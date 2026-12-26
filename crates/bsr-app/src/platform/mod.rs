use std::path::PathBuf;

use crate::integration::requests::Request;

#[cfg(target_vendor = "apple")]
mod apple;
#[cfg(target_os = "ios")]
mod ios;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "ios")]
use self::ios as backend;
#[cfg(target_os = "linux")]
use self::linux as backend;
#[cfg(target_os = "macos")]
use self::macos as backend;
#[cfg(windows)]
use self::windows as backend;

pub(crate) mod associations;
mod dialogs;
mod fallbacks;
#[cfg(any(windows, target_os = "linux", test))]
mod forwarded_message;
#[cfg(any(windows, target_os = "linux", test))]
mod game_install;
pub(crate) mod media_controls;
#[cfg(not(target_os = "linux"))]
mod native_tls;
#[cfg(any(windows, target_os = "linux", test))]
mod registration;
mod threads;
#[cfg(unix)]
mod unix;
#[cfg(any(windows, test))]
mod url_switch;
#[cfg(any(windows, target_vendor = "apple"))]
mod video_frames;

#[cfg(test)]
pub(crate) use backend::make_directory_junction;
pub(crate) use backend::{
    add_loop_event_fields, attach_parent_console, available_memory_mb, bring_to_front,
    claim_instance, clipboard_text, corner_safe_insets, delete_login_secret, dismiss_picker,
    event_loop, event_loop_ended, fallback_fonts, file_dialog, file_types, find_game_install,
    inject_x11_keys, install_launch_handlers, is_reparse_point, keyboard_height,
    link_after_url_switch, load_login_secret, memory_footprint_mb, open_own_link, open_path,
    open_url, panel_scale, pick_folder, post_memory_warning, prepare_audio_output,
    probe_video_codecs, process_cpu_seconds, reduced_motion, relaunch, request_orientation,
    save_login_secret, set_clipboard_text, surface_size, system_fonts, take_audio_pause_request,
    take_opened_files, take_opened_urls, thread_cpu, tls_config, tls_stream, type_text, user_dirs,
    window_attributes, window_created, MediaControls, SystemGpu, VideoDecoder, VideoEncoder,
    GPU_BACKENDS, NO_VIDEO_DECODER, NO_VIDEO_ENCODER, OPENED_LINKS_VIA, REESABERS_MODULE_FILE,
    TRAITS, USER_AGENT_OS,
};
pub(crate) use dialogs::{FileDialog, FolderPick, DIALOG_PROOF};
pub(crate) use threads::ThreadGroup;

/// A connection with the platform's TLS over it (the live socket's), and its TCP connection under it.
pub(crate) trait TlsStream: std::io::Read + std::io::Write + Send {
    fn tcp(&self) -> &std::net::TcpStream;
}

impl TlsStream for std::net::TcpStream {
    fn tcp(&self) -> &std::net::TcpStream {
        self
    }
}

/// A rendered video: `codec` + AAC in an MP4.
#[derive(Clone, Debug)]
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) struct EncoderSpec {
    pub(crate) path: PathBuf,
    /// Even.
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) fps: u32,
    /// The video's mean bits per second.
    pub(crate) bitrate: u32,
    pub(crate) codec: crate::render::VideoCodec,
    pub(crate) audio_rate: u32,
    pub(crate) channels: u32,
}

/// Where the app keeps settings.json and state.json, its disk cache, and bsr-app.log and crash.log.
pub(crate) struct UserDirs {
    pub(crate) config: Option<PathBuf>,
    pub(crate) cache: Option<PathBuf>,
    pub(crate) logs: Option<PathBuf>,
}

/// What differs between the systems beyond their services.
#[derive(Clone, Copy)]
pub(crate) struct Traits {
    pub(crate) command_key_is_super: bool,
    pub(crate) shift_insert_pastes: bool,
    pub(crate) touch_screen: bool,
    pub(crate) on_screen_keyboard: bool,
    pub(crate) window_is_whole_screen: bool,
    /// The ui-script's touches, typing, rotation, picker, memory-warning and own-link actions.
    pub(crate) device_test_actions: bool,
    /// The ui-script's `xkey:` action.
    pub(crate) x11_key_injection: bool,
    /// winit never returns from the event loop: the app ends the process itself.
    pub(crate) event_loop_never_returns: bool,
    /// A redraw request made while a frame is drawn is dropped: the loop draws each pass itself.
    pub(crate) draws_from_about_to_wait: bool,
    /// Without VSync the system hands out few swapchain images per refresh (macOS: about two): the loop draws on
    /// meanwhile, and each image gets the newest frame.
    pub(crate) presents_newest_frame: bool,
    /// The system sends no Occluded for an unmapped window.
    pub(crate) unmapped_window_is_minimized: bool,
    pub(crate) system_keeps_one_instance: bool,
    /// Registering media controls takes the media keys from the user's own player.
    pub(crate) media_controls_take_media_keys: bool,
    /// A launch by the system carries no arguments: test options come from the environment.
    pub(crate) reads_launch_environment: bool,
    pub(crate) login_redirect: LoginRedirect,
}

/// Where BeatLeader's login sends the browser back (RFC 8252).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub(crate) enum LoginRedirect {
    /// http://127.0.0.1:<port>/oauth: the desktop's, needing no registered scheme.
    Loopback,
    /// beatleader-replays://oauth: iOS suspends the app while Safari has the page, so nothing could listen.
    AppLink,
}

impl Traits {
    const DESKTOP: Traits = Traits {
        command_key_is_super: false,
        shift_insert_pastes: false,
        touch_screen: false,
        on_screen_keyboard: false,
        window_is_whole_screen: false,
        device_test_actions: false,
        x11_key_injection: false,
        event_loop_never_returns: false,
        draws_from_about_to_wait: false,
        presents_newest_frame: false,
        unmapped_window_is_minimized: false,
        system_keeps_one_instance: false,
        media_controls_take_media_keys: false,
        reads_launch_environment: false,
        login_redirect: LoginRedirect::Loopback,
    };
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub(crate) enum AudioPauseReason {
    Interruption,
    HeadphonesRemoved,
}

impl AudioPauseReason {
    pub(crate) fn name(self) -> &'static str {
        match self {
            AudioPauseReason::Interruption => "interruption",
            AudioPauseReason::HeadphonesRemoved => "headphones",
        }
    }
}

#[cfg_attr(target_vendor = "apple", allow(dead_code))]
pub(crate) enum Claim {
    /// This launch serves the channel for the process' life.
    Primary,
    /// The requests went to the running app (its PID when known).
    Forwarded(Option<u32>),
    /// No single instance (the reason).
    Alone(String),
}

#[derive(Clone, Debug)]
#[cfg_attr(target_vendor = "apple", allow(dead_code))]
pub(crate) struct Incoming {
    pub(crate) request: Request,
    pub(crate) from_pid: Option<u32>,
    pub(crate) via: &'static str,
}

/// The crash box's Reload: `program` with `args`.
fn spawn_relaunch(program: impl AsRef<std::ffi::OsStr>, args: &[String]) {
    match std::process::Command::new(program).args(args).spawn() {
        Ok(child) => println!(
            "{}",
            serde_json::json!({"event": "relaunch", "pid": child.id()})
        ),
        Err(e) => eprintln!("relaunch: {e}"),
    }
}
