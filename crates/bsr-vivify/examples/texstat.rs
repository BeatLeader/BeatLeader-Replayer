//! Texel statistics of named textures: `--example texstat -- <windows bundle> <out dir> <name>...`.
use bsr_pack::TexelFormat;
use bsr_vivify::assets::TextureData;
use bsr_vivify::{class, AssetBundle};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ab = AssetBundle::parse(&std::fs::read(&args[1]).expect("bundle")).expect("parse");
    let out = std::path::PathBuf::from(&args[2]);
    std::fs::create_dir_all(&out).unwrap();
    for (fi, o) in ab.objects() {
        if o.class_id == class::MATERIAL {
            let Ok(m) = bsr_vivify::assets::MaterialData::load(&ab, (fi, o.path_id)) else {
                continue;
            };
            if args[3..].iter().any(|n| *n == format!("mat:{}", m.name)) {
                println!("material {} keywords {:?}", m.name, m.keywords);
                for (k, v) in &m.floats {
                    if !k.starts_with("_AL") && !k.contains("Decal") {
                        print!("{k}={v} ");
                    }
                }
                println!();
                for (k, v) in &m.colors {
                    print!("{k}={v:?} ");
                }
                println!();
            }
            continue;
        }
        if o.class_id != class::TEXTURE_2D {
            continue;
        }
        let Ok(t) = TextureData::load(&ab, (fi, o.path_id)) else {
            continue;
        };
        if !args[3..].iter().any(|n| *n == t.name) {
            continue;
        }
        let texels = (t.width * t.height) as usize;
        let rgba = match t.format {
            1 => t.data[..texels]
                .iter()
                .flat_map(|&a| [255, 255, 255, a])
                .collect(),
            3 => t.data[..texels * 3]
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|&[r, g, b]| [r, g, b, 255])
                .collect(),
            4 => t.data[..texels * 4].to_vec(),
            10 | 12 => {
                let fmt = if t.format == 10 {
                    TexelFormat::Bc1RgbaUnorm
                } else {
                    TexelFormat::Bc3RgbaUnorm
                };
                bsr_pack::bcn::decode(fmt, &t.data, t.width, t.height).expect("decode")
            }
            _ => {
                println!("{}: format {} not decoded", t.name, t.format);
                continue;
            }
        };
        let n = (t.width * t.height) as f64;
        let mut sum = [0f64; 4];
        let mut wsum = [0f64; 3];
        let mut hist = [0usize; 8];
        let mut maxv = [0u8; 4];
        for p in rgba.chunks_exact(4) {
            let a = p[3] as f64 / 255.0;
            for c in 0..4 {
                sum[c] += p[c] as f64 / 255.0;
                maxv[c] = maxv[c].max(p[c]);
            }
            for c in 0..3 {
                wsum[c] += a * p[c] as f64 / 255.0;
            }
            hist[(p[3] / 32) as usize] += 1;
        }
        let asum = sum[3];
        println!(
            "{} {}x{} fmt {} srgb {} path {}: mean rgba {:.3} {:.3} {:.3} {:.3}, max {:?}, alpha-weighted rgb {:.3} {:.3} {:.3}",
            t.name,
            t.width,
            t.height,
            t.format,
            t.srgb,
            o.path_id,
            sum[0] / n,
            sum[1] / n,
            sum[2] / n,
            sum[3] / n,
            maxv,
            wsum[0] / asum.max(1e-9),
            wsum[1] / asum.max(1e-9),
            wsum[2] / asum.max(1e-9),
        );
        println!("  alpha histogram (/32): {hist:?}");
        let mut flipped = vec![0u8; rgba.len()];
        let row = (t.width * 4) as usize;
        for y in 0..t.height as usize {
            let src = &rgba[y * row..(y + 1) * row];
            let dst = (t.height as usize - 1 - y) * row;
            flipped[dst..dst + row].copy_from_slice(src);
        }
        let name: String = t
            .name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        image::save_buffer(
            out.join(format!("{name}-{}.png", o.path_id)),
            &flipped,
            t.width,
            t.height,
            image::ColorType::Rgba8,
        )
        .unwrap();
        let mut rgb = Vec::with_capacity(rgba.len());
        for p in flipped.chunks_exact(4) {
            rgb.extend_from_slice(&[p[0], p[1], p[2], 255]);
        }
        image::save_buffer(
            out.join(format!("{name}-{}-rgb.png", o.path_id)),
            &rgb,
            t.width,
            t.height,
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
}
