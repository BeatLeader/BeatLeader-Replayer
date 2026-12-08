//! Against the PC game's freeze dumps of NoteJump

use std::path::Path;

use bsr_format::bsor;
use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_game::{FrameState, Game, HarnessFreeze, Level, Options};
use glam::{Mat3, Quat, Vec3};
use serde_json::Value;

const WEBPARITY: &str = r"D:\bsq-perf\pcref\webparity";

fn load(
    hash: &str,
    characteristic: &str,
    difficulty: &str,
    replay: &str,
) -> Option<(bsr_format::LoadedMap, bsor::Replay)> {
    let zip = std::fs::read(
        Path::new(WEBPARITY)
            .join("maps")
            .join(format!("{hash}.zip")),
    )
    .ok()?;
    let files = MapFiles::from_entries(read_zip(&zip).ok()?);
    let map = files.load(characteristic, difficulty).ok()??;
    let replay =
        bsor::decode(&std::fs::read(Path::new(WEBPARITY).join("replays").join(replay)).ok()?)
            .ok()?;
    Some((map, replay))
}

fn find_hash(score: &str) -> Option<(String, String, String)> {
    let cat: Value =
        serde_json::from_slice(&std::fs::read(Path::new(WEBPARITY).join("catalog.json")).ok()?)
            .ok()?;
    for e in cat.as_array()? {
        if e["replayFile"].as_str()?.ends_with(score) {
            return Some((
                e["hash"].as_str()?.to_owned(),
                e["characteristic"].as_str()?.to_owned(),
                e["difficulty"].as_str()?.to_owned(),
            ));
        }
    }
    None
}

fn v3(v: &Value) -> Vec3 {
    Vec3::new(
        v[0].as_f64().unwrap() as f32,
        v[1].as_f64().unwrap() as f32,
        v[2].as_f64().unwrap() as f32,
    )
}

