//! Textures and keywords per pass: `--example texuse -- <windows bundle> [name ...]`.
use bsr_vivify::shader::{self, ShaderDesc};
use bsr_vivify::{class, AssetBundle};
use std::collections::BTreeSet;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ab = AssetBundle::parse_nodes(
        &std::fs::read(&args[1]).expect("bundle"),
        &bsr_vivify::keep_drawable,
    )
    .expect("parse");
    let want: Vec<&str> = args[2..].iter().map(String::as_str).collect();
    for (fi, o) in ab.objects() {
        if o.class_id != class::SHADER {
            continue;
        }
        let v = ab.read((fi, o.path_id)).unwrap();
        let d = ShaderDesc::from_value(&v);
        let blob = shader::platform_blobs(&v)
            .unwrap_or_default()
            .into_iter()
            .find(|b| b.platform == shader::PLATFORM_D3D11);
        let mut lines = Vec::new();
        let mut hit = want.is_empty();
        for (si, (_, passes)) in d.subshaders.iter().enumerate() {
            for (pi, p) in passes.iter().enumerate() {
                let lm = p
                    .tags
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("LightMode"))
                    .map(|(_, v)| v.clone())
                    .unwrap_or_default();
                let mut tex = BTreeSet::new();
                let mut kws = BTreeSet::new();
                for var in &p.variants {
                    kws.extend(var.keywords.iter().cloned());
                    let params = match (&var.params, var.param_blob, &blob) {
                        (Some(sp), _, _) => {
                            bsr_vivify::shader::dxbc::params_2019(sp, &|i| p.name_of(i)).ok()
                        }
                        (None, Some(pb), Some(b)) => b.entry(pb).and_then(|e| {
                            bsr_vivify::shader::dxbc::params_2021(e, var.common.as_deref(), &|i| {
                                p.name_of(i)
                            })
                            .ok()
                        }),
                        _ => None,
                    };
                    if let Some(pr) = params {
                        tex.extend(pr.textures.iter().map(|t| t.name.clone()));
                    }
                }
                if want.iter().any(|w| tex.contains(*w)) {
                    hit = true;
                }
                let stages: BTreeSet<&str> = p.variants.iter().map(|v| v.stage).collect();
                lines.push(format!(
                    "  sub {si} pass {pi} kind {} name {:?} lightmode {lm:?} use {:?} stages {stages:?}\n    textures {:?}\n    keywords {:?}",
                    p.kind, p.name, p.use_name, tex, kws
                ));
            }
        }
        if hit {
            println!(
                "shader {:?} (path id {}) fallback {:?}",
                d.name, o.path_id, d.fallback
            );
            for l in lines {
                println!("{l}");
            }
        }
    }
}
