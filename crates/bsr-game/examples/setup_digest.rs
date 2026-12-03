//! Digests of the level setup over the pcref catalog, for bit-identity checks of setup changes: per replay the
//! `Level` (its Debug text without Heck) and Heck's parse (its public tables, hash maps sorted) of
//!   new     Level::new, default options
//!   jd      a fixed jump distance (17 m)
//!   map     the map's own jump
//!   stream  Level::streaming over the first 20 s of frames
//!   sjd     Level::streaming over the first 60 s of frames, 17 m
//! Run it before and after a change and diff the outputs. `--rebuild` makes jd, map and sjd through
//! [`Level::with_jump`] from the new / stream levels (and checks a round trip back to the replay's jump): the same
//! digests as the full setups. `--sliced` runs every setup through [`bsr_game::LevelSetup`] in small steps.
//!
//! `cargo run --release -p bsr-game --example setup_digest -- [--rebuild | --sliced] [category filter] > digests.txt`

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::hash::Hasher;
use std::path::Path;

use bsr_format::bsor::Replay;
use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_format::LoadedMap;
use bsr_game::heck::Heck;
use bsr_game::{JumpSetting, Level, Options};

const CATALOG: &str = r"D:\bsq-perf\pcref\webparity\catalog.json";
const MAPS: &str = r"D:\bsq-perf\pcref\webparity\maps";

/// A fmt::Write that hashes what is written.
struct HashWriter(std::hash::DefaultHasher);

impl std::fmt::Write for HashWriter {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.0.write(s.as_bytes());
        Ok(())
    }
}

fn digest(f: impl FnOnce(&mut HashWriter)) -> u64 {
    let mut w = HashWriter(std::hash::DefaultHasher::new());
    f(&mut w);
    w.0.finish()
}

fn heck_digest(h: &Heck) -> u64 {
    digest(|w| {
        let ids: BTreeMap<&String, &u32> = h.track_ids.iter().collect();
        let parents: BTreeMap<&u32, _> = h.parents.iter().collect();
        write!(
            w,
            "{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}",
            h.v2, h.defs, h.providers, h.tracks, ids, h.slots, h.path_slots, h.event_times, parents, h.player, h.fog, h.malformed_events, h.malformed_example, h.event_count
        )
        .unwrap();
    })
}

fn level_digest(level: &Level) -> (u64, u64) {
    let mut plain = level.clone();
    let heck = plain.heck.take();
    // the layout a level keeps for `with_jump` (its inputs, not a result)
    let text = format!("{plain:?}").replace(", layout: Layout { mirror: false, .. }", "").replace(", layout: Layout { mirror: true, .. }", "");
    let l = digest(|w| w.write_str(&text).unwrap());
    let h = heck.map_or(0, |h| heck_digest(&h));
    (l, h)
}

fn head(replay: &Replay, seconds: f32) -> Replay {
    let mut r = replay.clone();
    r.frames.retain(|f| f.time < seconds);
    r
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rebuild = args.iter().any(|a| a == "--rebuild");
    let sliced = args.iter().any(|a| a == "--sliced");
    let filter = args.iter().find(|a| !a.starts_with("--")).cloned();
    let catalog: serde_json::Value = serde_json::from_slice(&std::fs::read(CATALOG).expect("catalog")).unwrap();
    for e in catalog.as_array().unwrap() {
        let s = |k: &str| e[k].as_str().unwrap().to_string();
        if filter.as_ref().is_some_and(|f| !s("category").contains(f.as_str())) {
            continue;
        }
        let id = e["beatleaderScoreId"].as_u64().unwrap();
        let data = std::fs::read(Path::new(MAPS).join(format!("{}.zip", s("hash")))).expect("map zip");
        let map: LoadedMap = MapFiles::from_entries(read_zip(&data).unwrap()).load(&s("characteristic"), &s("difficulty")).unwrap().expect("complete map");
        let replay = bsr_format::bsor::decode(&std::fs::read(s("replayFile")).unwrap()).unwrap();
        let jd = Options { jump: JumpSetting::Distance(17.0), ..Options::default() };
        let own = Options { jump: JumpSetting::Map, ..Options::default() };
        let rows: Vec<(&str, Level)> = if sliced {
            // the web player's steps (LevelSetup in 64 KB slices): the same levels as one call
            let run = |mut s: bsr_game::LevelSetup, r: &Replay| loop {
                if let Some(l) = s.step(&map, r, 64 << 10) {
                    break l;
                }
            };
            let (h20, h60) = (head(&replay, 20.0), head(&replay, 60.0));
            vec![
                ("new", run(bsr_game::LevelSetup::new(&map, &replay, &Options::default()), &replay)),
                ("jd", run(bsr_game::LevelSetup::new(&map, &replay, &jd), &replay)),
                ("map", run(bsr_game::LevelSetup::new(&map, &replay, &own), &replay)),
                ("stream", run(bsr_game::LevelSetup::streaming(&map, &h20, &Options::default()), &h20)),
                ("sjd", run(bsr_game::LevelSetup::streaming(&map, &h60, &jd), &h60)),
            ]
        } else if rebuild {
            // the jump settings through `with_jump` (the JD slider's path): they must equal the setups below
            let new = Level::new(&map, &replay, &Options::default());
            let stream = Level::streaming(&map, &head(&replay, 20.0), &Options::default());
            let jd = new.with_jump(&map, &replay, JumpSetting::Distance(17.0));
            let back = jd.with_jump(&map, &replay, JumpSetting::Replay);
            if level_digest(&back) != level_digest(&new) {
                println!("{id} back-to-the-replay's-jump differs");
            }
            vec![
                ("map", new.with_jump(&map, &replay, JumpSetting::Map)),
                ("sjd", stream.with_jump(&map, &head(&replay, 60.0), JumpSetting::Distance(17.0))),
                ("new", new),
                ("jd", jd),
                ("stream", stream),
            ]
        } else {
            vec![
                ("new", Level::new(&map, &replay, &Options::default())),
                ("jd", Level::new(&map, &replay, &jd)),
                ("map", Level::new(&map, &replay, &own)),
                ("stream", Level::streaming(&map, &head(&replay, 20.0), &Options::default())),
                ("sjd", Level::streaming(&map, &head(&replay, 60.0), &jd)),
            ]
        };
        let mut lines: Vec<String> = rows
            .iter()
            .map(|(kind, level)| {
                let (l, h) = level_digest(level);
                format!("{id} {} {} {kind} {l:016x} {h:016x}", s("glb"), s("category"))
            })
            .collect();
        let order = ["new", "jd", "map", "stream", "sjd"];
        lines.sort_by_key(|l| order.iter().position(|k| l.split(' ').nth(3) == Some(k)));
        for l in lines {
            println!("{l}");
        }
    }
}
