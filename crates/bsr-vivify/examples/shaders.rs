//! Shader program dump: `--example shaders -- <bundle> <out dir>`.
use bsr_vivify::shader::{self, ShaderDesc};
use bsr_vivify::{class, AssetBundle};

fn safe(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let bytes = std::fs::read(&args[1]).expect("read bundle");
    let out = std::path::PathBuf::from(&args[2]);
    std::fs::create_dir_all(&out).unwrap();
    let ab = AssetBundle::parse(&bytes).expect("parse");
    for (fi, o) in ab.objects() {
        if o.class_id != class::SHADER {
            continue;
        }
        let v = ab.read((fi, o.path_id)).unwrap();
        let desc = ShaderDesc::from_value(&v);
        let blobs = match shader::platform_blobs(&v) {
            Ok(b) => b,
            Err(e) => {
                println!("{} BLOB ERROR {e}", desc.name);
                continue;
            }
        };
        let mut passes = 0;
        let mut written = 0;
        for (si, (_, ps)) in desc.subshaders.iter().enumerate() {
            for (pi, p) in ps.iter().enumerate() {
                passes += 1;
                for var in &p.variants {
                    for b in &blobs {
                        let Some(raw) = b.entry(var.blob_index) else {
                            continue;
                        };
                        let Ok(sp) = shader::parse_subprogram(raw) else {
                            continue;
                        };
                        if sp.gpu_type != var.gpu_type {
                            continue;
                        }
                        let kw = if var.keywords.is_empty() {
                            "base".to_string()
                        } else {
                            var.keywords.join("+")
                        };
                        let base = format!(
                            "{}__s{si}p{pi}__{}__t{}__{}",
                            safe(&desc.name),
                            var.stage,
                            var.tier,
                            safe(&kw)
                        );
                        let (ext, data): (&str, Vec<u8>) = match sp.gpu_type {
                            t if shader::gpu::is_gles(t) => ("glsl", sp.code.clone()),
                            shader::gpu::SPIRV => ("smolv.bin", sp.code.clone()),
                            15..=22 => (
                                "dxbc",
                                shader::dxbc_container(&sp.code)
                                    .map(|c| c.to_vec())
                                    .unwrap_or_default(),
                            ),
                            _ => ("bin", sp.code.clone()),
                        };
                        let path = out.join(format!("{base}.{ext}"));
                        if !path.exists() {
                            std::fs::write(&path, &data).unwrap();
                            written += 1;
                        }
                    }
                }
            }
        }
        let kinds: Vec<String> = desc
            .subshaders
            .iter()
            .flat_map(|(_, ps)| {
                ps.iter()
                    .map(|p| format!("{}:{}v", p.kind, p.variants.len()))
            })
            .collect();
        println!(
            "{:60} platforms {:?} passes {passes} [{}] files {written} fallback {:?}",
            desc.name,
            desc.platforms,
            kinds.join(" "),
            desc.fallback
        );
    }
}
