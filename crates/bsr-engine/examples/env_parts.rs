//! Every pack's parts and the renderables without a part (must be 0). Usage: `cargo run --release
//! -p bsr-engine --example env_parts -- [--json <out>] [pack.bsenv.gz ...]` (default: web/envs/*
//! and web/assets/classic.bsenv.gz)

use std::io::Read;
use std::path::{Path, PathBuf};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let json_out = args
        .iter()
        .position(|a| a == "--json")
        .map(|i| PathBuf::from(&args[i + 1]));
    let mut packs: Vec<PathBuf> = args
        .iter()
        .enumerate()
        .filter(|(i, a)| a.ends_with(".gz") && (*i == 0 || args[i - 1] != "--json"))
        .map(|(_, a)| PathBuf::from(a))
        .collect();
    if packs.is_empty() {
        let web = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web");
        let mut v: Vec<PathBuf> = std::fs::read_dir(web.join("envs"))
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.to_string_lossy().ends_with(".bsenv.gz"))
            .collect();
        v.sort();
        v.push(web.join("assets/classic.bsenv.gz"));
        packs = v;
    }
    let mut all = serde_json::Map::new();
    for p in &packs {
        let gz = std::fs::read(p).unwrap();
        let mut bytes = Vec::new();
        flate2::read::GzDecoder::new(&gz[..])
            .read_to_end(&mut bytes)
            .unwrap();
        let pack = bsr_pack::Pack::read(&bytes).unwrap();
        let c = bsr_engine::env::parts::classify(&pack.nodes, &pack.env_data["lighting"]);
        let name = p
            .file_name()
            .unwrap()
            .to_string_lossy()
            .trim_end_matches(".bsenv.gz")
            .to_string();
        let without = bsr_engine::env::parts::renderables_without_part(&pack.nodes, &c);
        println!(
            "== {name} ({}): {} parts, renderables without a part: {without}",
            pack.meta.scene.clone().unwrap_or_default(),
            c.parts.len()
        );
        for g in ["lights", "objects", "atmosphere"] {
            let list: Vec<String> = c
                .parts
                .iter()
                .filter(|x| x.group == g)
                .map(|x| {
                    if x.count > 0 {
                        format!("{} {}", x.name, x.count)
                    } else {
                        x.name.clone()
                    }
                })
                .collect();
            if !list.is_empty() {
                println!("   {g}: {}", list.join("; "));
            }
        }
        all.insert(
            name,
            serde_json::from_str(&bsr_engine::env::parts::to_json(&c.parts)).unwrap(),
        );
    }
    if let Some(out) = json_out {
        std::fs::write(
            out,
            serde_json::to_string_pretty(&serde_json::Value::Object(all)).unwrap(),
        )
        .unwrap();
    }
}
