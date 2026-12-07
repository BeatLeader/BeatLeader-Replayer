//! Every map and replay of the pcref web-parity catalog. The full-catalog tests are `#[ignore]` (about a gigabyte):
//! `cargo test -p bsr-format --release -- --ignored --nocapture`. Without the catalog every test passes vacuously.

use std::path::{Path, PathBuf};
use std::time::Instant;

use bsr_format::beatmap::{MapVersion, NoteKind};
use bsr_format::bsor::{self, BsorStream, NoteEventType, Replay};
use bsr_format::package::MapFiles;
use bsr_format::timing::BpmTimeline;
use bsr_format::zip::{read_zip, ZipEntry, ZipStream};
use bsr_format::{Beatmap, LoadedMap};
use serde::Deserialize;

const CATALOG: &str = r"D:\bsq-perf\pcref\webparity\catalog.json";
const MAPS: &str = r"D:\bsq-perf\pcref\webparity\maps";

#[derive(Deserialize, Clone)]
#[allow(dead_code)]
struct CatalogEntry {
    glb: String,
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

/// xorshift64*.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Log-uniform chunk size in 1..=max (many tiny chunks, some large).
    fn chunk(&mut self, max: usize) -> usize {
        let bits = (self.next() % (usize::BITS - max.leading_zeros()) as u64) as u32;
        let hi = 1usize << bits;
        (hi + (self.next() as usize % hi)).clamp(1, max)
    }
}

fn chunks<'a>(data: &'a [u8], rng: &mut Rng, mode: Chunking) -> Vec<&'a [u8]> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < data.len() {
        let n = match mode {
            Chunking::One => 1,
            Chunking::Tiny => 1 + (rng.next() % 16) as usize,
            Chunking::Random => rng.chunk(256 * 1024),
        };
        let end = (at + n).min(data.len());
        out.push(&data[at..end]);
        at = end;
    }
    out
}

#[derive(Clone, Copy, Debug)]
enum Chunking {
    One,
    Tiny,
    Random,
}

fn stream_zip(data: &[u8], rng: &mut Rng, mode: Chunking) -> (Vec<ZipEntry>, bool) {
    let mut s = ZipStream::new();
    let mut out = Vec::new();
    for c in chunks(data, rng, mode) {
        s.push(c).expect("zip push");
        out.extend(s.take_entries());
    }
    let buffered = s.is_buffering();
    out.extend(s.finish().expect("zip finish"));
    (out, buffered)
}

fn stream_bsor(data: &[u8], rng: &mut Rng, mode: Chunking) -> (Replay, usize) {
    let mut s = BsorStream::new();
    let mut info_at = 0;
    for c in chunks(data, rng, mode) {
        s.push(c).expect("bsor push");
        if info_at == 0 && s.info().is_some() {
            info_at = s.bytes_received();
        }
    }
    (s.finish().expect("bsor finish"), info_at)
}

fn same_replay(a: &Replay, b: &Replay) -> bool {
    // Debug text compares NaN equal, unlike ==
    format!("{a:?}") == format!("{b:?}")
}

fn load_map(e: &CatalogEntry) -> Result<LoadedMap, String> {
    let data = std::fs::read(map_zip(e)).map_err(|err| format!("read zip: {err}"))?;
    let files = MapFiles::from_entries(read_zip(&data).map_err(|err| format!("zip: {err}"))?);
    files
        .load(&e.characteristic, &e.difficulty)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| "incomplete".to_owned())
}

