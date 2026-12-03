//! The vanilla replays of the pcref web-parity catalog (D:\bsq-perf\pcref\webparity\catalog.json):
//! `cargo test -p bsr-game --release -- --ignored --nocapture`. Without the catalog on disk every test here passes
//! vacuously.

use std::path::{Path, PathBuf};
use std::time::Instant;

use bsr_format::bsor::{self, Replay};
use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_format::LoadedMap;
use bsr_game::{FrameState, Game, GameplayType, Level, NotePhase, NoteResult, Options};
use serde::Deserialize;

const CATALOG: &str = r"D:\bsq-perf\pcref\webparity\catalog.json";
const MAPS: &str = r"D:\bsq-perf\pcref\webparity\maps";

#[derive(Deserialize, Clone)]
#[allow(dead_code)]
struct CatalogEntry {
    env: String,
    category: String,
    hash: String,
    difficulty: String,
    characteristic: String,
    #[serde(rename = "replayFile")]
    replay_file: String,
    #[serde(rename = "mapFormat")]
    map_format: String,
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
    let map = files.load(&e.characteristic, &e.difficulty).expect("map").expect("complete");
    let replay = bsor::decode(&std::fs::read(&e.replay_file).expect("replay")).expect("bsor");
    (map, replay)
}

fn finite(f: &FrameState) -> Result<(), String> {
    let v = |x: glam::Vec3| x.is_finite();
    let q = |x: glam::Quat| x.is_finite() && (x.length() - 1.0).abs() < 1e-3;
    if !(v(f.head.position) && q(f.head.rotation) && v(f.left_saber.position) && q(f.left_saber.rotation) && v(f.right_saber.position) && q(f.right_saber.rotation)) {
        return Err("pose".into());
    }
    for n in &f.notes {
        if !(v(n.position) && q(n.rotation) && q(n.root_rotation) && n.jump_progress.is_finite() && n.arrow_alpha.is_finite()) {
            return Err(format!("note {} {:?}", n.note, n));
        }
    }
    for o in &f.obstacles {
        if !(v(o.position) && q(o.rotation) && o.length.is_finite() && o.width.is_finite() && o.height.is_finite()) {
            return Err(format!("wall {} {:?}", o.obstacle, o));
        }
    }
    for a in &f.arcs {
        if !(v(a.position) && q(a.rotation) && a.time_since_head_jump.is_finite() && v(a.head_jump) && v(a.tail_jump) && a.intensity.is_finite() && v(a.attraction_point)) {
            return Err(format!("arc {} {:?}", a.arc, a));
        }
    }
    Ok(())
}

struct Report {
    notes_at_plane: usize,
    plane_max_dz: f32,
    plane_max_dy: f32,
    cut_checked: usize,
    frames: usize,
    frame_us_mean: f64,
    frame_us_max: f64,
    max_live: (usize, usize, usize),
    seek_checks: usize,
}

