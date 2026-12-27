use crate::clocks::{clock_freezes, frame_dts};
use crate::pcref::Pair;
use bsr_game::Game;
use glam::Vec3;
use serde_json::Value;

use super::try_vec3;

pub fn debris_scan(
    game: &Game,
    pair: &Pair,
    environment: &str,
    frames: &[f32],
    gameclock: Option<&Value>,
    crossing_dts: &[(f64, f32)],
) {
    let settle = pair.captures["settle"].as_u64().unwrap_or(60) as u32;
    let fixed_steps = gameclock.and_then(bsr_game::lights::FixedSteps::from_gameclock);
    let freezes = crate::clocks::probe_freezes(&pair.dir);
    let spawner_with = |interp: Vec<(f32, f32)>| {
        let run_clock = (!frames.is_empty()).then(|| bsr_game::objects::debris::RunClock {
            times: frames.to_vec(),
            freezes: clock_freezes(gameclock),
            dts: frame_dts(gameclock, frames, crossing_dts),
            fixed_steps: fixed_steps.clone().map(|mut f| {
                f.interp = interp.clone();
                f
            }),
        });
        // the harness's IRandom draws, as the renders take them
        bsr_game::objects::debris::NoteDebrisSpawner::lazy(
            game.level(),
            &pair.replay.notes,
            run_clock,
        )
        .with_fixed_random(Some(0.25))
        .with_environment(environment)
        .resolve_all(game.level(), &pair.replay.notes)
    };
    let unity_interp = crate::clocks::rigidbody_interpolation(gameclock, &freezes);
    println!("debris-scan: Rigidbody interpolation at the freezes {unity_interp:?}");
    let dts = frame_dts(gameclock, frames, crossing_dts);
    debris_against_dumps(game, frames, &dts, &freezes, &spawner_with, &unity_interp);
    let spawner = spawner_with(unity_interp);
    debris_against_trace(pair, &spawner);
    let mut states = Vec::new();
    let shots = pair.shots();
    for (k, shot) in shots.iter().enumerate() {
        let t_shot = shot["songTime"].as_f64().unwrap();
        let pose_index = shots[..k]
            .iter()
            .rev()
            .take_while(|state| state["songTime"].as_f64() == Some(t_shot))
            .count() as u32
            + 1;
        let t = frames
            .iter()
            .copied()
            .filter(|&x| x as f64 >= t_shot - 1e-4)
            .fold(f32::INFINITY, f32::min)
            .min((t_shot + 0.1) as f32);
        spawner.frame_frozen(t, (settle + 1) * pose_index, 0.0, &mut states);
        let n_frozen = states.len();
        spawner.frame(t, &mut states);
        println!(
            "debris-scan shot {} t {t_shot}: {} halves live at the crossing, {n_frozen} after the freeze",
            k + 1,
            states.len()
        );
        let matrix = |key: &str| {
            shot[key][0].as_array().map(|m| {
                let v: Vec<f32> = m.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect();
                glam::Mat4::from_cols_slice(&v).transpose()
            })
        };
        let (Some(view), Some(proj)) = (matrix("views"), matrix("projections")) else {
            continue;
        };
        let (width, height) = (
            shot["width"].as_f64().unwrap_or(1920.0) as f32,
            shot["height"].as_f64().unwrap_or(1080.0) as f32,
        );
        for state in &states {
            let position = state.position;
            let clip = proj * view * position.extend(1.0);
            let screen = (clip.w > 0.0).then(|| {
                [
                    (clip.x / clip.w * 0.5 + 0.5) * width,
                    (0.5 - clip.y / clip.w * 0.5) * height,
                ]
            });
            let cut = spawner.cuts().find(|c| c.note == state.note);
            println!(
                "  half note {} (time {:.4}) {} cutout {:.3} at {:.3?} screen {:.0?} delivered {:.4} seen {:.4} ttn {:.3}",
                state.note,
                game.level().notes[state.note as usize].time,
                state.half,
                state.cutout,
                position.to_array(),
                screen,
                cut.map_or(f32::NAN, |c| c.delivered_at),
                cut.map_or(f32::NAN, |c| c.song_time),
                cut.map_or(f32::NAN, |c| c.time_to_next_color_note),
            );
        }
    }
}

