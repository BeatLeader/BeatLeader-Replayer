/// winit ignores the event loop's exit where the loop never returns (iOS), so the shell remembers it too. A macro: the
/// callers hold borrows of other fields.
macro_rules! quit {
    ($shell:ident, $el:ident) => {{
        $shell.quit = true;
        $el.exit()
    }};
}

mod crash;
mod device_lost;
mod events;
mod frame;
mod keys;
mod offscreen;
mod presenter;
mod render;
mod report;
mod requests;
mod script;
mod script_run;
mod touch;
mod window;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bsr_engine::gpu::{Gpu, LimitsChoice};

use self::script::ScriptStep;
use crate::app::App;
use crate::cli::Launch;
use crate::platform;

pub(crate) use self::crash::install_panic_hook;
pub(crate) use self::offscreen::run_offscreen;
pub(crate) use self::render::run_render;

/// Explorer and the desktops start one process per selected file: a .bsor and its zip arrive apart.
const FILE_BATCH: Duration = Duration::from_millis(400);
const NO_IMAGE_PARK: u32 = 3;
const PARK_RETRY: Duration = Duration::from_millis(250);

#[derive(Default)]
pub(super) struct ShellProfile {
    pub(super) frames: u64,
    pub(super) app_frame_ms: f64,
    pub(super) view_ms: f64,
    pub(super) ui_run_ms: f64,
    pub(super) acquire_ms: f64,
    pub(super) encode_submit_ms: f64,
    pub(super) present_ms: f64,
    pub(super) wait_present_ms: f64,
    pub(super) wait_gpu_ms: f64,
    /// Frames that reached the swapchain.
    pub(super) presented: u64,
    pub(super) between_ms: f64,
    pub(super) last_end: Option<Instant>,
}

impl ShellProfile {
    pub(super) fn json(&self) -> serde_json::Value {
        let n = self.frames.max(1) as f64;
        let mean = |v: f64| (v / n * 1000.0).round() / 1000.0;
        serde_json::json!({
            "frames": self.frames,
            "appFrame": mean(self.app_frame_ms),
            "view": mean(self.view_ms),
            "uiRun": mean(self.ui_run_ms),
            "acquire": mean(self.acquire_ms),
            "encodeSubmit": mean(self.encode_submit_ms),
            "present": mean(self.present_ms),
            "waitPresent": mean(self.wait_present_ms),
            "waitGpu": mean(self.wait_gpu_ms),
            "presented": self.presented,
            "between": mean(self.between_ms),
        })
    }
}

struct Shell {
    launch: Launch,
    app: Option<App>,
    ui: Option<crate::ui::Ui>,
    presenter: Option<presenter::Presenter>,
    window: Option<Arc<winit::window::Window>>,
    surface: Option<wgpu::Surface<'static>>,
    config: Option<wgpu::SurfaceConfiguration>,
    error: Option<String>,
    modifiers: winit::keyboard::ModifiersState,
    scale: f64,
    /// CSS px.
    cursor: (f64, f64),
    left_mouse_down: bool,
    swapchain_reads: u32,
    opened: Instant,
    script: Vec<ScriptStep>,
    script_at: usize,
    ui_shot: Option<PathBuf>,
    dropped: Vec<PathBuf>,
    crashed: bool,
    minimized: bool,
    hidden_next: Instant,
    occluded: bool,
    no_image: u32,
    retry_at: Instant,
    no_park: bool,
    /// [frames drawn, hidden ticks] since the last "loop" event.
    loop_counts: [u64; 2],
    loop_since: Instant,
    rects_written: Option<String>,
    media: Option<crate::integration::media_session::MediaSession>,
    present_modes: Vec<wgpu::PresentMode>,
    device_lost_reason: Arc<Mutex<Option<String>>>,
    crash_box_gpu: Option<Gpu>,
    destroyed: bool,
    frame_due: Option<Instant>,
    /// fpsLimit's interval and its grid's next point.
    fps_grid: Option<(Duration, Instant)>,
    pending_files: Vec<PathBuf>,
    pending_at: Instant,
    quit: bool,
    redraw_events: u64,
    pumped: u64,
    /// (id, CSS px) of the fingers that began on the scene, not the UI.
    scene_touches: Vec<(u64, (f64, f64))>,
    /// Between the system's resign-active and become-active.
    inactive: bool,
    cached_view: Option<(Instant, crate::ui::View)>,
    view_dirty: bool,
    ui_next: Option<Instant>,
    ui_dirty: bool,
    /// The last drawn frame was not presented: a newer one takes its place.
    unpresented: bool,
    /// When the present thread last reported a frame shown.
    shown_at: Instant,
    /// The last frame's submission, while the loop may draw past the present thread.
    on_gpu: Option<wgpu::SubmissionIndex>,
    /// platform::panel_scale; None: the window may have changed displays, or its display its mode.
    panel_scale: Option<f64>,
    logged_panel_scale: f64,
    shell_profile: ShellProfile,
}