/// Evaluates one replay: a frame grid (finite values), the plane crossing of every note, the cut despawns and seek
/// equivalence.
fn check_replay(e: &CatalogEntry, failures: &mut Vec<String>) -> Option<Report> {
    let (map, replay) = load(e);
    let t0 = Instant::now();
    let level = Level::new(&map, &replay, &Options::default());
    let setup_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let end = level.notes.iter().map(|n| n.time).chain(level.obstacles.iter().map(|o| o.time + o.duration.max(0.0))).fold(0.0f32, f32::max) + 3.0;
    let mut game = Game::new(level.clone());
    let mut f = FrameState::default();

    // frame grid at 60 Hz: finite values, timing
    let (mut frames, mut total_us, mut max_us) = (0usize, 0.0f64, 0.0f64);
    let mut max_live = (0, 0, 0);
    let mut s = 0.0f64;
    while s < end as f64 {
        let t = Instant::now();
        game.frame(s, &mut f);
        let us = t.elapsed().as_secs_f64() * 1e6;
        total_us += us;
        max_us = max_us.max(us);
        frames += 1;
        max_live = (max_live.0.max(f.notes.len()), max_live.1.max(f.obstacles.len()), max_live.2.max(f.arcs.len()));
        if let Err(err) = finite(&f) {
            failures.push(format!("{} {}: non-finite at {s:.3}: {err}", e.score_id, e.env));
            return None;
        }
        s += 1.0 / 60.0;
    }

    // every note reaches the player plane at its time: lane z = head z + 0.65 + 0.25, y = the jump apex, num2 = 0.5
    let mut checker = Game::new(level.clone());
    let (mut at_plane, mut max_dz, mut max_dy) = (0usize, 0.0f32, 0.0f32);
    let mut order: Vec<usize> = (0..level.notes.len()).collect();
    order.sort_by(|&a, &b| level.notes[a].time.total_cmp(&level.notes[b].time));
    for &i in &order {
        let n = &level.notes[i];
        if n.time < 0.5 {
            continue;
        }
        checker.frame(n.time as f64, &mut f);
        let Some(st) = f.notes.iter().find(|x| x.note == i as u32) else {
            // cut before its time, or never spawned
            if n.cut_at > n.time {
                failures.push(format!("{} {}: note {i} at {} missing at its time (cut at {})", e.score_id, e.env, n.time, n.cut_at));
            }
            continue;
        };
        if st.phase != NotePhase::Jump || (st.jump_progress - 0.5).abs() > 1e-3 {
            failures.push(format!("{} {}: note {i} at {}: phase {:?} progress {}", e.score_id, e.env, n.time, st.phase, st.jump_progress));
            continue;
        }
        let lane = st.root_rotation.inverse() * st.position;
        let hz = level.head_z(n.time);
        let dz = (lane.z - (hz + 0.65 + 0.25)).abs();
        max_dz = max_dz.max(dz);
        if matches!(n.gameplay, GameplayType::Normal | GameplayType::Bomb | GameplayType::BurstSliderHead) {
            let apex = Level::highest_jump_y(n.line_layer) + n.spawn.jump_offset_y;
            let dy = if n.spawn.y_avoidance != 0.0 { 0.0 } else { (lane.y - apex).abs() };
            max_dy = max_dy.max(dy);
        }
        at_plane += 1;
    }
    if max_dz > 1e-3 || max_dy > 1e-3 {
        failures.push(format!("{} {}: plane crossing off by z {max_dz} / y {max_dy}", e.score_id, e.env));
    }

    // cut notes are gone from their delivery frame on (and present just before, unless their jump ended first)
    let mut cut_checked = 0;
    let mut cutter = Game::new(level.clone());
    for (i, n) in level.notes.iter().enumerate() {
        if !n.cut_at.is_finite() || n.cut_at <= n.spawn_time + 0.01 {
            continue;
        }
        cutter.frame(n.cut_at as f64, &mut f);
        if f.notes.iter().any(|x| x.note == i as u32) {
            failures.push(format!("{} {}: note {i} still there at its cut {}", e.score_id, e.env, n.cut_at));
        }
        let before = n.cut_at - 2e-3;
        if before < n.end_bound && before > n.spawn_time {
            cutter.frame(before as f64, &mut f);
            if !f.notes.iter().any(|x| x.note == i as u32) && n.result != NoteResult::None {
                failures.push(format!("{} {}: note {i} gone before its cut {} ({:?})", e.score_id, e.env, n.cut_at, n.result));
            }
        }
        cut_checked += 1;
    }

    // seek equivalence: frame(t) after continuous frames from t - 3 s, after a frame 10 s later, and fresh
    let mut seek_checks = 0;
    for k in 1..=6 {
        let t = end as f64 * k as f64 / 7.0;
        let mut a = Game::new(level.clone());
        let mut fa = FrameState::default();
        let mut s = (t - 3.0).max(0.0);
        while s < t {
            a.frame(s, &mut fa);
            s += 1.0 / 90.0;
        }
        a.frame(t, &mut fa);
        let mut b = Game::new(level.clone());
        let mut fb = FrameState::default();
        b.frame(t, &mut fb);
        let mut c = Game::new(level.clone());
        let mut fc = FrameState::default();
        c.frame(t + 10.0, &mut fc);
        c.frame(t, &mut fc);
        if fa != fb || fc != fb {
            let diff = fa.notes.iter().zip(&fb.notes).find(|(x, y)| x != y).map(|(x, y)| format!("{x:?} vs {y:?}"));
            failures.push(format!(
                "{} {}: seek mismatch at {t:.3}: notes {} / {} / {}, walls {} / {}, arcs {} / {}; first diff {diff:?}",
                e.score_id,
                e.env,
                fa.notes.len(),
                fb.notes.len(),
                fc.notes.len(),
                fa.obstacles.len(),
                fb.obstacles.len(),
                fa.arcs.len(),
                fb.arcs.len()
            ));
        }
        seek_checks += 1;
    }
    println!(
        "{:>9} {:<28} {} {:>4}: setup {setup_ms:6.1} ms, {} notes ({} cut, {} unmatched events, mirrored {} / left-handed flag {}), {} walls, {} arcs, {} chains; frame mean {:.1} us max {:.0} us; live max {:?}",
        e.score_id,
        e.env,
        e.map_format,
        e.difficulty,
        level.notes.len(),
        level.notes.iter().filter(|n| n.cut_at.is_finite()).count(),
        level.unmatched_events,
        level.mirrored,
        replay.info.left_handed,
        level.obstacles.len(),
        level.arcs.len(),
        level.chains.len(),
        total_us / frames as f64,
        max_us,
        max_live
    );
    Some(Report {
        notes_at_plane: at_plane,
        plane_max_dz: max_dz,
        plane_max_dy: max_dy,
        cut_checked,
        frames,
        frame_us_mean: total_us / frames as f64,
        frame_us_max: max_us,
        max_live,
        seek_checks,
    })
}

