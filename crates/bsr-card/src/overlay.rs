//! What the background's panel and frame show in the saber gradient (the kit's logo layers): the posed Replays logo, or
//! a card's own white shapes in its place (the page's render().overlay), each at its opacities in frame and panel.

use tiny_skia::{Mask, Path, Transform};

use crate::layout::{self as l, View};
use crate::paint;
use crate::raster::{self, Coverage};
use crate::shapes;

pub struct Overlay {
    pub mask: Mask,
    pub frame: f32,
    pub panel: f32,
}

/// The replay card's logo, turned and zoomed across the card.
pub fn logo(view: &View) -> Option<Overlay> {
    Some(Overlay {
        mask: paint::fill_mask(view, &shapes::logo()?)?,
        frame: l::LOGO_FRAME,
        panel: l::LOGO_PANEL,
    })
}

/// White shapes composited over each other at their opacities (source-over on the mask's alpha).
struct Shapes {
    view: View,
    alpha: Vec<f32>,
}

impl Shapes {
    fn new(view: &View) -> Shapes {
        Shapes {
            view: *view,
            alpha: vec![0.0; view.width as usize * view.height as usize],
        }
    }

    /// `path` in CSS px.
    fn add(&mut self, path: &Path, opacity: f32) {
        let scale = self.view.scale;
        let Some(path) = path.clone().transform(Transform::from_scale(scale, scale)) else {
            return;
        };
        let (width, height) = (self.view.width, self.view.height);
        let Some(coverage) = Coverage::new(&path, width, height) else {
            return;
        };
        let mask_width = coverage.mask.width() as usize;
        for (row, values) in coverage.mask.data().chunks_exact(mask_width).enumerate() {
            let start = (coverage.top + row) * width as usize + coverage.left;
            for (alpha, &value) in self.alpha[start..][..mask_width].iter_mut().zip(values) {
                let a = f32::from(value) / 255.0 * opacity;
                *alpha += a * (1.0 - *alpha);
            }
        }
    }

    /// Under the shapes, their copy blurred by `sigma` CSS px at `opacity` (the page's .overlay-glow group).
    fn glow(&mut self, sigma: f32, opacity: f32) {
        if opacity <= 0.0 {
            return;
        }
        let mut glow: Vec<u8> = self
            .alpha
            .iter()
            .map(|&a| raster::to_byte(a * 255.0))
            .collect();
        raster::blur(&mut glow, self.view.width as usize, 1, self.view.px(sigma));
        for (alpha, glow) in self.alpha.iter_mut().zip(glow) {
            let under = f32::from(glow) / 255.0 * opacity;
            *alpha += under * (1.0 - *alpha);
        }
    }

    fn mask(&self) -> Option<Mask> {
        let mut mask = Mask::new(self.view.width, self.view.height)?;
        for (value, &alpha) in mask.data_mut().iter_mut().zip(&self.alpha) {
            *value = raster::to_byte(alpha * 255.0);
        }
        Some(mask)
    }
}

/// beatleader-server docs/playlist-preview-v2.html: `--overlay-frame`, `--overlay-panel`, `--overlay-glow(-size)`.
const KALEIDOSCOPE_FRAME: f32 = 0.6;
const KALEIDOSCOPE_PANEL: f32 = 0.42;
const KALEIDOSCOPE_GLOW: f32 = 0.5;
const KALEIDOSCOPE_GLOW_SIZE: f32 = 6.0;
/// The chevron pair's centre and height in the logo's units.
const CHEVRONS_CENTER: (f64, f64) = (133.65, 127.72);
const CHEVRONS_HEIGHT: f64 = 87.8;

