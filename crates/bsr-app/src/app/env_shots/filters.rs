//! The CSS filters of the start page's and the loading screen's backgrounds, on encoded values.

use std::sync::Arc;

use super::{Kind, Picture};

/// The start page's picture: 24 px past each edge, blur(6px) brightness(0.55) saturate(1.1), under
/// rgba(5, 5, 10, 0.5), over #0c0b14.
const START_INSET: f32 = 24.0;
const START_BLUR: f32 = 6.0;
const START_BRIGHTNESS: f32 = 0.55;
const START_SATURATE: f32 = 1.1;
pub const START_OVERLAY: [f32; 4] = [5.0, 5.0, 10.0, 0.5];
pub const START_BACK: [u8; 3] = [0x0c, 0x0b, 0x14];
/// The glass: blur(18px) saturate(150%).
const GLASS_BLUR: f32 = 18.0;
const GLASS_SATURATE: f32 = 1.5;
const LOAD_BRIGHTNESS: f32 = 0.7;

/// The decoded WebP with its kind's CSS filters baked in.
pub(super) fn make_picture(
    key: u64,
    src: &str,
    env: String,
    bytes: &[u8],
    kind: Kind,
    width: f32,
    height: f32,
) -> Result<Picture, String> {
    let decoded = image::load_from_memory(bytes)
        .map_err(|e| e.to_string())?
        .to_rgba8();
    let (image_width, image_height) = (decoded.width() as usize, decoded.height() as usize);
    if image_width == 0 || image_height == 0 {
        return Err("an empty picture".into());
    }
    let mut px: Vec<f32> = decoded.as_raw().iter().map(|&b| b as f32).collect();
    let card = match kind {
        Kind::Load => {
            for p in px.as_chunks_mut::<4>().0 {
                for c in &mut p[..3] {
                    *c *= LOAD_BRIGHTNESS;
                }
            }
            None
        }
        Kind::Start => {
            // CSS px per picture px: object-fit cover of the window plus 24 px on each side.
            let scale = ((width + 2.0 * START_INSET) / image_width as f32)
                .max((height + 2.0 * START_INSET) / image_height as f32);
            gaussian(&mut px, image_width, image_height, START_BLUR / scale);
            for p in px.as_chunks_mut::<4>().0 {
                for c in &mut p[..3] {
                    *c *= START_BRIGHTNESS;
                }
                saturate(p, START_SATURATE);
            }
            Some(Arc::new(card_backdrop(
                &px,
                image_width,
                image_height,
                scale,
            )))
        }
    };
    Ok(Picture {
        key,
        src: src.to_owned(),
        env,
        image: Arc::new(to_image(&px, image_width, image_height)),
        card,
    })
}

/// The card's backdrop at half size; the flat overlay commutes with the blur.
fn card_backdrop(px: &[f32], width: usize, height: usize, scale: f32) -> egui::ColorImage {
    let (half_width, half_height) = (width.div_ceil(2), height.div_ceil(2));
    let mut half = vec![0f32; half_width * half_height * 4];
    for y in 0..half_height {
        for x in 0..half_width {
            for c in 0..3 {
                let mut sum = 0.0;
                let mut n = 0.0;
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (sx, sy) = ((2 * x + dx).min(width - 1), (2 * y + dy).min(height - 1));
                    sum += px[(sy * width + sx) * 4 + c];
                    n += 1.0;
                }
                half[(y * half_width + x) * 4 + c] = sum / n;
            }
            half[(y * half_width + x) * 4 + 3] = 255.0;
        }
    }
    gaussian(&mut half, half_width, half_height, GLASS_BLUR / scale / 2.0);
    let a = START_OVERLAY[3];
    for p in half.as_chunks_mut::<4>().0 {
        for (c, o) in p[..3].iter_mut().zip(START_OVERLAY) {
            *c = *c * (1.0 - a) + o * a;
        }
        saturate(p, GLASS_SATURATE);
    }
    to_image(&half, half_width, half_height)
}

/// The open box's backdrop where no picture shows (blurring a flat colour keeps it).
pub fn card_base() -> [u8; 3] {
    let a = START_OVERLAY[3];
    let mut p = [0f32; 4];
    for c in 0..3 {
        p[c] = START_BACK[c] as f32 * (1.0 - a) + START_OVERLAY[c] * a;
    }
    saturate(&mut p, GLASS_SATURATE);
    [
        p[0].round().clamp(0.0, 255.0) as u8,
        p[1].round().clamp(0.0, 255.0) as u8,
        p[2].round().clamp(0.0, 255.0) as u8,
    ]
}

