//! The card's body: smooth colour fields at a quarter of its size (the blurred cover under the panel and the frame's
//! colours), composited at full size inside the card's shape together with the soft shadows.

use std::sync::OnceLock;

use image::RgbImage;
use tiny_skia::{FillRule, Mask, Path, Pixmap, Transform};

use crate::layout::{self, Size};
use crate::raster::{self, to_byte, Region};
use crate::score::Rgb;
use crate::shapes::Panel;

const FIELD_DIVISOR: usize = 4;

/// BeatLeader's embed masks (beatleader-server wwwroot/images, MIT): the logo's two bands and the corners.
const GRADIENT_MASK: &[u8] = include_bytes!("../assets/GradientMask.png");
const GRADIENT_MASK_BLURRED: &[u8] = include_bytes!("../assets/GradientMaskBlurred.png");

/// An RGB image at a fraction of the card's size.
struct Field {
    width: usize,
    height: usize,
    data: Vec<f32>,
}

pub struct Fields {
    background: Field,
    frame: Field,
}

/// BeatLeader's saber colour gradient, left colour at (0.4, 0.6) to right colour at (0.6, 0.4) of the card.
struct Gradient {
    start: (f32, f32),
    direction: (f32, f32),
    left: [f32; 3],
    right: [f32; 3],
}

impl Gradient {
    fn new(size: Size, left: Rgb, right: Rgb) -> Gradient {
        let start = (size.w(0.4), size.h(0.6));
        let end = (size.w(0.6), size.h(0.4));
        let (dx, dy) = (end.0 - start.0, end.1 - start.1);
        let length_squared = dx * dx + dy * dy;
        Gradient {
            start,
            direction: (dx / length_squared, dy / length_squared),
            left: rgb(left),
            right: rgb(right),
        }
    }

    fn at(&self, x: f32, y: f32) -> [f32; 3] {
        let t = ((x - self.start.0) * self.direction.0 + (y - self.start.1) * self.direction.1)
            .clamp(0.0, 1.0);
        std::array::from_fn(|i| self.left[i] + (self.right[i] - self.left[i]) * t)
    }
}

fn rgb(color: Rgb) -> [f32; 3] {
    [color.0, color.1, color.2].map(f32::from)
}

/// A mask PNG's alpha channel and width, decoded once.
fn mask_alpha(
    png: &[u8],
    decoded: &'static OnceLock<(usize, Vec<u8>)>,
) -> &'static (usize, Vec<u8>) {
    decoded.get_or_init(|| match image::load_from_memory(png) {
        Ok(image) => {
            let image = image.into_rgba8();
            (
                image.width() as usize,
                image.pixels().map(|pixel| pixel[3]).collect(),
            )
        }
        Err(_) => (1, vec![0]),
    })
}

fn stretched_mask(
    png: &[u8],
    decoded: &'static OnceLock<(usize, Vec<u8>)>,
    width: usize,
    height: usize,
) -> Vec<u8> {
    let (source_width, alpha) = mask_alpha(png, decoded);
    let region = Region {
        x: 0.0,
        y: 0.0,
        width: *source_width as f32,
        height: (alpha.len() / source_width) as f32,
    };
    raster::resample(alpha, *source_width, 1, region, width, height)
}

pub fn fields(
    size: Size,
    cover: Option<&RgbImage>,
    left: Rgb,
    right: Rgb,
    panel: &Panel,
) -> Fields {
    static SHARP: OnceLock<(usize, Vec<u8>)> = OnceLock::new();
    static BLURRED: OnceLock<(usize, Vec<u8>)> = OnceLock::new();
    let width = (size.width as usize).div_ceil(FIELD_DIVISOR);
    let height = (size.height as usize).div_ceil(FIELD_DIVISOR);
    let cover = cover.map(|cover| {
        let region = Region::cover(cover.width(), cover.height(), width as u32, height as u32);
        let mut filled = raster::resample(
            cover.as_raw(),
            cover.width() as usize,
            3,
            region,
            width,
            height,
        );
        let sigma = size.w(layout::COVER_BLUR_W) / FIELD_DIVISOR as f32;
        raster::blur(&mut filled, width, 3, sigma);
        filled
    });
    let sharp = stretched_mask(GRADIENT_MASK, &SHARP, width, height);
    let blurred = stretched_mask(GRADIENT_MASK_BLURRED, &BLURRED, width, height);
    let gradient = Gradient::new(size, left, right);
    let shade_width = size.w(layout::PANEL_SHADE_WIDTH_W);
    let scale = FIELD_DIVISOR as f32;

    let mut background = Vec::with_capacity(width * height * 3);
    let mut frame = Vec::with_capacity(width * height * 3);
    for y in 0..height {
        for x in 0..width {
            let i = y * width + x;
            let (px, py) = ((x as f32 + 0.5) * scale, (y as f32 + 0.5) * scale);
            let saber = gradient.at(px, py);
            let base = cover.as_ref().map_or([24.0, 22.0, 30.0], |cover| {
                std::array::from_fn(|c| f32::from(cover[i * 3 + c]) * layout::COVER_TINT)
            });
            let overlay = f32::from(blurred[i]) / 255.0;
            let edge = (1.0 + panel.distance(px, py) / shade_width).clamp(0.0, 1.0);
            let shade = 1.0 - layout::PANEL_SHADE * edge * edge;
            background.extend((0..3).map(|c| (base[c] + (saber[c] - base[c]) * overlay) * shade));

            let amount = layout::FRAME_COLOR_MIN
                + (layout::FRAME_COLOR_MAX - layout::FRAME_COLOR_MIN) * f32::from(sharp[i]) / 255.0;
            frame.extend(
                (0..3).map(|c| layout::FRAME_BASE[c] + (saber[c] - layout::FRAME_BASE[c]) * amount),
            );
        }
    }
    let field = |data| Field {
        width,
        height,
        data,
    };
    Fields {
        background: field(background),
        frame: field(frame),
    }
}

