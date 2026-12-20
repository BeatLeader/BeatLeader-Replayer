use crate::overlay::HudQuad;
use bsr_game::song_view::SongLayout;
use glam::{Mat4, Vec2, Vec3};

/// Teko-Bold.json's digits: atlas x, y, width, height and advance (font units are atlas texels).
pub(super) const DIGITS: [[f32; 5]; 10] = [
    [330.0, 369.0, 29.0, 37.0, 21.042],
    [460.0, 369.0, 22.0, 37.0, 13.566],
    [484.0, 369.0, 28.0, 37.0, 19.698],
    [407.0, 317.0, 29.0, 37.0, 20.034],
    [438.0, 317.0, 31.0, 37.0, 21.294],
    [471.0, 317.0, 30.0, 37.0, 20.916],
    [25.0, 265.0, 29.0, 37.0, 20.748],
    [56.0, 265.0, 28.0, 37.0, 17.724],
    [86.0, 265.0, 29.0, 37.0, 20.916],
    [117.0, 265.0, 29.0, 37.0, 20.748],
];
/// The digits' ink in their boxes (Teko-Bold.png): from row 5 down to row 32, ending 5 columns short of the right.
pub(super) const INK_TOP: f32 = 5.0;
pub(super) const INK_BOTTOM: f32 = 32.0;
pub(super) const INK_RIGHT: f32 = 5.0;
/// Font units over the beat's line.
const LIFT: f32 = 4.0;

