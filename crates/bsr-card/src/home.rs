//! The web player's own card (beatleader-server docs/home-preview-v2.html), for links without a replay: the BLReplay
//! logo where a replay has the avatar, the name and a tagline beside it, what it plays along the bottom, an environment
//! shot behind.

use serde::Deserialize;
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Mask, Paint, Path, Pixmap, Point, Rect,
    SpreadMode, Transform,
};

use crate::fonts::{Family, FontSet};
use crate::layout::{self as l, Area, Colors, View};
use crate::paint::{self, baseline_px, Chip, ChipFill, ChipIcon, ChipStyle, Tab, TabIcon, Text};
use crate::raster::{self, to_byte, Bilinear};
use crate::render::{draw_body, Images};
use crate::score::{DEFAULT_LEFT_COLOR, DEFAULT_RIGHT_COLOR};
use crate::shapes::{self, Icon};
use crate::text::{self, Line};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeCard {
    /// One of the start page's environment shots.
    #[serde(default)]
    pub cover: Option<String>,
}

const TAB: &str = "BeatLeader";

/// BLReplay.svg's 1080 unit box: the page scales it so the ring's outer edge lands where the old logo's ring was in a
/// 132 px mark centred at (137.5, 120).
const MARK_UNIT: f32 = 172.37 / 953.35 * 132.0 / 182.0;
const MARK_LEFT: f32 = 137.5 - 66.0 + (135.275 - 540.0 * 172.37 / 953.35 - 44.0) * 132.0 / 182.0;
const MARK_TOP: f32 = 120.0 - 66.0 + (126.95 - 540.0 * 172.37 / 953.35 - 36.0) * 132.0 / 182.0;
/// Its ring's gradient line and stops, in its units.
const RING_GRADIENT: [(f32, f32); 2] = [(133.58, 129.2), (948.42, 944.03)];
const RING_STOPS: [(f32, [u8; 3]); 3] = [
    (0.0, [0xFF, 0x29, 0x73]),
    (0.5, [0xCB, 0x2A, 0xC8]),
    (1.0, [0x8B, 0x2A, 0xFF]),
];
/// Two chained drop-shadow() filters: (y, blur, alpha), the second cast by the logo and the first; drawn at half the
/// card's resolution.
const MARK_SHADOWS: [(f32, f32, f32); 2] = [(1.0, 2.0, 0.7 * 0.6), (5.0, 8.0, 0.7)];
const SHADOW_DIVISOR: f32 = 2.0;

const HERO: Area = Area {
    left: 437.0 - 208.0,
    top: 40.0,
    width: 208.0,
    height: 160.0,
};
const HERO_GAP: f32 = 4.0;
const TITLE: &str = "Replayer";
const TITLE_SIZES: (f32, f32) = (66.0, 40.0);
const TAGLINE: &str = "Watch Beat Saber replays, maps and live streams in your browser";
const TAGLINE_TEXT: f32 = 12.5;
const TAGLINE_LINE: f32 = 1.3;
const TAGLINE_OPACITY: f32 = 0.85;

const FEATURES: Area = Area {
    left: 21.0,
    top: 203.0,
    width: 470.0,
    height: 50.0,
};
const FEATURES_GAP: f32 = 7.0;
const FEATURE: ChipStyle = ChipStyle {
    height: 26.0,
    pad: 11.0,
    radius: 8.0,
    text: 12.5,
    gap: 6.0,
    icon: 12.0,
};
const FEATURE_LIST: [(Icon, &str); 4] = [
    (Icon::Play, "Replays"),
    (Icon::Map, "Maps"),
    (Icon::List, "Playlists"),
    (Icon::Dot, "Live"),
];

impl HomeCard {
    pub fn image_urls(&self) -> Vec<&str> {
        self.cover.as_deref().into_iter().collect()
    }

    pub fn texts(&self) -> Vec<(String, Family)> {
        let features = FEATURE_LIST.map(|(_, label)| label).join(" ");
        vec![
            (TAB.to_owned(), Family::Tab),
            (TITLE.to_owned(), Family::Numbers),
            (TAGLINE.to_owned(), Family::Bold),
            (features, Family::Text),
        ]
    }

