mod clipboard;
mod console;
mod cpu;
mod credentials;
mod dialogs;
pub(crate) mod file_types;
mod fonts;
mod game_install;
mod instance;
mod media_controls;
mod registry;
mod shell;
mod video_encoder;

use std::path::PathBuf;

use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
use windows::Win32::System::Environment::GetCommandLineW;
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};
use winit::dpi::PhysicalSize;
use winit::window::{Icon, WindowAttributes};

use super::{Traits, UserDirs};

pub(crate) use self::clipboard::{clipboard_text, set_clipboard_text};
pub(crate) use self::console::attach_parent_console;
pub(crate) use self::cpu::{process_cpu_seconds, thread_cpu};
pub(crate) use self::credentials::{delete_login_secret, load_login_secret, save_login_secret};
pub(crate) use self::dialogs::{file_dialog, pick_folder};
pub(crate) use self::fonts::{fallback_fonts, system_fonts};
pub(crate) use self::game_install::find_game_install;
pub(crate) use self::instance::claim_instance;
pub(crate) use self::media_controls::MediaControls;
pub(crate) use self::shell::{open_path, open_url};
pub(crate) use self::video_encoder::{
    no_codecs_found, probe_video_codecs, VideoEncoder, NO_VIDEO_ENCODER,
};
pub(crate) use super::fallbacks::{
    add_loop_event_fields, available_memory_mb, bring_to_front, corner_safe_insets, dismiss_picker,
    event_loop, event_loop_ended, inject_x11_keys, install_launch_handlers, keyboard_height,
    memory_footprint_mb, open_own_link, panel_scale, post_memory_warning, prepare_audio_output,
    relaunch, request_orientation, surface_size, take_audio_pause_request, take_opened_files,
    take_opened_urls, type_text, window_created, SystemGpu, OPENED_LINKS_VIA,
};
pub(crate) use super::native_tls::{tls_config, tls_stream};

pub(crate) const TRAITS: Traits = Traits {
    shift_insert_pastes: true,
    ..Traits::DESKTOP
};

pub(crate) const USER_AGENT_OS: &str = "Windows";
pub(crate) const REESABERS_MODULE_FILE: &str = "reesabers.dll";
pub(crate) const GPU_BACKENDS: &[wgpu::Backends] = &[wgpu::Backends::VULKAN, wgpu::Backends::DX12];

const ICON_RESOURCE: u16 = 1;

/// The settings roam (%APPDATA%); the logs and the cache stay on the machine (%LOCALAPPDATA%).
pub(crate) fn user_dirs() -> UserDirs {
    let under = |variable: &str| {
        std::env::var_os(variable).map(|a| PathBuf::from(a).join("BeatLeader").join("Replays"))
    };
    let local = under("LOCALAPPDATA");
    UserDirs {
        config: under("APPDATA"),
        cache: local.as_ref().map(|l| l.join("cache")),
        logs: local,
    }
}

/// Windows reports prefers-reduced-motion as "Animation effects" off.
pub(crate) fn reduced_motion() -> bool {
    let mut animations: i32 = 1;
    // SAFETY: the action writes one BOOL into `animations`
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut animations as *mut i32).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    read.is_ok() && animations == 0
}

pub(crate) fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
}

/// `mklink /J` needs no privilege.
#[cfg(test)]
pub(crate) fn make_directory_junction(
    link: &std::path::Path,
    target: &std::path::Path,
) -> Option<bool> {
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .is_ok_and(|o| o.status.success());
    Some(made)
}

/// The link as the raw command line has it.
pub(crate) fn link_after_url_switch(_next_argument: Option<String>) -> Option<String> {
    // SAFETY: the process' own NUL-terminated command line, read up to its NUL
    let command_line = unsafe {
        let line = GetCommandLineW();
        if line.is_null() {
            return None;
        }
        String::from_utf16_lossy(line.as_wide())
    };
    super::url_switch::link_after_url_switch(&command_line)
}

pub(crate) fn window_attributes(
    attributes: WindowAttributes,
    size: PhysicalSize<u32>,
) -> WindowAttributes {
    use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
    let attributes = attributes.with_inner_size(size);
    match Icon::from_resource(ICON_RESOURCE, None) {
        Ok(icon) => attributes
            .with_window_icon(Some(icon.clone()))
            .with_taskbar_icon(Some(icon)),
        Err(_) => attributes,
    }
}
