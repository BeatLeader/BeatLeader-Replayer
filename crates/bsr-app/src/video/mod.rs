pub(crate) mod container;
pub(crate) mod decode;
mod element;
pub(crate) mod frame;
mod stats;
pub(crate) mod stream;
pub(crate) mod vp9;

pub(crate) use decode::Input;
pub(crate) use element::VideoElement;
pub(crate) use frame::Frame;
pub(crate) use stats::STATS;

pub(crate) const NO_DECODER: Option<&str> = crate::platform::NO_VIDEO_DECODER;

/// --video-bgra: Media Foundation's RGB32 swapped to RGBA, even where the video processor gives RGBA.
pub(crate) static FORCE_BGRA: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
