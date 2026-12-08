//! A digest of every catalog replay's light show: the LightFrame

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::Path;

use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_game::{LightFrame, LightOptions, LightShow, LightShowSetup, ReplayTrack};

const CATALOG: &str = r"D:\bsq-perf\pcref\webparity\catalog.json";
const MAPS: &str = r"D:\bsq-perf\pcref\webparity\maps";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let sliced = args.iter().any(|a| a == "--sliced");
    let only: Option<Vec<String>> = args
        .iter()
        .position(|a| a == "--only")
        .map(|i| args[i + 1].split(',').map(str::to_string).collect());
    let catalog: serde_json::Value =
        serde_json::from_slice(&std::fs::read(CATALOG).expect("catalog")).unwrap();
    let envs = args.iter().position(|a| a == "--envs").map_or(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/envs"),
        |i| Path::new(&args[i + 1]).to_path_buf(),
    );
    for e in catalog.as_array().unwrap() {
        let s = |k: &str| e[k].as_str().unwrap_or("").to_string();
        let key = format!("{}-{}", s("glb"), s("category"));
        if only.as_ref().is_some_and(|o| !o.contains(&key)) {
            continue;
        }
        let Ok(zip) = std::fs::read(Path::new(MAPS).join(format!("{}.zip", s("hash")))) else {
            continue;
        };
        let Ok(map) = MapFiles::from_entries(read_zip(&zip).unwrap())
            .load(&s("characteristic"), &s("difficulty"))
        else {
            continue;
        };
        let Some(map) = map else { continue };
        let Ok(bsor) = std::fs::read(s("replayFile")) else {
            continue;
        };
        let replay = bsr_format::bsor::decode(&bsor).unwrap();
        let Ok(gz) = std::fs::read(envs.join(format!("{}.bsenv.gz", s("glb")))) else {
            continue;
        };
        let mut bytes = Vec::new();
        flate2::read::GzDecoder::new(&gz[..])
            .read_to_end(&mut bytes)
            .unwrap();
        let track = ReplayTrack::new(&replay);
        let options = LightOptions {
            time_scale: track.time_scale,
            ..LightOptions::default()
        };
        let mut show = if sliced {
            let mut taken = bsr_pack::Pack::read(&bytes).expect("pack");
            let extras: Vec<serde_json::Value> = taken
                .nodes
                .iter_mut()
                .map(|n| std::mem::take(&mut n.extras))
                .collect();
            let lighting = taken.env_data["lighting"].take();
            let table = taken
                .env_data
                .get_mut("lightIdTable")
                .map(serde_json::Value::take);
            let tables = bsr_game::lights::EnvTables {
                nodes: &taken.nodes,
                extras: Some(&extras),
                meshes: &taken.meshes,
                materials: &taken.materials,
                lighting: &lighting,
                light_id_table: table.as_ref(),
            };
            let mut setup = LightShowSetup::new(&map, &track.times, &options);
            while !setup.step(&map, &tables, &mut || false) {}
            setup.finish()
        } else {
            let pack = bsr_pack::Pack::read(&bytes).expect("pack");
            LightShow::new(&map, &pack, &track.times, &options)
        };
        let duration = e["durationSeconds"].as_f64().unwrap_or(120.0);
        let mut h = DefaultHasher::new();
        let mut f = LightFrame::default();
        for k in 0..24 {
            show.frame(duration * k as f64 / 23.0, &mut f);
            format!("{f:?}").hash(&mut h);
        }
        format!("{:?}", show.rig()).hash(&mut h);
        println!("{} {key} {:016x}", e["beatleaderScoreId"], h.finish());
    }
}
