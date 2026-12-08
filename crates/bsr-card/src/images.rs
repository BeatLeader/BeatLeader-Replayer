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

/// BeatLeader's avatar effect colouring (FloatColor.ApplyHsbTransform): the hue turned in YIQ space and the chroma
/// scaled, on straight (not premultiplied) colours.
pub fn shift_hue(image: &mut RgbaImage, hue_degrees: f32, saturation: f32) {
    if hue_degrees == 0.0 && saturation == 1.0 {
        return;
    }
    const RGB_TO_YIQ: [[f32; 3]; 3] = [
        [0.299, 0.587, 0.114],
        [0.5959, -0.275, -0.3213],
        [0.2115, -0.5227, 0.3112],
    ];
    const YIQ_TO_RGB: [[f32; 3]; 3] = [
        [1.0, 0.956, 0.619],
        [1.0, -0.272, -0.647],
        [1.0, -1.106, 1.702],
    ];
    let (sin, cos) = hue_degrees.to_radians().sin_cos();
    let turn = [
        [1.0, 0.0, 0.0],
        [0.0, saturation * cos, saturation * sin],
        [0.0, -saturation * sin, saturation * cos],
    ];
    let matrix = multiply(&YIQ_TO_RGB, &multiply(&turn, &RGB_TO_YIQ));
    for pixel in image.pixels_mut() {
        if pixel[3] == 0 {
            continue;
        }
        let rgb = [pixel[0], pixel[1], pixel[2]].map(f32::from);
        for (channel, row) in pixel.0[..3].iter_mut().zip(&matrix) {
            let value = row[0] * rgb[0] + row[1] * rgb[1] + row[2] * rgb[2];
            *channel = to_byte(value);
        }
    }
}

fn multiply(a: &[[f32; 3]; 3], b: &[[f32; 3]; 3]) -> [[f32; 3]; 3] {
    std::array::from_fn(|row| {
        std::array::from_fn(|column| (0..3).map(|k| a[row][k] * b[k][column]).sum())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_hue_and_full_saturation_keep_colours() {
        let mut image = RgbaImage::from_pixel(1, 1, image::Rgba([10, 120, 250, 255]));
        shift_hue(&mut image, 0.0, 1.0);
        assert_eq!(image.get_pixel(0, 0).0, [10, 120, 250, 255]);
    }

    #[test]
    fn no_saturation_is_grey() {
        let mut image = RgbaImage::from_pixel(1, 1, image::Rgba([200, 40, 40, 255]));
        shift_hue(&mut image, 90.0, 0.0);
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
