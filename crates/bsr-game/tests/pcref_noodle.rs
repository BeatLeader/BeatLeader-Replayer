//! Noodle Extensions objects against the PC game's NoteJump / ObstacleController freeze dumps.

use std::path::Path;

use bsr_format::bsor;
use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_game::{FrameState, Game, Level, Options};
use glam::Vec3;
use serde_json::Value;

const WEBPARITY: &str = r"D:\bsq-perf\pcref\webparity";

const RUNS: &[(&str, &str, &str)] = &[
    ("w9-second-n-notes-20261102-035425", "thesecond", "noodle"),
    (
        "gobj-monstercat2-noodle-notes-20261023-143353",
        "monstercat2",
        "noodle",
    ),
    ("mid8-panic-noodle-walls-20261023-194912", "panic", "noodle"),
    ("w9-rock-n-walls-20261102-034946", "rockmixtape", "noodle"),
    ("w10-ori-n-walls-20261104-001510", "origins", "noodle"),
    (
        "p17-skrillex-noodle-walls-20261102-052932",
        "skrillex",
        "noodle",
    ),
    ("w12-tf-n-walls-20261026-033240", "thefirst", "noodle"),
    ("billie-noodle-walls-20261018-134953", "billie", "noodle"),
    ("fitbeat-noodle-walls-20261020-005728", "fitbeat", "noodle"),
];

fn v3(v: &Value) -> Vec3 {
    let f = |i: usize| v[i].as_f64().unwrap_or(f64::NAN) as f32;
    Vec3::new(f(0), f(1), f(2))
}

#[test]
fn pcref_noodle_objects() {
    let Ok(bytes) = std::fs::read(Path::new(WEBPARITY).join("catalog.json")) else {
        return;
    };
    let cat: Value = serde_json::from_slice(&bytes).unwrap();
    for (dir, glb, category) in RUNS {
        let probe = Path::new(WEBPARITY).join("cmp").join(dir).join("probe");
        let Ok(rd) = std::fs::read_dir(&probe) else {
            continue;
        };
        let Some(e) = cat
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["glb"] == *glb && e["category"] == *category)
        else {
            continue;
        };
        let Ok(zip) = std::fs::read(
            Path::new(WEBPARITY)
                .join("maps")
                .join(format!("{}.zip", e["hash"].as_str().unwrap())),
        ) else {
            continue;
        };
        let files = MapFiles::from_entries(read_zip(&zip).unwrap());
        let map = files
            .load(
                e["characteristic"].as_str().unwrap(),
                e["difficulty"].as_str().unwrap(),
            )
            .unwrap()
            .unwrap();
        let Ok(rb) = std::fs::read(e["replayFile"].as_str().unwrap()) else {
            continue;
        };
        let replay = bsor::decode(&rb).unwrap();
        let mut game = Game::new(Level::new(&map, &replay, &Options::default()));
        let mut f = FrameState::default();
        let mut dumps: Vec<_> = rd
            .flatten()
            .map(|d| d.path())
            .filter(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("freeze-")
            })
            .collect();
        dumps.sort();
        for d in dumps {
            let v: Value = serde_json::from_slice(&std::fs::read(&d).unwrap()).unwrap();
            let t: f32 = v["songTime"]
                .as_str()
                .and_then(|s| s.parse().ok())
                .or_else(|| v["songTime"].as_f64().map(|x| x as f32))
                .unwrap();
            game.frame(t as f64, &mut f);
            let level = game.level();
            let (mut n, mut close, mut max, mut sum) = (0usize, 0usize, 0.0f32, 0.0f32);
            for nj in v["components"]["NoteJump"].as_array().into_iter().flatten() {
                if !nj["active"].as_bool().unwrap_or(false) {
                    continue;
                }
                let Some(nt) = nj["fields"]["_noteTime"].as_f64() else {
                    continue;
                };
                let pos = v3(&nj["position"]);
                let best = f
                    .notes
                    .iter()
                    .filter(|s| (level.notes[s.note as usize].time - nt as f32).abs() < 1e-3)
                    .map(|s| s.world.w_axis.truncate().distance(pos))
                    .fold(f32::INFINITY, f32::min);
                if !best.is_finite() {
                    continue;
                }
                n += 1;
                sum += best;
                max = max.max(best);
                if best < 1e-2 {
                    close += 1;
                }
            }
            if n > 0 {
                println!("{dir:<46} t {t:>8.3}: notes {n:>4}, within 1 cm {close:>4}, max {max:.4} m mean {:.4} m", sum / n as f32);
            }
            let (mut n, mut close, mut max, mut sum) = (0usize, 0usize, 0.0f32, 0.0f32);
            for oc in v["components"]["ObstacleController"]
                .as_array()
                .into_iter()
                .flatten()
            {
                if !oc["active"].as_bool().unwrap_or(false) {
                    continue;
                }
                let pos = v3(&oc["position"]);
                let best = f
                    .obstacles
                    .iter()
                    .map(|o| o.world.w_axis.truncate().distance(pos))
                    .fold(f32::INFINITY, f32::min);
                if !best.is_finite() {
                    continue;
                }
                n += 1;
                sum += best;
                max = max.max(best);
                if best < 1e-2 {
                    close += 1;
                }
            }
            if n > 0 {
                println!("{dir:<46} t {t:>8.3}: walls {n:>4}, within 1 cm {close:>4}, max {max:.4} m mean {:.4} m", sum / n as f32);
            }
        }
    }
}

