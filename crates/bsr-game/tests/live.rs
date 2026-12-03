//! A live recording (BeatLeader's live streaming protocol: the info first, then frames and events as they are recorded,
//! the frames' end last) set up as the player does it: a streaming level over the first frames with no event, mirrored
//! by the info's left-handed flag, then at every apply the level assembled again with the replay so far
//! (Level::with_jump). Once everything is in, it must equal Level::new on the whole replay. And the replay match's
//! left-handed rule (more than a tenth unmatched -> mirrored) must agree with info.leftHanded, which the live setup uses.
//!
//! The catalog is `#[ignore]`: `cargo test -p bsr-game --release --test live -- --ignored --nocapture`. Without the
//! catalog on disk the tests pass vacuously.

use std::fmt::Write as _;
use std::hash::Hasher;
use std::path::Path;
use std::time::Instant;

use bsr_format::bsor::{self, Replay};
use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_format::LoadedMap;
use bsr_game::hit_scores::HitScores;
use bsr_game::{JumpSetting, Level, Options};
use serde::Deserialize;

const CATALOG: &str = r"D:\bsq-perf\pcref\webparity\catalog.json";
const MAPS: &str = r"D:\bsq-perf\pcref\webparity\maps";
/// The live page applies about this often (s of song time).
const STEP: f32 = 0.5;

#[derive(Deserialize, Clone)]
struct CatalogEntry {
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

fn load(e: &CatalogEntry) -> Option<(LoadedMap, Replay)> {
    let data = std::fs::read(Path::new(MAPS).join(format!("{}.zip", e.hash))).ok()?;
    let files = MapFiles::from_entries(read_zip(&data).expect("zip"));
    let map = files.load(&e.characteristic, &e.difficulty).expect("map").expect("complete");
    let replay = bsor::decode(&std::fs::read(&e.replay_file).ok()?).expect("bsor");
    Some((map, replay))
}

struct HashWriter(std::hash::DefaultHasher);

impl std::fmt::Write for HashWriter {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.0.write(s.as_bytes());
        Ok(())
    }
}

/// The level's Debug text hashed: without Heck's parse (its hash maps print in no fixed order; it reads no replay) and
/// the layout (an input), with the options' mirror as the whole replay's setup has it (the live setup forces it).
fn digest(level: &Level) -> u64 {
    let mut plain = level.clone();
    plain.heck = None;
    let text = format!("{plain:?}")
        .replace(", layout: Layout { mirror: false, .. }", "")
        .replace(", layout: Layout { mirror: true, .. }", "")
        .replace("mirror: Some(false)", "mirror: None")
        .replace("mirror: Some(true)", "mirror: None");
    let mut w = HashWriter(std::hash::DefaultHasher::new());
    w.write_str(&text).unwrap();
    w.0.finish()
}

/// When each recorded event reaches the page: no earlier than its own time, nor before the events recorded ahead of it
/// (the game sends them in recorded order).
fn arrivals(times: impl Iterator<Item = f32>) -> Vec<f32> {
    let mut run = f32::NEG_INFINITY;
    times.map(|t| {
        run = run.max(t);
        run
    })
    .collect()
}

/// The live session's start: the first two frames, no event yet; the replay so far, its level and the frames sent.
fn start(map: &LoadedMap, replay: &Replay) -> (Replay, Level, usize) {
    let options = Options { mirror: Some(replay.info.left_handed), ..Options::default() };
    let mut r = replay.clone();
    let first = 2.min(replay.frames.len());
    r.frames.truncate(first);
    r.notes.clear();
    r.walls.clear();
    r.heights.clear();
    r.pauses.clear();
    let level = Level::streaming(map, &r, &options);
    (r, level, first)
}