/// The page's kaleidoscope(): v1's pattern of the logo's chevrons, seeds placed in one wedge, each repeated in every
/// segment and mirrored across the wedge's edge; the same id always gets the same pattern.
pub fn kaleidoscope(view: &View, id: &str) -> Option<Overlay> {
    let (width, height) = (f64::from(l::WIDTH), f64::from(l::HEIGHT));
    let mut random = Mulberry32::new(seed_of(id));
    let mut range = |from: f64, to: f64| from + random.next() * (to - from);
    let cx = width * (0.5 + range(-0.12, 0.12));
    let cy = height * (0.5 + range(-0.15, 0.15));
    let segments = 6.0 + (range(0.0, 1.0) * 4.0).floor();
    let wedge = std::f64::consts::PI / segments;
    let seeds = 5.0 + (range(0.0, 1.0) * 4.0).floor();

    let mut shapes = Shapes::new(view);
    let mut add = |x: f64, y: f64, rotation: f64, scale: f64, mirror: bool, intensity: f64| {
        let reach = scale * 0.75 + 42.0;
        if x < -reach || y < -reach || x > width + reach || y > height + reach {
            return;
        }
        // the transform as the page writes it into the SVG
        let k = 0.9 * scale / CHEVRONS_HEIGHT;
        let k = to_fixed(k, 4);
        let transform = Transform::from_translate(to_fixed(x, 1) as f32, to_fixed(y, 1) as f32)
            .pre_rotate(to_fixed(rotation * 180.0 / std::f64::consts::PI, 1) as f32)
            .pre_scale(k as f32, if mirror { -k } else { k } as f32)
            .pre_translate(-CHEVRONS_CENTER.0 as f32, -CHEVRONS_CENTER.1 as f32);
        if let Some(path) = shapes::chevrons(transform) {
            shapes.add(&path, to_fixed(intensity, 2) as f32);
        }
    };
    for _ in 0..seeds as u32 {
        let radius = range(24.0, 300.0);
        let angle = range(0.0, wedge);
        let rotation = range(0.0, std::f64::consts::PI * 2.0);
        let scale = 16.0 + radius * range(0.06, 0.11);
        let intensity = range(0.45, 1.0);
        for g in 0..segments as u32 {
            let turn = std::f64::consts::PI * 2.0 * f64::from(g) / segments;
            add(
                cx + radius * (angle + turn).cos(),
                cy + radius * (angle + turn).sin(),
                rotation + turn,
                scale,
                false,
                intensity,
            );
            add(
                cx + radius * (-angle + turn).cos(),
                cy + radius * (-angle + turn).sin(),
                -rotation + turn,
                scale,
                true,
                intensity,
            );
        }
    }
    shapes.glow(KALEIDOSCOPE_GLOW_SIZE, KALEIDOSCOPE_GLOW);
    Some(Overlay {
        mask: shapes.mask()?,
        frame: KALEIDOSCOPE_FRAME,
        panel: KALEIDOSCOPE_PANEL,
    })
}

/// The page's seedOf(): a numeric id as its number, any other by a 32-bit FNV-1a-like hash of its UTF-16 units (the
/// first unit of each code point).
fn seed_of(id: &str) -> u32 {
    if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) {
        // `+id >>> 0`: the number modulo 2^32
        return id
            .parse::<f64>()
            .map_or(0, |n| (n % 4_294_967_296.0) as u32);
    }
    id.chars().fold(2_166_136_261u32, |hash, ch| {
        let mut units = [0u16; 2];
        let unit = ch.encode_utf16(&mut units)[0];
        (hash ^ u32::from(unit)).wrapping_mul(16_777_619)
    })
}

/// The page's prng(): mulberry32 with JavaScript's 32-bit integer semantics.
struct Mulberry32 {
    state: u32,
}

impl Mulberry32 {
    fn new(seed: u32) -> Mulberry32 {
        Mulberry32 { state: seed }
    }

    fn next(&mut self) -> f64 {
        self.state = self.state.wrapping_add(0x6D2B_79F5);
        let a = self.state;
        let mut t = (a ^ (a >> 15)).wrapping_mul(1 | a);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }
}

/// JavaScript's `Number.prototype.toFixed(digits)` read back as a number: the nearest, ties away from zero, decided on
/// the double's exact value.
fn to_fixed(value: f64, digits: usize) -> f64 {
    let exact = format!("{:.80}", value.abs());
    let (whole, fraction) = exact.split_once('.').unwrap_or((&exact, ""));
    let kept = &fraction[..digits.min(fraction.len())];
    let up = fraction
        .as_bytes()
        .get(digits)
        .is_some_and(|&digit| digit >= b'5');
    let mut number: u128 = format!("{whole}{kept}").parse().unwrap_or(0);
    if up {
        number += 1;
    }
    (number as f64 / 10f64.powi(digits as i32)).copysign(value)
}