#[test]
#[ignore]
fn catalog_maps_parse() {
    let Some(cat) = catalog() else { return };
    let mut failures = Vec::new();
    let mut by_version = std::collections::BTreeMap::new();
    let mut slowest = (0.0f64, String::new(), 0usize);
    let mut seen = std::collections::BTreeSet::new();
    for e in &cat {
        if !seen.insert((
            e.hash.clone(),
            e.characteristic.clone(),
            e.difficulty.clone(),
        )) {
            continue;
        }
        let zip = match std::fs::read(map_zip(e)) {
            Ok(z) => z,
            Err(err) => {
                failures.push(format!("{} {}: {err}", e.hash, e.difficulty));
                continue;
            }
        };
        let entries = read_zip(&zip).expect("zip");
        let files = MapFiles::from_entries(entries);
        let t = Instant::now();
        match files.load(&e.characteristic, &e.difficulty) {
            Ok(Some(m)) => {
                let ms = t.elapsed().as_secs_f64() * 1000.0;
                let size = files
                    .resolve(&m.difficulty.beatmap_filename)
                    .map_or(0, |f| f.data.len());
                if ms > slowest.0 {
                    slowest = (
                        ms,
                        format!("{} {}", e.hash, m.difficulty.beatmap_filename),
                        size,
                    );
                }
                let fmt_major = e.map_format.split('.').next().unwrap_or("?").to_owned();
                let expected = match fmt_major.as_str() {
                    "2" => MapVersion::V2,
                    "3" => MapVersion::V3,
                    _ => MapVersion::V4,
                };
                assert_eq!(m.beatmap.version, expected, "{} version", e.hash);
                if m.beatmap.version == MapVersion::V4 {
                    assert!(m.beatmap.audio_data.is_some(), "{} v4 audio data", e.hash);
                    assert!(
                        !m.beatmap.light_color_event_box_groups.is_empty()
                            || !m.beatmap.basic_events.is_empty(),
                        "{} v4 lightshow",
                        e.hash
                    );
                }
                assert!(!m.beatmap.notes.is_empty(), "{} has notes", e.hash);
                *by_version
                    .entry(format!("{:?}", m.beatmap.version))
                    .or_insert(0) += 1;
            }
            Ok(None) => failures.push(format!("{} {}: incomplete", e.hash, e.difficulty)),
            Err(err) => failures.push(format!(
                "{} {} {}: {err}",
                e.hash, e.characteristic, e.difficulty
            )),
        }
    }
    println!(
        "maps parsed by version: {by_version:?}; slowest load {:.1} ms ({}, {} bytes)",
        slowest.0, slowest.1, slowest.2
    );
    assert!(
        failures.is_empty(),
        "map failures:\n{}",
        failures.join("\n")
    );
}

#[test]
#[ignore]
fn catalog_all_difficulties_parse() {
    let Some(cat) = catalog() else { return };
    let mut hashes: Vec<&str> = cat.iter().map(|e| e.hash.as_str()).collect();
    hashes.sort();
    hashes.dedup();
    let (mut ok, mut failures) = (0, Vec::new());
    for hash in hashes {
        let zip = std::fs::read(Path::new(MAPS).join(format!("{hash}.zip"))).expect("zip");
        let files = MapFiles::from_entries(read_zip(&zip).expect("zip"));
        let info = files.info().expect("info").expect("info parse");
        for set in &info.difficulty_sets {
            for d in &set.difficulties {
                match files.load(&set.characteristic, &d.difficulty) {
                    Ok(Some(_)) => ok += 1,
                    Ok(None) => failures.push(format!(
                        "{hash} {} {}: incomplete",
                        set.characteristic, d.difficulty
                    )),
                    Err(err) => failures.push(format!(
                        "{hash} {} {}: {err}",
                        set.characteristic, d.difficulty
                    )),
                }
            }
        }
    }
    println!("difficulties parsed: {ok}, failed: {}", failures.len());
    for f in &failures {
        println!("  {f}");
    }
    assert!(failures.is_empty());
}

