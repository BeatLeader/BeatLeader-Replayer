//! Objects of a player file without type trees, read with a bundle's type tree of the same Unity version:
//! `--example borrowtree -- <bundle with type trees> <serialized file> <class id> [name substring] [--full]`;
//! shaders: `--listing` (the D3D11 programs' DXBC), `--wgsl <keyword,...>` (the first pass as our
//! DXBC translator converts it).
use bsr_vivify::unity::serialized::SerializedFile;
use bsr_vivify::AssetBundle;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ab = AssetBundle::parse(&std::fs::read(&args[1]).expect("bundle")).expect("parse bundle");
    let mut sf =
        SerializedFile::parse(&std::fs::read(&args[2]).expect("file")).expect("parse file");
    let class: i32 = args[3].parse().unwrap();
    let want = args.get(4).filter(|a| !a.starts_with("--")).cloned();
    let full = args.iter().any(|a| a == "--full");
    let donor = ab
        .files
        .iter()
        .flat_map(|(_, f)| f.types.iter())
        .find(|t| t.class_id == class && !t.nodes.is_empty())
        .expect("no donor type tree");
    println!(
        "file unity {} (bundle {}), type tree {}",
        sf.unity_version, ab.files[0].1.unity_version, sf.type_tree
    );
    for t in sf.types.iter_mut().filter(|t| t.class_id == class) {
        t.nodes = donor.nodes.clone();
        t.end = donor.end.clone();
    }
    let objs: Vec<_> = sf
        .objects
        .iter()
        .filter(|o| o.class_id == class)
        .cloned()
        .collect();
    for o in objs {
        match sf.read(&o) {
            Ok(v) => {
                let name = v
                    .get("m_ParsedForm")
                    .map(|p| p.string("m_Name").to_string())
                    .unwrap_or_else(|| v.string("m_Name").to_string());
                if want.as_ref().is_some_and(|w| !name.contains(w.as_str())) {
                    continue;
                }
                println!("object {} {name:?}", o.path_id);
                if full {
                    println!("{}", v.summary(40, 400));
                }
                if args.iter().any(|a| a == "--listing") {
                    listing(&v);
                }
                if let Some(i) = args.iter().position(|a| a == "--wgsl") {
                    let keywords: Vec<String> = args
                        .get(i + 1)
                        .map(|k| {
                            k.split(',')
                                .filter(|s| !s.is_empty())
                                .map(String::from)
                                .collect()
                        })
                        .unwrap_or_default();
                    wgsl(&v, &keywords);
                }
            }
            Err(e) => println!("object {}: {e}", o.path_id),
        }
    }
}

fn listing(v: &bsr_vivify::Value) {
    use bsr_vivify::shader::{self, dxbc, ShaderDesc};
    let desc = ShaderDesc::from_value(v);
    let blobs = match shader::platform_blobs(v) {
        Ok(b) => b,
        Err(e) => return println!("blobs: {e}"),
    };
    let Some(d3d) = blobs.iter().find(|b| b.platform == shader::PLATFORM_D3D11) else {
        return println!("no d3d11 blob");
    };
    for (_, passes) in &desc.subshaders {
        for p in passes {
            for var in &p.variants {
                println!(
                    "// {} blob {} {:?}",
                    var.stage, var.blob_index, var.keywords
                );
                let Some(raw) = d3d.entry(var.blob_index) else {
                    println!("no entry");
                    continue;
                };
                let sp = match shader::parse_subprogram(raw) {
                    Ok(sp) => sp,
                    Err(e) => {
                        println!("subprogram: {e}");
                        continue;
                    }
                };
                let Some(c) = shader::dxbc_container(&sp.code) else {
                    println!("no container");
                    continue;
                };
                match dxbc::listing(c) {
                    Ok(s) => println!("{s}"),
                    Err(e) => println!("listing: {e}"),
                }
            }
        }
    }
}

fn wgsl(v: &bsr_vivify::Value, keywords: &[String]) {
    use bsr_vivify::shader::{self, dxbc, ShaderDesc};
    let desc = ShaderDesc::from_value(v);
    let blobs = shader::platform_blobs(v).expect("blobs");
    let d3d = blobs
        .iter()
        .find(|b| b.platform == shader::PLATFORM_D3D11)
        .expect("no d3d11 blob");
    let pass = &desc.subshaders[0].1[0];
    let mono: Vec<shader::Variant> = pass
        .variants
        .iter()
        .filter(|v| !v.keywords.iter().any(|k| shader::is_stereo_keyword(k)))
        .cloned()
        .collect();
    let pick = |stage: &str, types: &[i64]| {
        shader::pick_variant(&mono, stage, types, keywords).expect("variant")
    };
    let vs = pick(
        "vertex",
        &[shader::gpu::DX11_VERTEX_SM40, shader::gpu::DX11_VERTEX_SM50],
    );
    let ps = pick(
        "fragment",
        &[shader::gpu::DX11_PIXEL_SM40, shader::gpu::DX11_PIXEL_SM50],
    );
    let code = |v: &shader::Variant| {
        let sp = shader::parse_subprogram(d3d.entry(v.blob_index).expect("entry")).expect("sub");
        shader::dxbc_container(&sp.code)
            .expect("container")
            .to_vec()
    };
    let params = |v: &shader::Variant| {
        dxbc::params_2021(
            d3d.entry(v.param_blob.expect("param blob")).expect("entry"),
            v.common.as_deref(),
            &|i| pass.name_of(i),
        )
        .expect("params")
    };
    println!(
        "// vertex blob {} fragment blob {}",
        vs.blob_index, ps.blob_index
    );
    let c = dxbc::convert_dxbc(&code(vs), &code(ps), &params(vs), &params(ps)).expect("convert");
    println!("{}\n// fragment\n{}", c.vertex_wgsl, c.fragment_wgsl);
    println!(
        "{}",
        serde_json::to_string_pretty(&c.reflection).expect("json")
    );
}
