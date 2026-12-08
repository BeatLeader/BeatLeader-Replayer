//! Per-frame CPU of the game logic over a catalog replay

use std::io::Read;
use std::path::Path;
use std::time::Instant;

use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_game::{FrameState, Game, Level, LightFrame, LightOptions, LightShow, Options};

const CATALOG: &str = r"D:\bsq-perf\pcref\webparity\catalog.json";
const MAPS: &str = r"D:\bsq-perf\pcref\webparity\maps";

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let id: u64 = args.get(1).expect("<score id>").parse().expect("score id");
    let fps: f64 = args.get(2).map_or(60.0, |v| v.parse().expect("fps"));
    let top: usize = args.get(3).map_or(8, |v| v.parse().expect("top"));
    let runs: usize = args.get(4).map_or(1, |v| v.parse().expect("runs"));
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
    let t0 = Instant::now();
    let files = MapFiles::from_entries(read_zip(&data).unwrap());
    let unzip_ms = t0.elapsed().as_secs_f64() * 1e3;
    let t0 = Instant::now();
    let map = files
        .load(&s("characteristic"), &s("difficulty"))
        .unwrap()
        .expect("complete map");
    println!(
        "map: unzip {unzip_ms:.0} ms, load (parse) {:.0} ms",
        t0.elapsed().as_secs_f64() * 1e3
    );
    let replay = bsr_format::bsor::decode(&std::fs::read(s("replayFile")).unwrap()).unwrap();

    let t0 = Instant::now();
    let level = Level::new(&map, &replay, &Options::default());
    let level_ms = t0.elapsed().as_secs_f64() * 1e3;
    let gz = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../web/envs/{}.bsenv.gz", s("glb"))),
    )
    .expect("pack");
    let mut bytes = Vec::new();
    flate2::read::GzDecoder::new(&gz[..])
        .read_to_end(&mut bytes)
        .unwrap();
    let pack = bsr_pack::Pack::read(&bytes).unwrap();
    let t0 = Instant::now();
    let options = LightOptions {
        time_scale: level.replay.time_scale,
        ..LightOptions::default()
    };
    let mut show = LightShow::new(&map, &pack, &level.replay.times, &options);
    let show_ms = t0.elapsed().as_secs_f64() * 1e3;
    let t0 = Instant::now();
    let fx = bsr_game::objects::beat_effects::BeatEffects::new(&level, None);
    let fx_ms = t0.elapsed().as_secs_f64() * 1e3;
    drop(fx);
    if let Some(h) = level.heck.as_deref() {
        let tracked = level
            .notes
            .iter()
            .filter(|n| {
                n.overrides
                    .noodle
                    .as_deref()
                    .is_some_and(|o| !o.tracks.is_empty())
            })
            .count();
        println!(
            "heck: {} slots, {} path slots, providers {}; notes {} ({} on tracks)",
            h.slots.len(),
            h.path_slots.len(),
            !h.providers.is_empty(),
            level.notes.len(),
            tracked
        );
    }
    println!("{id} {} {}: Level::new {level_ms:.0} ms, LightShow::new {show_ms:.0} ms, BeatEffects::new {fx_ms:.0} ms", s("glb"), s("category"));

    let heck = level.heck.clone();
    let end = level.replay.times.last().copied().unwrap_or(0.0) as f64;
    let (mut fs, mut lf) = (FrameState::default(), LightFrame::default());
    // (song time, game us, show us, tracks us, notes, walls, arcs)
    let mut rows: Vec<(f64, f64, f64, f64, usize, usize, usize)> = Vec::new();
    let mut game = Game::new(level.clone());
    for run in 0..runs {
        if run > 0 {
            game = Game::new(level.clone());
            show = LightShow::new(&map, &pack, &level.replay.times, &options);
        }
        let mut t = 0.0;
        let mut k = 0;
        while t < end {
            let c = Instant::now();
            game.frame(t, &mut fs);
            let g = c.elapsed().as_secs_f64() * 1e6;
            let c = Instant::now();
            show.frame(t, &mut lf);
            let sh = c.elapsed().as_secs_f64() * 1e6;
            let c = Instant::now();
            if let Some(h) = heck.as_deref() {
                show.frame_tracks(h, game.track_frame(), &mut lf);
            }
            let tr = c.elapsed().as_secs_f64() * 1e6;
            let row = (
                t,
                g,
                sh,
                tr,
                fs.notes.len(),
                fs.obstacles.len(),
                fs.arcs.len(),
            );
            if run == 0 {
                rows.push(row);
            } else if g + sh + tr < rows[k].1 + rows[k].2 + rows[k].3 {
                rows[k] = row;
            }
            k += 1;
            t += 1.0 / fps;
        }
    }
    let pct = |f: fn(&(f64, f64, f64, f64, usize, usize, usize)) -> f64| {
        let mut v: Vec<f64> = rows.iter().map(f).collect();
        v.sort_by(f64::total_cmp);
        let q = |p: f64| v[((p * v.len() as f64) as usize).min(v.len() - 1)];
        format!(
            "p50 {:.0} p95 {:.0} p99 {:.0} max {:.0} us",
            q(0.5),
            q(0.95),
            q(0.99),
            q(1.0)
        )
    };
    println!(
        "{} frames at {fps} Hz, fastest of {runs} run(s)",
        rows.len()
    );
    println!("  game   {}", pct(|r| r.1));
    println!("  show   {}", pct(|r| r.2));
    println!("  tracks {}", pct(|r| r.3));
    println!("  total  {}", pct(|r| r.1 + r.2 + r.3));
    let mut worst = rows.clone();
    worst.sort_by(|a, b| (b.1 + b.2 + b.3).total_cmp(&(a.1 + a.2 + a.3)));
    println!("slowest frames (song time: game / show / tracks us, live notes / walls / arcs; then warm game, cold game, heck evaluate us):");
    for r in worst.iter().take(top) {
        let c = Instant::now();
        game.frame(r.0, &mut fs);
        let warm = c.elapsed().as_secs_f64() * 1e6;
        let mut fresh = Game::new(game.level().clone());
        let c = Instant::now();
        fresh.frame(r.0, &mut fs);
        let cold = c.elapsed().as_secs_f64() * 1e6;
        let he = heck.as_deref().map_or(0.0, |h| {
            let mut tf = bsr_game::heck::TrackFrame::default();
            let c = Instant::now();
            h.evaluate(
                r.0 as f32,
                &game.level().replay,
                &game.level().provider_inputs,
                &mut tf,
            );
            c.elapsed().as_secs_f64() * 1e6
        });
        println!("  {:.3}: {:.0} / {:.0} / {:.0}, {} / {} / {}; warm {warm:.0}, cold {cold:.0}, heck {he:.0}", r.0, r.1, r.2, r.3, r.4, r.5, r.6);
    }
}