#[test]
#[ignore]
fn catalog_replays_decode() {
    let Some(cat) = catalog() else { return };
    let mut failures = Vec::new();
    let (mut frames_total, mut dropped_total, mut notes_total) = (0usize, 0usize, 0usize);
    let mut custom_keys = std::collections::BTreeMap::new();
    for e in &cat {
        let data = std::fs::read(&e.replay_file).expect("replay file");
        let r = match bsor::decode(&data) {
            Ok(r) => r,
            Err(err) => {
                failures.push(format!("{}: {err}", e.replay_file));
                continue;
            }
        };
        if !r
            .info
            .hash
            .to_ascii_uppercase()
            .contains(&e.hash.to_ascii_uppercase())
        {
            failures.push(format!(
                "{}: hash {} != {}",
                e.replay_file, r.info.hash, e.hash
            ));
        }
        if r.info.difficulty != e.difficulty {
            failures.push(format!(
                "{}: difficulty {} != {}",
                e.replay_file, r.info.difficulty, e.difficulty
            ));
        }
        let backwards = r
            .frames
            .windows(2)
            .filter(|w| w[1].time < w[0].time)
            .count();
        if backwards > 0 {
            failures.push(format!(
                "{}: {backwards} frames go back in time",
                e.replay_file
            ));
        }
        if r.frames.is_empty() {
            failures.push(format!("{}: no frames", e.replay_file));
        }
        let early = r
            .notes
            .iter()
            .filter(|n| n.event_time + 1e-3 < n.spawn_time - 2.0)
            .count();
        if early > 0 {
            failures.push(format!(
                "{}: {early} note events long before their note",
                e.replay_file
            ));
        }
        for c in &r.custom_data {
            *custom_keys.entry(c.key.clone()).or_insert(0) += 1;
        }
        if r.custom_data("HeartBeatQuest").is_some() {
            assert!(
                r.heart_beat().is_some(),
                "{}: HeartBeatQuest",
                e.replay_file
            );
        }
        if r.custom_data("EyeTracking").is_some() {
            assert!(r.eye_tracking().is_some(), "{}: EyeTracking", e.replay_file);
        }
        if r.custom_data("reesabers:tricks-replay").is_some() {
            assert!(r.tricks().is_some(), "{}: tricks", e.replay_file);
        }
        frames_total += r.frames.len();
        dropped_total += r.dropped_frames;
        notes_total += r.notes.len();
    }
    println!(
        "replays decoded: {} ({} frames kept, {} dropped, {} note events); custom data keys: {custom_keys:?}",
        cat.len() - failures.len(),
        frames_total,
        dropped_total,
        notes_total
    );
    assert!(
        failures.is_empty(),
        "replay failures:\n{}",
        failures.join("\n")
    );
}

struct NoteCheck {
    events: usize,
    expected: usize,
    unmatched_spawn: usize,
}