/// NoteDebris.Init's inputs and placement, ours against the probe's effect trace (`debris` rows,
/// paired by cut point): the note's position and each half's Init position.
fn debris_against_trace(pair: &Pair, spawner: &bsr_game::objects::debris::NoteDebrisSpawner) {
    let Ok(text) = std::fs::read_to_string(pair.dir.join("probe").join("effecttrace.csv")) else {
        return;
    };
    let csv_vec3 = |value: &str| -> Option<Vec3> {
        let components: Vec<f32> = value.split(';').filter_map(|x| x.parse().ok()).collect();
        (components.len() == 3).then(|| Vec3::new(components[0], components[1], components[2]))
    };
    // kind, frame, dt, 4 empty, cutPoint, cutNormal, positionOffset, rotationOffset, notePos,
    // noteRot, noteScale, debrisPos, debrisRot
    let rows: Vec<(Vec3, Vec3, Vec3, Vec3)> = text
        .lines()
        .filter(|line| line.starts_with("debris,"))
        .filter_map(|line| {
            let fields: Vec<&str> = line.split(',').collect();
            Some((
                csv_vec3(fields.get(7)?)?,
                csv_vec3(fields.get(8)?)?,
                csv_vec3(fields.get(11)?)?,
                csv_vec3(fields.get(14)?)?,
            ))
        })
        .collect();
    let mut note_offsets = Vec::new();
    let mut init_offsets = Vec::new();
    for cut in spawner.cuts() {
        let Some(positions) = spawner.init_positions(cut.note) else {
            continue;
        };
        for (half, normal) in [-cut.cut_normal, cut.cut_normal].into_iter().enumerate() {
            let Some(row) = rows.iter().find(|candidate| {
                candidate.0 == cut.cut_point && (candidate.1 - normal).length() < 1e-5
            }) else {
                continue;
            };
            note_offsets.push(row.2 - cut.note_pos);
            init_offsets.push(row.3 - positions[half]);
        }
    }
    let summary = |name: &str, offsets: &mut Vec<Vec3>| {
        if offsets.is_empty() {
            return;
        }
        let median = |axis: usize, offsets: &mut Vec<Vec3>| {
            offsets.sort_by(|a, b| a[axis].total_cmp(&b[axis]));
            offsets[offsets.len() / 2][axis]
        };
        let max = offsets.iter().map(|v| v.length()).fold(0.0f32, f32::max);
        let medians = [median(0, offsets), median(1, offsets), median(2, offsets)];
        println!(
            "debris-trace {name}: {} halves, game - ours median {medians:.5?}, max |d| {max:.5}",
            offsets.len()
        );
    };
    println!("debris-trace: {} game Inits in the trace", rows.len());
    summary("notePos", &mut note_offsets);
    summary("Init position", &mut init_offsets);
}

/// A dumped NoteDebris (probe Types `NoteDebris`): its position, `_elapsedTime` and `_lifeTime`;
/// with `NoteDebrisSimplePhysics` dumped too, its velocities as the hand-over left them.
struct DumpedHalf {
    position: Vec3,
    rotation: Option<glam::Quat>,
    elapsed: f32,
    life: f32,
    simple: Option<(Vec3, Vec3)>,
}

