use std::path::PathBuf;
#[cfg(not(target_vendor = "apple"))]
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
#[cfg(not(target_vendor = "apple"))]
use std::thread::JoinHandle;
use std::time::Instant;

use bsr_engine::gpu::Gpu;

use super::frame::save_opaque;
use crate::gpu::Scene;
use crate::ui::{UiFrame, UiPainter};

pub(super) enum PresentUi {
    Direct(Option<UiFrame>),
    CacheUpdate(Option<UiFrame>),
    CacheReuse,
}

impl PresentUi {
    fn into_frame(self) -> Option<UiFrame> {
        match self {
            PresentUi::Direct(f) | PresentUi::CacheUpdate(f) => f,
            PresentUi::CacheReuse => None,
        }
    }
}

pub(super) struct PresentJob {
    pub(super) scene: Arc<Scene>,
    pub(super) ui: PresentUi,
    pub(super) swap_shot: Option<PathBuf>,
    pub(super) ui_shot: Option<PathBuf>,
    pub(super) profiling: bool,
}

#[derive(Default)]
pub(super) struct PresentOutcome {
    pub(super) presented: bool,
    pub(super) no_image: bool,
    pub(super) acquire_ms: f64,
    pub(super) encode_submit_ms: f64,
    pub(super) present_ms: f64,
}

struct WorkerState {
    gpu: Gpu,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    painter: Option<UiPainter>,
}

impl WorkerState {
    fn configure(&mut self, config: wgpu::SurfaceConfiguration) {
        self.config = config;
        self.surface.configure(&self.gpu.device, &self.config);
    }

    fn present(&mut self, job: PresentJob) -> PresentOutcome {
        let mut out = PresentOutcome::default();
        let t_acq = Instant::now();
        let current = self.surface.get_current_texture();
        if job.profiling {
            out.acquire_ms = t_acq.elapsed().as_secs_f64() * 1000.0;
        }
        match current {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                out.presented = true;
                let t_enc = Instant::now();
                let mut encoder =
                    self.gpu
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("present"),
                        });
                job.scene
                    .encode_copy_to(&self.gpu, &mut encoder, &frame.texture);
                if let Some(painter) = &mut self.painter {
                    let size = [self.config.width, self.config.height];
                    match job.ui {
                        PresentUi::Direct(Some(ui_frame)) => painter.paint(
                            &self.gpu.device,
                            &self.gpu.queue,
                            &mut encoder,
                            &frame.texture,
                            size,
                            Some(&job.scene.encoded_view),
                            ui_frame,
                        ),
                        PresentUi::CacheUpdate(Some(ui_frame)) => painter.paint_cached(
                            &self.gpu.device,
                            &self.gpu.queue,
                            &mut encoder,
                            &frame.texture,
                            size,
                            Some(&job.scene.encoded_view),
                            ui_frame,
                        ),
                        PresentUi::CacheReuse => {
                            painter.composite_cached(&mut encoder, &frame.texture, size)
                        }
                        PresentUi::Direct(None) | PresentUi::CacheUpdate(None) => {}
                    }
                }
                self.gpu.queue.submit(Some(encoder.finish()));
                if job.profiling {
                    out.encode_submit_ms = t_enc.elapsed().as_secs_f64() * 1000.0;
                }
                let readable = self.config.usage.contains(wgpu::TextureUsages::COPY_SRC);
                if let Some(path) = job.swap_shot {
                    if readable {
                        save_opaque(&self.gpu, &frame.texture, &path);
                    }
                }
                if let Some(path) = job.ui_shot {
                    if readable {
                        save_opaque(&self.gpu, &frame.texture, &path);
                        println!(
                            "{}",
                            serde_json::json!({"event": "uiShot", "path": path.display().to_string()})
                        );
                    } else {
                        eprintln!("uishot: the swapchain takes no copies");
                    }
                }
                let t_pres = Instant::now();
                self.gpu.queue.present(frame);
                if job.profiling {
                    out.present_ms = t_pres.elapsed().as_secs_f64() * 1000.0;
                }
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                if let (Some(painter), Some(ui_frame)) = (&mut self.painter, job.ui.into_frame()) {
                    painter.apply_textures(
                        &self.gpu.device,
                        &self.gpu.queue,
                        ui_frame.textures_delta,
                    );
                }
                self.surface.configure(&self.gpu.device, &self.config);
            }
            _ => {
                if let (Some(painter), Some(ui_frame)) = (&mut self.painter, job.ui.into_frame()) {
                    painter.apply_textures(
                        &self.gpu.device,
                        &self.gpu.queue,
                        ui_frame.textures_delta,
                    );
                }
                out.no_image = true;
            }
        }
        out
    }
}

#[cfg(not(target_vendor = "apple"))]
enum Cmd {
    Present(PresentJob),
    Configure(wgpu::SurfaceConfiguration, Sender<()>),
    Quit,
}