fn to_image(px: &[f32], width: usize, height: usize) -> egui::ColorImage {
    let bytes: Vec<u8> = px
        .iter()
        .map(|v| v.round().clamp(0.0, 255.0) as u8)
        .collect();
    egui::ColorImage::from_rgba_unmultiplied([width, height], &bytes)
}

/// CSS saturate(s) (the feColorMatrix saturate matrix), clamped.
fn saturate(p: &mut [f32], s: f32) {
    let (r, g, b) = (p[0], p[1], p[2]);
    p[0] = ((0.213 + 0.787 * s) * r + (0.715 - 0.715 * s) * g + (0.072 - 0.072 * s) * b)
        .clamp(0.0, 255.0);
    p[1] = ((0.213 - 0.213 * s) * r + (0.715 + 0.285 * s) * g + (0.072 - 0.072 * s) * b)
        .clamp(0.0, 255.0);
    p[2] = ((0.213 - 0.213 * s) * r + (0.715 - 0.715 * s) * g + (0.072 + 0.928 * s) * b)
        .clamp(0.0, 255.0);
}

/// Three box blurs per axis on RGB, as Skia blurs a large sigma; edges clamped.
fn gaussian(px: &mut [f32], width: usize, height: usize, sigma: f32) {
    if sigma < 0.3 {
        return;
    }
    for radius in box_radii(sigma) {
        let mut tmp = vec![0f32; px.len()];
        box_pass(px, &mut tmp, width, height, radius, true);
        box_pass(&tmp, px, width, height, radius, false);
    }
}

/// Their variances add up to sigma^2.
fn box_radii(sigma: f32) -> [usize; 3] {
    let n = 3.0f32;
    let ideal = (12.0 * sigma * sigma / n + 1.0).sqrt();
    let mut lower = ideal.floor() as i64;
    if lower % 2 == 0 {
        lower -= 1;
    }
    let lower = lower.max(1);
    let upper = lower + 2;
    let m = ((12.0 * sigma * sigma - n * (lower * lower) as f32 - 4.0 * n * lower as f32 - 3.0 * n)
        / (-4.0 * lower as f32 - 4.0))
        .round() as i64;
    let radius = |k: i64| (((if k < m { lower } else { upper }) - 1) / 2) as usize;
    [radius(0), radius(1), radius(2)]
}

fn box_pass(
    src: &[f32],
    dst: &mut [f32],
    width: usize,
    height: usize,
    radius: usize,
    horizontal: bool,
) {
    let (len, lines) = if horizontal {
        (width, height)
    } else {
        (height, width)
    };
    let index = |line: usize, i: usize| {
        if horizontal {
            (line * width + i) * 4
        } else {
            (i * width + line) * 4
        }
    };
    let norm = 1.0 / (2 * radius + 1) as f32;
    let r = radius as isize;
    for line in 0..lines {
        for c in 0..3 {
            let at = |i: isize| src[index(line, i.clamp(0, len as isize - 1) as usize) + c];
            let mut sum: f32 = (-r..=r).map(at).sum();
            for i in 0..len {
                dst[index(line, i) + c] = sum * norm;
                sum += at(i as isize + r + 1) - at(i as isize - r);
            }
        }
        for i in 0..len {
            dst[index(line, i) + 3] = src[index(line, i) + 3];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters() {
        // The boxes' variances add up to sigma^2 within a box's step.
        for sigma in [1.0f32, 4.0, 9.07, 27.0] {
            let v: f32 = box_radii(sigma)
                .iter()
                .map(|&r| (((2 * r + 1) * (2 * r + 1)) as f32 - 1.0) / 12.0)
                .sum();
            assert!(
                (v - sigma * sigma).abs() <= 2.0 * sigma + 2.0,
                "{sigma}: {v}"
            );
        }
        let mut flat = vec![100f32; 16 * 8 * 4];
        gaussian(&mut flat, 16, 8, 3.0);
        assert!(flat.iter().all(|v| (v - 100.0).abs() < 1e-3));
        let mut p = [200.0, 50.0, 10.0, 255.0];
        saturate(&mut p, 1.0);
        assert!(
            (p[0] - 200.0).abs() < 1e-3 && (p[1] - 50.0).abs() < 1e-3 && (p[2] - 10.0).abs() < 1e-3
        );
        let mut g = [80.0, 80.0, 80.0, 255.0];
        saturate(&mut g, 1.5);
        assert!(g[..3].iter().all(|v| (v - 80.0).abs() < 1e-2));
        // (12, 11, 20) under rgba(5, 5, 10, 0.5), saturated 150 %.
        assert_eq!(card_base(), [8, 8, 18]);
    }
}
