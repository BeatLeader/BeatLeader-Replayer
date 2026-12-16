//! White shapes shown in the saber gradient over the frame and the panel, each at its own opacity.

use bsr_shell_core::number::{js_to_fixed, to_uint32};
use tiny_skia::{Mask, Path, Transform};

use crate::layout::{self, View};
use crate::paint;
use crate::raster::{self, Coverage};
use crate::shapes;

pub(crate) struct Overlay {
    pub(crate) mask: Mask,
    pub(crate) frame: f32,
    pub(crate) panel: f32,
}

/// The replay card's logo, turned and zoomed across the card.
pub(crate) fn logo(view: &View) -> Option<Overlay> {
    Some(Overlay {
        mask: paint::fill_mask(view, &shapes::logo()?)?,
        frame: layout::LOGO_FRAME,
        panel: layout::LOGO_PANEL,
    })
}

/// White shapes composited source-over on the mask's alpha.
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

    /// Under the shapes, their copy blurred by `sigma` CSS px at `opacity`.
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

const KALEIDOSCOPE_FRAME: f32 = 0.6;
const KALEIDOSCOPE_PANEL: f32 = 0.42;
const KALEIDOSCOPE_GLOW: f32 = 0.5;
const KALEIDOSCOPE_GLOW_SIZE: f32 = 6.0;
/// The chevron pair's centre and height in the logo's units.
const CHEVRONS_CENTER: (f64, f64) = (133.65, 127.72);
const CHEVRONS_HEIGHT: f64 = 87.8;

/// The logo's chevrons placed in one wedge, each repeated in every segment and mirrored across the wedge's edge; the
/// same id always gets the same pattern.
pub(crate) fn kaleidoscope(view: &View, id: &str) -> Option<Overlay> {
    let (width, height) = (f64::from(layout::WIDTH), f64::from(layout::HEIGHT));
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
        let zoom = 0.9 * scale / CHEVRONS_HEIGHT;
        let zoom = to_fixed(zoom, 4);
        let transform = Transform::from_translate(to_fixed(x, 1) as f32, to_fixed(y, 1) as f32)
            .pre_rotate(to_fixed(rotation * 180.0 / std::f64::consts::PI, 1) as f32)
            .pre_scale(zoom as f32, if mirror { -zoom } else { zoom } as f32)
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
        for segment in 0..segments as u32 {
            let turn = std::f64::consts::PI * 2.0 * f64::from(segment) / segments;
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

/// A numeric id is its own seed; any other is hashed, FNV-1a-like, over the first UTF-16 unit of each code
/// point.
fn seed_of(id: &str) -> u32 {
    if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) {
        return id.parse::<f64>().map_or(0, to_uint32);
    }
    id.chars().fold(2_166_136_261u32, |hash, ch| {
        let mut units = [0u16; 2];
        let unit = ch.encode_utf16(&mut units)[0];
        (hash ^ u32::from(unit)).wrapping_mul(16_777_619)
    })
}

/// The mulberry32 generator.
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

/// `value` rounded to `digits` decimals.
fn to_fixed(value: f64, digits: usize) -> f64 {
    js_to_fixed(value, digits).parse().unwrap_or(value)
}

/// Rows of small logos at an angle, every other row shifted by half a step; only in the panel.
const TILES_FRAME: f32 = 0.0;
const TILES_PANEL: f32 = 0.2;
const TILE_SIZE: f64 = 26.0;
const TILE_GAP: f64 = 0.35;
const TILE_ANGLE_DEG: f64 = 163.0;
/// The ring's width in the logo's units.
const LOGO_SIZE: f64 = 172.4;

pub(crate) fn tiles(view: &View) -> Option<Overlay> {
    let step = TILE_SIZE * (1.0 + TILE_GAP);
    let zoom = (TILE_SIZE / LOGO_SIZE) as f32;
    let (center_x, center_y) = (
        f64::from(layout::WIDTH) / 2.0,
        f64::from(layout::HEIGHT) / 2.0,
    );
    // the pattern turns about the card's centre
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
                .pre_scale(zoom, zoom)
                .pre_translate(-layout::LOGO_CENTER.0, -layout::LOGO_CENTER.1);
            let mut center = [tiny_skia::Point::from_xy(x as f32, y as f32)];
            pattern.map_points(&mut center);
            let (px, py, margin) = (center[0].x, center[0].y, TILE_SIZE as f32);
            if px < -margin
                || py < -margin
                || px > layout::WIDTH + margin
                || py > layout::HEIGHT + margin
            {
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
        let mut random = Mulberry32::new(52);
        let first: Vec<u64> = (0..3)
            .map(|_| (random.next() * 4_294_967_296.0) as u64)
            .collect();
        assert_eq!(first, MULBERRY32_52);
    }

    // prng(52)'s first three values
    const MULBERRY32_52: [u64; 3] = [919_958_197, 18_517_380, 1_861_510_287];

    #[test]
    fn seeds_of_ids() {
        assert_eq!(seed_of("52"), 52);
        assert_eq!(seed_of("4294967298"), 2);
        assert_eq!(seed_of("replays"), 2_399_293_043);
        assert_eq!(seed_of("a\u{1F600}b"), 4_199_728_243);
    }
}