/// Bilinear sampling positions along one axis when upscaling by `scale`, edges extended.
struct Taps {
    pairs: Vec<(usize, usize, f32)>,
}

impl Taps {
    fn new(len: usize, source_len: usize, scale: f32, offset: f32) -> Taps {
        let last = source_len.saturating_sub(1);
        let pairs = (0..len)
            .map(|i| {
                let position = ((i as f32 + 0.5 - offset) / scale - 0.5).max(0.0);
                let low = (position as usize).min(last);
                (low, (low + 1).min(last), (position - low as f32).min(1.0))
            })
            .collect();
        Taps { pairs }
    }
}

/// Soft shadows at half size, darkening the body.
pub struct Shadow {
    mask: Mask,
    offset: f32,
}

impl Shadow {
    const DIVISOR: u32 = 2;

    pub fn new(width: u32, height: u32, offset: f32) -> Option<Shadow> {
        let mask = Mask::new(
            width.div_ceil(Self::DIVISOR),
            height.div_ceil(Self::DIVISOR),
        )?;
        Some(Shadow { mask, offset })
    }

    pub fn add(&mut self, path: &Path) {
        let scale = 1.0 / Self::DIVISOR as f32;
        self.mask.fill_path(
            path,
            FillRule::Winding,
            true,
            Transform::from_scale(scale, scale),
        );
    }

    pub fn blur(&mut self, sigma: f32) {
        let width = self.mask.width() as usize;
        raster::blur(self.mask.data_mut(), width, 1, sigma / Self::DIVISOR as f32);
    }
}

/// The background inside the panel, the frame around it and the shadows, clipped to the card's rounded outline.
pub fn composite(
    canvas: &mut Pixmap,
    fields: &Fields,
    outline: &Mask,
    panel: &Mask,
    shadow: &Shadow,
) {
    let (width, height) = (canvas.width() as usize, canvas.height() as usize);
    let field_scale = FIELD_DIVISOR as f32;
    let (field_width, field_height) = (fields.background.width, fields.background.height);
    let columns = Taps::new(width, field_width, field_scale, 0.0);
    let rows = Taps::new(height, field_height, field_scale, 0.0);
    let shadow_scale = Shadow::DIVISOR as f32;
    let shadow_width = shadow.mask.width() as usize;
    let shadow_columns = Taps::new(width, shadow_width, shadow_scale, 0.0);
    let shadow_rows = Taps::new(
        height,
        shadow.mask.height() as usize,
        shadow_scale,
        shadow.offset,
    );
    let shadow_data = shadow.mask.data();

    let mut background_row = vec![0.0; field_width * 3];
    let mut frame_row = vec![0.0; field_width * 3];
    let mut shadow_row = vec![0.0; shadow_width];
    let vertical = |field: &Field, (low, high, t): (usize, usize, f32), out: &mut [f32]| {
        let row = |y: usize| &field.data[y * field.width * 3..(y + 1) * field.width * 3];
        for ((value, a), b) in out.iter_mut().zip(row(low)).zip(row(high)) {
            *value = a + (b - a) * t;
        }
    };
    let pixels = canvas.data_mut();
    for y in 0..height {
        let outline_row = &outline.data()[y * width..(y + 1) * width];
        let panel_row = &panel.data()[y * width..(y + 1) * width];
        let out = &mut pixels[y * width * 4..(y + 1) * width * 4];
        vertical(&fields.background, rows.pairs[y], &mut background_row);
        vertical(&fields.frame, rows.pairs[y], &mut frame_row);
        let (low, high, t) = shadow_rows.pairs[y];
        for (x, value) in shadow_row.iter_mut().enumerate() {
            let a = f32::from(shadow_data[low * shadow_width + x]);
            let b = f32::from(shadow_data[high * shadow_width + x]);
            *value = a + (b - a) * t;
        }

        for x in 0..width {
            let coverage = outline_row[x];
            let pixel = &mut out[x * 4..x * 4 + 4];
            if coverage == 0 {
                pixel.fill(0);
                continue;
            }
            let (low, high, t) = columns.pairs[x];
            let inside = f32::from(panel_row[x]) / 255.0;
            let (shadow_low, shadow_high, shadow_t) = shadow_columns.pairs[x];
            let darkness = shadow_row[shadow_low]
                + (shadow_row[shadow_high] - shadow_row[shadow_low]) * shadow_t;
            let light =
                (1.0 - layout::SHADOW_OPACITY * darkness / 255.0) * f32::from(coverage) / 255.0;
            for c in 0..3 {
                let sample =
                    |row: &[f32]| row[low * 3 + c] + (row[high * 3 + c] - row[low * 3 + c]) * t;
                let frame = sample(&frame_row);
                let color = frame + (sample(&background_row) - frame) * inside;
                pixel[c] = to_byte(color * light);
            }
            pixel[3] = coverage;
        }
    }
}
