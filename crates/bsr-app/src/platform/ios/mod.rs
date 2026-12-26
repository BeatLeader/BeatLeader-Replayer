mod audio_session;
pub(crate) mod file_types;
mod fonts;
mod memory;
mod picker;
mod scene;
mod services;
mod window;

use std::path::PathBuf;

use objc2_foundation::NSURL;

use super::{LoginRedirect, Traits, UserDirs};

pub(crate) use self::audio_session::{prepare_audio_output, take_audio_pause_request};
pub(crate) use self::fonts::{fallback_fonts, system_fonts};
pub(crate) use self::memory::{
    add_loop_event_fields, available_memory_mb, memory_footprint_mb, post_memory_warning,
};
pub(crate) use self::picker::{dismiss_picker, file_dialog, pick_folder};
pub(crate) use self::services::{clipboard_text, open_own_link, open_url, set_clipboard_text};
pub(crate) use self::window::{
    corner_safe_insets, keyboard_height, request_orientation, surface_size, type_text,
    window_attributes, window_created,
};
pub(crate) use super::apple::{
    bring_to_front, claim_instance, delete_login_secret, load_login_secret, process_cpu_seconds,
    save_login_secret, take_opened_files, take_opened_urls, thread_cpu, MediaControls,
    VideoDecoder, GPU_BACKENDS, NO_VIDEO_DECODER,
};
#[cfg(test)]
pub(crate) use super::fallbacks::make_directory_junction;
pub(crate) use super::fallbacks::{
    attach_parent_console, event_loop, event_loop_ended, find_game_install, inject_x11_keys,
    is_reparse_point, link_after_url_switch, open_path, panel_scale, probe_video_codecs,
    reduced_motion, relaunch, SystemGpu, VideoEncoder, NO_VIDEO_ENCODER,
};
pub(crate) use super::native_tls::{tls_config, tls_stream};

pub(crate) const TRAITS: Traits = Traits {
    touch_screen: true,
    on_screen_keyboard: true,
    window_is_whole_screen: true,
    device_test_actions: true,
    event_loop_never_returns: true,
    draws_from_about_to_wait: true,
    system_keeps_one_instance: true,
    media_controls_take_media_keys: true,
    reads_launch_environment: true,
    login_redirect: LoginRedirect::AppLink,
    ..Traits::DESKTOP
};

pub(crate) const USER_AGENT_OS: &str = "iOS";
/// The App Store takes no loose dylibs: the module is a framework.
pub(crate) const REESABERS_MODULE_FILE: &str = "Frameworks/ReeSabers.framework/ReeSabers";
pub(crate) const OPENED_LINKS_VIA: &str = "scene";

/// The logs go to Documents/Logs, which the Files app shows (UIFileSharingEnabled).
pub(crate) fn user_dirs() -> UserDirs {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    UserDirs {
        config: home
            .as_ref()
            .map(|h| h.join("Library").join("Application Support")),
        cache: home.as_ref().map(|h| h.join("Library").join("Caches")),
        logs: home.as_ref().map(|h| h.join("Documents").join("Logs")),
    }
}

/// The scene delegate's class, registered before UIKit looks it up.
pub(crate) fn install_launch_handlers() {
    scene::install();
}

/// Ms since the process started, for the event log.
fn ms() -> f64 {
    let start = crate::app::PROCESS_START.get_or_init(std::time::Instant::now);
    (start.elapsed().as_secs_f64() * 10000.0).round() / 10.0
}

/// A security-scoped file (opened in place) is copied into tmp/Opened under a new name while its access is open, so the
/// loads (later, on their threads) read a file of the app's own; any other file is read where it is.
fn opened_file(url: &NSURL) -> Option<PathBuf> {
    let path = PathBuf::from(url.path()?.to_string());
    // SAFETY: balanced by stopAccessingSecurityScopedResource below when it returned true
    let scoped = unsafe { url.startAccessingSecurityScopedResource() };
    if !scoped {
        return Some(path);
    }
    let dir = std::env::temp_dir().join("Opened");
    let _ = std::fs::create_dir_all(&dir);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    let mut destination = dir.join(&name);
    let mut copy = 1;
    while destination.exists() {
        copy += 1;
        destination = dir.join(format!("{copy}-{name}"));
    }
    let copied = std::fs::copy(&path, &destination);
    // SAFETY: the access opened above
    unsafe { url.stopAccessingSecurityScopedResource() };
    match copied {
        Ok(bytes) => {
            println!(
                "{}",
                serde_json::json!({"event": "openedCopy", "from": path.display().to_string(), "to": destination.display().to_string(), "bytes": bytes})
            );
            Some(destination)
        }
        Err(e) => {
            eprintln!("{}: {e}", path.display());
            None
        }
    }
}