#[cfg(not(target_vendor = "apple"))]
struct Worker {
    tx: Sender<Cmd>,
    done_rx: Receiver<PresentOutcome>,
    in_flight: bool,
    drained: Option<PresentOutcome>,
    handle: Option<JoinHandle<()>>,
}

#[cfg(not(target_vendor = "apple"))]
impl Worker {
    fn spawn(state: WorkerState) -> Result<Worker, WorkerState> {
        let (start_tx, start_rx) = mpsc::channel::<WorkerState>();
        let (tx, rx) = mpsc::channel::<Cmd>();
        let (done_tx, done_rx) = mpsc::channel::<PresentOutcome>();
        let spawned = std::thread::Builder::new()
            .name("present".into())
            .spawn(move || {
                let Ok(mut state) = start_rx.recv() else {
                    return;
                };
                while let Ok(cmd) = rx.recv() {
                    match cmd {
                        Cmd::Present(job) => {
                            if done_tx.send(state.present(job)).is_err() {
                                break;
                            }
                        }
                        Cmd::Configure(config, reply) => {
                            state.configure(config);
                            let _ = reply.send(());
                        }
                        Cmd::Quit => break,
                    }
                }
            });
        let handle = match spawned {
            Ok(handle) => handle,
            Err(e) => {
                eprintln!("present thread: {e}");
                return Err(state);
            }
        };
        start_tx
            .send(state)
            .map_err(|mpsc::SendError(state)| state)?;
        Ok(Worker {
            tx,
            done_rx,
            in_flight: false,
            drained: None,
            handle: Some(handle),
        })
    }

    fn wait(&mut self) -> (Option<PresentOutcome>, f64) {
        if !self.in_flight {
            return (self.drained.take(), 0.0);
        }
        let t = Instant::now();
        self.in_flight = false;
        let out = self.done_rx.recv().ok();
        (out, t.elapsed().as_secs_f64() * 1000.0)
    }

    fn configure(&mut self, config: wgpu::SurfaceConfiguration) {
        if self.in_flight {
            self.in_flight = false;
            self.drained = self.done_rx.recv().ok();
        }
        let (reply_tx, reply_rx) = mpsc::channel();
        if self.tx.send(Cmd::Configure(config, reply_tx)).is_ok() {
            let _ = reply_rx.recv();
        }
    }

    fn submit(&mut self, job: PresentJob) -> Option<PresentOutcome> {
        let shot = job.swap_shot.is_some() || job.ui_shot.is_some();
        self.tx.send(Cmd::Present(job)).ok()?;
        if shot {
            return self.done_rx.recv().ok();
        }
        self.in_flight = true;
        None
    }
}

#[cfg(not(target_vendor = "apple"))]
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Quit);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

enum Mode {
    #[cfg(not(target_vendor = "apple"))]
    Threaded(Worker),
    Inline(WorkerState),
}

pub(super) struct Presenter {
    mode: Mode,
}

impl Presenter {
    pub(super) fn new(
        gpu: Gpu,
        surface: wgpu::Surface<'static>,
        config: wgpu::SurfaceConfiguration,
        painter: Option<UiPainter>,
    ) -> Presenter {
        let state = WorkerState {
            gpu,
            surface,
            config,
            painter,
        };
        // wgpu's Metal acquire reads the layer's NSWindow, which AppKit allows on the main thread only.
        #[cfg(target_vendor = "apple")]
        let mode = Mode::Inline(state);
        #[cfg(not(target_vendor = "apple"))]
        let mode = Worker::spawn(state).map_or_else(Mode::Inline, Mode::Threaded);
        Presenter { mode }
    }

    pub(super) fn threaded(&self) -> bool {
        match self.mode {
            #[cfg(not(target_vendor = "apple"))]
            Mode::Threaded(_) => true,
            Mode::Inline(_) => false,
        }
    }

    pub(super) fn wait(&mut self) -> (Option<PresentOutcome>, f64) {
        match &mut self.mode {
            #[cfg(not(target_vendor = "apple"))]
            Mode::Threaded(worker) => worker.wait(),
            Mode::Inline(_) => (None, 0.0),
        }
    }

    pub(super) fn configure(&mut self, config: wgpu::SurfaceConfiguration) {
        match &mut self.mode {
            #[cfg(not(target_vendor = "apple"))]
            Mode::Threaded(worker) => worker.configure(config),
            Mode::Inline(state) => state.configure(config),
        }
    }

    pub(super) fn submit(&mut self, job: PresentJob) -> Option<PresentOutcome> {
        match &mut self.mode {
            #[cfg(not(target_vendor = "apple"))]
            Mode::Threaded(worker) => worker.submit(job),
            Mode::Inline(state) => Some(state.present(job)),
        }
    }
}
