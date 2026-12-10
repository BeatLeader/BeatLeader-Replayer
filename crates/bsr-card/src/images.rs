use image::{RgbImage, RgbaImage};

use crate::raster::to_byte;

/// The first frame of a PNG, JPEG, GIF or WebP.
pub fn decode(bytes: &[u8]) -> Option<RgbaImage> {
    image::load_from_memory(bytes)
        .ok()
        .map(|image| image.into_rgba8())
}

/// The first frame without its alpha.
pub fn decode_rgb(bytes: &[u8]) -> Option<RgbImage> {
    image::load_from_memory(bytes)
        .ok()
        .map(|image| image.into_rgb8())
}

/// Premultiplied, so that resampling doesn't darken transparent edges.
pub fn premultiply(rgba: &mut [u8]) {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        for channel in &mut pixel[..3] {
            *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
        }
    }
}

pub type Matrix = [[f32; 3]; 3];

/// CSS `saturate()` (the SVG feColorMatrix's), on sRGB values.
pub fn saturate(amount: f32) -> Matrix {
    let s = amount;
    [
        [0.213 + 0.787 * s, 0.715 - 0.715 * s, 0.072 - 0.072 * s],
        [0.213 - 0.213 * s, 0.715 + 0.285 * s, 0.072 - 0.072 * s],
        [0.213 - 0.213 * s, 0.715 - 0.715 * s, 0.072 + 0.928 * s],
    ]
}

/// CSS `hue-rotate()`, on sRGB values.
pub fn hue_rotate(degrees: f32) -> Matrix {
    let (sin, cos) = degrees.to_radians().sin_cos();
    [
        [
            0.213 + cos * 0.787 - sin * 0.213,
            0.715 - cos * 0.715 - sin * 0.715,
            0.072 - cos * 0.072 + sin * 0.928,
        ],
        [
            0.213 - cos * 0.213 + sin * 0.143,
            0.715 + cos * 0.285 + sin * 0.140,
            0.072 - cos * 0.072 - sin * 0.283,
        ],
        [
            0.213 - cos * 0.213 - sin * 0.787,
            0.715 - cos * 0.715 + sin * 0.715,
            0.072 + cos * 0.928 + sin * 0.072,
        ],
    ]
}

/// The colour times the matrix, clamped as each CSS filter function clamps.
pub fn apply(matrix: &Matrix, rgb: [f32; 3]) -> [f32; 3] {
    matrix.map(|row| (row[0] * rgb[0] + row[1] * rgb[1] + row[2] * rgb[2]).clamp(0.0, 1.0))
}

/// The avatar effect's CSS `filter: hue-rotate() saturate()`, on straight (not premultiplied) colours.
pub fn hue_and_saturation(image: &mut RgbaImage, hue_degrees: f32, saturation: f32) {
    if hue_degrees == 0.0 && saturation == 1.0 {
        return;
    }
    let (hue, saturation) = (hue_rotate(hue_degrees), saturate(saturation));
    for pixel in image.pixels_mut() {
        if pixel[3] == 0 {
            continue;
        }
        let rgb = [pixel[0], pixel[1], pixel[2]].map(|c| f32::from(c) / 255.0);
        let rgb = apply(&saturation, apply(&hue, rgb));
        for (channel, value) in pixel.0[..3].iter_mut().zip(rgb) {
            *channel = to_byte(value * 255.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_hue_and_full_saturation_keep_colours() {
        let mut image = RgbaImage::from_pixel(1, 1, image::Rgba([10, 120, 250, 255]));
        hue_and_saturation(&mut image, 0.0, 1.0);
        assert_eq!(image.get_pixel(0, 0).0, [10, 120, 250, 255]);
        let rgb = apply(&hue_rotate(0.0), [0.04, 0.47, 0.98]);
        assert!(rgb
            .iter()
            .zip([0.04, 0.47, 0.98])
            .all(|(a, b)| (a - b).abs() < 1e-5));
    }

    #[test]
    fn no_saturation_is_grey() {
        let mut image = RgbaImage::from_pixel(1, 1, image::Rgba([200, 40, 40, 255]));
        hue_and_saturation(&mut image, 90.0, 0.0);
        let [r, g, b, _] = image.get_pixel(0, 0).0;
        assert!(r.abs_diff(g) <= 1 && g.abs_diff(b) <= 1);
    }

    #[test]
    fn premultiply_scales_by_alpha() {
        let mut pixel = [200, 100, 50, 128];
        premultiply(&mut pixel);
        assert_eq!(pixel, [100, 50, 25, 128]);
    }
}
