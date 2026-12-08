//! Crunched textures: `--example crunch -- <bundle> [<out dir>]`.
use bsr_vivify::assets::crunch;
use bsr_vivify::assets::{texture_format_name, TextureData};
use bsr_vivify::{class, AssetBundle};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ab = AssetBundle::parse_nodes(
        &std::fs::read(&args[1]).expect("bundle"),
        &bsr_vivify::keep_drawable,
    )
    .expect("parse");
    let out = args.get(2).map(std::path::PathBuf::from);
    if let Some(o) = &out {
        std::fs::create_dir_all(o).unwrap();
    }
    let (mut n, mut total_ms, mut worst) = (0, 0.0, 0f64);
    for (fi, o) in ab.objects() {
        if o.class_id != class::TEXTURE_2D && o.class_id != class::CUBEMAP {
            continue;
        }
        let Ok(t) = TextureData::load(&ab, (fi, o.path_id)) else {
            continue;
        };
        if !matches!(t.format, 28 | 29) {
            continue;
        }
        let t0 = std::time::Instant::now();
        let d = match crunch::decode(&t.data) {
            Ok(d) => d,
            Err(e) => {
                println!("{} {}: {e}", t.name, texture_format_name(t.format));
                continue;
            }
        };
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        n += 1;
        total_ms += ms;
        let slack: Vec<i64> = d
            .level_bits
            .iter()
            .map(|(r, tot)| *tot as i64 - *r as i64)
            .collect();
        worst = worst.max(slack.iter().map(|s| *s as f64).fold(0.0, f64::max));
        println!(
            "{} {} {}x{} faces {} levels {} (texture mips {}) crn {} bytes, decode {ms:.2} ms, unread bits per level {:?}",
            t.name,
            texture_format_name(t.format),
            d.header.width,
            d.header.height,
            d.header.faces,
            d.header.levels,
            t.mip_count,
            t.data.len(),
            slack
        );
        if let Some(o) = &out {
            let fmt = if d.block_bytes == 8 {
                bsr_pack::TexelFormat::Bc1RgbaUnorm
            } else {
                bsr_pack::TexelFormat::Bc3RgbaUnorm
            };
            let (w, h) = (d.header.width, d.header.height);
            let rgba = bsr_pack::bcn::decode(fmt, &d.levels[0][0], w, h).expect("bc decode");
            // Unity's rows run bottom-up
            let mut img = image::RgbaImage::new(w, h);
            for y in 0..h {
                for x in 0..w {
                    let s = (((h - 1 - y) * w + x) * 4) as usize;
                    img.put_pixel(
                        x,
                        y,
                        image::Rgba([rgba[s], rgba[s + 1], rgba[s + 2], rgba[s + 3]]),
                    );
                }
            }
            let safe: String = t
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
            img.save(o.join(format!("{safe}.png"))).unwrap();
        }
    }
    println!("{n} crunched textures, decode {total_ms:.1} ms in all, the most unread bits of a level {worst}");
}