/// The live setup of `replay`: frames and events arriving at their times, an apply every STEP s, then the end.
/// Returns the final level and the with_jump times (ms) of the applies.
fn live(map: &LoadedMap, replay: &Replay) -> (Level, Vec<f64>) {
    let notes_at = arrivals(replay.notes.iter().map(|n| n.event_time));
    let walls_at = arrivals(replay.walls.iter().map(|w| w.time));
    let heights_at = arrivals(replay.heights.iter().map(|h| h.time));
    let pauses_at = arrivals(replay.pauses.iter().map(|p| p.time));
    let (mut r, mut level, first) = start(map, replay);
    let mut sent = first;
    let end = replay.frames.last().map_or(0.0, |f| f.time);
    let mut t = replay.frames.get(first.saturating_sub(1)).map_or(0.0, |f| f.time);
    let mut ms = Vec::new();
    let take = |at: &[f32], t: f32| at.partition_point(|&a| a <= t);
    while t < end {
        t += STEP;
        let n = replay.frames.partition_point(|f| f.time <= t);
        if n > sent {
            level.append_frames(&replay.frames[sent..n]);
            r.frames.extend_from_slice(&replay.frames[sent..n]);
            sent = n;
        }
        let counts = (take(&notes_at, t), take(&walls_at, t), take(&heights_at, t), take(&pauses_at, t));
        if counts != (r.notes.len(), r.walls.len(), r.heights.len(), r.pauses.len()) {
            r.notes = replay.notes[..counts.0].to_vec();
            r.walls = replay.walls[..counts.1].to_vec();
            r.heights = replay.heights[..counts.2].to_vec();
            r.pauses = replay.pauses[..counts.3].to_vec();
            let clock = Instant::now();
            level = level.with_jump(map, &r, JumpSetting::Replay);
            ms.push(clock.elapsed().as_secs_f64() * 1000.0);
        }
    }
    // the end: the last frames, the frames' end, every event
    if sent < replay.frames.len() {
        level.append_frames(&replay.frames[sent..]);
        r.frames.extend_from_slice(&replay.frames[sent..]);
    }
    level.finish_frames();
    r.notes.clone_from(&replay.notes);
    r.walls.clone_from(&replay.walls);
    r.heights.clone_from(&replay.heights);
    r.pauses.clone_from(&replay.pauses);
    let clock = Instant::now();
    level = level.with_jump(map, &r, JumpSetting::Replay);
    ms.push(clock.elapsed().as_secs_f64() * 1000.0);
    (level, ms)
}

/// A live session drawn at 20 Hz, 2 s behind the newest frame, events applied as the page does (when the song time is
/// within 0.35 s of the earliest pending one): the flying scores kept across the applies (HitScores::level_replaced)
/// equal the ones made again after each apply, in the page's 3 s window at every drawn time. Returns the times compared.
fn hit_scores_carried(map: &LoadedMap, replay: &Replay, failures: &mut Vec<String>, name: &str) -> usize {
    let notes_at = arrivals(replay.notes.iter().map(|n| n.event_time));
    let walls_at = arrivals(replay.walls.iter().map(|w| w.time));
    let heights_at = arrivals(replay.heights.iter().map(|h| h.time));
    let pauses_at = arrivals(replay.pauses.iter().map(|p| p.time));
    let (mut r, mut level, first) = start(map, replay);
    let mut a = HitScores::new(&level, &r);
    let mut b = HitScores::new(&level, &r);
    let mut sent = first;
    let end = replay.frames.last().map_or(0.0, |f| f.time);
    let start = replay.frames.get(first.saturating_sub(1)).map_or(0.0, |f| f.time);
    let take = |at: &[f32], t: f32| at.partition_point(|&x| x <= t);
    let (mut la, mut lb) = (Vec::new(), Vec::new());
    let mut compared = 0;
    let mut k = 0u32;
    loop {
        let t = start + k as f32 / 20.0;
        k += 1;
        if t > end + 1.0 {
            break;
        }
        // what has arrived: the frames and events up to 2 s past the song time
        let edge = t + 2.0;
        let n = replay.frames.partition_point(|f| f.time <= edge);
        let mut appended = false;
        if n > sent {
            level.append_frames(&replay.frames[sent..n]);
            r.frames.extend_from_slice(&replay.frames[sent..n]);
            sent = n;
            appended = true;
        }
        if sent == replay.frames.len() && !level.replay.frames_complete() {
            level.finish_frames();
            appended = true;
        }
        if appended {
            a.frames_appended(&level, &r);
            b.frames_appended(&level, &r);
        }
        let counts = (take(&notes_at, edge), take(&walls_at, edge), take(&heights_at, edge), take(&pauses_at, edge));
        let earliest = [
            notes_at.get(r.notes.len()).copied(),
            walls_at.get(r.walls.len()).copied(),
            heights_at.get(r.heights.len()).copied(),
            pauses_at.get(r.pauses.len()).copied(),
        ]
        .into_iter()
        .flatten()
        .fold(f32::INFINITY, f32::min);
        if counts != (r.notes.len(), r.walls.len(), r.heights.len(), r.pauses.len()) && t + 0.35 >= earliest {
            r.notes = replay.notes[..counts.0].to_vec();
            r.walls = replay.walls[..counts.1].to_vec();
            r.heights = replay.heights[..counts.2].to_vec();
            r.pauses = replay.pauses[..counts.3].to_vec();
            level = level.with_jump(map, &r, JumpSetting::Replay);
            a.level_replaced(&level, &r);
            b = HitScores::new(&level, &r);
        }
        la.clear();
        lb.clear();
        a.in_range(&level, &r, t - 3.0, t, &mut la);
        b.in_range(&level, &r, t - 3.0, t, &mut lb);
        compared += 1;
        if format!("{la:?}") != format!("{lb:?}") {
            failures.push(format!("{name}: the flying scores at {t:.2} s differ (kept across the applies vs made again)"));
            break;
        }
    }
    compared
}

