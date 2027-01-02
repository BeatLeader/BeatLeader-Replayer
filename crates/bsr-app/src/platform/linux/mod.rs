mod clipboard;
mod cpu;
pub(crate) mod file_types;
mod file_uri;
mod fonts;
mod game_install;
mod instance;
mod mpris;
mod portal;
mod secret_service;
mod shell;
mod tls;
mod video_encoder;
mod x11_keys;

use std::path::PathBuf;

use winit::dpi::PhysicalSize;
use winit::window::{Window, WindowAttributes};

use super::{Traits, UserDirs};

pub(crate) use self::clipboard::{clipboard_text, set_clipboard_text};
pub(crate) use self::cpu::{process_cpu_seconds, thread_cpu};
pub(crate) use self::fonts::{fallback_fonts, system_fonts};
pub(crate) use self::game_install::find_game_install;
pub(crate) use self::instance::claim_instance;
pub(crate) use self::mpris::MediaControls;
pub(crate) use self::portal::{file_dialog, pick_folder};
pub(crate) use self::secret_service::{delete_login_secret, load_login_secret, save_login_secret};
pub(crate) use self::shell::{open_path, open_url};
pub(crate) use self::tls::{tls_config, tls_stream};
pub(crate) use self::video_encoder::{
    no_codecs_found, probe_video_codecs, VideoEncoder, NO_VIDEO_ENCODER,
};
#[cfg(test)]
pub(crate) use super::fallbacks::make_directory_junction;
pub(crate) use super::fallbacks::{
    add_loop_event_fields, attach_parent_console, available_memory_mb, corner_safe_insets,
    dismiss_picker, event_loop, install_launch_handlers, is_reparse_point, keyboard_height,
    link_after_url_switch, memory_footprint_mb, open_own_link, panel_scale, post_memory_warning,
    prepare_audio_output, reduced_motion, request_orientation, surface_size,
    take_audio_pause_request, take_opened_files, take_opened_urls, type_text, SystemGpu,
    OPENED_LINKS_VIA,
};

pub(crate) const TRAITS: Traits = Traits {
    x11_key_injection: true,
    unmapped_window_is_minimized: true,
    media_controls_take_media_keys: true,
    ..Traits::DESKTOP
};

pub(crate) const USER_AGENT_OS: &str = "Linux";
pub(crate) const REESABERS_MODULE_FILE: &str = "libreesabers.so";
pub(crate) const GPU_BACKENDS: &[wgpu::Backends] = &[wgpu::Backends::VULKAN];

/// The desktop entry's id: the dock takes the window's name and icon from it.
const APP_ID: &str = "com.beatleader.replay";
const FOLDER_NAME: &str = "beatleader-replays";

/// XDG's config, cache and state folders.
pub(crate) fn user_dirs() -> UserDirs {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let xdg = |variable: &str, default: &str| {
        std::env::var_os(variable)
            .map(PathBuf::from)
            .or_else(|| home.as_ref().map(|h| h.join(default)))
            .map(|d| d.join(FOLDER_NAME))
    };
    UserDirs {
        config: xdg("XDG_CONFIG_HOME", ".config"),
        cache: xdg("XDG_CACHE_HOME", ".cache"),
        logs: xdg("XDG_STATE_HOME", ".local/state"),
    }
}

/// The AppImage's own file: the binary inside its mount goes away with the process.
fn appimage() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
}

/// What the system starts for this copy.
pub(super) fn launchable_exe() -> PathBuf {
    appimage().unwrap_or_else(|| std::env::current_exe().unwrap_or_default())
}

pub(crate) fn relaunch(args: &[String]) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    super::spawn_relaunch(appimage().unwrap_or(exe), args);
}

pub(crate) fn window_attributes(
    attributes: WindowAttributes,
    size: PhysicalSize<u32>,
) -> WindowAttributes {
    use winit::platform::wayland::WindowAttributesExtWayland;
    use winit::platform::x11::WindowAttributesExtX11;
    let attributes = attributes.with_inner_size(size);
    let attributes = WindowAttributesExtX11::with_name(attributes, APP_ID, FOLDER_NAME);
    let attributes = WindowAttributesExtWayland::with_name(attributes, APP_ID, FOLDER_NAME);
    let icon = image::load_from_memory(include_bytes!(
        "../../../../../web/assets/img/favicon-128.png"
    ))
    .ok()
    .and_then(|image| {
        let rgba = image.to_rgba8();
        let (width, height) = rgba.dimensions();
        winit::window::Icon::from_rgba(rgba.into_raw(), width, height).ok()
    });
    match icon {
        Some(icon) => attributes.with_window_icon(Some(icon)),
        None => attributes,
    }
}

/// The portal's dialogs are tied to the window; the clipboard uses Wayland's own when the window is a Wayland one.
pub(crate) fn window_created(window: &Window) {
    portal::set_parent_window(window);
    clipboard::init_clipboard(window);
}

/// The clipboard's Wayland worker ends while winit's display is still there.
pub(crate) fn event_loop_ended() {
    clipboard::drop_clipboard();
}

/// Wayland lets no client take the focus: the window asks for attention there.
pub(crate) fn bring_to_front(window: &Window) {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    super::fallbacks::bring_to_front(window);
    if matches!(
        window.window_handle().map(|h| h.as_raw()),
        Ok(RawWindowHandle::Wayland(_))
    ) {
        window.request_user_attention(Some(winit::window::UserAttentionType::Informational));
    }
}

pub(crate) fn inject_x11_keys(window: &Window, spec: &str) -> Result<(), String> {
    x11_keys::send_x11_input(window, spec)
}