impl Shell {
    fn new(mut launch: Launch) -> Shell {
        let now = Instant::now();
        let script = std::mem::take(&mut launch.ui_script)
            .into_iter()
            .map(|(at, text)| ScriptStep::parse(at, text))
            .collect();
        Shell {
            pending_files: launch.initial_files.clone(),
            pending_at: now,
            no_park: launch.no_park,
            launch,
            app: None,
            ui: None,
            presenter: None,
            window: None,
            surface: None,
            config: None,
            error: None,
            modifiers: Default::default(),
            scale: 1.0,
            cursor: (0.0, 0.0),
            left_mouse_down: false,
            swapchain_reads: 0,
            opened: now,
            script,
            script_at: 0,
            ui_shot: None,
            dropped: Vec::new(),
            crashed: false,
            minimized: false,
            hidden_next: now,
            occluded: false,
            no_image: 0,
            retry_at: now,
            loop_counts: [0, 0],
            loop_since: now,
            rects_written: None,
            media: None,
            present_modes: Vec::new(),
            device_lost_reason: Arc::new(Mutex::new(None)),
            crash_box_gpu: None,
            destroyed: false,
            frame_due: None,
            fps_grid: None,
            quit: false,
            redraw_events: 0,
            pumped: 0,
            scene_touches: Vec::new(),
            inactive: false,
            cached_view: None,
            view_dirty: true,
            ui_next: None,
            ui_dirty: true,
            unpresented: false,
            shown_at: now,
            on_gpu: None,
            panel_scale: None,
            logged_panel_scale: 1.0,
            shell_profile: ShellProfile::default(),
        }
    }

    fn css_view(&self) -> (f64, f64) {
        self.config.as_ref().map_or((0.0, 0.0), |c| {
            (
                f64::from(c.width) / self.scale,
                f64::from(c.height) / self.scale,
            )
        })
    }
}

fn limits(launch: &Launch) -> LimitsChoice {
    if launch.default_limits {
        LimitsChoice::SpecDefault
    } else {
        LimitsChoice::Adapter
    }
}

/// Must run after Gpu::with_limits (which sets the gate from the adapter) and before any environment loads.
fn apply_no_indirect_draws(launch: &Launch) {
    if launch.no_indirect_draws {
        bsr_engine::gpu::INDIRECT_DRAWS.store(false, std::sync::atomic::Ordering::Relaxed);
        println!(
            "{}",
            serde_json::json!({"event": "noIndirectDraws", "indirectDraws": false})
        );
    }
}

pub(crate) fn run_window(launch: Launch) -> Result<(), String> {
    let activate = launch.activate.unwrap_or(!launch.automated);
    let event_loop = platform::event_loop(activate, launch.automated && !activate)?;
    event_loop.set_control_flow(winit::event_loop::ControlFlow::Poll);
    platform::install_launch_handlers();
    let mut shell = Shell::new(launch);
    let ran = event_loop.run_app(&mut shell).map_err(|e| e.to_string());
    if ran.is_ok() {
        platform::event_loop_ended();
    }
    let error = ran.err().or_else(|| shell.error.take());
    if let Some(app) = &mut shell.app {
        if error.is_none() {
            report::finish(app, &shell.launch, Some(&shell.shell_profile));
        } else {
            app.audio.finish();
        }
        app.render_queue_shut_down();
        app.net.finish();
    }
    error.map_or(Ok(()), Err)
}
