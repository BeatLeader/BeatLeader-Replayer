//! The replayed ScoreController against BSOR info.score over the catalog.

use std::path::Path;

use bsr_format::bsor;
use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_game::scoring::Scoring;
use bsr_game::{Level, Options};
use serde_json::Value;

const WEBPARITY: &str = r"D:\bsq-perf\pcref\webparity";

#[test]
fn scoring_catalog() {
    let Ok(bytes) = std::fs::read(Path::new(WEBPARITY).join("catalog.json")) else {
        return;
    };
    let cat: Value = serde_json::from_slice(&bytes).unwrap();
    let only = std::env::var("BSR_SCORE_ONLY").ok();
    let (mut n, mut exact) = (0, 0);
    let mut off = Vec::new();
    let (mut energy_checked, mut worst_energy, mut energy_off, mut fails) =
        (0, 0.0f32, Vec::new(), Vec::new());
    for e in cat.as_array().unwrap() {
        let id = e["beatleaderScoreId"].as_u64().unwrap_or(0);
        if only.as_ref().is_some_and(|o| o != &id.to_string()) {
            continue;
        }
        let Ok(zip) = std::fs::read(
            Path::new(WEBPARITY)
                .join("maps")
                .join(format!("{}.zip", e["hash"].as_str().unwrap())),
        ) else {
            continue;
        };
        let files = MapFiles::from_entries(read_zip(&zip).unwrap());
        let Ok(Some(map)) = files.load(
            e["characteristic"].as_str().unwrap(),
            e["difficulty"].as_str().unwrap(),
        ) else {
            continue;
        };
        let Ok(rb) = std::fs::read(e["replayFile"].as_str().unwrap()) else {
            continue;
        };
        let replay = bsor::decode(&rb).unwrap();
        let level = Level::new(&map, &replay, &Options::default());
        let s = Scoring::new(&level, &replay);
        let (final_score, final_max) = s.final_scores(&level);
        // energy against BeatLeader's records: 1.44 replays store the energy with each wall event
        if replay.info.game_version.starts_with("1.44") {
            for w in &replay.walls {
                // BeatLeader writes the energy as the head leaves the wall
                let exit = s
                    .dwells()
                    .iter()
                    .find(|d| d.0.to_bits() == w.time.to_bits())
                    .map_or(w.time, |d| d.1);
                let k = level.replay.times.partition_point(|&t| t < exit);
                let ours = s.at(level.replay.times[k.saturating_sub(1)]).energy;
                energy_checked += 1;
                worst_energy = worst_energy.max((ours - w.energy).abs());
                if (ours - w.energy).abs() > 1e-3 || std::env::var("BSR_ENERGY_DEBUG").is_ok() {
                    energy_off.push(format!(
                        "{id} wall at {:.3}: ours {ours:.4} recorded {:.4}",
                        w.time, w.energy
                    ));
                    if std::env::var("BSR_ENERGY_DEBUG").is_ok() {
                        let k = level.replay.times.partition_point(|&t| t < w.time);
                        let trail: Vec<String> = level.replay.times
                            [k.saturating_sub(1)..(k + 30).min(level.replay.times.len())]
                            .iter()
                            .map(|&t| format!("{:.3}:{:.4}", t, s.at(t).energy))
                            .collect();
                        energy_off.push(format!("    {}", trail.join(" ")));
                    }
                }
            }
        }
        if replay.info.fail_time > 0.0 || s.fail_time().is_some() {
            fails.push(format!(
                "{id} {} {}: fail ours {:?} recorded {:.3} (modifiers {:?})",
                e["glb"].as_str().unwrap_or(""),
                e["category"].as_str().unwrap_or(""),
                s.fail_time(),
                replay.info.fail_time,
                replay.info.modifiers
            ));
        }
        if std::env::var("BSR_SCORE_DEBUG").is_ok() {
            // the events scored with another type than the level's own
            for (e, ev) in level.replay.events.iter().enumerate() {
                let (Some(ni), Some(t)) = (level.event_note(e), level.event_scoring(e)) else {
                    continue;
                };
                if t != level.notes[ni as usize].scoring {
                    println!(
                        "  t {:.2} {:?}: level {:?}, recorded {t:?} (id {})",
                        ev.event_time, ev.event_type, level.notes[ni as usize].scoring, ev.id
                    );
                }
            }
            for x in s.notes.iter().rev().take(3) {
                println!("  last scored {x:?}");
            }
        }
        n += 1;
        if final_score == replay.info.score {
            exact += 1;
        } else {
            off.push(format!(
                "{id} {} {}: ours {} recorded {} ({:+}; max {}, modifiers {:?}, fail {:.1}, unmatched events {})",
                e["glb"].as_str().unwrap_or(""),
                e["category"].as_str().unwrap_or(""),
                final_score,
                replay.info.score,
                final_score - replay.info.score,
                final_max,
                replay.info.modifiers,
                replay.info.fail_time,
                level.unmatched_events
            ));
        }
    }
    println!("scores: {exact} / {n} exact");
    for o in &off {
        println!("  {o}");
    }
    println!("energy at {energy_checked} recorded wall entries (1.44 replays): worst |d| {worst_energy:.5}");
    for o in energy_off.iter().chain(&fails) {
        println!("  {o}");
    }
    assert!(
        off.is_empty(),
        "{} of {n} scores differ from the recorded ones",
        off.len()
    );
    // some exits are one frame of drain apart
    assert!(
        worst_energy < 0.0145,
        "energy at a wall exit differs by more than a frame of drain ({worst_energy})"
    );
}