/// beatleader-server docs/live-preview-v2.html, background "tiles": rows of small logos at an angle, every other row
/// shifted by half a step; only in the panel.
const TILES_FRAME: f32 = 0.0;
const TILES_PANEL: f32 = 0.2;
const TILE_SIZE: f64 = 26.0;
const TILE_GAP: f64 = 0.35;
const TILE_ANGLE_DEG: f64 = 163.0;
/// The ring's width in the logo's units.
const LOGO_SIZE: f64 = 172.4;

pub fn tiles(view: &View) -> Option<Overlay> {
    let step = TILE_SIZE * (1.0 + TILE_GAP);
    let k = (TILE_SIZE / LOGO_SIZE) as f32;
    let (center_x, center_y) = (f64::from(l::WIDTH) / 2.0, f64::from(l::HEIGHT) / 2.0);
    // patternTransform: rotate(angle, centre of the card)
    let pattern = Transform::from_translate(center_x as f32, center_y as f32)
        .pre_rotate(TILE_ANGLE_DEG as f32)
        .pre_translate(-center_x as f32, -center_y as f32);
    // pattern space within the card's half diagonal of its centre, and a tile more
    let reach = center_x.hypot(center_y) + 2.0 * step;
    let around = |center: f64| {
        ((center - reach) / step).floor() as i32..=((center + reach) / step).ceil() as i32
    };
    let mut shapes = Shapes::new(view);
    for row in around(center_y) {
        for column in around(center_x) {
            // tile-a at (step / 2, step / 2), tiles b and c (cut at the tile's edges) at (0 and step, 1.5 step)
            let (x, y) = if row % 2 == 0 {
                (
                    step / 2.0 + f64::from(column) * step,
                    step / 2.0 + f64::from(row) * step,
                )
            } else {
                (f64::from(column) * step, step / 2.0 + f64::from(row) * step)
            };
            let transform = pattern
                .pre_translate(x as f32, y as f32)
                .pre_scale(k, k)
                .pre_translate(-l::LOGO_CENTER.0, -l::LOGO_CENTER.1);
            let mut center = [tiny_skia::Point::from_xy(x as f32, y as f32)];
            pattern.map_points(&mut center);
            let (px, py, margin) = (center[0].x, center[0].y, TILE_SIZE as f32);
            if px < -margin || py < -margin || px > l::WIDTH + margin || py > l::HEIGHT + margin {
                continue;
            }
            if let Some(path) = shapes::logo_shapes(transform) {
                shapes.add(&path, 1.0);
            }
        }
    }
    Some(Overlay {
        mask: shapes.mask()?,
        frame: TILES_FRAME,
        panel: TILES_PANEL,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_fixed_rounds_ties_away_from_zero() {
        assert_eq!(to_fixed(0.25, 1), 0.3);
        assert_eq!(to_fixed(-0.25, 1), -0.3);
        assert_eq!(to_fixed(1.005, 2), 1.0);
        assert_eq!(to_fixed(123.456, 1), 123.5);
        assert_eq!(to_fixed(0.12345, 4), 0.1235);
    }

    #[test]
    fn mulberry32_matches_javascript() {
        // prng(52) in the page: its first three values
        let mut random = Mulberry32::new(52);
        let first: Vec<u64> = (0..3)
            .map(|_| (random.next() * 4_294_967_296.0) as u64)
            .collect();
        assert_eq!(first, MULBERRY32_52);
    }

    // from the page's prng() in Node
    const MULBERRY32_52: [u64; 3] = [919_958_197, 18_517_380, 1_861_510_287];

    #[test]
    fn seeds_of_ids() {
        assert_eq!(seed_of("52"), 52);
        assert_eq!(seed_of("4294967298"), 2);
        assert_eq!(seed_of("replays"), 2_399_293_043);
        assert_eq!(seed_of("a\u{1F600}b"), 4_199_728_243);
    }
}
