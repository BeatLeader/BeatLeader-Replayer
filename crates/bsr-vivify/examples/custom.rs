//! `--example custom -- <saber|note|wall> <output directory> <files...> [--materials]`.
use bsr_vivify::{custom, pack::Pack};
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let kind =
        custom::ModelKind::parse(args.first().expect("kind")).expect("kind: saber, note or wall");
    let out = std::path::Path::new(args.get(1).expect("output directory"));
    std::fs::create_dir_all(out).unwrap();
    let list = args.iter().any(|a| a == "--materials");
    for path in args[2..].iter().filter(|a| !a.starts_with("--")) {
        let start = std::time::Instant::now();
        let now = || start.elapsed().as_secs_f64() * 1000.0;
        let bytes = std::fs::read(path).unwrap();
        let name = std::path::Path::new(path)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        match custom::convert(kind, &bytes, &now).and_then(|bytes| {
            std::fs::write(out.join(format!("{name}.bsviv")), &bytes).unwrap();
            Pack::from_vec(bytes)
        }) {
            Ok(mut pack) => {
                pack.load_all().unwrap();
                let t = &pack.tables;
                let model = serde_json::json!({ "saber": t.saber, "note": t.note, "wall": t.wall });
                println!(
                    "{}",
                    serde_json::json!({ "file": name, "ms": now(), "model": model, "prefabs": t.prefabs.keys().collect::<Vec<_>>(), "stats": t.stats, "log": t.log })
                );
                if list {
                    for (i, m) in t.materials.iter().enumerate() {
                        let props: Vec<String> = m
                            .shader
                            .and_then(|s| t.shaders.get(s))
                            .map(|s| {
                                s.props
                                    .iter()
                                    .map(|p| format!("{}:{}", p.name, p.kind))
                                    .collect()
                            })
                            .unwrap_or_default();
                        println!("  material {i} {:?} shader {:?} queue {} passes {} props {props:?} floats {:?}", m.name, pack.shader_name(i), m.queue, m.passes.len(), m.floats);
                    }
                    for (asset, nodes) in &t.prefabs {
                        for n in nodes {
                            for r in n.renderers.iter().filter(|r| r.trail.is_some()) {
                                println!(
                                    "  trail {asset} {:?} materials {:?} {}",
                                    n.name,
                                    r.materials,
                                    r.trail.as_ref().unwrap()
                                );
                            }
                        }
                    }
                }
            }
            Err(error) => {
                eprintln!("{path}: {error}");
                std::process::exit(1);
            }
        }
    }
}
