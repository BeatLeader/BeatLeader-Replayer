//! Every Chroma and Noodle catalog replay over a 30 Hz grid: no panic or non-finite value

use std::path::{Path, PathBuf};
use std::time::Instant;

use bsr_format::bsor::{self, Replay};
use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_format::LoadedMap;
use bsr_game::{FrameState, Game, Level, Options};
use serde::Deserialize;

const CATALOG: &str = r"D:\bsq-perf\pcref\webparity\catalog.json";
const MAPS: &str = r"D:\bsq-perf\pcref\webparity\maps";

#[derive(Deserialize, Clone)]
#[allow(dead_code)]
struct CatalogEntry {
    env: String,
    glb: String,
    category: String,
    hash: String,
    difficulty: String,
    characteristic: String,
    #[serde(rename = "replayFile")]
    replay_file: String,
    #[serde(rename = "beatleaderScoreId")]
    score_id: u64,
}

fn catalog() -> Option<Vec<CatalogEntry>> {
    let bytes = std::fs::read(CATALOG).ok()?;
    Some(serde_json::from_slice(&bytes).expect("catalog.json"))
}

fn map_zip(e: &CatalogEntry) -> PathBuf {
    Path::new(MAPS).join(format!("{}.zip", e.hash))
}

fn load(e: &CatalogEntry) -> (LoadedMap, Replay) {
    let data = std::fs::read(map_zip(e)).expect("map zip");
    let files = MapFiles::from_entries(read_zip(&data).expect("zip"));
    let map = files
        .load(&e.characteristic, &e.difficulty)
        .expect("map")
        .expect("complete");
    let replay = bsor::decode(&std::fs::read(&e.replay_file).expect("replay")).expect("bsor");
    (map, replay)
}

fn finite(f: &FrameState) -> Result<(), String> {
    let v = |x: glam::Vec3| x.is_finite();
    let q = |x: glam::Quat| x.is_finite() && (x.length() - 1.0).abs() < 1e-2;
    let m = |x: &glam::Mat4| x.is_finite();
    for n in &f.notes {
        if !(v(n.position)
            && q(n.rotation)
            && q(n.root_rotation)
            && m(&n.world)
            && n.jump_progress.is_finite()
            && n.arrow_alpha.is_finite()
            && n.dissolve.is_finite())
        {
            return Err(format!("note {} {:?}", n.note, n));
        }
        if n.chroma_color.is_some_and(|c| !c.is_finite()) {
            return Err(format!("note color {} {:?}", n.note, n.chroma_color));
        }
    }
    for o in &f.obstacles {
        if !(v(o.position)
            && q(o.rotation)
            && m(&o.world)
            && o.length.is_finite()
            && o.width.is_finite()
            && o.height.is_finite()
            && o.dissolve.is_finite())
        {
            return Err(format!("wall {} {:?}", o.obstacle, o));
        }
    }
    for a in &f.arcs {
        if !(v(a.position)
            && q(a.rotation)
            && m(&a.world)
            && a.time_since_head_jump.is_finite()
            && a.intensity.is_finite())
        {
            return Err(format!("arc {} {:?}", a.arc, a));
        }
    }
    if f.player.is_some_and(|p| !p.is_finite()) {
        return Err("player rig".into());
    }
    Ok(())
}

struct Row {
    name: String,
    setup_ms: f64,
    mean_us: f64,
    p99_us: f64,
    max_us: f64,
    worst_at: f64,
    live: usize,
    tracks: usize,
    events: u32,
    malformed: u32,
    filtered: usize,
}

