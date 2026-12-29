#[cfg(target_vendor = "apple")]
mod apple;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(windows, target_vendor = "apple"))]
mod video_frames;
#[cfg(windows)]
pub mod windows;

#[cfg(target_vendor = "apple")]
pub(crate) use self::apple::{VideoDecoder, NO_VIDEO_DECODER};
#[cfg(target_os = "linux")]
pub(crate) use self::linux::{VideoDecoder, NO_VIDEO_DECODER};
#[cfg(windows)]
pub(crate) use self::windows::{VideoDecoder, NO_VIDEO_DECODER};