#[test]
#[ignore]
fn live_hit_scores() {
    let Some(entries) = catalog() else { return };
    let mut failures = Vec::new();
    let mut times = 0;
    let clock = Instant::now();
    for e in &entries {
        let Some((map, replay)) = load(e) else { continue };
        let name = format!("{} {} {}", e.category, e.score_id, e.hash.get(..5).unwrap_or(""));
        times += hit_scores_carried(&map, &replay, &mut failures, &name);
    }
    println!("{times} drawn times compared over {} replays in {:.0} s", entries.len(), clock.elapsed().as_secs_f64());
    assert!(failures.is_empty(), "{} failures:\n{}", failures.len(), failures.join("\n"));
}

#[test]
#[ignore]
fn live_catalog() {
    let Some(entries) = catalog() else { return };
    let mut failures = Vec::new();
    let (mut rule_same, mut rule_left) = (0, 0);
    let mut worst: Vec<(f64, String)> = Vec::new();
    for e in &entries {
        let Some((map, replay)) = load(e) else { continue };
        let name = format!("{} {} {}", e.category, e.score_id, e.hash.get(..5).unwrap_or(""));
        let whole = Level::new(&map, &replay, &Options::default());
        // the replay match's rule vs the info's flag
        if whole.mirrored == replay.info.left_handed {
            rule_same += 1;
        } else {
            failures.push(format!("{name}: the match mirrored {} but info.leftHanded {} (unmatched {})", whole.mirrored, replay.info.left_handed, whole.unmatched_events));
        }
        if replay.info.left_handed {
            rule_left += 1;
        }
        let (level, ms) = live(&map, &replay);
        if digest(&level) != digest(&whole) {
            failures.push(format!("{name}: the live level after its end differs from Level::new"));
        }
        let max = ms.iter().copied().fold(0.0, f64::max);
        let mean = ms.iter().sum::<f64>() / ms.len().max(1) as f64;
        println!("{name}: {} applies, with_jump mean {mean:.2} ms, max {max:.2} ms", ms.len());
        worst.push((max, name));
    }
    worst.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("left-handed rule = info.leftHanded: {rule_same} / {} ({rule_left} left-handed)", entries.len());
    println!("slowest applies: {:?}", &worst[..worst.len().min(8)]);
    assert!(failures.is_empty(), "{} failures:\n{}", failures.len(), failures.join("\n"));
}
