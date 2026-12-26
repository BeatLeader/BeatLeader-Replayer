use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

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
    /// Take the next frame's swapchain image once this one is presented, so the wait for it isn't the main thread's.
    pub(super) acquire_next: bool,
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
    /// The image taken ahead for the next job; goes back before the surface is configured or dropped.
    next: Option<wgpu::SurfaceTexture>,
    gpu: Gpu,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    painter: Option<UiPainter>,
}

impl WorkerState {
    fn configure(&mut self, config: wgpu::SurfaceConfiguration) {
        self.next = None;
        self.config = config;
        self.surface.configure(&self.gpu.device, &self.config);
    }

    fn present(&mut self, job: PresentJob) -> PresentOutcome {
        let mut out = PresentOutcome::default();
        let t_acq = Instant::now();
        let current = match self.next.take() {
            Some(frame) => wgpu::CurrentSurfaceTexture::Success(frame),
            None => self.surface.get_current_texture(),
        };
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
                if job.acquire_next {
                    let t_next = Instant::now();
                    // Without an image the next job asks again and handles the answer.
                    if let wgpu::CurrentSurfaceTexture::Success(frame)
                    | wgpu::CurrentSurfaceTexture::Suboptimal(frame) =
                        self.surface.get_current_texture()
                    {
                        self.next = Some(frame);
                    }
                    if job.profiling {
                        out.acquire_ms += t_next.elapsed().as_secs_f64() * 1000.0;
                    }
                }
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                if let (Some(painter), Some(ui_frame)) = (&mut self.painter, job.ui.into_frame()) {
                    painter.apply_textures(&self.gpu.device, &self.gpu.queue, ui_frame.textures_delta);
                }
                self.surface.configure(&self.gpu.device, &self.config);
            }
            _ => {
                if let (Some(painter), Some(ui_frame)) = (&mut self.painter, job.ui.into_frame()) {
                    painter.apply_textures(&self.gpu.device, &self.gpu.queue, ui_frame.textures_delta);
                }
                out.no_image = true;
            }
        }
        out
    }
}

enum Cmd {
    Present(PresentJob),
    Configure(wgpu::SurfaceConfiguration, Sender<()>),
    Quit,
}

enum Mode {
    #[cfg(not(target_os = "ios"))]
    Threaded {
        tx: Sender<Cmd>,
        done_rx: Receiver<PresentOutcome>,
        in_flight: bool,
        /// The last job's outcome, seen by `busy_after` before a `wait` took it.
        finished: Option<PresentOutcome>,
        handle: Option<JoinHandle<()>>,
    },
    #[cfg(target_os = "ios")]
    Inline(WorkerState),
}

/// Runs swapchain acquire, scene copy, egui paint, and present on a dedicated thread on desktop
/// (Windows, Linux, macOS; 1 frame in flight, double-buffered `Scene`), and inline on iOS.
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
            next: None,
            gpu,
            surface,
            config,
            painter,
        };
        #[cfg(not(target_os = "ios"))]
        {
            let (tx, rx) = mpsc::channel::<Cmd>();
            let (done_tx, done_rx) = mpsc::channel::<PresentOutcome>();
            let spawned = std::thread::Builder::new()
                .name("present".into())
                .spawn(move || {
                    let mut state = state;
                    while let Ok(cmd) = rx.recv() {
                        match cmd {
                            Cmd::Present(job) => {
                                let out = state.present(job);
                                if done_tx.send(out).is_err() {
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
            if let Ok(handle) = spawned {
                return Presenter {
                    mode: Mode::Threaded {
                        tx,
                        done_rx,
                        in_flight: false,
                        finished: None,
                        handle: Some(handle),
                    },
                };
            }
            // Fallback shouldn't happen unless OS refuses threads; unreachable since `state` moved.
            unreachable!("failed to spawn present thread")
        }
        #[cfg(target_os = "ios")]
        {
            Presenter {
                mode: Mode::Inline(state),
            }
        }
    }

    /// The present thread is still on its last job (or on the image for the next one) after `grace`.
    pub(super) fn busy_after(&mut self, grace: Duration) -> bool {
        match &mut self.mode {
            #[cfg(not(target_os = "ios"))]
            Mode::Threaded {
                done_rx,
                in_flight,
                finished,
                ..
            } => {
                if *in_flight {
                    match done_rx.recv_timeout(grace) {
                        Ok(out) => *finished = Some(out),
                        Err(mpsc::RecvTimeoutError::Timeout) => return true,
                        Err(mpsc::RecvTimeoutError::Disconnected) => {}
                    }
                    *in_flight = false;
                }
                false
            }
            #[cfg(target_os = "ios")]
            Mode::Inline(_) => {
                let _ = grace;
                false
            }
        }
    }

    /// Waits for any in-flight present to finish and returns its outcome (plus wait time in ms).
    pub(super) fn wait(&mut self) -> (Option<PresentOutcome>, f64) {
        match &mut self.mode {
            #[cfg(not(target_os = "ios"))]
            Mode::Threaded {
                done_rx,
                in_flight,
                finished,
                ..
            } => {
                if !*in_flight {
                    return (finished.take(), 0.0);
                }
                let t = Instant::now();
                let out = done_rx.recv().ok();
                *in_flight = false;
                (out, t.elapsed().as_secs_f64() * 1000.0)
            }
            #[cfg(target_os = "ios")]
            Mode::Inline(_) => (None, 0.0),
        }
    }

    /// Synchronously reconfigures the swapchain after draining any in-flight present.
    pub(super) fn configure(&mut self, config: wgpu::SurfaceConfiguration) -> Option<PresentOutcome> {
        let (prev, _) = self.wait();
        match &mut self.mode {
            #[cfg(not(target_os = "ios"))]
            Mode::Threaded { tx, .. } => {
                let (reply_tx, reply_rx) = mpsc::channel();
                if tx.send(Cmd::Configure(config, reply_tx)).is_ok() {
                    let _ = reply_rx.recv();
                }
            }
            #[cfg(target_os = "ios")]
            Mode::Inline(state) => state.configure(config),
        }
        prev
    }

    /// Submits `job` to the present thread (after waiting for the previous frame if still in flight).
    /// When a screenshot is requested, waits synchronously so the file is written before returning.
    pub(super) fn submit(&mut self, job: PresentJob) -> (Option<PresentOutcome>, f64) {
        let sync_shot = job.swap_shot.is_some() || job.ui_shot.is_some();
        match &mut self.mode {
            #[cfg(not(target_os = "ios"))]
            Mode::Threaded {
                tx,
                done_rx,
                in_flight,
                ..
            } => {
                let t = Instant::now();
                let mut out = if *in_flight {
                    *in_flight = false;
                    done_rx.recv().ok()
                } else {
                    None
                };
                let wait_ms = t.elapsed().as_secs_f64() * 1000.0;
                if tx.send(Cmd::Present(job)).is_ok() {
                    *in_flight = true;
                    if sync_shot {
                        out = done_rx.recv().ok();
                        *in_flight = false;
                    }
                }
                (out, wait_ms)
            }
            #[cfg(target_os = "ios")]
            Mode::Inline(state) => (Some(state.present(job)), 0.0),
        }
    }
}

impl Drop for Presenter {
    fn drop(&mut self) {
        let _ = self.wait();
        #[cfg(not(target_os = "ios"))]
        {
            let Mode::Threaded { tx, handle, .. } = &mut self.mode;
            let _ = tx.send(Cmd::Quit);
            if let Some(handle) = handle.take() {
                let _ = handle.join();
            }
        }
    }
}