fn run(e: &CatalogEntry, failures: &mut Vec<String>, step: f64) -> Option<Row> {
    let (map, replay) = load(e);
    let t0 = Instant::now();
    let level = Level::new(&map, &replay, &Options::default());
    let setup_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let end = level
        .notes
        .iter()
        .map(|n| n.time)
        .chain(level.obstacles.iter().map(|o| o.time + o.duration.max(0.0)))
        .fold(0.0f32, f32::max) as f64
        + 2.0;
    let (tracks, events, malformed) = level.heck.as_ref().map_or((0, 0, 0), |h| {
        (h.tracks.len(), h.event_count, h.malformed_events)
    });
    let filtered = level.noodle_filtered;
    if let Some(h) = level.heck.as_ref() {
        if std::env::var("HECK_ONLY").is_ok() {
            let keys: Vec<&str> = h.providers.keys.iter().map(|k| k.text.as_str()).collect();
            let fn_ = level
                .notes
                .iter()
                .filter(|n| !n.spawn_time.is_finite())
                .count();
            let fw: Vec<(f32, f32, f32, f32, Option<(f32, f32)>)> = level
                .obstacles
                .iter()
                .filter(|o| o.end_bound == f32::NEG_INFINITY)
                .map(|o| {
                    (
                        o.time,
                        o.duration,
                        o.spawn_time,
                        level.replay.delivery_time(o.spawn_time),
                        o.overrides
                            .noodle
                            .as_ref()
                            .and_then(|n| n.movement)
                            .map(|m| (m.njs, m.half_jump_duration)),
                    )
                })
                .take(3)
                .collect();
            let fa = level
                .arcs
                .iter()
                .filter(|a| a.end_bound == f32::NEG_INFINITY)
                .count();
            println!(
                "  filtered: {fn_} notes, {} walls (first {fw:?}), {fa} arcs",
                level
                    .obstacles
                    .iter()
                    .filter(|o| o.end_bound == f32::NEG_INFINITY)
                    .count()
            );
            println!(
                "  {} {}: {} slots, {} path slots, {} defs ({} dynamic), providers {keys:?}",
                e.score_id,
                e.glb,
                h.slots.len(),
                h.path_slots.len(),
                h.defs.len(),
                h.defs.iter().filter(|d| d.dynamic).count()
            );
        }
    }
    if let Some(ex) = level
        .heck
        .as_ref()
        .and_then(|h| h.malformed_example.as_ref())
    {
        println!("  {} {}: first malformed event: {ex}", e.score_id, e.glb);
    }
    let mut game = Game::new(level.clone());
    let mut f = FrameState::default();
    let mut times = Vec::new();
    let (mut live, mut worst, mut worst_at) = (0usize, 0.0f64, 0.0f64);
    let mut s = 0.0f64;
    while s < end {
        let t = Instant::now();
        game.frame(s, &mut f);
        let us = t.elapsed().as_secs_f64() * 1e6;
        times.push(us);
        if us > worst {
            worst = us;
            worst_at = s;
        }
        live = live.max(f.notes.len() + f.obstacles.len() + f.arcs.len());
        if let Err(err) = finite(&f) {
            failures.push(format!(
                "{} {} {}: non-finite at {s:.3}: {err}",
                e.score_id, e.category, e.env
            ));
            return None;
        }
        s += step;
    }
    // seek equivalence: continuous play into t, a fresh game at t, a seek back from t + 7 s
    for k in 1..=4 {
        let t = end * k as f64 / 5.0;
        let mut a = Game::new(level.clone());
        let mut fa = FrameState::default();
        let mut u = (t - 1.5).max(0.0);
        while u < t {
            a.frame(u, &mut fa);
            u += 1.0 / 90.0;
        }
        a.frame(t, &mut fa);
        let mut b = Game::new(level.clone());
        let mut fb = FrameState::default();
        b.frame(t, &mut fb);
        let mut c = Game::new(level.clone());
        let mut fc = FrameState::default();
        c.frame(t + 7.0, &mut fc);
        c.frame(t, &mut fc);
        let close = |x: &FrameState, y: &FrameState| -> Option<String> {
            if x.notes.len() != y.notes.len()
                || x.obstacles.len() != y.obstacles.len()
                || x.arcs.len() != y.arcs.len()
            {
                return Some(format!(
                    "counts {} / {} notes, {} / {} walls, {} / {} arcs",
                    x.notes.len(),
                    y.notes.len(),
                    x.obstacles.len(),
                    y.obstacles.len(),
                    x.arcs.len(),
                    y.arcs.len()
                ));
            }
            for (p, q) in x.notes.iter().zip(&y.notes) {
                if p.note != q.note
                    || p.position.distance(q.position) > 1e-4
                    || p.rotation.dot(q.rotation).abs() < 0.999_99
                    || (p.dissolve - q.dissolve).abs() > 1e-5
                {
                    return Some(format!(
                        "note {} {:?} vs {:?}",
                        p.note, p.position, q.position
                    ));
                }
            }
            for (p, q) in x.obstacles.iter().zip(&y.obstacles) {
                if p.obstacle != q.obstacle
                    || p.position.distance(q.position) > 1e-4
                    || (p.dissolve - q.dissolve).abs() > 1e-5
                {
                    return Some(format!(
                        "wall {} {:?} vs {:?}",
                        p.obstacle, p.position, q.position
                    ));
                }
            }
            for (p, q) in x.arcs.iter().zip(&y.arcs) {
                if p.arc != q.arc || p.position.distance(q.position) > 1e-4 {
                    return Some(format!(
                        "arc {} {:?} vs {:?}",
                        p.arc, p.position, q.position
                    ));
                }
            }
            None
        };
        if let Some(d) = close(&fa, &fb).or_else(|| close(&fc, &fb)) {
            failures.push(format!(
                "{} {} {}: seek mismatch at {t:.3}: {d}",
                e.score_id, e.category, e.env
            ));
        }
    }
    let mut sorted = times.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let mean = times.iter().sum::<f64>() / times.len().max(1) as f64;
    Some(Row {
        name: format!("{} {} {}", e.score_id, e.category, e.glb),
        setup_ms,
        mean_us: mean,
        p99_us: sorted[(sorted.len() * 99) / 100],
        max_us: worst,
        worst_at,
        live,
        tracks,
        events,
        malformed,
        filtered,
    })
}

