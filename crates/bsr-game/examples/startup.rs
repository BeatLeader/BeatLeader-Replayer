//! What the web player's `Player::start` and `attach_lights` cost natively, step by step

use std::io::Read;
use std::path::Path;
use std::time::Instant;

use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_format::BpmTimeline;
use bsr_game::{Level, LightOptions, LightShow, Options};

const CATALOG: &str = r"D:\bsq-perf\pcref\webparity\catalog.json";
const MAPS: &str = r"D:\bsq-perf\pcref\webparity\maps";

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let id: u64 = args.get(1).expect("<score id>").parse().expect("score id");
    let runs: usize = args.get(2).map_or(3, |v| v.parse().expect("runs"));
    let catalog: serde_json::Value =
        serde_json::from_slice(&std::fs::read(CATALOG).expect("catalog")).unwrap();
    let e = catalog
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["beatleaderScoreId"].as_u64() == Some(id))
        .expect("score id in the catalog");
    let s = |k: &str| e[k].as_str().unwrap().to_string();
    let data = std::fs::read(Path::new(MAPS).join(format!("{}.zip", s("hash")))).expect("map zip");
    let bsor = std::fs::read(s("replayFile")).unwrap();
    let gz = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../web/envs/{}.bsenv.gz", s("glb"))),
    )
    .expect("pack");
    let mut pack_bytes = Vec::new();
    flate2::read::GzDecoder::new(&gz[..])
        .read_to_end(&mut pack_bytes)
        .unwrap();

    let mut steps: Vec<(&str, f64)> = Vec::new();
    let mut slices = (0usize, (0.0f64, ""));
    for _ in 0..runs {
        let mut k = 0;
        let mut time = |name: &'static str, t0: Instant| {
            let ms = t0.elapsed().as_secs_f64() * 1e3;
            match steps.get_mut(k) {
                Some(s) => s.1 = s.1.min(ms),
                None => steps.push((name, ms)),
            }
            k += 1;
        };
        let t0 = Instant::now();
        let files = MapFiles::from_entries(read_zip(&data).unwrap());
        time("map unzip", t0);
        let t0 = Instant::now();
        let map = files
            .load(&s("characteristic"), &s("difficulty"))
            .unwrap()
            .expect("complete map");
        time("map parse", t0);
        let t0 = Instant::now();
        let replay = bsr_format::bsor::decode(&bsor).unwrap();
        time("bsor decode", t0);
        let t0 = Instant::now();
        let parsed: Vec<serde_json::Value> = map
            .beatmap
            .custom_events
            .iter()
            .filter_map(|e| e.data.as_deref())
            .map(|r| serde_json::from_str(r.get()).unwrap())
            .collect();
        time("  (custom events -> Value)", t0);
        drop(parsed);
        let t0 = Instant::now();
        for r in map
            .beatmap
            .custom_events
            .iter()
            .filter_map(|e| e.data.as_deref())
        {
            let _: serde::de::IgnoredAny = serde_json::from_str(r.get()).unwrap();
        }
        time("  (custom events scan)", t0);
        let t0 = Instant::now();
        let mut n = 0;
        for r in map
            .beatmap
            .custom_events
            .iter()
            .filter_map(|e| e.data.as_deref())
        {
            let m: std::collections::HashMap<&str, &serde_json::value::RawValue> =
                serde_json::from_str(r.get()).unwrap();
            n += m.len();
        }
        time("  (custom events shallow)", t0);
        let t0 = Instant::now();
        let mut pts = 0;
        for r in map
            .beatmap
            .custom_events
            .iter()
            .filter_map(|e| e.data.as_deref())
        {
            let m: std::collections::HashMap<&str, &serde_json::value::RawValue> =
                serde_json::from_str(r.get()).unwrap();
            for v in m.values() {
                if let Ok(list) = serde_json::from_str::<Vec<Vec<NumOrStr>>>(v.get()) {
                    pts += list.len();
                }
            }
        }
        time("  (shallow + typed points)", t0);
        assert!(n > 0 || pts == 0);
        let t0 = Instant::now();
        let heck = bsr_game::heck::Heck::new(
            &map.beatmap,
            &BpmTimeline::new(&map.beatmap, map.info.beats_per_minute),
        );
        time("  (Heck::new alone)", t0);
        drop(heck);
        let t0 = Instant::now();
        let level = Level::new(&map, &replay, &Options::default());
        time("Level::new", t0);
        let t0 = Instant::now();
        let rebuilt = level.with_jump(&map, &replay, bsr_game::JumpSetting::Distance(20.0));
        time("  (Level::with_jump)", t0);
        drop(rebuilt);
        let t0 = Instant::now();
        let _scoring = bsr_game::scoring::Scoring::new(&level, &replay);
        time("Scoring::new", t0);
        let t0 = Instant::now();
        let _fx = bsr_game::objects::beat_effects::BeatEffects::new(&level, None);
        time("BeatEffects::new", t0);
        let t0 = Instant::now();
        let _trails = bsr_game::objects::saber_trail::SaberTrails::new(&level);
        time("SaberTrails::new", t0);
        let t0 = Instant::now();
        let _lines = bsr_game::objects::beat_lines::BeatLines::new(&level, None);
        time("BeatLines::new", t0);
        let t0 = Instant::now();
        let _tiles = bsr_game::objects::floor_tiles::FloorTiles::new(&level, None);
        time("FloorTiles::new", t0);
        let t0 = Instant::now();
        let _debris =
            bsr_game::objects::debris::NoteDebrisSpawner::new(&level, &replay.notes, None);
        time("NoteDebrisSpawner::new", t0);
        let t0 = Instant::now();
        let pack = bsr_pack::Pack::read(&pack_bytes).unwrap();
        time("Pack::read", t0);
        let t0 = Instant::now();
        let options = LightOptions {
            time_scale: level.replay.time_scale,
            ..Default::default()
        };
        let mut show = LightShow::new(&map, &pack, &level.replay.times, &options);
        time("LightShow::new", t0);
        let t0 = Instant::now();
        show.set_level(&level);
        time("LightShow::set_level", t0);
        let t0 = Instant::now();
        let tables = bsr_game::lights::EnvTables::of(&pack);
        let mut setup = bsr_game::LightShowSetup::new(&map, &level.replay.times, &options);
        let (mut n, mut longest) = (0usize, (0.0f64, ""));
        loop {
            let s0 = Instant::now();
            let stage = setup.stage();
            let done = setup.step(&map, &tables, &mut || {
                s0.elapsed().as_secs_f64() * 1e3 < 2.0
            });
            n += 1;
            let ms = s0.elapsed().as_secs_f64() * 1e3;
            if ms > longest.0 {
                longest = (ms, stage);
            }
            if done {
                break;
            }
        }
        drop(setup.finish());
        time("  (LightShowSetup 2 ms)", t0);
        slices = (n, longest);
    }
    println!(
        "LightShowSetup in 2 ms slices: {} steps, the longest {:.1} ms ({}; last run)",
        slices.0, slices.1 .0, slices.1 .1
    );
    let raw: usize = catalog_map_events(&data, &s("characteristic"), &s("difficulty"));
    println!(
        "{id} {} {} (fastest of {runs}; {raw} custom event bytes):",
        s("glb"),
        s("category")
    );
    let total: f64 = steps
        .iter()
        .filter(|s| !s.0.starts_with(' '))
        .map(|s| s.1)
        .sum();
    for (name, ms) in &steps {
        println!("  {name:<24} {ms:8.1} ms");
    }
    println!("  {:<24} {total:8.1} ms", "total");
}

