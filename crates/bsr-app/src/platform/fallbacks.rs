use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use bsr_engine::gpu::Gpu;
use winit::dpi::PhysicalSize;
use winit::window::Window;

use super::AudioPauseReason;

#[cfg_attr(windows, allow(dead_code))]
pub(crate) const MAKE_DEFAULT_LABEL: &str = "Make default";
#[cfg_attr(windows, allow(dead_code))]
pub(crate) const MAKE_DEFAULT_TIP: &str =
    "Make this app the default for .bsor, playlists and links.";

#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn attach_parent_console() {}

#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn reduced_motion() -> bool {
    false
}

#[cfg_attr(target_vendor = "apple", allow(dead_code))]
pub(crate) const OPENED_LINKS_VIA: &str = "system";

#[cfg_attr(target_vendor = "apple", allow(dead_code))]
pub(crate) fn take_opened_files() -> Vec<PathBuf> {
    Vec::new()
}

#[cfg_attr(target_vendor = "apple", allow(dead_code))]
pub(crate) fn take_opened_urls() -> Vec<String> {
    Vec::new()
}

#[cfg_attr(target_vendor = "apple", allow(dead_code))]
pub(crate) fn install_launch_handlers() {}

#[cfg_attr(target_os = "ios", allow(dead_code))]
pub(crate) fn prepare_audio_output() {}

#[cfg_attr(target_os = "ios", allow(dead_code))]
pub(crate) fn take_audio_pause_request() -> Option<AudioPauseReason> {
    None
}

#[cfg_attr(target_os = "ios", allow(dead_code))]
pub(crate) fn keyboard_height() -> f32 {
    0.0
}

#[cfg_attr(target_os = "ios", allow(dead_code))]
pub(crate) fn corner_safe_insets() -> Option<[f32; 4]> {
    None
}

#[cfg_attr(target_os = "ios", allow(dead_code))]
pub(crate) fn memory_footprint_mb() -> Option<f64> {
    None
}

#[cfg_attr(target_os = "ios", allow(dead_code))]
pub(crate) fn available_memory_mb() -> Option<f64> {
    None
}

#[cfg_attr(target_os = "ios", allow(dead_code))]
pub(crate) fn add_loop_event_fields(
    _event: &mut serde_json::Value,
    _redraw_events: u64,
    _pumped: u64,
    _inactive: bool,
) {
}

#[cfg_attr(target_os = "ios", allow(dead_code))]
pub(crate) fn type_text(_window: &Window, _text: &str) {}

#[cfg_attr(target_os = "ios", allow(dead_code))]
pub(crate) fn request_orientation(_which: &str) {}

#[cfg_attr(target_os = "ios", allow(dead_code))]
pub(crate) fn dismiss_picker() {}

#[cfg_attr(target_os = "ios", allow(dead_code))]
pub(crate) fn post_memory_warning() {}

#[cfg_attr(target_os = "ios", allow(dead_code))]
pub(crate) fn open_own_link(_link: &str) {}

#[cfg_attr(target_os = "linux", allow(dead_code))]
pub(crate) fn inject_x11_keys(_window: &Window, _spec: &str) -> Result<(), String> {
    Err("no X11 here".into())
}

#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn is_reparse_point(_metadata: &std::fs::Metadata) -> bool {
    false
}

#[cfg(test)]
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn make_directory_junction(
    _link: &std::path::Path,
    _target: &std::path::Path,
) -> Option<bool> {
    None
}

#[cfg_attr(any(windows, target_os = "linux"), allow(dead_code))]
pub(crate) fn find_game_install() -> Option<PathBuf> {
    None
}

#[cfg_attr(target_os = "linux", allow(dead_code))]
pub(crate) fn relaunch(args: &[String]) {
    if let Ok(exe) = std::env::current_exe() {
        super::spawn_relaunch(exe, args);
    }
}

#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn link_after_url_switch(next_argument: Option<String>) -> Option<String> {
    next_argument
}

#[cfg_attr(any(target_os = "ios", target_os = "linux"), allow(dead_code))]
pub(crate) fn window_created(_window: &Window) {}

#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn event_loop(
    _activate: bool,
    _hide_from_dock: bool,
) -> Result<winit::event_loop::EventLoop<()>, String> {
    winit::event_loop::EventLoop::new().map_err(|e| e.to_string())
}

#[cfg_attr(target_os = "linux", allow(dead_code))]
pub(crate) fn event_loop_ended() {}

#[cfg_attr(target_os = "ios", allow(dead_code))]
pub(crate) fn surface_size(window: &Window) -> PhysicalSize<u32> {
    window.inner_size()
}

/// The panel's pixels per pixel the system has the window draw, at most 1.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn panel_scale(_window: &Window) -> f64 {
    1.0
}

#[cfg_attr(target_vendor = "apple", allow(dead_code))]
pub(crate) fn bring_to_front(window: &Window) {
    window.focus_window();
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) struct SystemGpu;

#[cfg_attr(target_os = "macos", allow(dead_code))]
impl SystemGpu {
    pub(crate) fn hold() -> SystemGpu {
        SystemGpu
    }

    pub(crate) fn offscreen_opened(&self, _gpu: &Gpu) {}

    pub(crate) fn window_opened(&self, _gpu: &Gpu, _lost: &Arc<Mutex<Option<String>>>) {}
}

/// Not yet here: the Rendering tab shows only where videos encode, and the Clip tool's Open GIF and Show folder do
/// nothing.
#[cfg_attr(any(windows, target_os = "linux"), allow(dead_code))]
pub(crate) fn open_path(_path: &std::path::Path) {}

const NO_ENCODER_YET: &str = "Rendering videos needs the Windows or Linux app for now.";

#[cfg_attr(any(windows, target_os = "linux"), allow(dead_code))]
pub(crate) const NO_VIDEO_ENCODER: Option<&str> = Some(NO_ENCODER_YET);

#[cfg_attr(any(windows, target_os = "linux"), allow(dead_code))]
pub(crate) fn no_codecs_found() -> &'static str {
    NO_ENCODER_YET
}

/// The codecs this system encodes: none yet.
#[cfg_attr(any(windows, target_os = "linux"), allow(dead_code))]
pub(crate) fn probe_video_codecs() -> Vec<crate::render::CodecSupport> {
    Vec::new()
}

/// No encoder on this system yet.
#[cfg_attr(any(windows, target_os = "linux"), allow(dead_code))]
pub(crate) struct VideoEncoder {
    pub(crate) hardware: bool,
}

#[cfg_attr(any(windows, target_os = "linux"), allow(dead_code))]
impl VideoEncoder {
    pub(crate) fn create(_spec: &super::EncoderSpec) -> Result<VideoEncoder, String> {
        Err(NO_VIDEO_ENCODER.unwrap_or_default().into())
    }

    pub(crate) fn video(&mut self, _nv12: &[u8], _index: u64) -> Result<(), String> {
        Ok(())
    }

    pub(crate) fn audio(&mut self, _pcm: &[i16], _first: u64) -> Result<(), String> {
        Ok(())
    }

    pub(crate) fn finish(self) -> Result<(), String> {
        Ok(())
    }

    pub(crate) fn discard(self) {}
}
