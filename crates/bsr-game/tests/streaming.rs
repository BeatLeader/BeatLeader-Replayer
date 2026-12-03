//! Streamed replays: a level set up from the first seconds of frames (playback starts at READY_AHEAD of frames past the
//! start), with the rest appended while it plays, gives the same frames as the whole replay as long as the frames stay
//! ahead of the song time.
//!
//! The full catalog: `cargo test -p bsr-game --release --test streaming -- --ignored --nocapture`. Without the catalog
//! on disk every test here passes vacuously.

use std::path::Path;

use bsr_format::bsor::{self, Frame, Replay};
use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_format::LoadedMap;
use bsr_game::beat_effects::BeatEffects;
use bsr_game::debris::NoteDebrisSpawner;
use bsr_game::{FrameState, Game, Level, Options};
use serde::Deserialize;

const CATALOG: &str = r"D:\bsq-perf\pcref\webparity\catalog.json";
const MAPS: &str = r"D:\bsq-perf\pcref\webparity\maps";
const READY_AHEAD: f32 = 5.0;

#[derive(Deserialize, Clone)]
struct CatalogEntry {
    category: String,
    glb: String,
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

fn load(e: &CatalogEntry) -> Option<(LoadedMap, Replay)> {
    let data = std::fs::read(Path::new(MAPS).join(format!("{}.zip", e.hash))).ok()?;
    let files = MapFiles::from_entries(read_zip(&data).expect("zip"));
    let map = files.load(&e.characteristic, &e.difficulty).expect("map").expect("complete");
    let replay = bsor::decode(&std::fs::read(&e.replay_file).ok()?).expect("bsor");
    Some((map, replay))
}

/// The replay as the stream has it when playback starts: every section, the frames up to READY_AHEAD past the start.
fn head_of(replay: &Replay, start: f32) -> (Replay, usize) {
    let mut head = replay.clone();
    // playback needs at least two frames
    let n = replay.frames.iter().position(|f| f.time >= start + READY_AHEAD).map_or(replay.frames.len(), |i| (i + 1).max(2));
    head.frames.truncate(n);
    (head, n)
}

/// Plays `replay` streamed from song time `start` at 60 Hz, the frames arriving `lead` seconds ahead of the song time
/// in uneven chunks, and compares every frame with the whole replay's. Returns the number of frames compared.
fn compare(name: &str, map: &LoadedMap, replay: &Replay, start: f32, lead: f32, failures: &mut Vec<String>) -> usize {
    let whole = Level::new(map, replay, &Options::default());
    let end = whole.notes.iter().map(|n| n.time).fold(start, f32::max) + 3.0;
    let mut a = Game::new(whole.clone());
    let (head, mut sent) = head_of(replay, start);
    let mut b = Game::new(Level::streaming(map, &head, &Options::default()));
    // the note spawn flashes, placed on the frames so far and again as frames arrive
    let fx_a = BeatEffects::new(a.level(), None);
    let mut fx_b = BeatEffects::new(b.level(), None);
    let (mut ea, mut eb) = (Vec::new(), Vec::new());
    // the cut debris: resolved at setup on the whole replay, per frame on the streamed one
    let debris_a = NoteDebrisSpawner::new(a.level(), &replay.notes, None);
    let mut debris_b = NoteDebrisSpawner::lazy(b.level(), &head.notes, None);
    let (mut da, mut db) = (Vec::new(), Vec::new());
    let frames: &[Frame] = &replay.frames;
    let (mut fa, mut fb) = (FrameState::default(), FrameState::default());
    let mut t = start as f64;
    let mut compared = 0;
    let mut chunk = 0usize;
    let mut finished = false;
    while t < end as f64 {
        // network chunks of 1..700 frames, while the frames received stay `lead` ahead of the song time
        while sent < frames.len() && frames[sent - 1].time < t as f32 + lead {
            chunk = (chunk * 7 + 13) % 700 + 1;
            let to = (sent + chunk).min(frames.len());
            b.append_frames(&frames[sent..to]);
            fx_b.append_frames(b.level());
            debris_b.append_frames(b.level(), &head.notes);
            sent = to;
        }
        if sent == frames.len() && !finished {
            b.finish_frames();
            fx_b.append_frames(b.level());
            debris_b.append_frames(b.level(), &head.notes);
            finished = true;
        }
        a.frame(t, &mut fa);
        b.frame(t, &mut fb);
        // a live note's future cut time can be provisional (its delivery needs frames not received yet)
        let s = t as f32;
        if fa.notes.len() == fb.notes.len() {
            for (x, y) in fa.notes.iter().zip(fb.notes.iter_mut()) {
                if x.cut_at != y.cut_at && x.cut_at > s && y.cut_at > s {
                    y.cut_at = x.cut_at;
                }
            }
        }
        if fa != fb {
            if std::env::var("BSR_STREAM_DEBUG").is_ok() {
                eprintln!("whole {:?}
streamed {:?}", (fa.head, fa.left_saber, &fa.obstacles, &fa.arcs), (fb.head, fb.left_saber, &fb.obstacles, &fb.arcs));
            }
            failures.push(format!("{name} start {start} lead {lead}: frame at {t:.4} differs ({} vs {} notes, {} vs {} cuts)", fa.notes.len(), fb.notes.len(), fa.cuts.len(), fb.cuts.len()));
            return compared;
        }
        fx_a.frame(s, &mut ea);
        fx_b.frame(s, &mut eb);
        if ea != eb {
            let first = ea.iter().zip(&eb).find(|(x, y)| x != y).map(|(x, y)| format!("{x:?} vs {y:?}"));
            failures.push(format!("{name} start {start} lead {lead}: spawn flashes at {t:.4} differ ({} vs {}; {first:?})", ea.len(), eb.len()));
            return compared;
        }
        debris_a.frame(s, &mut da);
        debris_b.prepare(b.level(), &head.notes, s);
        debris_b.frame(s, &mut db);
        if da != db {
            let first = da.iter().zip(&db).find(|(x, y)| x != y).map(|(x, y)| format!("{x:?} vs {y:?}"));
            failures.push(format!("{name} start {start} lead {lead}: debris at {t:.4} differs ({} vs {}; {first:?})", da.len(), db.len()));
            return compared;
        }
        compared += 1;
        t += 1.0 / 60.0;
    }
    if !finished {
        b.append_frames(&frames[sent..]);
        b.finish_frames();
    }
    let (la, lb) = (a.level(), b.level());
    if la.replay.times != lb.replay.times {
        failures.push(format!("{name}: frame times differ"));
    }
    for (i, (x, y)) in la.replay.events.iter().zip(&lb.replay.events).enumerate() {
        if x.delivered_at.to_bits() != y.delivered_at.to_bits() {
            failures.push(format!("{name}: event {i} delivered {} vs {}", x.delivered_at, y.delivered_at));
            break;
        }
    }
    for (i, (x, y)) in la.notes.iter().zip(&lb.notes).enumerate() {
        if x.cut_at.to_bits() != y.cut_at.to_bits() || x.end_bound.to_bits() != y.end_bound.to_bits() || x.spawn.disappear_min != y.spawn.disappear_min || x.spawn.disappear_max != y.spawn.disappear_max {
            failures.push(format!("{name}: note {i} differs after the last frame"));
            break;
        }
    }
    compared
}

/// Frames late (the song passes the frames received): every frame stays finite and the poses hold; once the rest
/// arrives the frames equal the whole replay's again.
fn stall(name: &str, map: &LoadedMap, replay: &Replay, failures: &mut Vec<String>) {
    let whole = Level::new(map, replay, &Options::default());
    let mut a = Game::new(whole);
    let (head, sent) = head_of(replay, 0.0);
    let mut b = Game::new(Level::streaming(map, &head, &Options::default()));
    let held = head.frames.last().unwrap().time;
    let mut fb = FrameState::default();
    let mut t = 0.0f64;
    while t < held as f64 + 20.0 {
        b.frame(t, &mut fb);
        if !(fb.head.position.is_finite() && fb.left_saber.position.is_finite() && fb.notes.iter().all(|n| n.position.is_finite())) {
            failures.push(format!("{name}: stalled frame at {t:.3} not finite"));
            return;
        }
        t += 1.0 / 60.0;
    }
    if fb.head.position != b.level().replay.head_position(held) {
        failures.push(format!("{name}: the head does not hold the last frame received"));
    }
    // the rest arrives behind the song time
    b.append_frames(&replay.frames[sent..]);
    b.finish_frames();
    let mut fa = FrameState::default();
    for k in 0..240 {
        let t = held as f64 + 20.0 + k as f64 / 60.0;
        a.frame(t, &mut fa);
        b.frame(t, &mut fb);
        if fa != fb {
            failures.push(format!("{name}: after the late frames, frame at {t:.4} differs"));
            return;
        }
    }
}

fn run(entries: &[CatalogEntry]) {
    let mut failures = Vec::new();
    let mut total = 0;
    for e in entries {
        let Some((map, replay)) = load(e) else { continue };
        let name = format!("{} {}", e.score_id, e.category);
        total += compare(&name, &map, &replay, 0.0, READY_AHEAD, &mut failures);
        // a start past the beginning, and frames only just ahead
        total += compare(&name, &map, &replay, 60.0, READY_AHEAD, &mut failures);
        total += compare(&name, &map, &replay, 0.0, 0.05, &mut failures);
        stall(&name, &map, &replay, &mut failures);
    }
    println!("streamed frames compared: {total}");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn streaming_smoke() {
    let Some(c) = catalog() else { return };
    let picked: Vec<CatalogEntry> = c.iter().filter(|e| e.category == "vanilla").take(2).cloned().collect();
    run(&picked);
    // disappearing arrows read the head pose at each spawn in setup: forced on one replay
    if let Some(e) = picked.first() {
        if let Some((map, mut replay)) = load(e) {
            replay.info.modifiers = "DA".into();
            let mut failures = Vec::new();
            compare("DA", &map, &replay, 0.0, READY_AHEAD, &mut failures);
            assert!(failures.is_empty(), "{}", failures.join("\n"));
        }
    }
}

#[test]
#[ignore]
fn streaming_catalog() {
    let Some(c) = catalog() else { return };
    let only = std::env::var("BSR_STREAM_ONLY").ok();
    let c: Vec<CatalogEntry> = c.into_iter().filter(|e| only.as_ref().is_none_or(|o| e.score_id.to_string() == *o)).collect();
    run(&c);
}

/// What a light show set up again on the complete frame timeline costs (once a streamed replay's last frame is in).
#[test]
#[ignore]
fn light_show_setup_cost() {
    use std::io::Read;
    let Some(c) = catalog() else { return };
    for e in c.iter().filter(|e| e.category == "vanilla" && ["grid", "prodigy", "lizzo", "metallica", "bigmirror"].contains(&e.glb.as_str())) {
        let Some((map, replay)) = load(e) else { continue };
        let gz = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../web/envs/{}.bsenv.gz", e.glb))).unwrap();
        let mut bytes = Vec::new();
        flate2::read::GzDecoder::new(&gz[..]).read_to_end(&mut bytes).unwrap();
        let level = Level::new(&map, &replay, &Options::default());
        let t = std::time::Instant::now();
        let pack = bsr_pack::Pack::read(&bytes).unwrap();
        let read_ms = t.elapsed().as_secs_f64() * 1e3;
        let t = std::time::Instant::now();
        let options = bsr_game::LightOptions { time_scale: level.replay.time_scale, ..Default::default() };
        let _show = bsr_game::LightShow::new(&map, &pack, &level.replay.times, &options);
        let new_ms = t.elapsed().as_secs_f64() * 1e3;
        println!("{} {}: Pack::read {read_ms:.1} ms, LightShow::new {new_ms:.1} ms", e.glb, e.score_id);
    }
}
