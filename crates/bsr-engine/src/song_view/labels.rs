use crate::overlay::HudQuad;
use bsr_game::song_view::SongLayout;
use glam::{Mat4, Quat, Vec2, Vec3};
use std::collections::HashMap;
use std::sync::OnceLock;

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
/// The digits' ink in their boxes (Teko-Bold.png): from row 5 down to row 32.
pub(super) const INK_TOP: f32 = 5.0;
pub(super) const INK_BOTTOM: f32 = 32.0;
/// Font units over the beat's line.
const LIFT: f32 = 4.0;

const NUMBER_HEIGHT: f32 = 0.24;
const NUMBER_GAP: f32 = 1.6;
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

#[derive(Clone, Debug, PartialEq)]
pub struct BookmarkMark {
    pub time: f32,
    pub name: String,
    /// sRGB rgba 0..1.
    pub color: [f32; 4],
}

#[derive(Clone, Copy)]
struct Glyph {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    xoffset: f32,
    yoffset: f32,
    xadvance: f32,
}

fn font_glyphs() -> &'static HashMap<u32, Glyph> {
    static GLYPHS: OnceLock<HashMap<u32, Glyph>> = OnceLock::new();
    GLYPHS.get_or_init(|| {
        const JSON: &str = include_str!("../../../../web/assets/fonts/Teko-Bold.json");
        let mut map = HashMap::new();
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(JSON) {
            if let Some(chars) = v.get("chars").and_then(|c| c.as_array()) {
                for ch in chars {
                    let Some(id) = ch.get("id").and_then(|x| x.as_u64()) else {
                        continue;
                    };
                    let f = |k: &str| ch.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
                    map.insert(
                        id as u32,
                        Glyph {
                            x: f("x"),
                            y: f("y"),
                            w: f("width"),
                            h: f("height"),
                            xoffset: f("xoffset"),
                            yoffset: f("yoffset"),
                            xadvance: f("xadvance"),
                        },
                    );
                }
            }
        }
        map
    })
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
    floor_y: f32,
    atlas: [f32; 2],
) {
    let Some((t0, t1)) = layout.window() else {
        return;
    };
    let from = beats.partition_point(|b| b.time < t0);
    let to = beats.partition_point(|b| b.time <= t1);
    let y = LABEL_Y + floor_y;
    let anchor = |t: f32| layout.position(x, y, t);
    let unit = NUMBER_HEIGHT / (INK_BOTTOM - INK_TOP);
    for i in from..to {
        let mark = beats[i];
        let (Some(p), Some(yaw)) = (anchor(mark.time), layout.yaw_at(mark.time)) else {
            continue;
        };
        let gap = [Some(i + 1), i.checked_sub(1)]
            .into_iter()
            .flatten()
            .filter_map(|k| beats.get(k))
            .find_map(|o| anchor(o.time))
            .map_or(f32::INFINITY, |q| (q - p).length());
        let mut every = 1;
        while gap * (every as f32) < NUMBER_GAP * NUMBER_HEIGHT && every < 1 << 16 {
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
        let rot = Quat::from_rotation_y(yaw.to_radians());
        let lane_right = rot * Vec3::X;
        let lane_forward = rot * Vec3::Z;
        let text = mark.beat.to_string();
        let glyphs = text.bytes().map(|d| DIGITS[(d - b'0') as usize]);
        let mut pen = 0.0f32;
        for [gx, gy, gw, gh, advance] in glyphs {
            let origin =
                p + lane_right * (pen * unit) + lane_forward * ((INK_BOTTOM + LIFT) * unit);
            out.push(quad(
                origin,
                lane_right * (gw * unit),
                -lane_forward * (gh * unit),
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

/// Flat 3D bookmark lines and MSDF labels to the right of the beat numbers.
pub(super) fn bookmark_labels(
    out: &mut Vec<HudQuad>,
    bookmarks: &[BookmarkMark],
    layout: &SongLayout,
    fade: &Fade,
    lanes: f32,
    label_x: f32,
    floor_y: f32,
    atlas: [f32; 2],
) {
    if bookmarks.is_empty() {
        return;
    }
    let Some((t0, t1)) = layout.window() else {
        return;
    };
    let from = bookmarks.partition_point(|b| b.time < t0);
    let to = bookmarks.partition_point(|b| b.time <= t1);
    if from >= to {
        return;
    }
    let glyphs = font_glyphs();
    let band_y = LABEL_Y + floor_y + 0.001;
    let text_y = LABEL_Y + floor_y + 0.003;
    let unit = NUMBER_HEIGHT / (INK_BOTTOM - INK_TOP);
    const BAND_BACK: f32 = -0.02;
    const BAND_FRONT: f32 = LIFT * (NUMBER_HEIGHT / (INK_BOTTOM - INK_TOP)) + NUMBER_HEIGHT + 0.04;
    const BAND_DEPTH: f32 = BAND_FRONT - BAND_BACK;
    const PAD_RIGHT: f32 = 0.14;
    for bm in &bookmarks[from..to] {
        let (Some(p_label), Some(yaw)) = (layout.position(label_x, text_y, bm.time), layout.yaw_at(bm.time)) else {
            continue;
        };
        let alpha = fade.at(layout.z_at(bm.time).unwrap_or(0.0));
        if alpha <= 0.0 {
            continue;
        }
        let rot = Quat::from_rotation_y(yaw.to_radians());
        let lane_right = rot * Vec3::X;
        let lane_forward = rot * Vec3::Z;
        let text_w: f32 = bm
            .name
            .chars()
            .filter_map(|ch| glyphs.get(&(ch as u32)))
            .map(|g| g.xadvance * unit)
            .sum();
        if let Some(p_left) = layout.position(-lanes, band_y, bm.time) {
            let line_len = (lanes + label_x + text_w + PAD_RIGHT).max(0.1);
            out.push(quad(
                p_left + lane_forward * BAND_FRONT,
                lane_right * line_len,
                -lane_forward * BAND_DEPTH,
                [0.0; 4],
                [bm.color[0], bm.color[1], bm.color[2], 0.32 * bm.color[3] * alpha],
                1.0,
            ));
        }
        let text_color = [
            0.75 + 0.25 * bm.color[0],
            0.75 + 0.25 * bm.color[1],
            0.75 + 0.25 * bm.color[2],
            alpha,
        ];
        let mut pen = 0.0f32;
        for ch in bm.name.chars() {
            let Some(&g) = glyphs.get(&(ch as u32)) else {
                continue;
            };
            if g.w > 0.0 && g.h > 0.0 {
                let origin = p_label
                    + lane_right * ((pen + g.xoffset) * unit)
                    + lane_forward * ((LIFT - g.yoffset + INK_TOP) * unit);
                out.push(quad(
                    origin,
                    lane_right * (g.w * unit),
                    -lane_forward * (g.h * unit),
                    [
                        g.x / atlas[0],
                        g.y / atlas[1],
                        (g.x + g.w) / atlas[0],
                        (g.y + g.h) / atlas[1],
                    ],
                    text_color,
                    0.0,
                ));
            }
            pen += g.xadvance;
        }
    }
}

/// Over each column's middle at `time`, as large as the columns' spacing allows.
pub(super) fn channel_icons(
    out: &mut Vec<HudQuad>,
    icons: &[ChannelIcon],
    layout: &SongLayout,
    time: f32,
    floor_y: f32,
    camera: &Camera,
    atlas: [f32; 2],
) {
    let Some((t0, t1)) = layout.window() else {
        return;
    };
    let time = time.clamp(t0, t1);
    let y = LABEL_Y + floor_y;
    let anchors: Vec<Option<Vec3>> = icons
        .iter()
        .map(|i| layout.position((i.x[0] + i.x[1]) * 0.5, y, time))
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