#[test]
#[ignore]
fn catalog_vanilla_frames() {
    let Some(cat) = catalog() else { return };
    let mut failures = Vec::new();
    let mut reports = Vec::new();
    for e in cat.iter().filter(|e| e.category == "vanilla") {
        if let Some(r) = check_replay(e, &mut failures) {
            reports.push(r);
        }
    }
    let n = reports.len();
    let sum = |f: &dyn Fn(&Report) -> f64| reports.iter().map(f).sum::<f64>();
    println!(
        "{n} vanilla replays: {} frames, {} notes at the plane (max |dz| {:.2e} m, |dy| {:.2e} m), {} cut despawns, {} seek checks; frame mean {:.1} us (worst replay {:.1}), max {:.0} us; live max notes {} walls {} arcs {}",
        sum(&|r| r.frames as f64),
        sum(&|r| r.notes_at_plane as f64),
        reports.iter().map(|r| r.plane_max_dz).fold(0.0, f32::max),
        reports.iter().map(|r| r.plane_max_dy).fold(0.0, f32::max),
        sum(&|r| r.cut_checked as f64),
        sum(&|r| r.seek_checks as f64),
        sum(&|r| r.frame_us_mean) / n.max(1) as f64,
        reports.iter().map(|r| r.frame_us_mean).fold(0.0, f64::max),
        reports.iter().map(|r| r.frame_us_max).fold(0.0, f64::max),
        reports.iter().map(|r| r.max_live.0).max().unwrap_or(0),
        reports.iter().map(|r| r.max_live.1).max().unwrap_or(0),
        reports.iter().map(|r| r.max_live.2).max().unwrap_or(0),
    );
    for f in failures.iter().take(60) {
        println!("  FAIL {f}");
    }
    assert!(failures.is_empty(), "{} failures", failures.len());
}

