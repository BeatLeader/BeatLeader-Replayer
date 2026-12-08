//! The flying score effects over the catalog: every good cut resolves with the recorded scores.

use std::path::Path;

use bsr_format::bsor;
use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_game::scoring::hit_scores::{HitKind, HitScores};
use bsr_game::{Level, Options};
use serde_json::Value;

const WEBPARITY: &str = r"D:\bsq-perf\pcref\webparity";

#[test]
fn hit_scores_catalog() {
    let Ok(bytes) = std::fs::read(Path::new(WEBPARITY).join("catalog.json")) else {
        return;
    };
    let cat: Value = serde_json::from_slice(&bytes).unwrap();
    let limit: usize = std::env::var("BSR_HIT_LIMIT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(usize::MAX);
    let (
        mut replays,
        mut goods,
        mut rated,
        mut same_after,
        mut within1,
        mut bads,
        mut misses,
        mut bombs,
    ) = (0, 0, 0, 0, 0, 0, 0, 0);
    let mut durations = Vec::new();
    for e in cat.as_array().unwrap().iter().take(limit) {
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
        let mut hs = HitScores::new(&level, &replay);
        let all = hs.all(&level, &replay);
        replays += 1;
        let (mut r_same, mut r_rated) = (0, 0);
        for h in &all {
            match h.kind {
                HitKind::Good => {
                    goods += 1;
                    let ev = &level.replay.events[h.event as usize];
                    let cut = replay.notes[ev.index as usize].cut.unwrap();
                    let total = h.before + h.center + h.after_final + h.definition[5];
                    let (_, recorded) = bsr_game::scoring::cut_score(
                        &h.definition,
                        cut.before_cut_rating,
                        cut.after_cut_rating,
                        cut.cut_distance_to_center,
                    );
                    assert_eq!(total, recorded, "event {}", h.event);
                    assert!(
                        h.spawn > ev.delivered_at && h.anim_start > h.spawn,
                        "event {} spawns after its cut",
                        h.event
                    );
                    assert_eq!(h.after_at(f32::INFINITY), h.after_final);
                    if h.after_steps.len() >= 2 {
                        rated += 1;
                        r_rated += 1;
                        let sim = h.after_steps[h.after_steps.len() - 2].1;
                        if sim == h.after_final {
                            same_after += 1;
                            r_same += 1;
                        }
                        if (sim - h.after_final).abs() <= 1 {
                            within1 += 1;
                        }
                        durations.push(
                            ((h.finish - ev.delivered_at) / level.replay.time_scale * 1000.0)
                                as i32,
                        );
                    }
                }
                HitKind::Bad => bads += 1,
                HitKind::Miss => misses += 1,
                HitKind::Bomb => bombs += 1,
            }
        }
        println!(
            "{} {}: {} effects, after-cut counter = recorded {}/{}",
            e["beatleaderScoreId"],
            e["glb"].as_str().unwrap_or(""),
            all.len(),
            r_same,
            r_rated
        );
    }
    durations.sort();
    let pct = |p: f32| {
        durations
            .get(((durations.len() as f32 - 1.0) * p) as usize)
            .copied()
            .unwrap_or(0)
    };
    println!(
        "{replays} replays: {goods} good cuts ({rated} rated after the cut: simulated = recorded {same_after}, within 1 {within1}), {bads} bad cuts, {misses} misses, {bombs} bomb hits; buffer finish after the cut p10 {} p50 {} p90 {} ms",
        pct(0.1),
        pct(0.5),
        pct(0.9)
    );
}
