use bsr_pack::{TexelFormat, Texture, TextureLevel};
use glam::Vec2;

/// As WebGL samples it bilinear at mip 0; three.js flips the image (v = 0 is the bottom row).
pub(crate) fn atlas_texel(atlas: &image::RgbaImage, uv: Vec2) -> [u8; 4] {
    let (w, h) = (atlas.width() as i64, atlas.height() as i64);
    let (x, y) = (
        uv.x as f64 * w as f64 - 0.5,
        (1.0 - uv.y as f64) * h as f64 - 0.5,
    );
    let (x0, y0) = (x.floor() as i64, y.floor() as i64);
    let (fx, fy) = (x - x0 as f64, y - y0 as f64);
    let p = |xx: i64, yy: i64| {
        atlas
            .get_pixel(xx.clamp(0, w - 1) as u32, yy.clamp(0, h - 1) as u32)
            .0
    };
    let mut out = [0u8; 4];
    for (c, o) in out.iter_mut().enumerate() {
        let v = p(x0, y0)[c] as f64 * (1.0 - fx) * (1.0 - fy)
            + p(x0 + 1, y0)[c] as f64 * fx * (1.0 - fy)
            + p(x0, y0 + 1)[c] as f64 * (1.0 - fx) * fy
            + p(x0 + 1, y0 + 1)[c] as f64 * fx * fy;
        *o = v.round().clamp(0.0, 255.0) as u8;
    }
    out
}

pub(crate) fn weighted_mean(pixels: impl Iterator<Item = [u8; 4]>) -> image::Rgba<u8> {
    let (mut rgb, mut a, mut plain, mut n) = ([0f64; 3], 0f64, [0f64; 3], 0f64);
    for p in pixels {
        let pa = p[3] as f64;
        for c in 0..3 {
            rgb[c] += p[c] as f64 * pa;
            plain[c] += p[c] as f64;
        }
        a += pa;
        n += 1.0;
    }
    let c = |i: usize| {
        (if a > 0.0 { rgb[i] / a } else { plain[i] / n })
            .round()
            .clamp(0.0, 255.0) as u8
    };
    image::Rgba([c(0), c(1), c(2), (a / n).round() as u8])
}

pub(crate) fn downscale(img: &image::RgbaImage, k: u32) -> image::RgbaImage {
    let (w, h) = (img.width() / k, img.height() / k);
    image::RgbaImage::from_fn(w, h, |x, y| {
        weighted_mean(
            (0..k).flat_map(|dy| (0..k).map(move |dx| img.get_pixel(x * k + dx, y * k + dy).0)),
        )
    })
}

pub(crate) fn halve(img: &image::RgbaImage) -> image::RgbaImage {
    let (w, h) = (img.width(), img.height());
    image::RgbaImage::from_fn((w / 2).max(1), (h / 2).max(1), |x, y| {
        weighted_mean(
            [
                (2 * x, 2 * y),
                (2 * x + 1, 2 * y),
                (2 * x, 2 * y + 1),
                (2 * x + 1, 2 * y + 1),
            ]
            .into_iter()
            .map(|(sx, sy)| img.get_pixel(sx.min(w - 1), sy.min(h - 1)).0),
        )
    })
}

pub(crate) fn levels(top_first: &image::RgbaImage, texels: &mut Vec<u8>) -> Vec<TextureLevel> {
    let mut img = image::imageops::flip_vertical(top_first);
    let mut out = Vec::new();
    loop {
        while texels.len() % 16 != 0 {
            texels.push(0);
        }
        out.push(TextureLevel {
            offset: texels.len() as u64,
            size: img.as_raw().len() as u64,
            width: img.width(),
            height: img.height(),
        });
        texels.extend_from_slice(img.as_raw());
        if img.width() == 1 && img.height() == 1 {
            break;
        }
        img = halve(&img);
    }
    out
}

pub(crate) fn texture(file: &str, levels: Vec<TextureLevel>) -> Texture {
    Texture {
        file: file.to_string(),
        format: TexelFormat::Rgba8Unorm,
        levels,
        game_data: false,
        // the JS stage shaders work in gamma space
        srgb: false,
        // three.js: LinearMipmapLinear for power-of-two images, ClampToEdge
        filter: 2,
        aniso: 1,
        mip_bias: 0.0,
        wrap_u: 1,
        wrap_v: 1,
        source_format: Some("PNG/JPEG (BeatSaber-Web-Replays)".into()),
        faces: 1,
    }
}
