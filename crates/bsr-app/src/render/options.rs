//! What the Rendering tab and the Clip tool offer.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Quality {
    Standard,
    High,
    Best,
}

impl Quality {
    pub(crate) const ALL: [Quality; 3] = [Quality::Standard, Quality::High, Quality::Best];

    pub(crate) fn id(self) -> &'static str {
        match self {
            Quality::Standard => "standard",
            Quality::High => "high",
            Quality::Best => "best",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Quality::Standard => "Standard",
            Quality::High => "High",
            Quality::Best => "Best",
        }
    }

    pub(crate) fn of_id(id: &str) -> Option<Quality> {
        Quality::ALL.into_iter().find(|q| q.id() == id)
    }

    fn bits_per_pixel(self) -> f64 {
        match self {
            Quality::Standard => 0.07,
            Quality::High => 0.12,
            Quality::Best => 0.2,
        }
    }

    pub(crate) fn bitrate(self, width: u32, height: u32, fps: u32) -> u32 {
        (width as f64 * height as f64 * fps as f64 * self.bits_per_pixel()).min(u32::MAX as f64)
            as u32
    }
}

/// 16:9 heights.
pub(crate) const HEIGHTS: [u32; 4] = [720, 1080, 1440, 2160];
pub(crate) const FRAME_RATES: [u32; 3] = [30, 60, 120];

/// Even, as NV12 needs.
pub(crate) fn size_of_height(height: u32) -> (u32, u32) {
    ((height * 16 / 9) & !1, height & !1)
}

/// The GIF sizes (the longer side) and frame rates the Clip tool offers.
pub(crate) const CLIP_SIZES: [u32; 3] = [320, 480, 640];
pub(crate) const CLIP_RATES: [u32; 3] = [15, 25, 30];

/// The GIF of `crop` of a view `aspect` (width / height) wide, `size` on its longer side.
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
        assert_eq!(Quality::High.bitrate(1920, 1080, 60), 14_929_920);
        assert_eq!(Quality::Standard.bitrate(1280, 720, 30), 1_935_360);
        assert_eq!(Quality::Best.bitrate(100_000, 100_000, 240), u32::MAX);
        for quality in Quality::ALL {
            assert_eq!(Quality::of_id(quality.id()), Some(quality));
        }
        assert_eq!(Quality::of_id("ultra"), None);
    }

    #[test]
    fn clips_keep_the_crop_shape_on_their_longer_side() {
        let view = 16.0 / 9.0;
        assert_eq!(clip_size([0.0, 0.0, 1.0, 1.0], view, 480), (480, 270));
        assert_eq!(clip_size([0.25, 0.0, 0.5, 1.0], view, 480), (213, 480));
        assert_eq!(clip_size([0.5, 0.5, 1.0, 1.0], view, 320), (320, 180));
        assert_eq!(clip_size([0.0, 0.0, 1.0, 0.0001], view, 640), (640, 1));
    }
}