/// A number's height: metres, and screen pixels at least and at most.
const NUMBER_HEIGHT: f32 = 0.2;
const NUMBER_PX: [f32; 2] = [13.0, 34.0];
/// Numbers at least this many heights apart, else every 4th, 16th, ... beat.
const NUMBER_GAP: f32 = 1.8;
const BEATS_PER_BAR: u32 = 4;
const ICON_SIZE: f32 = 0.26;
const ICON_PX: [f32; 2] = [14.0, 44.0];
/// Metres over the floor.
const LABEL_Y: f32 = 0.02;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeatMark {
    pub time: f32,
    pub beat: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChannelIcon {
    /// The column's edges across.
    pub x: [f32; 2],
    /// sRGB.
    pub color: [f32; 3],
    /// Atlas pixels: x, y, width, height.
    pub rect: [f32; 4],
}

pub(super) struct Camera {
    pub(super) view_proj: Mat4,
    pub(super) right: Vec3,
    pub(super) up: Vec3,
    pub(super) viewport: [f32; 2],
}

impl Camera {
    pub(super) fn new(view: Mat4, proj: Mat4, viewport: [u32; 2]) -> Camera {
        Camera {
            view_proj: proj * view,
            right: view.row(0).truncate().normalize_or_zero(),
            up: view.row(1).truncate().normalize_or_zero(),
            viewport: [viewport[0] as f32, viewport[1] as f32],
        }
    }

    /// Pixels from the viewport's centre, y up; None behind the camera.
    pub(super) fn pixel(&self, p: Vec3) -> Option<Vec2> {
        let c = self.view_proj * p.extend(1.0);
        (c.w > 1e-3)
            .then(|| Vec2::new(c.x / c.w * self.viewport[0], c.y / c.w * self.viewport[1]) * 0.5)
    }

    /// Screen pixels a metre up the screen spans at `p`.
    fn scale(&self, p: Vec3) -> Option<f32> {
        Some((self.pixel(p + self.up * 0.1)? - self.pixel(p)?).length() * 10.0)
    }
}

/// As the shader fades the window.
pub(super) struct Fade {
    pub(super) z: [f32; 2],
    pub(super) metres: [f32; 2],
}

impl Fade {
    fn at(&self, z: f32) -> f32 {
        let near = ((z - self.z[0]) / self.metres[0].max(1e-4)).clamp(0.0, 1.0);
        let far = ((self.z[1] - z) / self.metres[1].max(1e-4)).clamp(0.0, 1.0);
        near * far
    }
}

fn quad(origin: Vec3, u: Vec3, v: Vec3, uv: [f32; 4], color: [f32; 4], kind: f32) -> HudQuad {
    HudQuad {
        origin: origin.extend(kind).to_array(),
        u: u.extend(1.0).to_array(),
        v: v.extend(0.0).to_array(),
        uv,
        color,
        ..Default::default()
    }
}

/// Every beat while the numbers stand far enough apart, else every bar, every 4th bar, ...
pub(super) fn beat_numbers(
    out: &mut Vec<HudQuad>,
    beats: &[BeatMark],
    layout: &SongLayout,
    fade: &Fade,
    x: f32,
    camera: &Camera,
    atlas: [f32; 2],
) {
    let Some((t0, t1)) = layout.window() else {
        return;
    };
    let from = beats.partition_point(|b| b.time < t0);
    let to = beats.partition_point(|b| b.time <= t1);
    let anchor = |t: f32| layout.position(x, LABEL_Y, t);
    for i in from..to {
        let mark = beats[i];
        let Some(p) = anchor(mark.time) else {
            continue;
        };
        let (Some(ppm), Some(here)) = (camera.scale(p), camera.pixel(p)) else {
            continue;
        };
        if ppm <= 0.0 {
            continue;
        }
        let height = (NUMBER_HEIGHT * ppm).clamp(NUMBER_PX[0], NUMBER_PX[1]);
        // the on-screen gap to the next beat (the one before it at the window's end)
        let gap = [Some(i + 1), i.checked_sub(1)]
            .into_iter()
            .flatten()
            .filter_map(|k| beats.get(k))
            .find_map(|o| anchor(o.time))
            .and_then(|q| camera.pixel(q))
            .map_or(f32::INFINITY, |q| (q - here).length());
        let mut every = 1;
        while gap * (every as f32) < NUMBER_GAP * height && every < 1 << 16 {
            every *= BEATS_PER_BAR;
        }
        if !mark.beat.is_multiple_of(every) {
            continue;
        }
        let alpha = fade.at(layout.z_at(mark.time).unwrap_or(0.0));
        if alpha <= 0.0 {
            continue;
        }
        let bar = mark.beat.is_multiple_of(BEATS_PER_BAR);
        let color = if bar {
            [1.0, 1.0, 1.0, alpha]
        } else {
            [0.8, 0.86, 1.0, 0.8 * alpha]
        };
        let unit = height / ppm / (INK_BOTTOM - INK_TOP);
        let text = mark.beat.to_string();
        let glyphs = text.bytes().map(|d| DIGITS[(d - b'0') as usize]);
        let last = glyphs.clone().next_back().unwrap_or_default();
        let width: f32 = glyphs.clone().map(|g| g[4]).sum::<f32>() - last[4] + last[2] - INK_RIGHT;
        let mut pen = -width;
        for [gx, gy, gw, gh, advance] in glyphs {
            let origin = p + camera.right * (pen * unit) + camera.up * ((INK_BOTTOM + LIFT) * unit);
            out.push(quad(
                origin,
                camera.right * (gw * unit),
                -camera.up * (gh * unit),
                [
                    gx / atlas[0],
                    gy / atlas[1],
                    (gx + gw) / atlas[0],
                    (gy + gh) / atlas[1],
                ],
                color,
                0.0,
            ));
            pen += advance;
        }
    }
}

/// Over each column's middle at `time`, as large as the columns' spacing allows.
pub(super) fn channel_icons(
    out: &mut Vec<HudQuad>,
    icons: &[ChannelIcon],
    layout: &SongLayout,
    time: f32,
    camera: &Camera,
    atlas: [f32; 2],
) {
    let Some((t0, t1)) = layout.window() else {
        return;
    };
    let time = time.clamp(t0, t1);
    let anchors: Vec<Option<Vec3>> = icons
        .iter()
        .map(|i| layout.position((i.x[0] + i.x[1]) * 0.5, LABEL_Y, time))
        .collect();
    for (k, icon) in icons.iter().enumerate() {
        if icon.rect[2] <= 0.0 || icon.rect[3] <= 0.0 {
            continue;
        }
        let Some(p) = anchors[k] else {
            continue;
        };
        let (Some(ppm), Some(here)) = (camera.scale(p), camera.pixel(p)) else {
            continue;
        };
        if ppm <= 0.0 {
            continue;
        }
        let pitch = [k.checked_sub(1), Some(k + 1)]
            .into_iter()
            .flatten()
            .filter_map(|j| anchors.get(j).copied().flatten())
            .filter_map(|q| camera.pixel(q))
            .map(|q| (q - here).length())
            .fold(f32::INFINITY, f32::min);
        let size = (ICON_SIZE * ppm)
            .clamp(ICON_PX[0], ICON_PX[1])
            .min((0.92 * pitch).max(9.0));
        let side = size / ppm;
        let [x, y, w, h] = icon.rect;
        out.push(quad(
            p - camera.right * (side * 0.5) + camera.up * side,
            camera.right * side,
            -camera.up * side,
            [
                x / atlas[0],
                y / atlas[1],
                (x + w) / atlas[0],
                (y + h) / atlas[1],
            ],
            [icon.color[0], icon.color[1], icon.color[2], 0.95],
            4.0,
        ));
    }
}
