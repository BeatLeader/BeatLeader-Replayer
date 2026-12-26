mod clipboard;
mod display;
pub(crate) mod file_types;
mod fonts;
mod gpu;
mod open_documents;
mod panels;

use std::path::PathBuf;

use winit::dpi::PhysicalSize;
use winit::window::WindowAttributes;

use super::{Traits, UserDirs};

pub(crate) use self::clipboard::{clipboard_text, set_clipboard_text};
pub(crate) use self::display::panel_scale;
pub(crate) use self::fonts::{fallback_fonts, system_fonts};
pub(crate) use self::gpu::SystemGpu;
pub(crate) use self::panels::{file_dialog, pick_folder};
pub(crate) use super::apple::{
    bring_to_front, claim_instance, delete_login_secret, load_login_secret, process_cpu_seconds,
    save_login_secret, take_opened_files, take_opened_urls, thread_cpu, MediaControls,
    VideoDecoder, GPU_BACKENDS, NO_VIDEO_DECODER,
};
#[cfg(test)]
pub(crate) use super::fallbacks::make_directory_junction;
pub(crate) use super::fallbacks::{
    add_loop_event_fields, attach_parent_console, available_memory_mb, corner_safe_insets,
    dismiss_picker, event_loop_ended, find_game_install, inject_x11_keys, is_reparse_point,
    keyboard_height, link_after_url_switch, memory_footprint_mb, open_own_link, open_path,
    post_memory_warning, prepare_audio_output, probe_video_codecs, reduced_motion,
    request_orientation, surface_size, take_audio_pause_request, type_text, window_created,
    VideoEncoder, NO_VIDEO_ENCODER,
};
pub(crate) use super::native_tls::{tls_config, tls_stream};

pub(crate) const TRAITS: Traits = Traits {
    command_key_is_super: true,
    presents_newest_frame: true,
    system_keeps_one_instance: true,
    media_controls_take_media_keys: true,
    ..Traits::DESKTOP
};

pub(crate) const USER_AGENT_OS: &str = "macOS";
pub(crate) const REESABERS_MODULE_FILE: &str = "../Frameworks/libreesabers.dylib";
pub(crate) const OPENED_LINKS_VIA: &str = "appleEvent";

/// Info.plist's CFBundleIdentifier.
const BUNDLE_ID: &str = "com.beatleader.replay";

/// ~/Library/{Application Support, Caches, Logs}/<bundle id>.
pub(crate) fn user_dirs() -> UserDirs {
    let library = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library"));
    let under = |folder: &str| library.as_ref().map(|l| l.join(folder).join(BUNDLE_ID));
    UserDirs {
        config: under("Application Support"),
        cache: under("Caches"),
        logs: under("Logs"),
    }
}

/// The executable's .app ancestor.
fn enclosing_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .map(|p| p.to_owned())
}

/// This app's bundle, else the executable.
fn bundle() -> PathBuf {
    enclosing_bundle().unwrap_or_else(|| std::env::current_exe().unwrap_or_default())
}

/// Its process waited for on a thread.
pub(crate) fn open_url(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    if let Ok(mut child) = std::process::Command::new("/usr/bin/open").arg(url).spawn() {
        let _ = std::thread::Builder::new()
            .name("open".into())
            .spawn(move || child.wait());
    }
}

/// A new instance of the bundle through LaunchServices, so it runs as the app proper.
pub(crate) fn relaunch(args: &[String]) {
    let Some(bundle) = enclosing_bundle() else {
        super::fallbacks::relaunch(args);
        return;
    };
    match std::process::Command::new("/usr/bin/open")
        .arg("-n")
        .arg(bundle)
        .arg("--args")
        .args(args)
        .spawn()
    {
        Ok(child) => println!(
            "{}",
            serde_json::json!({"event": "relaunch", "open": child.id()})
        ),
        Err(e) => eprintln!("relaunch: {e}"),
    }
}

/// Finder's Open With, double-clicked files and the app's links reach the app.
pub(crate) fn install_launch_handlers() {
    open_documents::install();
}

pub(crate) fn window_attributes(
    attributes: WindowAttributes,
    size: PhysicalSize<u32>,
) -> WindowAttributes {
    attributes.with_inner_size(size)
}

/// winit activates the app at launch unless told not to; a background-only app has no Dock icon or menu bar.
pub(crate) fn event_loop(
    activate: bool,
    hide_from_dock: bool,
) -> Result<winit::event_loop::EventLoop<()>, String> {
    use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
    let mut builder = winit::event_loop::EventLoop::builder();
    builder.with_activate_ignoring_other_apps(activate);
    if hide_from_dock {
        builder.with_activation_policy(ActivationPolicy::Accessory);
    }
    builder.build().map_err(|e| e.to_string())
}
