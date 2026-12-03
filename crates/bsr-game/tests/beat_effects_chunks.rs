//! The note spawn flashes placed in chunks (BeatEffects::setup + BeatEffectsSetup::step) equal BeatEffects::new's (their
//! Debug text), on the catalog's replays and their maps' previews, streamed and whole, for several chunk sizes.
//!
//! The catalog is `#[ignore]`: `cargo test -p bsr-game --release --test beat_effects_chunks -- --ignored --nocapture`.
//! Without the catalog on disk the test passes vacuously.

use std::path::Path;

use bsr_format::bsor::{self, Replay};
use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_format::LoadedMap;
use bsr_game::beat_effects::BeatEffects;
use bsr_game::{Level, Options};
use serde::Deserialize;

const CATALOG: &str = r"D:\bsq-perf\pcref\webparity\catalog.json";
const MAPS: &str = r"D:\bsq-perf\pcref\webparity\maps";

#[derive(Deserialize, Clone)]
struct CatalogEntry {
    hash: String,
    difficulty: String,
    characteristic: String,
    #[serde(rename = "replayFile")]
    replay_file: String,
}

fn load(e: &CatalogEntry) -> Option<(LoadedMap, Replay)> {
    let data = std::fs::read(Path::new(MAPS).join(format!("{}.zip", e.hash))).ok()?;
    let files = MapFiles::from_entries(read_zip(&data).expect("zip"));
    let map = files.load(&e.characteristic, &e.difficulty).expect("map").expect("complete");
    let replay = bsor::decode(&std::fs::read(&e.replay_file).ok()?).expect("bsor");
    Some((map, replay))
}

fn chunked(level: &Level, n: usize) -> String {
    let mut s = BeatEffects::setup(level, None);
    while !s.step(level, n) {}
    format!("{:?}", s.finish(level))
}

#[test]
#[ignore]
fn chunked_spawn_flashes_equal_one_call() {
    let Ok(bytes) = std::fs::read(CATALOG) else {
        eprintln!("no catalog: skipped");
        return;
    };
    let entries: Vec<CatalogEntry> = serde_json::from_slice(&bytes).expect("catalog.json");
    let mut bad = Vec::new();
    let (mut levels, mut effects) = (0usize, 0usize);
    let mut seen = std::collections::HashSet::new();
    for e in &entries {
        let Some((map, replay)) = load(e) else { continue };
        let mut cases: Vec<(String, Level)> = Vec::new();
        cases.push((format!("{} whole", e.replay_file), Level::new(&map, &replay, &Options::default())));
        // streamed: the frames to 30 s
        let mut head = replay.clone();
        head.frames.truncate(replay.frames.iter().position(|f| f.time >= 30.0).map_or(replay.frames.len(), |i| (i + 1).max(2)));
        cases.push((format!("{} streamed", e.replay_file), Level::streaming(&map, &head, &Options::default())));
        // the map's preview, once per map
        if seen.insert((e.hash.clone(), e.characteristic.clone(), e.difficulty.clone())) {
            let stand_in = bsr_game::preview::replay(&map, &e.characteristic);
            let options = Options { preview: true, ..Options::default() };
            cases.push((format!("{} {} {} preview", e.hash, e.characteristic, e.difficulty), Level::new(&map, &stand_in, &options)));
        }
        for (name, level) in &cases {
            let one = format!("{:?}", BeatEffects::new(level, None));
            for n in [1usize, 7, 64, 1000] {
                if chunked(level, n) != one {
                    bad.push(format!("{name}: chunks of {n} differ"));
                }
            }
            levels += 1;
            effects += level.notes.len();
        }
    }
    eprintln!("{levels} levels ({effects} notes): chunked spawn flashes {}", if bad.is_empty() { "equal to one call" } else { "DIFFER" });
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
