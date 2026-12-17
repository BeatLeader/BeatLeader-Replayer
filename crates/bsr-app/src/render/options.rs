//! What the Rendering tab and the Clip tool offer.

use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VideoCodec {
    H264,
    Hevc,
    Av1,
}

impl VideoCodec {
    pub(crate) const ALL: [VideoCodec; 3] = [VideoCodec::H264, VideoCodec::Hevc, VideoCodec::Av1];

    pub(crate) fn id(self) -> &'static str {
        match self {
            VideoCodec::H264 => "h264",
            VideoCodec::Hevc => "hevc",
            VideoCodec::Av1 => "av1",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            VideoCodec::H264 => "H.264",
            VideoCodec::Hevc => "HEVC",
            VideoCodec::Av1 => "AV1",
        }
    }

    pub(crate) fn of_id(id: &str) -> Option<VideoCodec> {
        VideoCodec::ALL.into_iter().find(|c| c.id() == id)
    }
}

/// A codec this system encodes, on the GPU or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CodecSupport {
    pub(crate) codec: VideoCodec,
    pub(crate) hardware: bool,
}

impl CodecSupport {
    pub(crate) fn label(self) -> String {
        if self.hardware {
            self.codec.label().to_owned()
        } else {
            format!("{} (software)", self.codec.label())
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Quality {
    Standard,
    High,
    Best,
    /// The bitrate the user set.
    Custom,
}

impl Quality {
    pub(crate) const ALL: [Quality; 4] = [
        Quality::Standard,
        Quality::High,
        Quality::Best,
        Quality::Custom,
    ];

    pub(crate) fn id(self) -> &'static str {
        match self {
            Quality::Standard => "standard",
            Quality::High => "high",
            Quality::Best => "best",
            Quality::Custom => "custom",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Quality::Standard => "Standard",
            Quality::High => "High",
            Quality::Best => "Best",
            Quality::Custom => "Custom",
        }
    }

    pub(crate) fn of_id(id: &str) -> Option<Quality> {
        Quality::ALL.into_iter().find(|q| q.id() == id)
    }

    fn bits_per_pixel(self) -> Option<f64> {
        match self {
            Quality::Standard => Some(0.07),
            Quality::High => Some(0.12),
            Quality::Best => Some(0.2),
            Quality::Custom => None,
        }
    }

    /// The preset's; Custom has none.
    pub(crate) fn bitrate(self, width: u32, height: u32, fps: u32) -> Option<u32> {
        self.bits_per_pixel().map(|bits| {
            (width as f64 * height as f64 * fps as f64 * bits).min(u32::MAX as f64) as u32
        })
    }

    /// Custom's is `custom_kbps`, else High's.
    pub(crate) fn effective_bitrate(
        self,
        custom_kbps: Option<u32>,
        width: u32,
        height: u32,
        fps: u32,
    ) -> u32 {
        let high = || {
            Quality::High
                .bitrate(width, height, fps)
                .unwrap_or_default()
        };
        match self.bitrate(width, height, fps) {
            Some(bitrate) => bitrate,
            None => custom_kbps.map_or_else(high, |kbps| kbps.saturating_mul(1000)),
        }
    }
}

/// The Bitrate slider: kbps = MIN * (MAX / MIN)^t for t in 0..1.
pub(crate) const BITRATE_MIN_KBPS: u32 = 1000;
pub(crate) const BITRATE_MAX_KBPS: u32 = 200_000;

/// The slider's kbps at `t`: 100 kbps steps below 10 Mbps, 1 Mbps steps above.
pub(crate) fn slider_kbps(t: f64) -> u32 {
    let (min, max) = (BITRATE_MIN_KBPS as f64, BITRATE_MAX_KBPS as f64);
    let kbps = min * (max / min).powf(t.clamp(0.0, 1.0));
    let step = if kbps < 10_000.0 { 100.0 } else { 1000.0 };
    ((kbps / step).round() * step).clamp(min, max) as u32
}

/// Where `bps` sits on the slider.
pub(crate) fn slider_position(bps: u32) -> f64 {
    let (min, max) = (BITRATE_MIN_KBPS as f64, BITRATE_MAX_KBPS as f64);
    let kbps = (bps as f64 / 1000.0).clamp(min, max);
    (kbps / min).ln() / (max / min).ln()
}

pub(crate) fn bitrate_text(bps: u32) -> String {
    let kbps = bps as f64 / 1000.0;
    if kbps < 10_000.0 {
        format!("{:.1} Mbps", kbps / 1000.0)
    } else {
        format!("{:.0} Mbps", kbps / 1000.0)
    }
}

/// The AAC beside the video.
pub(crate) const AUDIO_BITRATE: u32 = 192_000;

/// The rough size of `seconds` of video: the bitrates' mean, container aside.
pub(crate) fn estimated_bytes(video_bps: u32, seconds: f64) -> f64 {
    (video_bps as f64 + AUDIO_BITRATE as f64) * seconds / 8.0
}

fn size_text(bytes: f64) -> String {
    let mb = bytes / 1e6;
    if mb < 10.0 {
        format!("{mb:.1} MB")
    } else if mb < 1000.0 {
        format!("{mb:.0} MB")
    } else {
        format!("{:.1} GB", bytes / 1e9)
    }
}

/// For the open replay's `seconds` of video, else for a minute.
pub(crate) fn estimate_text(video_bps: u32, seconds: Option<f64>) -> String {
    match seconds {
        Some(seconds) => format!(
            "About {} for this replay.",
            size_text(estimated_bytes(video_bps, seconds))
        ),
        None => format!(
            "About {} a minute.",
            size_text(estimated_bytes(video_bps, 60.0))
        ),
    }
}

/// 16:9 heights.
pub(crate) const HEIGHTS: [u32; 4] = [720, 1080, 1440, 2160];
pub(crate) const FRAME_RATES: [u32; 3] = [30, 60, 120];

/// Even, as NV12 needs.
pub(crate) fn size_of_height(height: u32) -> (u32, u32) {
    ((height * 16 / 9) & !1, height & !1)
}

/// The Clip tool's files: an animated WebP (the default) or a GIF.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ClipFormat {
    #[default]
    Webp,
    Gif,
}

impl ClipFormat {
    pub(crate) const ALL: [ClipFormat; 2] = [ClipFormat::Webp, ClipFormat::Gif];