#[test]
fn scoring_streamed() {
    let Ok(bytes) = std::fs::read(Path::new(WEBPARITY).join("catalog.json")) else {
        return;
    };
    let cat: Value = serde_json::from_slice(&bytes).unwrap();
    let mut checked = 0;
    for e in cat.as_array().unwrap().iter().step_by(8) {
        let Ok(zip) = std::fs::read(
            Path::new(WEBPARITY)
                .join("maps")
                .join(format!("{}.zip", e["hash"].as_str().unwrap())),
        ) else {
            continue;
        };
        let files = MapFiles::from_entries(read_zip(&zip).unwrap());
        let Ok(Some(map)) = files.load(
            e["characteristic"].as_str().unwrap(),
            e["difficulty"].as_str().unwrap(),
        ) else {
            continue;
        };
        let Ok(rb) = std::fs::read(e["replayFile"].as_str().unwrap()) else {
            continue;
        };
        let replay = bsor::decode(&rb).unwrap();
        let whole_level = Level::new(&map, &replay, &Options::default());
        let whole = Scoring::new(&whole_level, &replay);
        let mut head = replay.clone();
        let n = replay
            .frames
            .iter()
            .position(|f| f.time >= 5.0)
            .map_or(replay.frames.len(), |i| (i + 1).max(2));
        head.frames.truncate(n);
        let mut level = Level::streaming(&map, &head, &Options::default());
        let mut s = Scoring::new(&level, &head);
        let mut sent = n;
        let mut chunk = 0;
        while sent < replay.frames.len() {
            chunk = (chunk * 7 + 13) % 700 + 1;
            let to = (sent + chunk).min(replay.frames.len());
            level.append_frames(&replay.frames[sent..to]);
            s.extend(&level, &level.replay.times);
            sent = to;
        }
        level.finish_frames();
        s.extend(&level, &level.replay.times);
        for &t in &level.replay.times {
            assert_eq!(s.at(t), whole.at(t), "{} at {t}", e["beatleaderScoreId"]);
        }
        assert_eq!(s.final_scores(&level), whole.final_scores(&whole_level));
        checked += 1;
    }
    println!("streamed scoring checked on {checked} replays");
}

/// BSOR wall events next to the obstacles near them
#[test]
#[ignore]
fn wall_events_dump() {
    let Ok(bytes) = std::fs::read(Path::new(WEBPARITY).join("catalog.json")) else {
        return;
    };
    let cat: Value = serde_json::from_slice(&bytes).unwrap();
    let only = std::env::var("BSR_WALLS_ONLY").ok();
    for e in cat.as_array().unwrap() {
        let id = e["beatleaderScoreId"].as_u64().unwrap_or(0);
        if only.as_ref().is_some_and(|o| o != &id.to_string()) {
            continue;
        }
        let Ok(zip) = std::fs::read(
            Path::new(WEBPARITY)
                .join("maps")
                .join(format!("{}.zip", e["hash"].as_str().unwrap())),
        ) else {
            continue;
        };
        let files = MapFiles::from_entries(read_zip(&zip).unwrap());
        let Ok(Some(map)) = files.load(
            e["characteristic"].as_str().unwrap(),
            e["difficulty"].as_str().unwrap(),
        ) else {
            continue;
        };
        let Ok(rb) = std::fs::read(e["replayFile"].as_str().unwrap()) else {
            continue;
        };
        let replay = bsor::decode(&rb).unwrap();
        if replay.walls.is_empty() {
            continue;
        }
        let level = Level::new(&map, &replay, &Options::default());
        println!(
            "{id} {} {} ({:?}, game {}): {} wall events, {} obstacles",
            e["glb"],
            e["category"],
            map.beatmap.version,
            replay.info.game_version,
            replay.walls.len(),
            level.obstacles.len()
        );
        for w in replay.walls.iter().take(6) {
            println!(
                "  wall id {} time {:.3} spawn {:.3} energy {:.4}",
                w.wall_id, w.time, w.spawn_time, w.energy
            );
            for (i, o) in level.obstacles.iter().enumerate() {
                if (o.time - w.spawn_time).abs() < 0.6
                    || (o.spawn_time - w.spawn_time).abs() < 0.05
                    || (o.time <= w.time && w.time <= o.time + o.duration)
                {
                    println!("    obstacle {i}: time {:.3} spawn {:.3} dur {:.3} line {} layer {} width {} height {}", o.time, o.spawn_time, o.duration, o.line_index, o.line_layer, o.width, o.height);
                }
            }
        }
    }
}
