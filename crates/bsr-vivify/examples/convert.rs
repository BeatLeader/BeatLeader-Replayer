//! GLES3 -> WGSL survey: `--example convert -- <out dir> <bundle>...`.
use bsr_vivify::shader::glsl;
use bsr_vivify::shader::{self, ShaderDesc};
use bsr_vivify::{class, AssetBundle};
use std::collections::BTreeMap;

fn safe(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = std::path::PathBuf::from(&args[1]);
    std::fs::create_dir_all(&out).unwrap();
    let mut grand = (0usize, 0usize, 0usize, 0usize);
    let mut errors: BTreeMap<String, usize> = BTreeMap::new();
    let mut total_ms = 0.0;
    for path in args[2..].iter().filter(|a| !a.starts_with('-')) {
        let bytes = std::fs::read(path).expect("read");
        let ab = AssetBundle::parse(&bytes).expect("parse");
        let tag = path
            .replace('\\', "/")
            .split('/')
            .rev()
            .nth(1)
            .unwrap_or("x")
            .to_string();
        let (mut ok, mut total, mut sh_ok, mut sh_total) = (0, 0, 0, 0);
        for (fi, o) in ab.objects() {
            if o.class_id != class::SHADER {
                continue;
            }
            let v = ab.read((fi, o.path_id)).unwrap();
            let desc = ShaderDesc::from_value(&v);
            let Ok(blobs) = shader::platform_blobs(&v) else {
                continue;
            };
            let Some(gles) = blobs.iter().find(|b| b.platform == shader::PLATFORM_GLES3) else {
                continue;
            };
            let mut seen = std::collections::HashSet::new();
            let mut shader_ok = true;
            let mut any = false;
            for (si, (_, passes)) in desc.subshaders.iter().enumerate() {
                for (pi, p) in passes.iter().enumerate() {
                    for var in &p.variants {
                        if !shader::gpu::is_gles(var.gpu_type) || !seen.insert(var.blob_index) {
                            continue;
                        }
                        let Some(raw) = gles.entry(var.blob_index) else {
                            continue;
                        };
                        let Ok(sp) = shader::parse_subprogram(raw) else {
                            continue;
                        };
                        let text = String::from_utf8_lossy(&sp.code).to_string();
                        total += 1;
                        let mono = !var.keywords.iter().any(|k| shader::is_stereo_keyword(k));
                        let t = std::time::Instant::now();
                        let r = glsl::convert_gles3(&text);
                        total_ms += t.elapsed().as_secs_f64() * 1000.0;
                        match r {
                            Ok(c) => {
                                ok += 1;
                                if mono {
                                    any = true;
                                }
                                if args.iter().any(|a| a == "--keep") {
                                    let base = format!(
                                        "{tag}__{}__s{si}p{pi}__b{}",
                                        safe(&desc.name),
                                        var.blob_index
                                    );
                                    std::fs::write(
                                        out.join(format!("{base}.vs.wgsl")),
                                        &c.vertex_wgsl,
                                    )
                                    .ok();
                                    std::fs::write(
                                        out.join(format!("{base}.fs.wgsl")),
                                        &c.fragment_wgsl,
                                    )
                                    .ok();
                                }
                            }
                            Err(e) => {
                                if mono {
                                    shader_ok = false;
                                }
                                let first = e
                                    .message
                                    .lines()
                                    .find(|l| l.contains("error"))
                                    .unwrap_or(e.message.lines().next().unwrap_or(""))
                                    .to_string();
                                let key = format!(
                                    "{}: {}",
                                    e.stage,
                                    first.chars().take(110).collect::<String>()
                                );
                                *errors.entry(key).or_default() += 1;
                                let base = format!(
                                    "{tag}__{}__s{si}p{pi}__b{}",
                                    safe(&desc.name),
                                    var.blob_index
                                );
                                std::fs::write(
                                    out.join(format!("{base}.err.txt")),
                                    format!("{}\n\n{}", e.message, e.source),
                                )
                                .ok();
                                std::fs::write(out.join(format!("{base}.orig.glsl")), &text).ok();
                            }
                        }
                    }
                }
            }
            sh_total += 1;
            if shader_ok && any {
                sh_ok += 1;
            } else if args.iter().any(|a| a == "-v") {
                println!("   shader not fully converted: {}", desc.name);
            }
        }
        println!("{tag}: programs {ok}/{total}, shaders (all mono variants) {sh_ok}/{sh_total}");
        grand.0 += ok;
        grand.1 += total;
        grand.2 += sh_ok;
        grand.3 += sh_total;
    }
    println!(
        "TOTAL programs {}/{} ({:.1}%), shaders {}/{} ({:.1}%), convert time {:.0} ms",
        grand.0,
        grand.1,
        100.0 * grand.0 as f64 / grand.1.max(1) as f64,
        grand.2,
        grand.3,
        100.0 * grand.2 as f64 / grand.3.max(1) as f64,
        total_ms
    );
    for (k, v) in &errors {
        println!("  {v:4} {k}");
    }
}
