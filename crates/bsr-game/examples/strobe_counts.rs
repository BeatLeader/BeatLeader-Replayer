//! The Strobe filter (bsr_game::strobe_filter) over the pcref catalog's maps: per played difficulty the basic events
//! before / after, the streaks collapsed, the type 0-4 events dropped, the v3 / v4 strobes cleared, and per light type
//! 0-4 the counts before -> after.
//!
//! `cargo run --release -p bsr-game --example strobe_counts -- [category or hash filter] [--all-difficulties]`

use std::path::Path;

use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_format::LoadedMap;

const CATALOG: &str = r"D:\bsq-perf\pcref\webparity\catalog.json";
const MAPS: &str = r"D:\bsq-perf\pcref\webparity\maps";

/// BeatmapLevel.GetEnvironmentName, as bsr-shot resolves it.
fn environment_scene(map: &LoadedMap) -> String {
    let info = &map.info;
    if let Some(idx) = map.difficulty.environment_name_idx {
        if let Some(name) = info.environment_names.get(idx.max(0) as usize) {
            return name.clone();
        }
    }
    if map.characteristic == "360Degree" || map.characteristic == "90Degree" {
        return if info.all_directions_environment_name.is_empty() { "GlassDesertEnvironment".into() } else { info.all_directions_environment_name.clone() };
    }
    info.environment_name.clone()
}

fn per_type(map: &LoadedMap) -> [usize; 5] {
    let mut n = [0usize; 5];
    for e in &map.beatmap.basic_events {
        if (0..5).contains(&e.event_type) {
            n[e.event_type as usize] += 1;
        }
    }
    n
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let filter = args.iter().find(|a| !a.starts_with("--")).cloned();
    let catalog: serde_json::Value = serde_json::from_slice(&std::fs::read(CATALOG).expect("catalog")).unwrap();
    let mut seen = std::collections::HashSet::new();
    for e in catalog.as_array().unwrap() {
        let s = |k: &str| e[k].as_str().unwrap_or("").to_string();
        if filter.as_ref().is_some_and(|f| !s("category").contains(f.as_str()) && !s("hash").contains(f.as_str()) && !s("glb").contains(f.as_str())) {
            continue;
        }
        if !seen.insert((s("hash"), s("characteristic"), s("difficulty"))) {
            continue;
        }
        let Ok(data) = std::fs::read(Path::new(MAPS).join(format!("{}.zip", s("hash")))) else { continue };
        let Ok(Some(map)) = MapFiles::from_entries(read_zip(&data).unwrap()).load(&s("characteristic"), &s("difficulty")) else { continue };
        let env = environment_scene(&map);
        let (filtered, st) = bsr_game::strobe_filter::filtered(&map, &env);
        let (a, b) = (per_type(&map), per_type(&filtered));
        let types: Vec<String> = (0..5).map(|t| format!("{}:{}->{}", t, a[t], b[t])).collect();
        println!(
            "{:<10} {:<12} {:<26} {:<36} basic {:>5} -> {:>5}  collapsed {:>4} dropped {:>5} ring {:>2} strobes {:>4}  {}",
            s("category"),
            s("difficulty"),
            env,
            s("glb"),
            st.basic_before,
            st.basic_after,
            st.collapsed,
            st.dropped,
            st.removed_ring_events,
            st.strobes_cleared,
            types.join(" ")
        );
    }
}
