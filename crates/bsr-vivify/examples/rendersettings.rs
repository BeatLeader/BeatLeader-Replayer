//! RenderSettings / LightmapSettings: `--example rendersettings -- <bundle> [--all]`.
use bsr_vivify::AssetBundle;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ab = AssetBundle::parse(&std::fs::read(&args[1]).unwrap()).unwrap();
    let all = args.iter().any(|a| a == "--all");
    for (fi, o) in ab.objects() {
        let class = o.class_id;
        if class == 142 {
            if let Ok(v) = ab.read((fi, o.path_id)) {
                println!(
                    "file {fi} AssetBundle scenes: {}",
                    v.get("m_SceneHashes")
                        .map_or(String::new(), |s| s.summary(3, 40))
                );
            }
            continue;
        }
        if !matches!(class, 104 | 157) && !(all && matches!(class, 108 | 215)) {
            continue;
        }
        match ab.read((fi, o.path_id)) {
            Ok(v) => println!(
                "file {fi} ({}) object {} class {class}:\n  {}",
                ab.files[fi].0,
                o.path_id,
                v.summary(4, 40)
            ),
            Err(e) => println!("file {fi} object {} class {class}: {e}", o.path_id),
        }
    }
}
