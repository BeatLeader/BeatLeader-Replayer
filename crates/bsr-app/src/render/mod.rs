//! Video renders. The Rendering tab's queue runs each one as a process of its own (`--render`): the app offscreen on a
//! clock of its own, drawing frame after frame as fast as the GPU and the encoder go, never in real time. The song and
//! the hit sounds are mixed on that clock by the app's own mixer, not recorded, and encoded beside the frames. A clip
//! (`--clip`) is the same process making a WebP or a GIF of part of the replay: a rectangle of the view, no sound.

mod crop;
mod encode;
mod file_name;
mod nv12;
mod options;
mod process;
mod progress;
pub(crate) mod queue;
mod readback;

use std::path::{Path, PathBuf};

use bsr_shell_core::json::Json;

pub(crate) use self::crop::CropReader;
pub(crate) use self::encode::Encoder;
pub(crate) use self::file_name::default_folder;
pub(crate) use self::nv12::Nv12Reader;
pub(crate) use self::options::{
    bitrate_text, clip_size, estimate_text, size_of_height, slider_kbps, slider_position,
    ClipFormat, CodecSupport, Quality, VideoCodec, BITRATE_MAX_KBPS, BITRATE_MIN_KBPS, CLIP_RATES,
    CLIP_SIZES, FRAME_RATES, HEIGHTS,
};
pub(crate) use self::progress::Progress;

#[derive(Clone, Debug)]
pub(crate) struct RenderSpec {
    pub(crate) out: PathBuf,
    pub(crate) fps: u32,
    /// The video's mean bits per second.
    pub(crate) bitrate: u32,
    pub(crate) codec: VideoCodec,
    pub(crate) clip: Option<ClipSpec>,
}

/// A WebP or a GIF of part of the replay instead of the video.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ClipSpec {
    /// Song times.
    pub(crate) from: f64,
    pub(crate) until: f64,
    /// Fractions of the view's width and height: x0, y0, x1, y1.
    pub(crate) crop: [f64; 4],
    pub(crate) size: (u32, u32),
    /// The file's, as its extension says.
    pub(crate) format: ClipFormat,
}

impl ClipSpec {
    pub(crate) fn arguments(&self) -> [String; 3] {
        let [x0, y0, x1, y1] = self.crop;
        [
            format!("--clip={},{}", self.from, self.until),
            format!("--crop={x0},{y0},{x1},{y1}"),
            format!("--clip-size={}x{}", self.size.0, self.size.1),
        ]
    }
}

/// The file a render writes until it is complete.
pub(crate) fn part_path(out: &Path) -> PathBuf {
    let mut name = out.as_os_str().to_owned();
    name.push(".part");
    PathBuf::from(name)
}

/// The master volume of a render: a song mastered to full scale has hit sounds over it at 1, and clips.
const RENDER_VOLUME: f64 = 0.5;

/// Over the user's settings, never saved: one master volume (the user's music and hit sound mix kept), no sound delay
/// (picture and sound share one clock), no loop or next replay, no frame counter.
pub(crate) fn page_layer() -> Vec<(String, Json)> {
    [
        ("volume", Json::Num(RENDER_VOLUME)),
        ("soundDelay", Json::Num(0.0)),
        ("loopReplays", Json::Bool(false)),
        ("autoplayRandomScore", Json::Bool(false)),
        ("autoplayOnLoad", Json::Bool(true)),
        ("showFps", Json::Bool(false)),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_owned(), value))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn part_files_sit_beside_their_file() {
        assert_eq!(
            part_path(Path::new("videos/a b.mp4")),
            Path::new("videos/a b.mp4.part")
        );
    }

    #[test]
    fn page_layer_sets_one_clock_and_no_extras() {
        let layer = page_layer();
        assert_eq!(layer[0], ("volume".to_owned(), Json::Num(0.5)));
        assert_eq!(layer.len(), 6);
    }
}