fn dumped_halves(dump: &Value) -> Vec<DumpedHalf> {
    let simple = dump["components"]["NoteDebrisSimplePhysics"].as_array();
    dump["components"]["NoteDebris"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter(|(_, debris)| debris["active"].as_bool() == Some(true))
        .filter_map(|(i, debris)| {
            let position = try_vec3(&debris["position"])?;
            // the components of one object are dumped at the same index
            let simple = simple
                .and_then(|simple_physics| simple_physics.get(i))
                .filter(|simple_physics| try_vec3(&simple_physics["position"]) == Some(position))
                .and_then(|simple_physics| {
                    Some((
                        try_vec3(&simple_physics["fields"]["_currentLinearVelocity"])?,
                        try_vec3(&simple_physics["fields"]["_currentAngularVelocityDegrees"])?,
                    ))
                });
            Some(DumpedHalf {
                position,
                // Quaternion.Euler: z, then x, then y
                rotation: try_vec3(&debris["euler"]).map(|e| {
                    glam::Quat::from_euler(
                        glam::EulerRot::YXZ,
                        e.y.to_radians(),
                        e.x.to_radians(),
                        e.z.to_radians(),
                    )
                }),
                elapsed: debris["fields"]["_elapsedTime"].as_f64()? as f32,
                life: debris["fields"]["_lifeTime"].as_f64()? as f32,
                simple,
            })
        })
        .collect()
}

/// Our halves against the run's dumped ones at each freeze, paired greedily by distance within
/// the same lifetime: the distances for a few interpolation factors, then each pair.
fn debris_against_dumps(
    game: &Game,
    frames: &[f32],
    dts: &[f32],
    freezes: &[(f64, Value)],
    spawner_with: &dyn Fn(Vec<(f32, f32)>) -> bsr_game::objects::debris::NoteDebrisSpawner,
    unity_interp: &[(f32, f32)],
) {
    let dumps: Vec<(f32, Vec<DumpedHalf>)> = freezes
        .iter()
        .map(|(t, d)| (*t as f32, dumped_halves(d)))
        .filter(|(_, h)| !h.is_empty())
        .collect();
    if dumps.is_empty() {
        return;
    }
    let helper: Vec<(f32, f32)> = freezes
        .iter()
        .filter_map(|(t, d)| {
            Some((
                *t as f32,
                d["timeHelper"][0]["interpolationFactor"].as_f64()? as f32,
            ))
        })
        .collect();
    let constant = |a: f32| dumps.iter().map(|(t, _)| (*t, a)).collect::<Vec<_>>();
    let candidates = [
        ("Rigidbody (Time.time - fixedTime)", unity_interp.to_vec()),
        ("TimeHelper.InterpolationFactor", helper),
        ("0", constant(0.0)),
        ("0.5", constant(0.5)),
        ("1", constant(1.0)),
    ];
    let frame_at = |capture: f32| {
        frames
            .iter()
            .copied()
            .filter(|&x| x >= capture - 1e-4)
            .fold(f32::INFINITY, f32::min)
            .min(capture + 0.1)
    };
    let life_of = |spawner: &bsr_game::objects::debris::NoteDebrisSpawner, note: u32| {
        spawner
            .cuts()
            .find(|c| c.note == note)
            .map_or(f32::NAN, |c| {
                (c.time_to_next_color_note + 0.05).clamp(0.2, 2.0)
            })
    };
    let delivered_of = |spawner: &bsr_game::objects::debris::NoteDebrisSpawner, note: u32| {
        spawner
            .cuts()
            .find(|c| c.note == note)
            .map_or(f32::NAN, |c| c.delivered_at)
    };
    // NoteDebris counts deltaTime from the frame after the Init through the crossing frame, whose
    // deltaTime the probe's trim of the song step leaves whole; a hitch's deltaTime outruns the
    // song
    let time_scale = game.level().replay.time_scale.max(1e-3);
    let elapsed_between = |delivered: f32, at: f32| -> f32 {
        let (lo, hi) = (
            frames.partition_point(|&t| t <= delivered),
            frames.partition_point(|&t| t <= at),
        );
        (lo..hi)
            .map(|k| match dts.get(k) {
                Some(&dt) if dt.is_finite() => dt,
                _ => (frames[k] - frames[k.saturating_sub(1)]) / time_scale,
            })
            .sum()
    };
    let mut states = Vec::new();
    let mut initial = Vec::new();
    for (k, (name, interp)) in candidates.iter().enumerate() {
        let spawner = spawner_with(interp.clone());
        let mut line = format!("debris vs dumps, factor {name}:");
        for (capture, game_halves) in &dumps {
            let at = frame_at(*capture);
            // the dump follows frozen frames: a half whose elapsed time reached its life is gone
            spawner.frame_frozen(at, 1, 0.0, &mut states);
            // the probe drops a frame whose song time did not advance (an ATSC stall) with its
            // deltaTime: a half living through one counts a frame more than our sum
            let mut pairs: Vec<(bool, f32, usize, usize)> = Vec::new();
            for (i, state) in states.iter().enumerate() {
                let life = life_of(&spawner, state.note);
                let elapsed = elapsed_between(delivered_of(&spawner, state.note), at);
                for (j, game_half) in game_halves.iter().enumerate() {
                    let gap = game_half.elapsed - elapsed;
                    if (game_half.life - life).abs() < 1e-3 && gap > -0.0125 && gap < 0.0375 {
                        pairs.push((
                            gap.abs() >= 0.0125,
                            state.position.distance(game_half.position),
                            i,
                            j,
                        ));
                    }
                }
            }
            pairs.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
            let (mut ours_used, mut game_used) =
                (vec![false; states.len()], vec![false; game_halves.len()]);
            let mut matched = Vec::new();
            for (_, d, i, j) in pairs {
                if !ours_used[i] && !game_used[j] {
                    ours_used[i] = true;
                    game_used[j] = true;
                    matched.push((d, i, j));
                }
            }
            let mut distances: Vec<f32> = matched.iter().map(|m| m.0).collect();
            distances.sort_by(f32::total_cmp);
            let median = distances
                .get(distances.len() / 2)
                .copied()
                .unwrap_or(f32::NAN);
            line += &format!(
                " t {capture}: {} of {} ours / {} game paired, median {:.4} m, under 2 cm {};",
                matched.len(),
                states.len(),
                game_halves.len(),
                median,
                distances.iter().filter(|&&d| d < 0.02).count()
            );
            if k == 0 {
                matched.sort_by_key(|m| (states[m.1].note, states[m.1].half));
                for (d, i, j) in &matched {
                    let (state, game_half) = (&states[*i], &game_halves[*j]);
                    let life = life_of(&spawner, state.note);
                    let delivered = delivered_of(&spawner, state.note);
                    spawner.frame(delivered, &mut initial);
                    let start = initial
                        .iter()
                        .find(|h| h.note == state.note && h.half == state.half)
                        .map_or(Vec3::NAN, |h| h.position);
                    // the offset along our path from the Init: the share the game's half lacks
                    let moved = state.position - start;
                    let off = game_half.position - state.position;
                    let behind = -off.dot(moved) / moved.length_squared();
                    let across = (off + moved * behind).length();
                    println!(
                        "  t {capture} half note {} (time {:.4}) {}: ours {:.4?} game {:.4?} off {:.4} m, behind {:.3} of {:.3} m moved, across {:.4}; elapsed game {:.4} life {:.3}, delivered {:.4}",
                        state.note,
                        game.level().notes[state.note as usize].time,
                        state.half,
                        state.position.to_array(),
                        game_half.position.to_array(),
                        d,
                        behind,
                        moved.length(),
                        across,
                        game_half.elapsed,
                        life,
                        delivered
                    );
                    if let Some(game_rotation) = game_half.rotation {
                        let (_, ours, _) = state.world.to_scale_rotation_translation();
                        let euler = |q: glam::Quat| {
                            let (y, x, z) = q.to_euler(glam::EulerRot::YXZ);
                            [x.to_degrees(), y.to_degrees(), z.to_degrees()]
                        };
                        println!(
                            "    rotation ours {:.2?} game {:.2?}: {:.2} deg apart",
                            euler(ours),
                            euler(game_rotation),
                            ours.angle_between(game_rotation).to_degrees()
                        );
                    }
                    let init = spawner
                        .init_velocities(state.note)
                        .map(|init_velocity| init_velocity[state.half as usize]);
                    if let (
                        Some((init_velocity, init_angular)),
                        Some((game_velocity, game_angular)),
                    ) = (init, game_half.simple)
                    {
                        // x and z hold the Init force through the simple phase; y gains g per
                        // second
                        let flat = |a: Vec3| Vec3::new(a.x, 0.0, a.z);
                        println!(
                            "    init velocity ours {:.4?} game at hand-over {:.4?}: horizontal off {:.4} of {:.4} m/s, simple time from y {:.4} s; angular ours {:.3?} game {:.3?} off {:.3} deg/s",
                            init_velocity.to_array(),
                            game_velocity.to_array(),
                            flat(game_velocity - init_velocity).length(),
                            flat(init_velocity).length(),
                            (game_velocity.y - init_velocity.y) / -9.81,
                            init_angular.to_array(),
                            game_angular.to_array(),
                            (game_angular - init_angular).length(),
                        );
                    }
                }
                for (i, state) in states.iter().enumerate().filter(|(i, _)| !ours_used[*i]) {
                    let delivered = delivered_of(&spawner, state.note);
                    println!(
                        "  t {capture} unpaired ours: half {i} note {} {} life {:.3} elapsed {:.4} at {:.4?}",
                        state.note,
                        state.half,
                        life_of(&spawner, state.note),
                        elapsed_between(delivered, at),
                        state.position.to_array()
                    );
                }
                for (j, game_half) in game_halves
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| !game_used[*j])
                {
                    println!(
                        "  t {capture} unpaired game: half {j} life {:.3} elapsed {:.4} at {:.4?}",
                        game_half.life,
                        game_half.elapsed,
                        game_half.position.to_array()
                    );
                }
            }
        }
        println!("{line}");
    }
}