/// The note spawn flashes against the dumped BeatEffect lights, on the probe run's own frames
#[test]
fn pcref_noodle_beat_effects() {
    use bsr_game::objects::beat_effects::{BeatEffects, FrameClock};
    let Ok(bytes) = std::fs::read(Path::new(WEBPARITY).join("catalog.json")) else {
        return;
    };
    let cat: Value = serde_json::from_slice(&bytes).unwrap();
    let runs =
        RUNS.iter()
            .copied()
            .chain([("thefirst-noodle-20261022-084846", "thefirst", "noodle")]);
    let (mut total, mut worst) = (0usize, 0.0f32);
    for (dir, glb, category) in runs {
        let probe = Path::new(WEBPARITY).join("cmp").join(dir).join("probe");
        let Ok(rd) = std::fs::read_dir(&probe) else {
            continue;
        };
        let Ok(steps) = std::fs::read(probe.join("fixedsteps.json")) else {
            continue;
        };
        let steps: Value = serde_json::from_slice(&steps).unwrap();
        let times: Vec<f32> = steps["frames"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_f64)
            .map(|x| x as f32)
            .collect();
        let Some(e) = cat
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["glb"] == *glb && e["category"] == *category)
        else {
            continue;
        };
        let Ok(zip) = std::fs::read(
            Path::new(WEBPARITY)
                .join("maps")
                .join(format!("{}.zip", e["hash"].as_str().unwrap())),
        ) else {
            continue;
        };
        let files = MapFiles::from_entries(read_zip(&zip).unwrap());
        let map = files
            .load(
                e["characteristic"].as_str().unwrap(),
                e["difficulty"].as_str().unwrap(),
            )
            .unwrap()
            .unwrap();
        let Ok(rb) = std::fs::read(e["replayFile"].as_str().unwrap()) else {
            continue;
        };
        let replay = bsor::decode(&rb).unwrap();
        let level = Level::new(&map, &replay, &Options::default());
        let fx = BeatEffects::new(
            &level,
            Some(FrameClock {
                times,
                dts: Vec::new(),
                repeats: Vec::new(),
            }),
        );
        let mut ours = Vec::new();
        let mut dumps: Vec<_> = rd
            .flatten()
            .map(|d| d.path())
            .filter(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("freeze-")
            })
            .collect();
        dumps.sort();
        for d in dumps {
            let v: Value = serde_json::from_slice(&std::fs::read(&d).unwrap()).unwrap();
            let t: f32 = v["songTime"]
                .as_str()
                .and_then(|s| s.parse().ok())
                .or_else(|| v["songTime"].as_f64().map(|x| x as f32))
                .unwrap();
            fx.frame(t, &mut ours);
            let (mut n, mut far, mut max, mut alpha) = (0usize, 0usize, 0.0f32, 0.0f32);
            for l in v["components"]["TubeBloomPrePassLight"]
                .as_array()
                .into_iter()
                .flatten()
            {
                if !l["path"].as_str().is_some_and(|p| p.contains("BeatEffect"))
                    || !l["active"].as_bool().unwrap_or(false)
                {
                    continue;
                }
                let pos = v3(&l["position"]);
                let Some(best) = ours.iter().min_by(|a, b| {
                    a.position
                        .distance(pos)
                        .total_cmp(&b.position.distance(pos))
                }) else {
                    far += 1;
                    continue;
                };
                let dist = best.position.distance(pos);
                if dist > 1.0 {
                    if far == 0 {
                        println!(
                            "  unmatched at {pos:?} (alpha {}): nearest of ours {dist:.2} m away",
                            l["fields"]["_color"][3]
                        );
                    }
                    far += 1;
                    continue;
                }
                n += 1;
                max = max.max(dist);
                alpha = alpha.max(
                    (best.light_alpha
                        - l["fields"]["_color"][3].as_f64().unwrap_or(f64::NAN) as f32)
                        .abs(),
                );
            }
            if n + far > 0 {
                println!("{dir:<46} t {t:>8.3}: beat effects {n:>3} (+{far} without one of ours within 1 m), max {max:.4} m, light alpha max |d| {alpha:.4}");
            }
            total += n;
            worst = worst.max(max);
        }
    }
    println!("beat effects matched: {total}, max distance {worst:.4} m");
    assert!(worst < 0.01, "a spawn flash {worst} m from the game's");
}
