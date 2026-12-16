//! Objects of a player file without type trees, read with a bundle's type tree of the same Unity version:
//! `--example borrowtree -- <bundle with type trees> <serialized file> <class id> [name substring] [--full]`.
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