fn dumps(dir: &str) -> Vec<(f32, Value)> {
    let probe = Path::new(WEBPARITY).join("cmp").join(dir).join("probe");
    let Ok(rd) = std::fs::read_dir(&probe) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !name.starts_with("freeze-") {
            continue;
        }
        let d: Value = serde_json::from_slice(&std::fs::read(e.path()).unwrap()).unwrap();
        let t: f32 = d["songTime"]
            .as_str()
            .map(|s| s.parse().unwrap())
            .or(d["songTime"].as_f64().map(|x| x as f32))
            .unwrap();
        out.push((t, d));
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// The song time the game froze at for a capture at `t`: the first frame
fn freeze_time(dir: &str, t: f32) -> f32 {
    let path = Path::new(WEBPARITY)
        .join("cmp")
        .join(dir)
        .join("probe")
        .join("fixedsteps.json");
    let Ok(bytes) = std::fs::read(path) else {
        return t;
    };
    let v: Value = serde_json::from_slice(&bytes).unwrap();
    let frames: Vec<f32> = v["frames"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|x| x.as_f64())
        .map(|x| x as f32)
        .collect();
    frames
        .iter()
        .copied()
        .filter(|&f| f >= t - 1e-6)
        .fold(f32::INFINITY, f32::min)
        .min(t + 0.1)
}

/// The callbacks' song time a dump recorded (BeatmapCallbacksController._songTime)
fn dumped_song_time(d: &Value) -> Option<f32> {
    for (_, list) in d["components"].as_object()? {
        for c in list.as_array()? {
            if let Some(t) = c["fields"]["_variableMovementDataProvider"]
                ["_beatmapCallbacksController"]["_songTime"]
                .as_f64()
            {
                return Some(t as f32);
            }
        }
    }
    None
}

fn matrix_rotation(m: &Value) -> (Quat, Vec3) {
    let f = |i: usize| m[i].as_f64().unwrap() as f32;
    let cols = Mat3::from_cols(
        Vec3::new(f(0), f(4), f(8)),
        Vec3::new(f(1), f(5), f(9)),
        Vec3::new(f(2), f(6), f(10)),
    );
    let scale = Vec3::new(
        cols.x_axis.length(),
        cols.y_axis.length(),
        cols.z_axis.length(),
    );
    let r = Mat3::from_cols(
        cols.x_axis / scale.x,
        cols.y_axis / scale.y,
        cols.z_axis / scale.z,
    );
    (
        Quat::from_mat3(&r).normalize(),
        Vec3::new(f(3), f(7), f(11)),
    )
}

fn angle_deg(a: Quat, b: Quat) -> f32 {
    (2.0 * a.dot(b).abs().min(1.0).acos()).to_degrees()
}

/// A 360° v2 map at a fixed jump duration
#[test]
fn glassdesert_notes() {
    let score = "34957323.bsor";
    let Some((hash, ch, diff)) = find_hash(score) else {
        return;
    };
    let Some((map, replay)) = load(&hash, &ch, &diff, score) else {
        return;
    };
    let ds = dumps("gobj-glassdesert-vanilla-notes-20261023-143635");
    if ds.is_empty() {
        return;
    }
    let (mut n, mut max_pos, mut sum_pos, mut nrot) = (0, 0.0f32, 0.0f32, 0);
    // BeatLeader's Rewind re-created some notes at the shot (identity start) and not others
    let (mut max_first, mut max_past) = (0.0f32, 0.0f32);
    for (t, d) in &ds {
        let t = &freeze_time("gobj-glassdesert-vanilla-notes-20261023-143635", *t);
        // 20 frozen NoteJump updates before the dump
        let freeze = |rewound| Options {
            harness_freeze: Some(HarnessFreeze {
                time: *t,
                frames: 20,
                rewound,
            }),
            ..Options::default()
        };
        let mut game = Game::new(Level::new(&map, &replay, &freeze(true)));
        let mut f = FrameState::default();
        game.frame(*t as f64, &mut f);
        let mut played = Game::new(Level::new(&map, &replay, &freeze(false)));
        let mut fp = FrameState::default();
        played.frame(*t as f64, &mut fp);
        let matrices = d["matrices"].as_array().unwrap();
        for nj in d["components"]["NoteJump"].as_array().unwrap() {
            if !nj["active"].as_bool().unwrap_or(false) {
                continue;
            }
            let note_time = nj["fields"]["_noteTime"].as_f64().unwrap() as f32;
            let pos = v3(&nj["position"]);
            let game_level = game.level();
            let best = f
                .notes
                .iter()
                .filter(|s| (game_level.notes[s.note as usize].time - note_time).abs() < 1e-4)
                .min_by(|a, b| {
                    a.position
                        .distance(pos)
                        .total_cmp(&b.position.distance(pos))
                });
            let Some(ours) = best else {
                println!("  {t}: no live note at {note_time} (game {pos:?})");
                continue;
            };
            let dp = ours.position.distance(pos);
            n += 1;
            max_pos = max_pos.max(dp);
            sum_pos += dp;
            let cube = matrices.windows(2).find(|w| {
                w[1]["path"]
                    .as_str()
                    .is_some_and(|p| p.ends_with("/NoteCube"))
                    && matrix_rotation(&w[0]["localToWorldMatrix"]).1.distance(pos) < 1e-4
            });
            if let Some(w) = cube {
                let (q, _) = matrix_rotation(&w[1]["localToWorldMatrix"]);
                let a = angle_deg(q, ours.rotation);
                let a_played = fp
                    .notes
                    .iter()
                    .find(|x| x.note == ours.note)
                    .map_or(f32::NAN, |x| angle_deg(q, x.rotation));
                if a > 0.05 || a_played > 0.05 {
                    println!("  {t}: note {note_time} progress {:.3}: rotation off {a:.3}° (from the played history instead: {a_played:.3}°)", ours.jump_progress);
                }
                let best = a.min(a_played);
                if ours.jump_progress < 0.5 {
                    max_first = max_first.max(best);
                } else {
                    max_past = max_past.max(best);
                }
                nrot += 1;
            }
            if dp > 1e-3 {
                println!(
                    "  {t}: note {note_time} {:?} ours {:?} game {pos:?} ({dp:.5} m)",
                    ours.phase, ours.position
                );
            }
        }
    }
    println!(
        "glassdesert vanilla notes: {n} matched, position max {max_pos:.2e} m mean {:.2e}; cube rotation ({nrot}, better of rewound / played start) first half max {max_first:.3}°, past half max {max_past:.3}°",
        sum_pos / n.max(1) as f32
    );
    assert!(max_first < 0.1, "look rotation {max_first}");
    assert!(n > 20);
    assert!(max_pos < 2e-3, "position {max_pos}");
}

/// A v3 map at a fixed jump duration: ObstacleController positions and lengths at three freezes
#[test]
fn lattice_walls() {
    let score = "35118136.bsor";
    let Some((hash, ch, diff)) = find_hash(score) else {
        return;
    };
    let Some((map, replay)) = load(&hash, &ch, &diff, score) else {
        return;
    };
    let ds = dumps("lattice-vanilla-20261018-181655");
    if ds.is_empty() {
        return;
    }
    let level = Level::new(&map, &replay, &Options::default());
    let mut game = Game::new(level);
    let mut f = FrameState::default();
    let (mut n, mut max_pos, mut max_len, mut sum_pos) = (0, 0.0f32, 0.0f32, 0.0f32);
    for (t, d) in &ds {
        if d["components"]["ObstacleController"].is_null() {
            continue;
        }
        let t = &dumped_song_time(d).unwrap_or(*t);
        game.frame(*t as f64, &mut f);
        for oc in d["components"]["ObstacleController"].as_array().unwrap() {
            if !oc["active"].as_bool().unwrap_or(false) {
                continue;
            }
            let fields = &oc["fields"];
            let (Some(start_offset), Some(len)) = (
                fields["_startTimeOffset"].as_f64(),
                fields["_length"].as_f64(),
            ) else {
                continue;
            };
            let (start_offset, len) = (start_offset as f32, len as f32);
            let pos = v3(&oc["position"]);
            let lv = game.level();
            let best = f
                .obstacles
                .iter()
                .filter(|o| {
                    let ob = &lv.obstacles[o.obstacle as usize];
                    let hjd = lv.movement.at(*t).half_jump_duration;
                    ((ob.time - 0.5 - hjd) - start_offset).abs() < 2e-3
                })
                .min_by(|a, b| {
                    a.position
                        .distance(pos)
                        .total_cmp(&b.position.distance(pos))
                });
            let Some(ours) = best else {
                println!("  {t}: no live wall with start offset {start_offset} (game {pos:?})");
                continue;
            };
            let dp = ours.position.distance(pos);
            let dl = (ours.length - len).abs();
            n += 1;
            max_pos = max_pos.max(dp);
            sum_pos += dp;
            max_len = max_len.max(dl);
            if dp > 1e-4 || dl > 1e-4 {
                println!(
                    "  {t}: wall ours {:?} len {} game {pos:?} len {len} ({dp:.6} m, {dl:.6})",
                    ours.position, ours.length
                );
            }
        }
    }
    println!("lattice vanilla walls: {n} matched, position max {max_pos:.2e} m mean {:.2e}, length max {max_len:.2e} m", sum_pos / n.max(1) as f32);
    assert!(n > 5);
    assert!(max_pos < 2e-3 && max_len < 2e-3);
}

#[test]
fn halloween2_arcs() {
    let score = "35098332.bsor";
    let Some((hash, ch, diff)) = find_hash(score) else {
        return;
    };
    let Some((map, replay)) = load(&hash, &ch, &diff, score) else {
        return;
    };
    let level = Level::new(&map, &replay, &Options::default());
    let mut game = Game::new(level);
    let mut f = FrameState::default();
    let (mut n, mut max_z, mut max_tsh, mut max_int, mut att_mismatch, mut max_att, mut natt) =
        (0, 0.0f32, 0.0f32, 0.0f32, 0, 0.0f32, 0);
    let dirs = [
        "arcdump2-halloween2-vanilla-20261029-114757",
        "arcmesh-halloween2-vanilla-20261029-183004",
    ];
    for (dir, (t, d)) in dirs
        .iter()
        .flat_map(|dir| dumps(dir).into_iter().map(move |x| (*dir, x)))
    {
        let t = &freeze_time(dir, t);
        game.frame(*t as f64, &mut f);
        for m in d["matrices"].as_array().unwrap() {
            if !m["path"]
                .as_str()
                .is_some_and(|p| p.ends_with("Slider_MeshRenderer"))
            {
                continue;
            }
            let r = &m["renderers"][0]["propertyBlock"];
            let Some(tsh) = r["_TimeSinceHeadNoteJump"].as_f64().map(|x| x as f32) else {
                continue;
            };
            let (_, translation) = matrix_rotation(&m["localToWorldMatrix"]);
            let best = f.arcs.iter().min_by(|a, b| {
                (a.time_since_head_jump - tsh)
                    .abs()
                    .total_cmp(&(b.time_since_head_jump - tsh).abs())
            });
            let Some(ours) = best else { continue };
            if (ours.time_since_head_jump - tsh).abs() > 0.01 {
                continue;
            }
            n += 1;
            let dz = ours.position.distance(translation);
            max_z = max_z.max(dz);
            max_tsh = max_tsh.max((ours.time_since_head_jump - tsh).abs());
            let color_a = r["_Color"][3].as_f64().unwrap_or(0.0) as f32;
            max_int = max_int.max((ours.intensity - color_a).abs());
            let mult = r["_SaberAttractionMultiplier"].as_f64().unwrap_or(0.0) as f32;
            if mult != ours.attraction {
                att_mismatch += 1;
            }
            if mult > 0.0 {
                let p = v3(&r["_SaberAttractionPoint"]);
                let da = p.distance(ours.attraction_point);
                max_att = max_att.max(da);
                natt += 1;
                println!(
                    "  {t}: attracted arc tsh {tsh:.4}: point ours {:?} game {p:?} ({da:.4} m)",
                    ours.attraction_point
                );
            }
            println!(
                "  {t}: arc {} tsh ours {:.6} game {tsh:.6}; z ours {:.6} game {:.6}; intensity ours {:.4} game {color_a:.4}; attraction ours {} game {mult}",
                ours.arc, ours.time_since_head_jump, ours.position.z, translation.z, ours.intensity, ours.attraction
            );
        }
    }
    println!(
        "halloween2 vanilla arcs: {n} matched, position max {max_z:.2e} m, time since head jump max {max_tsh:.2e} s, intensity (color alpha) max diff {max_int:.3}, attraction multiplier mismatches {att_mismatch}, attraction point ({natt}) max {max_att:.4} m"
    );
    if n == 0 {
        return;
    }
    assert!(max_z < 2e-3 && max_tsh < 1e-3);
}