fn report(rows: &mut [Row]) {
    rows.sort_by(|a, b| b.mean_us.total_cmp(&a.mean_us));
    println!("objects frame cost (us) mean / p99 / max (at s), setup ms, max live, tracks, events, malformed, NE-filtered:");
    for r in rows.iter() {
        println!(
            "  {:7.1} {:7.1} {:8.0} ({:6.1}) setup {:7.1}  live {:5}  tracks {:5} events {:6} malformed {:3} filtered {:3}  {}",
            r.mean_us, r.p99_us, r.max_us, r.worst_at, r.setup_ms, r.live, r.tracks, r.events, r.malformed, r.filtered, r.name
        );
    }
}

#[test]
#[ignore]
fn heck_catalog_objects() {
    let Some(cat) = catalog() else { return };
    let mut failures = Vec::new();
    let mut rows = Vec::new();
    let only = std::env::var("HECK_ONLY").ok();
    for e in cat.iter().filter(|e| {
        e.category != "vanilla"
            && only
                .as_ref()
                .is_none_or(|o| o.split(',').any(|x| x == e.score_id.to_string()))
    }) {
        if let Some(r) = run(e, &mut failures, 1.0 / 30.0) {
            rows.push(r);
        }
    }
    report(&mut rows);
    println!(
        "{} Chroma / Noodle replays evaluated; {} failures",
        rows.len(),
        failures.len()
    );
    for f in failures.iter().take(80) {
        println!("  FAIL {f}");
    }
    assert!(failures.is_empty(), "{} failures", failures.len());
}

