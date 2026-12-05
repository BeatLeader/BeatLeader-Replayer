mod cpu;
mod keychain;
mod now_playing;
mod opened;
mod video;

use winit::window::Window;

use super::{Claim, Incoming};

pub(crate) use self::cpu::{process_cpu_seconds, thread_cpu};
pub(crate) use self::keychain::{delete_login_secret, load_login_secret, save_login_secret};
pub(crate) use self::now_playing::MediaControls;
pub(in crate::platform) use self::opened::{push_files, push_link};
pub(crate) use self::opened::{take_opened_files, take_opened_urls};
pub(crate) use self::video::{VideoDecoder, NO_VIDEO_DECODER};

pub(crate) const GPU_BACKENDS: &[wgpu::Backends] = &[wgpu::Backends::METAL];

/// The system brings the app forward itself when it hands it a file or a link.
pub(crate) fn bring_to_front(_window: &Window) {}

/// LaunchServices (macOS) and UIKit (iOS) run one process per app.
pub(crate) fn claim_instance(
    _part: Option<&str>,
    _messages: &[String],
    _forward: bool,
    _deliver: fn(Incoming),
) -> Claim {
    Claim::Alone("the system keeps one instance".into())
}
