use crate::clocks::{clock_freezes, frame_dts};
use crate::pcref::Pair;
use crate::readback::{mean_diff, read_rgba};
use crate::shots::{Capture, Shots};
use bsr_game::{FrameState, Game, LightFrame, LightShow};
use glam::Vec3;
use serde_json::Value;
use std::collections::BTreeMap;

const SPLIT_ALL: &str = "cubes+arrows+glows+bombs+walls+arcs+sabers+debris+beateffect+trails+shockwave+sparkles+beatlines";

pub fn fx(show: &mut LightShow, pack: &bsr_pack::Pack, shots: &[Value], scan: Option<&str>) {
    let fx = show.rig().fx.clone();
    let mut by: BTreeMap<String, Vec<String>> = Default::default();
    for f in &fx {
        let name = pack
            .nodes
            .get(f.target.node as usize)
            .map_or("?", |n| n.name.as_str());
        by.entry(format!("{:?} {:?}", f.kind, f.property))
            .or_default()
            .push(format!("{name}#{}", f.target.instance));
    }
    for (k, v) in &by {
        println!(
            "fx {k}: {} targets, e.g. {:?}",
            v.len(),
            &v[..v.len().min(4)]
        );
    }
    let mut lf = LightFrame::default();
    if let Some(kind) = scan {
        let mut last = String::new();
        let mut t = 0.0;
        while t < 600.0 {
            show.frame(t, &mut lf);
            let (mut mn, mut mx) = (f32::MAX, f32::MIN);
            for (i, f) in fx.iter().enumerate() {
                if format!("{:?}", f.kind).contains(kind) {
                    mn = mn.min(lf.fx[i][0]);
                    mx = mx.max(lf.fx[i][0]);
                }
            }
            let now = format!("{mn:.2}..{mx:.2}");
            if now != last {
                println!("  t {t:.2}: {kind} {now}");
                last = now;
            }
            t += 0.25;
        }
        return;
    }
    for shot in shots {
        let t = shot["songTime"].as_f64().unwrap();
        show.frame(t, &mut lf);
        let mut vals: BTreeMap<String, Vec<f32>> = Default::default();
        for (i, f) in fx.iter().enumerate() {
            vals.entry(format!("{:?} {:?}", f.kind, f.property))
                .or_default()
                .push(lf.fx[i][0]);
        }
        for (k, v) in &vals {
            let (mn, mx) = v
                .iter()
                .fold((f32::MAX, f32::MIN), |a, &x| (a.0.min(x), a.1.max(x)));
            println!("  t {t}: {k} values {mn:.3}..{mx:.3}");
        }
    }
}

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
    let freezes = crate::clocks::probe_freezes(&pair.run_dir);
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
            .take_while(|s| s["songTime"].as_f64() == Some(t_shot))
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
        for s in &states {
            let p = s.position;
            let clip = proj * view * p.extend(1.0);
            let screen = (clip.w > 0.0).then(|| {
                [
                    (clip.x / clip.w * 0.5 + 0.5) * width,
                    (0.5 - clip.y / clip.w * 0.5) * height,
                ]
            });
            let cut = spawner.cuts().find(|c| c.note == s.note);
            println!(
                "  half note {} (time {:.4}) {} cutout {:.3} at {:.3?} screen {:.0?} delivered {:.4} seen {:.4} ttn {:.3}",
                s.note,
                game.level().notes[s.note as usize].time,
                s.half,
                s.cutout,
                p.to_array(),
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
    let v3 = |s: &str| -> Option<Vec3> {
        let c: Vec<f32> = s.split(';').filter_map(|x| x.parse().ok()).collect();
        (c.len() == 3).then(|| Vec3::new(c[0], c[1], c[2]))
    };
    // kind, frame, dt, 4 empty, cutPoint, cutNormal, positionOffset, rotationOffset, notePos,
    // noteRot, noteScale, debrisPos, debrisRot
    let rows: Vec<(Vec3, Vec3, Vec3, Vec3)> = text
        .lines()
        .filter(|l| l.starts_with("debris,"))
        .filter_map(|l| {
            let f: Vec<&str> = l.split(',').collect();
            Some((
                v3(f.get(7)?)?,
                v3(f.get(8)?)?,
                v3(f.get(11)?)?,
                v3(f.get(14)?)?,
            ))
        })
        .collect();
    let mut note_d = Vec::new();
    let mut init_d = Vec::new();
    for c in spawner.cuts() {
        let Some(positions) = spawner.init_positions(c.note) else {
            continue;
        };
        for (half, normal) in [-c.cut_normal, c.cut_normal].into_iter().enumerate() {
            let Some(row) = rows
                .iter()
                .find(|r| r.0 == c.cut_point && (r.1 - normal).length() < 1e-5)
            else {
                continue;
            };
            note_d.push(row.2 - c.note_pos);
            init_d.push(row.3 - positions[half]);
        }
    }
    let summary = |name: &str, d: &mut Vec<Vec3>| {
        if d.is_empty() {
            return;
        }
        let median = |axis: usize, d: &mut Vec<Vec3>| {
            d.sort_by(|a, b| a[axis].total_cmp(&b[axis]));
            d[d.len() / 2][axis]
        };
        let max = d.iter().map(|v| v.length()).fold(0.0f32, f32::max);
        let m = [median(0, d), median(1, d), median(2, d)];
        println!(
            "debris-trace {name}: {} halves, game - ours median {m:.5?}, max |d| {max:.5}",
            d.len()
        );
    };
    println!("debris-trace: {} game Inits in the trace", rows.len());
    summary("notePos", &mut note_d);
    summary("Init position", &mut init_d);
}

/// The cut sparkles at each probe freeze against WebParityProbe's ParticleSystem dumps, particle by
/// particle in the game's array order (positions in simulation space, base velocities, ages,
/// lifetimes, colors). With `pairs`, the first dumped particles are also paired with ours by age
/// and start lifetime, and their shape stream searched for the offset that places them.
pub fn sparkles_scan(
    game: &Game,
    pair: &Pair,
    frames: &[f32],
    gameclock: Option<&Value>,
    crossing_dts: &[(f64, f32)],
    colors: bsr_engine::objects::colors::ObjectColors,
    pairs: bool,
) {
    use bsr_engine::objects::cut_sparks::{CutSparks, SparkSystem};
    let level = game.level();
    let notes = &pair.replay.notes;
    let freezes = clock_freezes(gameclock);
    let dts = frame_dts(gameclock, frames, crossing_dts);
    let timeline = bsr_engine::objects::shockwave::Timeline {
        times: frames,
        dts: Some(&dts),
        freezes: &freezes,
        run_clock: true,
    };
    let mut debris = bsr_game::objects::debris::NoteDebrisSpawner::lazy(
        level,
        notes,
        Some(bsr_game::objects::debris::RunClock {
            times: frames.to_vec(),
            freezes: freezes.clone(),
            dts: dts.clone(),
            fixed_steps: gameclock.and_then(bsr_game::lights::FixedSteps::from_gameclock),
        }),
    )
    .with_fixed_random(Some(0.25));
    let repeats = crate::clocks::frame_repeats(gameclock, frames);
    if !repeats.is_empty() {
        println!(
            "sparkles-scan: {} repeated frames (song time held), {:.4} s",
            repeats.len(),
            repeats.iter().map(|r| r.1).sum::<f32>()
        );
    }
    let mut sparks = CutSparks::new(level, notes, &timeline, &repeats, colors);
    let systems = [
        (
            SparkSystem::Direction,
            "NoteCutParticlesEffect/DirectionSparkles",
        ),
        (
            SparkSystem::Explosion,
            "NoteCutParticlesEffect/ExplosionSparkles",
        ),
        (SparkSystem::Bomb, "BombExplosionEffect/ExplosionSparkles"),
    ];
    let vec3 = |v: &Value| -> Vec3 {
        Vec3::new(
            v[0].as_f64().unwrap_or(f64::NAN) as f32,
            v[1].as_f64().unwrap_or(f64::NAN) as f32,
            v[2].as_f64().unwrap_or(f64::NAN) as f32,
        )
    };
    for (t, dump) in crate::clocks::probe_freezes(&pair.run_dir) {
        // the crossing's own frame: another can sit within a millisecond before it
        let Some(k) = (0..frames.len())
            .filter(|&i| (f64::from(frames[i]) - t).abs() < 1e-3)
            .min_by(|&a, &b| {
                (f64::from(frames[a]) - t)
                    .abs()
                    .total_cmp(&(f64::from(frames[b]) - t).abs())
            })
        else {
            println!("sparkles-scan t {t}: no run frame");
            continue;
        };
        let grid_times = sparks.frame_times().to_vec();
        let run_frame = k;
        let k = sparks.grid_frame(run_frame).unwrap_or(run_frame);
        sparks.take_cuts(level, notes, &mut debris, k);
        println!(
            "sparkles-scan t {t}: frame {run_frame} ({}), systems frame {k}, dt {}",
            frames[run_frame], dts[run_frame]
        );
        for (system, path) in systems {
            let entry = dump["components"]["ParticleSystem"]
                .as_array()
                .and_then(|a| {
                    a.iter()
                        .find(|e| e["path"].as_str().is_some_and(|p| p.ends_with(path)))
                });
            let Some(entry) = entry else {
                println!("  {path}: not dumped");
                continue;
            };
            let list = entry["particles"]["list"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let game_count = entry["particles"]["particleCount"].as_u64().unwrap_or(0);
            let s = sparks.system(system);
            let count = s.census_count(k);
            let ours = s.ordered_at(k);
            let emitted = s.emits().iter().filter(|e| e.frame <= k).count();
            let capped: Vec<usize> = (0..emitted)
                .filter(|&i| {
                    let requested = s.emits()[i].count;
                    s.record(i).is_some_and(|r| r.accepted < requested)
                })
                .collect();
            if let Some(&first) = capped.first() {
                println!(
                    "  {path}: {} of {emitted} emits capped by max particles, the first at {}",
                    capped.len(),
                    grid_times[s.emits()[first].frame]
                );
            }
            let (mut pos, mut vel, mut age, mut life, mut color_off) = (0f32, 0f32, 0f32, 0f32, 0);
            let mut shown = 0;
            for (i, (g, p)) in list.iter().zip(&ours).enumerate() {
                let local = vec3(&g["localPos"]);
                let dp = (local - Vec3::from_array(p.position)).abs().max_element();
                let dv = (vec3(&g["vel"]) - Vec3::from_array(p.velocity))
                    .abs()
                    .max_element();
                let da = (g["age"].as_f64().unwrap_or(f64::NAN) as f32 - p.age()).abs();
                let dl = (g["life"].as_f64().unwrap_or(f64::NAN) as f32 - p.lifetime).abs();
                let ours_color = s.color(p);
                let game_color: Vec<i32> = (0..4)
                    .map(|c| (g["color"][c].as_f64().unwrap_or(-1.0) * 255.0).round() as i32)
                    .collect();
                let off = game_color
                    .iter()
                    .zip(ours_color)
                    .any(|(&a, b)| (a - i32::from(b)).abs() > 1);
                pos = pos.max(dp);
                vel = vel.max(dv);
                age = age.max(da);
                life = life.max(dl);
                color_off += usize::from(off);
                if (dp > 1e-3 || dv > 1e-3 || da > 1e-3 || dl > 1e-3 || off) && shown < 4 {
                    shown += 1;
                    println!(
                        "    #{i} emit {} index {}: pos {:?} vs {:?}, vel {:?} vs {:?}, age {} vs {}, life {} vs {}, color {game_color:?} vs {ours_color:?}",
                        p.emit,
                        p.index,
                        local.to_array(),
                        p.position,
                        vec3(&g["vel"]).to_array(),
                        p.velocity,
                        g["age"],
                        p.age(),
                        g["life"],
                        p.lifetime,
                    );
                }
            }
            println!(
                "  {path}: game {game_count} (listed {}), ours {count} (simulated {}); max |d| pos {pos:.2e} vel {vel:.2e} age {age:.2e} life {life:.2e}, colors off by > 1: {color_off}",
                list.len(),
                ours.len()
            );
            // each listed particle's nearest of ours, whatever the array order
            let mut matched = 0;
            for (i, g) in list.iter().enumerate() {
                let local = vec3(&g["localPos"]);
                let game_life = g["life"].as_f64().unwrap_or(f64::NAN) as f32;
                let game_age = g["age"].as_f64().unwrap_or(f64::NAN) as f32;
                let best = ours
                    .iter()
                    .map(|p| {
                        let d = (local - Vec3::from_array(p.position)).length()
                            + (game_life - p.lifetime).abs()
                            + (game_age - p.age()).abs();
                        (d, p)
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                let Some((d, p)) = best else { continue };
                let dv = (vec3(&g["vel"]) - Vec3::from_array(p.velocity))
                    .abs()
                    .max_element();
                if d < 2e-3 && dv < 2e-3 {
                    matched += 1;
                } else if i < 6 {
                    println!(
                        "    nearest to #{i} (age {game_age} life {game_life}): emit {} index {} at {d:.3e}, age {} life {}, vel off {dv:.3e}",
                        p.emit,
                        p.index,
                        p.age(),
                        p.lifetime
                    );
                }
            }
            println!("    {matched} of {} listed match one of ours", list.len());
            if pairs {
                // the same particle by its age and start lifetime
                for (i, g) in list.iter().enumerate().take(12) {
                    let game_life = g["life"].as_f64().unwrap_or(f64::NAN) as f32;
                    let game_age = g["age"].as_f64().unwrap_or(f64::NAN) as f32;
                    let same: Vec<_> = ours
                        .iter()
                        .filter(|p| {
                            (game_life - p.lifetime).abs() < 6e-5
                                && (game_age - p.age()).abs() < 2e-3
                        })
                        .collect();
                    let local = vec3(&g["localPos"]);
                    let vel = vec3(&g["vel"]);
                    for p in same {
                        println!(
                            "    pair #{i} age {game_age} life {game_life}: emit {} index {}, pos {:?} off {:?}, vel {:?} off {:?}",
                            p.emit,
                            p.index,
                            local.to_array(),
                            (local - Vec3::from_array(p.position)).to_array(),
                            vel.to_array(),
                            (vel - Vec3::from_array(p.velocity)).to_array(),
                        );
                        let base = s.shape_draws_before(p.emit as usize);
                        let mut best = (f32::MAX, 0isize);
                        let mut at_zero = f32::NAN;
                        for delta in -3000isize..=3000 {
                            let Some(draws) = base.checked_add_signed(delta) else {
                                continue;
                            };
                            let Some(q) =
                                s.particle_with_shape_draws(p.emit as usize, p.index, draws, k)
                            else {
                                continue;
                            };
                            let d = (local - Vec3::from_array(q.position)).length()
                                + (vel - Vec3::from_array(q.velocity)).length();
                            if delta == 0 {
                                at_zero = d;
                            }
                            if d < best.0 {
                                best = (d, delta);
                            }
                        }
                        let (before, accepted) = s
                            .record(p.emit as usize)
                            .map_or((0, 0), |r| (r.count_before, r.accepted));
                        let e = &s.emits()[p.emit as usize];
                        println!(
                            "      emit frame {} count {} alive before {before} accepted {accepted}; shape stream {base} draws in: |d pos| + |d vel| {at_zero:.3e}, best {:+} draws at {:.3e}",
                            e.frame, e.count, best.1, best.0
                        );
                    }
                }
            }
        }
        bomb_debris_against_dump(&dump, &mut sparks, k, pairs);
    }
    census_against_trace(pair, &mut sparks);
}

/// BombExplosionEffect/DebrisPS against a freeze dump, simulated with the run's seed (its
/// SetParticleSystemSeed takes Environment.TickCount): each listed particle by its random seed.
fn bomb_debris_against_dump(
    dump: &Value,
    sparks: &mut bsr_engine::objects::cut_sparks::CutSparks,
    frame: usize,
    pairs: bool,
) {
    let Some(particles) = crate::particles::bomb_debris_entry(dump).map(|e| &e["particles"]) else {
        println!("  DebrisPS: not dumped");
        return;
    };
    let Some(seed) = particles["randomSeed"].as_u64() else {
        println!("  DebrisPS: no randomSeed");
        return;
    };
    sparks.set_bomb_debris_seed(seed as u32);
    let system = sparks.bomb_debris();
    let count = system.census_count(frame);
    let ours = system.ordered_at(frame);
    let list = particles["list"].as_array().cloned().unwrap_or_default();
    let number = |v: &Value| v.as_f64().unwrap_or(f64::NAN) as f32;
    let vec3 = |v: &Value| Vec3::new(number(&v[0]), number(&v[1]), number(&v[2]));
    // Unity's Euler angles in degrees, wrapped
    let angle_off = |a: f32, b: f32| (a - b + 180.0).rem_euclid(360.0) - 180.0;
    let (mut pos, mut vel, mut age, mut life, mut rot, mut size, mut matched) =
        (0f32, 0f32, 0f32, 0f32, 0f32, 0f32, 0);
    let mut shown = 0;
    for g in &list {
        let game_seed = g["seed"].as_u64().unwrap_or(u64::MAX);
        let Some(p) = ours.iter().find(|p| u64::from(p.random_seed) == game_seed) else {
            if shown < 4 {
                shown += 1;
                println!("    seed {game_seed}: none of ours");
            }
            continue;
        };
        matched += 1;
        let game_rot = vec3(&g["rot3R"]);
        let our_rot = Vec3::from_array(p.rotation).map(f32::to_degrees);
        let dp = (vec3(&g["posR"]) - Vec3::from_array(p.position))
            .abs()
            .max_element();
        let dv = (vec3(&g["velR"]) - Vec3::from_array(p.velocity))
            .abs()
            .max_element();
        // "age" is rounded to 0.1 ms
        let game_age = number(&g["startLife"]) - number(&g["remaining"]);
        let da = (game_age - p.age()).abs();
        let dl = (number(&g["startLife"]) - p.lifetime).abs();
        let dr = (0..3)
            .map(|i| angle_off(game_rot[i], our_rot[i]).abs())
            .fold(0f32, f32::max);
        let ds = (number(&g["size3"][0]) - system.size(p)).abs();
        if pairs {
            // the start directions in the shape's frame (gravity along y only), as the point on
            // the cone's unit disc they lean out through
            let shape_frame = glam::Quat::from_rotation_x(30f32.to_radians());
            let disc = |v: Vec3, age: f32| {
                let d = shape_frame * (v + Vec3::Y * 9.81 * age);
                let t = 70f32.to_radians().tan();
                [d.x / d.z / t, d.y / d.z / t]
            };
            let game_disc = disc(vec3(&g["velR"]), game_age);
            let our_disc = disc(Vec3::from_array(p.velocity), p.age());
            // the start offsets' difference (x and z exact; y's gravity terms cancel), on the disc
            let start = |pos: Vec3, vel: Vec3, age: f32| pos - vel * age;
            let offset = shape_frame
                * (start(vec3(&g["posR"]), vec3(&g["velR"]), game_age)
                    - start(
                        Vec3::from_array(p.position),
                        Vec3::from_array(p.velocity),
                        p.age(),
                    ))
                / 0.02;
            println!(
                "    seed {game_seed}: start direction's disc point game {game_disc:?} ours {our_disc:?}, d ({:+.5}, {:+.5}); start offset d ({:+.5}, {:+.5}, {:+.5}); speed game {} ours {}",
                game_disc[0] - our_disc[0],
                game_disc[1] - our_disc[1],
                offset.x,
                offset.y,
                offset.z,
                (vec3(&g["velR"]) + Vec3::Y * 9.81 * game_age).length(),
                (Vec3::from_array(p.velocity) + Vec3::Y * 9.81 * p.age()).length(),
            );
        }
        if (dp > 1e-3 || dv > 1e-3 || dr > 0.1 || ds > 1e-3) && shown < 4 {
            shown += 1;
            println!(
                "    seed {game_seed} emit {} index {}: pos {:?} vs {:?}, vel {:?} vs {:?}, rot3 {:?} vs {:?}, size {} vs {}",
                p.emit,
                p.index,
                vec3(&g["posR"]).to_array(),
                p.position,
                vec3(&g["velR"]).to_array(),
                p.velocity,
                game_rot.to_array(),
                our_rot.to_array(),
                g["size3"][0],
                system.size(p),
            );
        }
        pos = pos.max(dp);
        vel = vel.max(dv);
        age = age.max(da);
        life = life.max(dl);
        rot = rot.max(dr);
        size = size.max(ds);
    }
    println!(
        "  DebrisPS (seed {seed}): game {} (listed {}), ours {count}; {matched} by seed, max |d| pos {pos:.2e} vel {vel:.2e} age {age:.2e} life {life:.2e} rot3 {rot:.2e} deg size {size:.2e}",
        particles["particleCount"],
        list.len(),
    );
}

/// Each emit's particle count before it and the count it let in, ours against the probe's effect
/// trace (`sparkles` rows: NoteCutParticlesEffect.SpawnParticles; `bombcounts`: SpawnExplosion).
fn census_against_trace(pair: &Pair, sparks: &mut bsr_engine::objects::cut_sparks::CutSparks) {
    use bsr_engine::objects::cut_sparks::SparkSystem;
    let frames = sparks.frame_times().to_vec();
    let Ok(text) = std::fs::read_to_string(pair.dir.join("probe").join("effecttrace.csv")) else {
        return;
    };
    let mut note_rows = Vec::new();
    let mut bomb_rows = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split(',').collect();
        let num = |i: usize| f.get(i).and_then(|s| s.parse::<i64>().ok());
        match f.first() {
            // kind, frame, dt, sparkles, explosion, before, after, before, after, lifetime x
            Some(&"sparkles") => {
                if let (Some(frame), Some(b0), Some(a0), Some(b1), Some(a1)) =
                    (num(1), num(5), num(6), num(7), num(8))
                {
                    note_rows.push((frame, [(b0, a0 - b0), (b1, a1 - b1)]));
                }
            }
            Some(&"bombcounts") => {
                if let (Some(frame), Some(b0), Some(a0)) = (num(1), num(3), num(4)) {
                    bomb_rows.push((frame, [(b0, a0 - b0)]));
                }
            }
            _ => {}
        }
    }
    let systems: [(SparkSystem, &str, Vec<(i64, (i64, i64))>); 3] = [
        (
            SparkSystem::Direction,
            "DirectionSparkles",
            note_rows.iter().map(|r| (r.0, r.1[0])).collect(),
        ),
        (
            SparkSystem::Explosion,
            "ExplosionSparkles",
            note_rows.iter().map(|r| (r.0, r.1[1])).collect(),
        ),
        (
            SparkSystem::Bomb,
            "BombExplosionEffect/ExplosionSparkles",
            bomb_rows.iter().map(|r| (r.0, r.1[0])).collect(),
        ),
    ];
    for (system, name, game) in systems {
        if game.is_empty() {
            continue;
        }
        let s = sparks.system(system);
        let last = frames.len().saturating_sub(1);
        s.census_count(last);
        let ours: Vec<(usize, u32, u32)> = (0..s.emits().len())
            .filter_map(|i| {
                let frame = s.emits()[i].frame;
                s.record(i).map(|r| (frame, r.count_before, r.accepted))
            })
            .collect();
        let mut first_off = None;
        let mut off = 0;
        for (i, ((game_frame, (before, accepted)), (frame, our_before, our_accepted))) in
            game.iter().zip(&ours).enumerate()
        {
            if i64::from(*our_before) != *before || i64::from(*our_accepted) != *accepted {
                off += 1;
                if first_off.is_none() {
                    first_off = Some(i);
                }
                if off <= 8 {
                    println!(
                        "census {name} emit {i}: game frame {game_frame} before {before} accepted {accepted}; ours frame {frame} ({}) before {our_before} accepted {our_accepted}",
                        frames.get(*frame).copied().unwrap_or(f32::NAN)
                    );
                }
            }
        }
        println!(
            "census {name}: {} game emits, {} ours, {off} differ, the first at {first_off:?}",
            game.len(),
            ours.len()
        );
    }
}

/// A dumped NoteDebris (probe Types `NoteDebris`): its transform's position, `_elapsedTime` and `_lifeTime`;
/// with `NoteDebrisSimplePhysics` also dumped, its velocities as the hand-over left them.
struct DumpedHalf {
    position: Vec3,
    elapsed: f32,
    life: f32,
    simple: Option<(Vec3, Vec3)>,
}

fn dumped_halves(dump: &Value) -> Vec<DumpedHalf> {
    let v3 = |v: &Value| {
        Some(Vec3::new(
            v[0].as_f64()? as f32,
            v[1].as_f64()? as f32,
            v[2].as_f64()? as f32,
        ))
    };
    let simple = dump["components"]["NoteDebrisSimplePhysics"].as_array();
    dump["components"]["NoteDebris"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter(|(_, d)| d["active"].as_bool() == Some(true))
        .filter_map(|(i, d)| {
            let position = v3(&d["position"])?;
            // the components of one object are dumped at the same index
            let simple = simple
                .and_then(|s| s.get(i))
                .filter(|s| v3(&s["position"]) == Some(position))
                .and_then(|s| {
                    Some((
                        v3(&s["fields"]["_currentLinearVelocity"])?,
                        v3(&s["fields"]["_currentAngularVelocityDegrees"])?,
                    ))
                });
            Some(DumpedHalf {
                position,
                elapsed: d["fields"]["_elapsedTime"].as_f64()? as f32,
                life: d["fields"]["_lifeTime"].as_f64()? as f32,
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
    // deltaTime the probe's trim of the song step leaves whole; a hitch's deltaTime outruns the song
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
            // the probe drops a frame whose song time did not advance (an ATSC stall) with its deltaTime: a
            // half living through one counts a frame more than our sum
            let mut pairs: Vec<(bool, f32, usize, usize)> = Vec::new();
            for (i, s) in states.iter().enumerate() {
                let life = life_of(&spawner, s.note);
                let elapsed = elapsed_between(delivered_of(&spawner, s.note), at);
                for (j, g) in game_halves.iter().enumerate() {
                    let gap = g.elapsed - elapsed;
                    if (g.life - life).abs() < 1e-3 && gap > -0.0125 && gap < 0.0375 {
                        pairs.push((gap.abs() >= 0.0125, s.position.distance(g.position), i, j));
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
                    let (s, g) = (&states[*i], &game_halves[*j]);
                    let life = life_of(&spawner, s.note);
                    let delivered = delivered_of(&spawner, s.note);
                    spawner.frame(delivered, &mut initial);
                    let start = initial
                        .iter()
                        .find(|h| h.note == s.note && h.half == s.half)
                        .map_or(Vec3::NAN, |h| h.position);
                    // the offset along our own path from the Init: the share of it the game's half lacks
                    let moved = s.position - start;
                    let off = g.position - s.position;
                    let behind = -off.dot(moved) / moved.length_squared();
                    let across = (off + moved * behind).length();
                    println!(
                        "  t {capture} half note {} (time {:.4}) {}: ours {:.4?} game {:.4?} off {:.4} m, behind {:.3} of {:.3} m moved, across {:.4}; elapsed game {:.4} life {:.3}, delivered {:.4}",
                        s.note,
                        game.level().notes[s.note as usize].time,
                        s.half,
                        s.position.to_array(),
                        g.position.to_array(),
                        d,
                        behind,
                        moved.length(),
                        across,
                        g.elapsed,
                        life,
                        delivered
                    );
                    let init = spawner.init_velocities(s.note).map(|v| v[s.half as usize]);
                    if let (Some((v, w)), Some((gv, gw))) = (init, g.simple) {
                        // x and z hold the Init force through the simple phase; y has gained g per second
                        let flat = |a: Vec3| Vec3::new(a.x, 0.0, a.z);
                        println!(
                            "    init velocity ours {:.4?} game at hand-over {:.4?}: horizontal off {:.4} of {:.4} m/s, simple time from y {:.4} s; angular ours {:.3?} game {:.3?} off {:.3} deg/s",
                            v.to_array(),
                            gv.to_array(),
                            flat(gv - v).length(),
                            flat(v).length(),
                            (gv.y - v.y) / -9.81,
                            w.to_array(),
                            gw.to_array(),
                            (gw - w).length(),
                        );
                    }
                }
                for (i, s) in states.iter().enumerate().filter(|(i, _)| !ours_used[*i]) {
                    let delivered = delivered_of(&spawner, s.note);
                    println!(
                        "  t {capture} unpaired ours: half {i} note {} {} life {:.3} elapsed {:.4} at {:.4?}",
                        s.note,
                        s.half,
                        life_of(&spawner, s.note),
                        elapsed_between(delivered, at),
                        s.position.to_array()
                    );
                }
                for (j, g) in game_halves
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| !game_used[*j])
                {
                    println!(
                        "  t {capture} unpaired game: half {j} life {:.3} elapsed {:.4} at {:.4?}",
                        g.life,
                        g.elapsed,
                        g.position.to_array()
                    );
                }
            }
        }
        println!("{line}");
    }
}

pub fn chroma_report(show: &LightShow, details: bool) {
    let (objs, errs) = show.env_objects();
    let rig = show.rig();
    if !objs.is_empty() || !rig.geometry.is_empty() {
        let lights = rig.geometry_units.iter().filter(|u| u.is_some()).count();
        println!(
            "chroma: {} objects, {} entries threw, {} geometry ({} registered lights), {} materials",
            objs.len(),
            errs.len(),
            rig.geometry.len(),
            lights,
            rig.geometry_materials.len()
        );
        if details {
            for e in errs.iter().take(10) {
                println!("  threw: {e}");
            }
            for m in &rig.geometry_materials {
                println!(
                    "  material {:?} {} color {:?} keywords {:?} tracks {:?} glowing {}",
                    m.name, m.shader, m.color, m.keywords, m.tracks, m.glowing
                );
            }
        }
    }
}

pub fn track_sweep(
    game: &mut Game,
    show: &mut LightShow,
    frame: &mut FrameState,
    lf: &mut LightFrame,
    end: f64,
) {
    if let Some(heck) = game.level().heck.clone() {
        let mut cost = Vec::new();
        let mut t = 0.0;
        while t < end {
            game.frame(t, frame);
            show.frame(t, lf);
            let started = std::time::Instant::now();
            show.frame_tracks(&heck, game.track_frame(), lf);
            cost.push((started.elapsed().as_secs_f64() * 1e6, t));
            t += 1.0 / 60.0;
        }
        let mut sorted: Vec<f64> = cost.iter().map(|c| c.0).collect();
        sorted.sort_by(f64::total_cmp);
        let q = |p: f64| sorted[((p * sorted.len() as f64) as usize).min(sorted.len() - 1)];
        println!(
            "track sweep {} frames: p50 {:.0} us p95 {:.0} p99 {:.0} max {:.0}",
            sorted.len(),
            q(0.5),
            q(0.95),
            q(0.99),
            q(1.0)
        );
        cost.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (us, t) in cost.iter().take(12) {
            println!("  {t:.3} s: {us:.0} us");
        }
    }
}

pub fn per_render(run: &mut Shots, capture: &Capture) {
    let (n, t, w, h) = (capture.n, capture.t, capture.w, capture.h);
    let diagnostics = &run.options.diagnostics;
    if let Some(count) = diagnostics.render_bench {
        let mut ms = Vec::with_capacity(count);
        for _ in 0..count {
            let c = std::time::Instant::now();
            run.renderer.render(
                &run.gpu.device,
                &run.gpu.queue,
                &capture.target,
                w,
                h,
                t as f32,
            );
            let _ = run.gpu.device.poll(wgpu::PollType::wait_indefinitely());
            ms.push(c.elapsed().as_secs_f64() * 1000.0);
        }
        ms.sort_by(f64::total_cmp);
        println!(
            "render bench shot {n}: {count} frames, median {:.3} ms, p95 {:.3} ms",
            ms[count / 2],
            ms[(count * 95 / 100).min(count - 1)]
        );
    }
    if diagnostics.fire {
        for l in run.renderer.fire_debug(t as f32) {
            println!("  {l}");
        }
    }
    if let (Some(part), Some(particles)) =
        (&diagnostics.particle_states, run.renderer.particles_mut())
    {
        for (i, a, st, wpos) in particles.debug.take().unwrap_or_default() {
            let path = &particles.systems[i].path;
            if path.contains(part.as_str()) {
                println!(
                    "  psys {path} k {} age {:.4} life {:.4} size {:.4?} rot {:.3} deg dir {:.4?} color8 {:?} world {:.3?}",
                    a.index,
                    a.age,
                    a.life,
                    st.size,
                    st.rotation.to_degrees(),
                    st.direction,
                    st.color32,
                    wpos
                );
            }
        }
    }
}

pub fn after_render(run: &mut Shots) {
    let diagnostics = &run.options.diagnostics;
    let renderer = &mut run.renderer;
    let game = &run.game;
    let frame = &run.frame;
    let show = &mut run.show;
    let lf = &mut run.lights;
    let pack = run.pack;
    if diagnostics.debris {
        for s in renderer.objects.debris_states() {
            let w = s.world.w_axis;
            let cut = renderer
                .objects
                .debris()
                .and_then(|d| d.cuts().filter(|c| c.note == s.note).last());
            if let Some(c) = cut {
                println!(
                    "  debris note {} (time {:.4}) {:?} at {:.3?} cutout {:.3}; cut delivered {:.4} (t {:.4}) note pos {:.3?} cut point {:.3?} normal {:.2?} saber dir {:.2?} speed {:.2} move {:.2?} ttn {:.3} half {} plane {:.4?} note rot {:.4?}",
                    s.note,
                    game.level().notes[s.note as usize].time,
                    s.gameplay,
                    [w.x, w.y, w.z],
                    s.cutout,
                    c.delivered_at,
                    c.song_time,
                    c.note_pos.to_array(),
                    c.cut_point.to_array(),
                    c.cut_normal.to_array(),
                    c.saber_dir.to_array(),
                    c.saber_speed,
                    c.move_vec.to_array(),
                    c.time_to_next_color_note,
                    s.half,
                    s.cut_plane.to_array(),
                    c.note_rot.to_array()
                );
            }
        }
    }
    if diagnostics.tiles {
        let tiles = renderer.objects.floor_tile_lights();
        println!("  floor tiles: {} lit", tiles.len());
        for (line, row, c) in tiles.iter().take(12) {
            println!("    line {line} row {row} color {c:.3?}");
        }
    }
    if diagnostics.arcs {
        // the values SliderShaderHelper / SliderController put on the live arcs' blocks
        for a in &frame.arcs {
            let def = &game.level().arcs[a.arc as usize];
            println!(
                "  arc {} head {:.4} tail {:.4} pos {:.4?} tshj {:.6} z_len {:.5} njs {:.3} hjd {:.5} jd {:.4} head_jump {:.5?} attract {} point {:.5?} intensity {:.4} random {:.3} tail_off {:.4}",
                a.arc,
                def.time,
                def.tail_time,
                a.position.to_array(),
                a.time_since_head_jump,
                a.z_length,
                a.njs,
                a.half_jump_duration,
                a.jump_distance,
                a.head_jump.to_array(),
                a.attraction,
                a.attraction_point.to_array(),
                a.intensity,
                a.random,
                a.tail_head_jump_offset_difference
            );
        }
    }
    if diagnostics.walls {
        println!("  fog params {:?}", renderer.fog_params());
        for o in &frame.obstacles {
            println!(
                "  wall {} world scale {:.2?} pos {:.2?} rot {:.3?} size {:.5}x{:.5}x{:.5} render_w {:.5} dissolve {:.3} color {:?}",
                o.obstacle,
                o.world.to_scale_rotation_translation().0.to_array(),
                o.position.to_array(),
                o.rotation.to_array(),
                o.width,
                o.height,
                o.length,
                o.render_width,
                o.dissolve,
                o.chroma_color.map(|c| c.to_array())
            );
        }
    }
    if diagnostics.transforms {
        let rig = show.rig();
        for (i, r) in rig.transforms.iter().enumerate() {
            let (Some(t), Some(rest)) = (lf.transforms.get(i), rig.transform_rest.get(i)) else {
                continue;
            };
            let name = pack
                .nodes
                .get(r.node as usize)
                .map_or("?", |n| n.name.as_str());
            let e = t.rotation.to_euler(glam::EulerRot::YXZ);
            let er = rest.rotation.to_euler(glam::EulerRot::YXZ);
            println!(
                "  tf {i} inst {} node {} {name}: pos {:.3?} rot(yxz deg) {:.2?} (rest {:.3?} {:.2?})",
                r.instance,
                r.node,
                t.translation.to_array(),
                [e.0.to_degrees(), e.1.to_degrees(), e.2.to_degrees()],
                rest.translation.to_array(),
                [er.0.to_degrees(), er.1.to_degrees(), er.2.to_degrees()]
            );
        }
    }
    if diagnostics.time_tracks {
        if let Some(heck) = game.level().heck.as_deref() {
            let n = 200;
            let started = std::time::Instant::now();
            for _ in 0..n {
                show.frame_tracks(heck, game.track_frame(), lf);
            }
            println!(
                "  frame_tracks {:.1} us",
                started.elapsed().as_secs_f64() * 1e6 / n as f64
            );
        }
    }
    if diagnostics.mirror {
        let (plane, drawn) = renderer.debug_mirror();
        println!("  mirror plane {plane:?} drawn {drawn}");
    }
    if diagnostics.chroma {
        println!(
            "  fog {:?}  tube multipliers {}  material colors {:?}",
            lf.fog,
            lf.tube_multipliers.len(),
            lf.material_colors.iter().take(16).collect::<Vec<_>>()
        );
        let rig = show.rig();
        let fwd = renderer.camera.rotation * Vec3::Z;
        let mut shown = 0;
        for (k, g) in rig.geometry.iter().enumerate() {
            let Some(t) = lf.geometry.get(k) else {
                continue;
            };
            let d = t.translation - renderer.camera.position;
            if !g.active
                || rig.geometry_units[k].is_some()
                || d.dot(fwd) <= 0.0
                || d.normalize().dot(fwd) < 0.8
                || shown >= 12
            {
                continue;
            }
            shown += 1;
            println!(
                "  geometry {k} {} {}: pos {:.2?} scale {:.3?} tracks {:?}",
                g.shape,
                rig.geometry_materials[g.material_index].shader,
                t.translation.to_array(),
                t.scale.to_array(),
                g.tracks
            );
        }
    }
    if diagnostics.tubes {
        let fwd = renderer.camera.rotation * Vec3::Z;
        for (name, p, len, c, parts, ovr) in renderer.tube_debug() {
            let d = p - renderer.camera.position;
            if parts == 0 || c[3] <= 0.0 || d.dot(fwd) <= 0.0 {
                continue;
            }
            let ang = d.normalize().dot(fwd).clamp(-1.0, 1.0).acos().to_degrees();
            if ang < 20.0 {
                println!(
                    "  tube {name}: pos {:.1?} scale {:.2?} angle {ang:.1} color {:.2?} parts {parts} ovr {:.2?}",
                    p.to_array(),
                    len.to_array(),
                    c,
                    ovr
                );
            }
        }
    }
    if diagnostics.collisions {
        // every tube a collision / reflection effect drives: world origin, current _length,
        // collisionLength (-1: no hit), flags (1 useCollision, 2 length, 4 start alpha),
        // _startAlpha
        if diagnostics.reflections {
            for l in renderer.reflection_debug() {
                println!("  {l}");
            }
        }
        for (name, p, up, c, hit) in renderer.collision_debug() {
            println!(
                "  coll {name}: pos {:.3?} len {:.3} coll {:.3} flags {} start {:.3} up {:.3?} hit {hit}",
                p.to_array(),
                c[0],
                if c[1] >= f32::MAX { -1.0 } else { c[1] },
                c[2],
                c[3],
                up.to_array()
            );
        }
    }
    if let Some(filter) = &diagnostics.tube_name {
        for (name, p, len, c, parts, ovr) in renderer.tube_debug() {
            if name.contains(filter.as_str()) {
                println!(
                    "  tube {name}: pos {:.1?} scale {:.2?} color {:.3?} parts {parts} ovr {:.2?}",
                    p.to_array(),
                    len.to_array(),
                    c,
                    ovr
                );
            }
        }
    }
    if let Some(filter) = &diagnostics.units {
        let rig = show.rig();
        for (u, unit) in rig.units.iter().enumerate() {
            let name = pack
                .nodes
                .get(unit.target.node as usize)
                .map_or("?", |n| n.name.as_str());
            if !name.contains(filter.as_str()) {
                continue;
            }
            let uf = lf.units.get(u);
            println!(
                "  unit {u} inst {} node {} {name}: {:?} {} {:?} ids {:?} color {:?} visible {:?}",
                unit.target.instance,
                unit.target.node,
                unit.kind,
                unit.class,
                unit.property,
                if unit.light_ids.is_empty() {
                    vec![unit.light_id]
                } else {
                    unit.light_ids.iter().take(4).copied().collect()
                },
                uf.map(|x| x.color),
                uf.map(|x| x.visible)
            );
        }
    }
    if let Some(filter) = &diagnostics.node {
        for (i, n) in pack.nodes.iter().enumerate() {
            if !n.name.contains(filter.as_str()) {
                continue;
            }
            if let Some(w) = renderer.node_world(i as u32) {
                let (s, r, t) = w.to_scale_rotation_translation();
                let e = r.to_euler(glam::EulerRot::YXZ);
                println!(
                    "  node {i} {}: pos {:.2?} rot(yxz deg) {:.1?} scale {:.2?} active {}",
                    n.name,
                    t.to_array(),
                    [e.0.to_degrees(), e.1.to_degrees(), e.2.to_degrees()],
                    s.to_array(),
                    renderer.node_active(i as u32)
                );
            }
        }
    }
    if diagnostics.ids {
        for id in 0..lf.id_colors.len().min(12) {
            println!("  id {id}: {:?}", lf.id_colors[id]);
        }
        println!("  lightmap bake ids {:?}", lf.lightmap_bake_ids);
        println!("  probe bake ids {:?}", lf.probe_bake_ids);
        for (k, d) in lf.dir_lights.iter().enumerate() {
            println!(
                "  dir light slot {k}: light {} color {:?} radius {}",
                d.light, d.color, d.radius
            );
        }
    }
}

pub fn split(run: &mut Shots, capture: &Capture, shot: &Value, groups: &[String], pixels: &[u8]) {
    let (n, t, w, h) = (capture.n, capture.t, capture.w, capture.h);
    let game_raw = image::open(run.pair.run_dir.join(shot["file"].as_str().unwrap()))
        .map(|i| i.to_rgba8())
        .ok()
        .filter(|g| g.width() == w && g.height() == h);
    for g in groups {
        let g = g.as_str();
        run.renderer.objects.unhide_all();
        let parts = if g == "all" { SPLIT_ALL } else { g };
        for part in parts.split('+').filter(|p| *p != "none") {
            assert!(
                run.renderer.objects.hide_group(part),
                "--split: unknown group {part}"
            );
        }
        run.renderer.objects.update(
            &run.gpu.device,
            &run.gpu.queue,
            run.game.level(),
            &run.frame,
        );
        run.renderer.render(
            &run.gpu.device,
            &run.gpu.queue,
            &capture.target,
            w,
            h,
            t as f32,
        );
        let hp = read_rgba(run.gpu, &capture.texture, w, h);
        let mask: Vec<u8> = pixels
            .chunks_exact(4)
            .zip(hp.chunks_exact(4))
            .map(|(a, b)| {
                if (0..3).any(|c| (a[c] as i32 - b[c] as i32).abs() > 2) {
                    255
                } else {
                    0
                }
            })
            .collect();
        let changed = mask.iter().filter(|&&m| m != 0).count();
        image::save_buffer(
            run.options
                .out
                .join(format!("shot-{n}.mask-{}.png", g.replace('+', "_"))),
            &mask,
            w,
            h,
            image::ExtendedColorType::L8,
        )
        .expect("mask png");
        let dh = game_raw
            .as_ref()
            .map_or(f64::NAN, |gi| mean_diff(&hp, gi.as_raw()));
        println!(
            "split shot {n} {g}: changed {changed} px ({:.3} %) hidden vs game {dh:.3}",
            changed as f64 * 100.0 / (w * h) as f64
        );
    }
    run.renderer.objects.unhide_all();
    for g in &run.options.hide_objects {
        run.renderer.objects.hide_group(g);
    }
}

pub fn dump_fog(run: &mut Shots, n: usize) {
    for (name, (fw, fh, px)) in ["light", "fog", "mirror-light", "mirror-fog"]
        .iter()
        .zip(run.renderer.read_fog(&run.gpu.device, &run.gpu.queue))
    {
        let mut raw = Vec::with_capacity(px.len() * 16);
        for p in &px {
            for v in [p[0], p[1], p[2], 1.0] {
                raw.extend_from_slice(&v.to_le_bytes());
            }
        }
        std::fs::write(
            run.options
                .out
                .join(format!("shot-{n}.{name}.{fw}x{fh}.rgbaf32")),
            raw,
        )
        .unwrap();
    }
}