/// A quick slice of the above: two Noodle maps.
#[test]
fn heck_catalog_smoke() {
    let Some(cat) = catalog() else { return };
    let mut failures = Vec::new();
    let mut rows = Vec::new();
    for e in cat
        .iter()
        .filter(|e| e.category == "noodle" && (e.glb == "thefirst" || e.glb == "weave"))
    {
        if let Some(r) = run(e, &mut failures, 1.0 / 60.0) {
            rows.push(r);
        }
    }
    report(&mut rows);
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The Heck track table alone (Heck::evaluate) at 60 Hz on the heaviest maps
#[test]
#[ignore]
fn heck_track_eval_cost() {
    let Some(cat) = catalog() else { return };
    let only = std::env::var("HECK_ONLY").unwrap_or_else(|_| "35118712,35118288,34847634".into());
    for e in cat
        .iter()
        .filter(|e| only.split(',').any(|x| x == e.score_id.to_string()))
    {
        let (map, replay) = load(e);
        let level = Level::new(&map, &replay, &Options::default());
        let Some(h) = level.heck.as_ref() else {
            continue;
        };
        let end = level.notes.iter().map(|n| n.time).fold(0.0f32, f32::max) as f64 + 2.0;
        let mut f = bsr_game::heck::TrackFrame::default();
        let (mut total, mut worst, mut n, mut worst_at, mut worst_sampled, mut sampled_sum) =
            (0.0f64, 0.0f64, 0usize, 0.0f64, 0u32, 0u64);
        let mut s = 0.0f64;
        while s < end {
            let t = Instant::now();
            h.evaluate(s as f32, &level.replay, &level.provider_inputs, &mut f);
            let us = t.elapsed().as_secs_f64() * 1e6;
            total += us;
            sampled_sum += f.sampled as u64;
            if us > worst {
                worst = us;
                worst_at = s;
                worst_sampled = f.sampled;
            }
            n += 1;
            s += 1.0 / 60.0;
        }
        let mut again = Vec::new();
        for _ in 0..5 {
            let mut g = bsr_game::heck::TrackFrame::default();
            let mut u = (worst_at - 0.5).max(0.0);
            while u < worst_at - 1e-9 {
                h.evaluate(u as f32, &level.replay, &level.provider_inputs, &mut g);
                u += 1.0 / 60.0;
            }
            let t = Instant::now();
            h.evaluate(
                worst_at as f32,
                &level.replay,
                &level.provider_inputs,
                &mut g,
            );
            again.push(t.elapsed().as_secs_f64() * 1e6);
        }
        println!("  worst frame re-timed: {again:.0?}");
        println!(
            "{} {}: Heck::evaluate mean {:.1} us (sampled {:.0} slots), max {:.0} us at {worst_at:.2} s ({worst_sampled} sampled) over {n} frames ({} slots)",
            e.score_id,
            e.glb,
            total / n as f64,
            sampled_sum as f64 / n as f64,
            worst,
            h.slots.len()
        );
    }
}

/// A track whose AnimateTrack point holds a null (Heck reads it as 0)
#[test]
#[ignore]
fn juan5_null_point() {
    let Ok(spec) = std::env::var("JUAN5") else {
        return;
    };
    let p: Vec<&str> = spec.split(';').collect();
    let files = MapFiles::from_entries(read_zip(&std::fs::read(p[0]).unwrap()).unwrap());
    let replay = bsor::decode(&std::fs::read(p[1]).unwrap()).unwrap();
    let map = files
        .load(&replay.info.mode, &replay.info.difficulty)
        .unwrap()
        .unwrap();
    let level = Level::new(&map, &replay, &Options::default());
    let h = level.heck.as_ref().expect("heck");
    println!(
        "track juan5: id {:?}; malformed events {}",
        h.track_ids.get("juan5"),
        h.malformed_events
    );
    let mut game = Game::new(level.clone());
    let mut f = FrameState::default();
    for t in [66.5, 67.1, 70.0] {
        game.frame(t, &mut f);
        for n in f.notes.iter().filter(|n| n.note == 345) {
            let w = n.world;
            println!(
                "t {t}: note 345 visible {} pos ({:.3}, {:.3}, {:.3}) columns ({:.3}, {:.3}, {:.3}) dissolve {:.3}",
                n.visible,
                w.w_axis.x,
                w.w_axis.y,
                w.w_axis.z,
                w.x_axis.truncate().length(),
                w.y_axis.truncate().length(),
                w.z_axis.truncate().length(),
                n.dissolve
            );
        }
    }
}