/// Every catalog replay (Chroma and Noodle included) sets up and evaluates without panics or non-finite values.
#[test]
#[ignore]
fn catalog_all_setup() {
    let Some(cat) = catalog() else { return };
    let mut failures = Vec::new();
    for e in &cat {
        let (map, replay) = load(e);
        let level = Level::new(&map, &replay, &Options::default());
        let end = level.notes.iter().map(|n| n.time).fold(0.0f32, f32::max) + 3.0;
        let mut game = Game::new(level);
        let mut f = FrameState::default();
        let mut s = 0.0f64;
        while s < end as f64 {
            game.frame(s, &mut f);
            if let Err(err) = finite(&f) {
                failures.push(format!("{} {} {}: non-finite at {s:.3}: {err}", e.score_id, e.category, e.env));
                break;
            }
            s += 0.25;
        }
    }
    println!("{} replays set up and evaluated; {} failures", cat.len(), failures.len());
    for f in &failures {
        println!("  FAIL {f}");
    }
    assert!(failures.is_empty());
}

/// A quick slice of the above that runs by default when the catalog is on disk.
#[test]
fn catalog_smoke() {
    let Some(cat) = catalog() else { return };
    let mut failures = Vec::new();
    for e in cat.iter().filter(|e| e.category == "vanilla").take(2) {
        check_replay(e, &mut failures);
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// Frame cost over every catalog replay at 60 Hz playback (release): mean, p99 and max per replay, the worst listed.
#[test]
#[ignore]
fn catalog_frame_cost() {
    let Some(cat) = catalog() else { return };
    let mut rows = Vec::new();
    for e in &cat {
        let (map, replay) = load(e);
        let t0 = Instant::now();
        let level = Level::new(&map, &replay, &Options::default());
        let setup_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let objects = level.notes.len() + level.obstacles.len() + level.arcs.len();
        let end = level.notes.iter().map(|n| n.time).fold(0.0f32, f32::max) + 3.0;
        let mut game = Game::new(level);
        let mut f = FrameState::default();
        let mut times = Vec::new();
        let mut live = 0usize;
        let mut s = 0.0f64;
        while s < end as f64 {
            let t = Instant::now();
            game.frame(s, &mut f);
            times.push(t.elapsed().as_secs_f64() * 1e6);
            live = live.max(f.notes.len() + f.obstacles.len() + f.arcs.len());
            s += 1.0 / 60.0;
        }
        // a cold seek into the middle
        let mut cold = Game::new(game.level().clone());
        let t = Instant::now();
        cold.frame(end as f64 / 2.0, &mut f);
        let seek_us = t.elapsed().as_secs_f64() * 1e6;
        let mean = times.iter().sum::<f64>() / times.len() as f64;
        let mut sorted = times.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let p99 = sorted[(sorted.len() * 99) / 100];
        let max = *sorted.last().unwrap();
        rows.push((mean, p99, max, seek_us, setup_ms, objects, live, format!("{} {} {}", e.score_id, e.category, e.env)));
    }
    rows.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("frame cost (us) mean / p99 / max, cold seek, setup ms, objects, max live:");
    for r in rows.iter().take(12) {
        println!("  {:6.1} {:7.1} {:7.0} seek {:6.0}  setup {:6.1}  {:6} objects, live {:4}  {}", r.0, r.1, r.2, r.3, r.4, r.5, r.6, r.7);
    }
    let mean_all = rows.iter().map(|r| r.0).sum::<f64>() / rows.len() as f64;
    let worst_p99 = rows.iter().map(|r| r.1).fold(0.0, f64::max);
    let worst_seek = rows.iter().map(|r| r.3).fold(0.0, f64::max);
    let worst_setup = rows.iter().map(|r| r.4).fold(0.0, f64::max);
    println!("{} replays: mean of means {mean_all:.1} us, worst p99 {worst_p99:.0} us, worst cold seek {worst_seek:.0} us, worst setup {worst_setup:.0} ms", rows.len());
}