#[allow(dead_code)]
enum NumOrStr {
    Num(f32),
    Str(String),
}

impl<'de> serde::Deserialize<'de> for NumOrStr {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl serde::de::Visitor<'_> for V {
            type Value = NumOrStr;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a number or a string")
            }
            fn visit_f64<E>(self, v: f64) -> Result<NumOrStr, E> {
                Ok(NumOrStr::Num(v as f32))
            }
            fn visit_u64<E>(self, v: u64) -> Result<NumOrStr, E> {
                Ok(NumOrStr::Num(v as f32))
            }
            fn visit_i64<E>(self, v: i64) -> Result<NumOrStr, E> {
                Ok(NumOrStr::Num(v as f32))
            }
            fn visit_str<E>(self, v: &str) -> Result<NumOrStr, E> {
                Ok(NumOrStr::Str(v.to_owned()))
            }
        }
        d.deserialize_any(V)
    }
}

fn catalog_map_events(data: &[u8], characteristic: &str, difficulty: &str) -> usize {
    let map = MapFiles::from_entries(read_zip(data).unwrap())
        .load(characteristic, difficulty)
        .unwrap()
        .unwrap();
    println!("{} custom events", map.beatmap.custom_events.len());
    map.beatmap
        .custom_events
        .iter()
        .filter_map(|e| e.data.as_deref())
        .map(|r| r.get().len())
        .sum()
}
