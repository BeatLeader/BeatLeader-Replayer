mod bytes;
mod container;
mod decode;
mod element;
mod frame;
pub mod platform;
mod stats;
mod stream;
mod vp9;

pub use decode::Input;
pub use element::{ElementState, VideoElement};
pub use frame::Frame;
pub use stats::STATS;
pub use stream::{Opener, RangeOpener, Stream};

pub const NO_DECODER: Option<&str> = crate::platform::NO_VIDEO_DECODER;

/// --video-bgra: Media Foundation's RGB32 swapped to RGBA, even where the video processor gives RGBA.
pub static FORCE_BGRA: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
