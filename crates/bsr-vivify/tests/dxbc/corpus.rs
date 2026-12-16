use super::*;

#[test]
#[ignore]
fn corpus_translates() {
    use bsr_vivify::shader::{self, ShaderDesc};
    let paths = std::env::var("BSR_VIVIFY_BUNDLES").expect("BSR_VIVIFY_BUNDLES");
    let (mut ok, mut failed, mut safari26_rejects) = (0, Vec::new(), Vec::new());
    for path in paths.split(';').filter(|p| !p.is_empty()) {
        let bytes = std::fs::read(path).expect("bundle");
        let ab = bsr_vivify::AssetBundle::parse(&bytes).expect("parse");
        for (fi, o) in ab.objects() {
            if o.class_id != bsr_vivify::class::SHADER {
                continue;
            }
            let v = ab.read((fi, o.path_id)).unwrap();
            let desc = ShaderDesc::from_value(&v);
            let blobs = shader::platform_blobs(&v).unwrap();
            let Some(d3d) = blobs.iter().find(|b| b.platform == shader::PLATFORM_D3D11) else {
                continue;
            };
            for (_, passes) in &desc.subshaders {
                for p in passes {
                    for var in p
                        .variants
                        .iter()
                        .filter(|v| !v.keywords.iter().any(|k| shader::is_stereo_keyword(k)))
                    {
                        let stage = match var.stage {
                            "vertex" => dxbc::Stage::Vertex,
                            "fragment" => dxbc::Stage::Fragment,
                            _ => continue,
                        };
                        let sp =
                            shader::parse_subprogram(d3d.entry(var.blob_index).unwrap()).unwrap();
                        let code = shader::dxbc_container(&sp.code).unwrap();
                        let prm = match (&var.params, var.param_blob) {
                            (Some(inline), _) => dxbc::params_2019(inline, &|i| p.name_of(i)),
                            (None, Some(pb)) => d3d
                                .entry(pb)
                                .ok_or_else(|| "parameter entry missing".to_string())
                                .and_then(|e| {
                                    dxbc::params_2021(e, var.common.as_deref(), &|i| p.name_of(i))
                                }),
                            (None, None) => Err("no parameters".to_string()),
                        };
                        let prm = match prm {
                            Ok(prm) => prm,
                            Err(e) => {
                                failed.push(format!(
                                    "{} blob {}: parameters: {e}",
                                    desc.name, var.blob_index
                                ));
                                continue;
                            }
                        };
                        match dxbc::translate_alone(code, &prm, stage) {
                            Ok(wgsl) => {
                                ok += 1;
                                let rejected = literals::rejected(&wgsl);
                                if !rejected.is_empty() {
                                    safari26_rejects.push(format!(
                                        "{} blob {}: {rejected:?}",
                                        desc.name, var.blob_index
                                    ));
                                }
                            }
                            Err(e) if e.contains("system value 4") => {}
                            Err(e) => {
                                failed.push(format!("{} blob {}: {e}", desc.name, var.blob_index))
                            }
                        }
                    }
                }
            }
        }
    }
    println!("{ok} programs translated");
    assert!(
        safari26_rejects.is_empty(),
        "Safari 26 rejects literals of {} programs:\n{}",
        safari26_rejects.len(),
        safari26_rejects.join("\n")
    );
    assert!(
        failed.is_empty(),
        "{} failed, first: {}",
        failed.len(),
        failed[0]
    );
    assert!(ok > 0);
}