/// A full play has one note event per scoring object, and every event's spawn time is a map object's song time
/// (tests the BPM timeline).
fn check_notes(map: &Beatmap, info_bpm: f32, replay: &Replay) -> NoteCheck {
    let timeline = BpmTimeline::new(map, info_bpm);
    let mut times: Vec<f32> = Vec::new();
    for n in map.notes.iter().filter(|n| !n.fake) {
        times.push(timeline.beat_to_time(n.beat));
    }
    for c in map.chains.iter().filter(|c| !c.fake) {
        // BurstSliderSpawner: link i of n at LerpUnclamped(head, tail, i / (n - 1)) in seconds
        let (h, t) = (
            timeline.beat_to_time(c.beat),
            timeline.beat_to_time(c.tail_beat),
        );
        for i in 1..c.slice_count.max(1) {
            times.push(h + (t - h) * (i as f32 / (c.slice_count - 1) as f32));
        }
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let near = |t: f32| {
        let i = times.partition_point(|&x| x < t - 1e-3);
        times.get(i).is_some_and(|&x| (x - t).abs() <= 1e-3)
    };
    let events = replay
        .notes
        .iter()
        .filter(|n| n.event_type != NoteEventType::Bomb)
        .count();
    let unmatched_spawn = replay.notes.iter().filter(|n| !near(n.spawn_time)).count();
    NoteCheck {
        events,
        expected: map.cuttable_count(),
        unmatched_spawn,
    }
}

#[test]
#[ignore]
fn catalog_replays_match_maps() {
    let Some(cat) = catalog() else { return };
    let mut report = Vec::new();
    let mut failures = Vec::new();
    let mut exact = 0;
    for e in &cat {
        let replay = bsor::decode(&std::fs::read(&e.replay_file).unwrap()).unwrap();
        let map = match load_map(e) {
            Ok(m) => m,
            Err(err) => {
                failures.push(format!("{}: map {err}", e.hash));
                continue;
            }
        };
        let c = check_notes(&map.beatmap, map.info.beats_per_minute, &replay);
        let full_play = replay.info.fail_time == 0.0 && replay.info.start_time == 0.0;
        if c.unmatched_spawn > 0 {
            failures.push(format!(
                "{} {} ({}): {} of {} note events have no map object at their spawn time",
                e.score_id,
                e.hash,
                e.map_format,
                c.unmatched_spawn,
                replay.notes.len()
            ));
        }
        if full_play && c.events == c.expected {
            exact += 1;
        } else {
            report.push(format!(
                "{} {} {} ({}): events {} map {} (fail {:.1}, start {:.1}, speed {})",
                e.score_id,
                e.category,
                e.hash,
                e.map_format,
                c.events,
                c.expected,
                replay.info.fail_time,
                replay.info.start_time,
                replay.info.speed
            ));
        }
    }
    println!(
        "note events == map scoring objects on {exact} of {} replays; the rest:",
        cat.len()
    );
    for r in &report {
        println!("  {r}");
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Streaming = whole-file, in random chunk sizes; the smallest few also in 1-byte and tiny chunks.
#[test]
#[ignore]
fn catalog_streaming_matches_whole() {
    let Some(cat) = catalog() else { return };
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut hashes: Vec<&CatalogEntry> = Vec::new();
    for e in &cat {
        if !hashes.iter().any(|h| h.hash == e.hash) {
            hashes.push(e);
        }
    }
    let (mut zips, mut zip_bytes, mut zip_entries, mut fallbacks) = (0, 0usize, 0usize, 0usize);
    let mut byte_by_byte = Vec::new();
    let mut sizes: Vec<(usize, &CatalogEntry)> = hashes
        .iter()
        .map(|e| (std::fs::metadata(map_zip(e)).unwrap().len() as usize, *e))
        .collect();
    sizes.sort_by_key(|s| s.0);
    for (i, (_, e)) in sizes.iter().enumerate() {
        let data = std::fs::read(map_zip(e)).unwrap();
        let whole = read_zip(&data).unwrap();
        let modes: &[Chunking] = match i {
            0..=2 => &[Chunking::One, Chunking::Tiny, Chunking::Random],
            3..=7 => &[Chunking::Tiny, Chunking::Random],
            _ => &[Chunking::Random],
        };
        for &mode in modes {
            let (streamed, buffered) = stream_zip(&data, &mut rng, mode);
            fallbacks += buffered as usize;
            assert_eq!(
                streamed.len(),
                whole.len(),
                "{} {mode:?}: entry count",
                e.hash
            );
            for (a, b) in streamed.iter().zip(&whole) {
                assert_eq!(a.name, b.name, "{} {mode:?}: order", e.hash);
                assert!(a.data == b.data, "{} {mode:?}: {} differs", e.hash, a.name);
                assert_eq!(a.crc_ok, b.crc_ok);
                assert!(a.crc_ok, "{} {}: crc", e.hash, a.name);
            }
            if matches!(mode, Chunking::One) {
                byte_by_byte.push(format!("{} ({} bytes)", e.hash, data.len()));
            }
        }
        zips += 1;
        zip_bytes += data.len();
        zip_entries += whole.len();
    }

    let mut replays: Vec<&CatalogEntry> = cat.iter().collect();
    replays.sort_by_key(|e| std::fs::metadata(&e.replay_file).unwrap().len());
    let (mut replay_bytes, mut info_bytes_max) = (0usize, 0usize);
    for (i, e) in replays.iter().enumerate() {
        let data = std::fs::read(&e.replay_file).unwrap();
        let whole = bsor::decode(&data).unwrap();
        let modes: &[Chunking] = match i {
            0..=2 => &[Chunking::One, Chunking::Tiny, Chunking::Random],
            3..=7 => &[Chunking::Tiny, Chunking::Random],
            _ => &[Chunking::Random],
        };
        for &mode in modes {
            let (streamed, info_at) = stream_bsor(&data, &mut rng, mode);
            assert!(
                same_replay(&streamed, &whole),
                "{} {mode:?}: streamed replay differs",
                e.replay_file
            );
            if matches!(mode, Chunking::One) {
                info_bytes_max = info_bytes_max.max(info_at);
                byte_by_byte.push(format!("{} ({} bytes)", e.replay_file, data.len()));
            }
        }
        let (info, layout) = bsor::decode_head(&data).unwrap().unwrap();
        let mut frames = Vec::new();
        let mut fr = bsor::FrameReader::new();
        for c in chunks(
            &data[layout.frames_start()..layout.frames_end],
            &mut rng,
            Chunking::Random,
        ) {
            fr.push(c, &mut frames);
        }
        let tail = bsor::decode_tail(&data[layout.frames_end..]).unwrap();
        assert_eq!(info, whole.info);
        assert!(
            format!("{frames:?}") == format!("{:?}", whole.frames),
            "{}: range frames",
            e.replay_file
        );
        assert!(
            format!("{:?}", tail.notes) == format!("{:?}", whole.notes),
            "{}: range tail",
            e.replay_file
        );
        replay_bytes += data.len();
    }
    println!(
        "streaming == whole: {zips} zips ({zip_entries} entries, {} MB; {fallbacks} streams fell back to the central directory), {} replays ({} MB); replay info ready after <= {info_bytes_max} bytes (1-byte runs); byte-by-byte: {}",
        zip_bytes >> 20,
        replays.len(),
        replay_bytes >> 20,
        byte_by_byte.join(", ")
    );
}

#[test]
fn catalog_smoke() {
    let Some(cat) = catalog() else { return };
    let mut rng = Rng(7);
    for e in cat
        .iter()
        .filter(|e| e.category == "vanilla")
        .take(2)
        .chain(cat.iter().filter(|e| e.category == "noodle").take(1))
    {
        let map = load_map(e).expect("map");
        assert!(!map.beatmap.notes.is_empty());
        assert!(map.beatmap.notes.iter().any(|n| n.kind == NoteKind::Note));
        let data = std::fs::read(&e.replay_file).unwrap();
        let whole = bsor::decode(&data).unwrap();
        assert!(same_replay(
            &stream_bsor(&data, &mut rng, Chunking::Random).0,
            &whole
        ));
    }
}

/// Parse time of the largest difficulties against a bare JSON skip and a serde_json::Value tree (--release).
#[test]
#[ignore]
fn parse_speed_largest_maps() {
    if catalog().is_none() {
        return;
    }
    let best_of_5 = |f: &dyn Fn()| {
        (0..5)
            .map(|_| {
                let t = Instant::now();
                f();
                t.elapsed().as_secs_f64() * 1000.0
            })
            .fold(f64::MAX, f64::min)
    };
    for hash in [
        "82973A2FDE08A0292B6A3547E47A39399B978158",
        "6DB3D9DA217B41607D250AA7A28C5DC26A082188",
        "EAA73932276DE46277A82FF720D62500557F18FD",
        "9BB1CDB8A6271C77FE036AE0C3E91E9AA31EF877",
    ] {
        let Ok(zip) = std::fs::read(Path::new(MAPS).join(format!("{hash}.zip"))) else {
            continue;
        };
        let entries = read_zip(&zip).unwrap();
        let data = &entries
            .iter()
            .find(|e| e.name == "ExpertPlusStandard.dat")
            .unwrap()
            .data;
        let skip = best_of_5(&|| {
            serde_json::from_slice::<serde::de::IgnoredAny>(data).unwrap();
        });
        let value = best_of_5(&|| {
            serde_json::from_slice::<serde_json::Value>(data).unwrap();
        });
        let ours = best_of_5(&|| {
            Beatmap::parse(data, None, None).unwrap();
        });
        let m = Beatmap::parse(data, None, None).unwrap();
        println!(
            "{hash} {:.1} MB {:?}: skip {skip:.1} ms, Value {value:.1} ms, Beatmap {ours:.1} ms ({} notes, {} walls, {} events, {} custom events)",
            data.len() as f64 / 1e6,
            m.version,
            m.notes.len(),
            m.obstacles.len(),
            m.basic_events.len(),
            m.custom_events.len()
        );
    }
}