    pub(crate) fn draw(&self, canvas: &mut Pixmap, view: &View, fonts: &FontSet, images: &Images) {
        let tab = Tab::new(fonts, TabIcon::None, TAB, false);
        draw_body(
            canvas,
            view,
            fonts,
            images.get(self.cover.as_deref()),
            &Colors::kit((DEFAULT_LEFT_COLOR, DEFAULT_RIGHT_COLOR)),
            &tab,
            None,
        );
        draw_mark(canvas, view);
        draw_hero(canvas, view, fonts);
        let chips: Vec<Chip> = FEATURE_LIST
            .iter()
            .map(|&(icon, label)| {
                Chip::new(
                    fonts,
                    &FEATURE,
                    ChipFill::Frost,
                    Some(ChipIcon::Shape(icon)),
                    label,
                    false,
                )
            })
            .collect();
        paint::draw_chip_rows(
            canvas,
            view,
            fonts,
            &chips,
            (
                FEATURES.left,
                FEATURES.top + (FEATURES.height - FEATURE.height) / 2.0,
                FEATURES.width,
            ),
            FEATURES_GAP,
        );
    }
}

fn draw_mark(canvas: &mut Pixmap, view: &View) {
    let transform = Transform::from_row(
        view.scale * MARK_UNIT,
        0.0,
        0.0,
        view.scale * MARK_UNIT,
        view.px(MARK_LEFT),
        view.px(MARK_TOP),
    );
    let (Some(ring), Some(arrows)) = (
        shapes::blreplay_ring(transform),
        shapes::blreplay_arrows(transform),
    ) else {
        return;
    };
    drop_shadows(canvas, view, &[&ring, &arrows]);
    let stops = RING_STOPS
        .iter()
        .map(|&(at, [r, g, b])| GradientStop::new(at, Color::from_rgba8(r, g, b, 255)))
        .collect();
    let [start, end] = RING_GRADIENT.map(|(x, y)| Point::from_xy(x, y));
    if let Some(shader) = LinearGradient::new(start, end, stops, SpreadMode::Pad, transform) {
        let paint = Paint {
            shader,
            anti_alias: true,
            ..Paint::default()
        };
        canvas.fill_path(
            &ring,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    paint::fill(canvas, &arrows, Color::WHITE);
}

/// MARK_SHADOWS under `shapes` (device px) on the opaque canvas.
fn drop_shadows(canvas: &mut Pixmap, view: &View, shapes: &[&Path]) {
    let Some(bounds) = shapes.iter().map(|path| path.bounds()).reduce(|a, b| {
        Rect::from_ltrb(
            a.left().min(b.left()),
            a.top().min(b.top()),
            a.right().max(b.right()),
            a.bottom().max(b.bottom()),
        )
        .unwrap_or(a)
    }) else {
        return;
    };
    let margin = MARK_SHADOWS
        .iter()
        .map(|&(y, blur, _)| view.px(y + 3.0 * blur) + 2.0)
        .sum::<f32>();
    let (left, top) = (
        (bounds.left() - margin).floor().max(0.0),
        (bounds.top() - margin).floor().max(0.0),
    );
    let right = (bounds.right() + margin).ceil().min(canvas.width() as f32);
    let bottom = (bounds.bottom() + margin)
        .ceil()
        .min(canvas.height() as f32);
    let width = ((right - left) / SHADOW_DIVISOR).ceil() as usize;
    let height = ((bottom - top) / SHADOW_DIVISOR).ceil() as usize;
    let Some(mut mask) = Mask::new(width as u32, height as u32) else {
        return;
    };
    let to_area = Transform::from_translate(-left, -top)
        .post_scale(1.0 / SHADOW_DIVISOR, 1.0 / SHADOW_DIVISOR);
    for path in shapes {
        mask.fill_path(path, FillRule::Winding, true, to_area);
    }
    let mut cast: Vec<f32> = mask.data().iter().map(|&a| f32::from(a) / 255.0).collect();
    let mut keep = vec![1.0f32; cast.len()];
    for &(y, blur, alpha) in &MARK_SHADOWS {
        let mut soft: Vec<u8> = cast.iter().map(|&a| to_byte(a * 255.0)).collect();
        // drop-shadow()'s blur length is the deviation itself (box and text shadows take half)
        raster::blur(&mut soft, width, 1, view.px(blur) / SHADOW_DIVISOR);
        let shadow = shifted(&soft, width, view.px(y) / SHADOW_DIVISOR, alpha);
        for ((cast, keep), &shadow) in cast.iter_mut().zip(&mut keep).zip(&shadow) {
            *cast += shadow * (1.0 - *cast);
            *keep *= 1.0 - shadow;
        }
    }

    let columns = Bilinear::new(right as usize, width, SHADOW_DIVISOR, left);
    let rows = Bilinear::new(bottom as usize, height, SHADOW_DIVISOR, top);
    let canvas_width = canvas.width() as usize;
    let pixels = canvas.data_mut();
    let (left, top) = (left as usize, top as usize);
    for (y, &(low, high, t)) in rows.pairs.iter().enumerate().skip(top) {
        for (x, &(first, second, u)) in columns.pairs.iter().enumerate().skip(left) {
            let at = |row: usize| {
                let row = &keep[row * width..];
                row[first] + (row[second] - row[first]) * u
            };
            let amount = at(low) + (at(high) - at(low)) * t;
            if amount >= 1.0 {
                continue;
            }
            let at = (y * canvas_width + x) * 4;
            for channel in &mut pixels[at..at + 3] {
                *channel = to_byte(f32::from(*channel) * amount);
            }
        }
    }
}

/// `soft` moved down by `y` device px (linearly between rows), times `alpha`.
fn shifted(soft: &[u8], width: usize, y: f32, alpha: f32) -> Vec<f32> {
    let height = soft.len() / width.max(1);
    let (whole, t) = (y.floor() as usize, y.fract());
    let at = |row: Option<usize>, x: usize| {
        row.filter(|&row| row < height)
            .map_or(0.0, |row| f32::from(soft[row * width + x]) / 255.0)
    };
    let mut out = vec![0.0; soft.len()];
    for row in 0..height {
        let (upper, lower) = (row.checked_sub(whole + 1), row.checked_sub(whole));
        for x in 0..width {
            out[row * width + x] = alpha * (at(lower, x) * (1.0 - t) + at(upper, x) * t);
        }
    }
    out
}

/// The title fitted to the column and the tagline under it, centred in HERO.
fn draw_hero(canvas: &mut Pixmap, view: &View, fonts: &FontSet) {
    let shaped = fonts.shape(TITLE, Family::Numbers);
    let (size, _) = text::fit_size(shaped.width, HERO.width, TITLE_SIZES);
    let title = Line { shaped, size };
    let tagline = text::clamped(fonts, TAGLINE, Family::Bold, TAGLINE_TEXT, HERO.width).lines;
    let line = TAGLINE_LINE * TAGLINE_TEXT;
    let total = size + HERO_GAP + line * tagline.len() as f32;
    let top = HERO.top + (HERO.height - total) / 2.0;
    let center = HERO.center_x();

    let mut text = Text::new(fonts, view, &l::TEXT_SHADOWS);
    text.push(
        &title,
        center - title.width() / 2.0,
        baseline_px(
            fonts,
            view,
            Family::Numbers,
            size,
            top,
            size,
            l::NUMBER_NUDGE_EM,
        ),
        1.0,
    );
    text.draw(canvas);
    // Chrome paints each line's shadows just before the line.
    for (i, row) in tagline.iter().enumerate() {
        let mut text = Text::new(fonts, view, &l::TEXT_SHADOWS);
        let row_top = top + size + HERO_GAP + i as f32 * line;
        text.push(
            row,
            center - row.width() / 2.0,
            baseline_px(fonts, view, Family::Bold, TAGLINE_TEXT, row_top, line, 0.0),
            TAGLINE_OPACITY,
        );
        text.draw(canvas);
    }
}