    /// The file's extension, and the format's id in state.json.
    pub(crate) fn extension(self) -> &'static str {
        match self {
            ClipFormat::Webp => "webp",
            ClipFormat::Gif => "gif",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            ClipFormat::Webp => "WebP",
            ClipFormat::Gif => "GIF",
        }
    }

    pub(crate) fn of_extension(extension: &str) -> Option<ClipFormat> {
        ClipFormat::ALL
            .into_iter()
            .find(|f| f.extension().eq_ignore_ascii_case(extension))
    }

    pub(crate) fn of_path(path: &Path) -> Option<ClipFormat> {
        ClipFormat::of_extension(path.extension()?.to_str()?)
    }
}

/// The clip sizes (the longer side) and frame rates the Clip tool offers.
pub(crate) const CLIP_SIZES: [u32; 3] = [320, 480, 640];
pub(crate) const CLIP_RATES: [u32; 3] = [15, 25, 30];

/// The clip of `crop` of a view `aspect` (width / height) wide, `size` on its longer side.
pub(crate) fn clip_size(crop: [f64; 4], aspect: f64, size: u32) -> (u32, u32) {
    let w = (crop[2] - crop[0]) * aspect;
    let h = crop[3] - crop[1];
    let other = |a: f64, b: f64| ((size as f64 * a / b).round() as u32).max(1);
    if w >= h {
        (size, other(h, w))
    } else {
        (other(w, h), size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_even_and_sixteen_by_nine() {
        assert_eq!(size_of_height(1080), (1920, 1080));
        assert_eq!(size_of_height(720), (1280, 720));
        assert_eq!(size_of_height(2160), (3840, 2160));
        assert_eq!(size_of_height(1441), (2560, 1440));
    }

    #[test]
    fn bitrates_follow_the_quality() {
        assert_eq!(Quality::High.bitrate(1920, 1080, 60), Some(14_929_920));
        assert_eq!(Quality::Standard.bitrate(1280, 720, 30), Some(1_935_360));
        assert_eq!(Quality::Best.bitrate(100_000, 100_000, 240), Some(u32::MAX));
        assert_eq!(Quality::Custom.bitrate(1920, 1080, 60), None);
        for quality in Quality::ALL {
            assert_eq!(Quality::of_id(quality.id()), Some(quality));
        }
        assert_eq!(Quality::of_id("ultra"), None);
    }

    #[test]
    fn custom_bitrates_are_the_users_else_high() {
        assert_eq!(
            Quality::Custom.effective_bitrate(Some(25_000), 1920, 1080, 60),
            25_000_000
        );
        assert_eq!(
            Quality::Custom.effective_bitrate(None, 1920, 1080, 60),
            14_929_920
        );
        assert_eq!(
            Quality::Best.effective_bitrate(Some(25_000), 1280, 720, 30),
            5_529_600
        );
    }

    #[test]
    fn codecs_round_trip_their_ids() {
        for codec in VideoCodec::ALL {
            assert_eq!(VideoCodec::of_id(codec.id()), Some(codec));
        }
        assert_eq!(VideoCodec::of_id("vp9"), None);
        let software = CodecSupport {
            codec: VideoCodec::Av1,
            hardware: false,
        };
        assert_eq!(software.label(), "AV1 (software)");
        let hardware = CodecSupport {
            codec: VideoCodec::Hevc,
            hardware: true,
        };
        assert_eq!(hardware.label(), "HEVC");
    }

    #[test]
    fn the_slider_is_logarithmic_and_snapped() {
        assert_eq!(slider_kbps(0.0), 1000);
        assert_eq!(slider_kbps(1.0), 200_000);
        assert_eq!(slider_kbps(-1.0), 1000);
        assert_eq!(slider_kbps(0.5), 14_000);
        assert_eq!(slider_kbps(0.3), 4_900);
        assert!((slider_position(1_000_000) - 0.0).abs() < 1e-12);
        assert!((slider_position(200_000_000) - 1.0).abs() < 1e-12);
        assert!((slider_position(500_000_000) - 1.0).abs() < 1e-12);
        for kbps in [1000, 4_900, 14_000, 123_000, 200_000] {
            assert_eq!(slider_kbps(slider_position(kbps * 1000)), kbps);
        }
    }

    #[test]
    fn bitrates_read_in_mbps() {
        assert_eq!(bitrate_text(14_929_920), "15 Mbps");
        assert_eq!(bitrate_text(9_940_000), "9.9 Mbps");
        assert_eq!(bitrate_text(1_000_000), "1.0 Mbps");
        assert_eq!(bitrate_text(10_000_000), "10 Mbps");
    }

    #[test]
    fn sizes_are_estimated_from_the_bitrates() {
        assert_eq!(estimated_bytes(14_929_920, 60.0), 113_414_400.0);
        assert_eq!(estimate_text(14_929_920, None), "About 113 MB a minute.");
        assert_eq!(
            estimate_text(14_929_920, Some(200.0)),
            "About 378 MB for this replay."
        );
        assert_eq!(
            estimate_text(1_000_000, Some(10.0)),
            "About 1.5 MB for this replay."
        );
        assert_eq!(
            estimate_text(199_065_600, Some(600.0)),
            "About 14.9 GB for this replay."
        );
    }

    #[test]
    fn clips_keep_the_crop_shape_on_their_longer_side() {
        let view = 16.0 / 9.0;
        assert_eq!(clip_size([0.0, 0.0, 1.0, 1.0], view, 480), (480, 270));
        assert_eq!(clip_size([0.25, 0.0, 0.5, 1.0], view, 480), (213, 480));
        assert_eq!(clip_size([0.5, 0.5, 1.0, 1.0], view, 320), (320, 180));
        assert_eq!(clip_size([0.0, 0.0, 1.0, 0.0001], view, 640), (640, 1));
    }

    #[test]
    fn clip_files_are_known_by_their_extension() {
        assert_eq!(
            ClipFormat::of_path(Path::new("a/b.WebP")),
            Some(ClipFormat::Webp)
        );
        assert_eq!(
            ClipFormat::of_path(Path::new("b.gif")),
            Some(ClipFormat::Gif)
        );
        assert_eq!(ClipFormat::of_path(Path::new("b.mp4")), None);
        assert_eq!(ClipFormat::of_path(Path::new("gif")), None);
        assert_eq!(ClipFormat::default(), ClipFormat::Webp);
    }
}
