use bsr_game::Game;
use glam::Vec3;
use serde_json::Value;

use super::{number, vec3};
use crate::clocks::{clock_freezes, frame_dts};
use crate::particles::{particle_system_entry, BOMB_DEBRIS_PATH};
use crate::pcref::Pair;

/// Each emit's (frame, (particles before it, particles it let in)).
type EmitCounts = Vec<(i64, (i64, i64))>;

/// The cut sparkles at each probe freeze against the dumps, particle by particle in array order.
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
    let timeline = bsr_engine::objects::timeline::Timeline {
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
            let Some(entry) = particle_system_entry(&dump, path) else {
                println!("  {path}: not dumped");
                continue;
            };
            let list = entry["particles"]["list"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let game_count = entry["particles"]["particleCount"].as_u64().unwrap_or(0);
            let simulated = sparks.system(system);
            let count = simulated.census_count(k);
            let ours = simulated.ordered_at(k);
            let emitted = simulated
                .emits()
                .iter()
                .filter(|emit| emit.frame <= k)
                .count();
            let capped: Vec<usize> = (0..emitted)
                .filter(|&i| {
                    let requested = simulated.emits()[i].count;
                    simulated.record(i).is_some_and(|r| r.accepted < requested)
                })
                .collect();
            if let Some(&first) = capped.first() {
                println!(
                    "  {path}: {} of {emitted} emits capped by max particles, the first at {}",
                    capped.len(),
                    grid_times[simulated.emits()[first].frame]
                );
            }
            let (mut pos, mut vel, mut age, mut life, mut color_off) = (0f32, 0f32, 0f32, 0f32, 0);
            let mut shown = 0;
            for (i, (game_particle, particle)) in list.iter().zip(&ours).enumerate() {
                let local = vec3(&game_particle["localPos"]);
                let dp = (local - Vec3::from_array(particle.position))
                    .abs()
                    .max_element();
                let dv = (vec3(&game_particle["vel"]) - Vec3::from_array(particle.velocity))
                    .abs()
                    .max_element();
                let da = (game_particle["age"].as_f64().unwrap_or(f64::NAN) as f32
                    - particle.age())
                .abs();
                let dl = (game_particle["life"].as_f64().unwrap_or(f64::NAN) as f32
                    - particle.lifetime)
                    .abs();
                let ours_color = simulated.color(particle);
                let game_color: Vec<i32> = (0..4)
                    .map(|c| {
                        (game_particle["color"][c].as_f64().unwrap_or(-1.0) * 255.0).round() as i32
                    })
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
                        particle.emit,
                        particle.index,
                        local.to_array(),
                        particle.position,
                        vec3(&game_particle["vel"]).to_array(),
                        particle.velocity,
                        game_particle["age"],
                        particle.age(),
                        game_particle["life"],
                        particle.lifetime,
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
            for (i, game_particle) in list.iter().enumerate() {
                let local = vec3(&game_particle["localPos"]);
                let game_life = game_particle["life"].as_f64().unwrap_or(f64::NAN) as f32;
                let game_age = game_particle["age"].as_f64().unwrap_or(f64::NAN) as f32;
                let best = ours
                    .iter()
                    .map(|particle| {
                        let d = (local - Vec3::from_array(particle.position)).length()
                            + (game_life - particle.lifetime).abs()
                            + (game_age - particle.age()).abs();
                        (d, particle)
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                let Some((d, particle)) = best else { continue };
                let dv = (vec3(&game_particle["vel"]) - Vec3::from_array(particle.velocity))
                    .abs()
                    .max_element();
                if d < 2e-3 && dv < 2e-3 {
                    matched += 1;
                } else if i < 6 {
                    println!(
                        "    nearest to #{i} (age {game_age} life {game_life}): emit {} index {} at {d:.3e}, age {} life {}, vel off {dv:.3e}",
                        particle.emit,
                        particle.index,
                        particle.age(),
                        particle.lifetime
                    );
                }
            }
            println!("    {matched} of {} listed match one of ours", list.len());
            if pairs {
                // the same particle by its age and start lifetime
                for (i, game_particle) in list.iter().enumerate().take(12) {
                    let game_life = game_particle["life"].as_f64().unwrap_or(f64::NAN) as f32;
                    let game_age = game_particle["age"].as_f64().unwrap_or(f64::NAN) as f32;
                    let same: Vec<_> = ours
                        .iter()
                        .filter(|particle| {
                            (game_life - particle.lifetime).abs() < 6e-5
                                && (game_age - particle.age()).abs() < 2e-3
                        })
                        .collect();
                    let local = vec3(&game_particle["localPos"]);
                    let vel = vec3(&game_particle["vel"]);
                    for particle in same {
                        println!(
                            "    pair #{i} age {game_age} life {game_life}: emit {} index {}, pos {:?} off {:?}, vel {:?} off {:?}",
                            particle.emit,
                            particle.index,
                            local.to_array(),
                            (local - Vec3::from_array(particle.position)).to_array(),
                            vel.to_array(),
                            (vel - Vec3::from_array(particle.velocity)).to_array(),
                        );
                        let base = simulated.shape_draws_before(particle.emit as usize);
                        let mut best = (f32::MAX, 0isize);
                        let mut at_zero = f32::NAN;
                        for delta in -3000isize..=3000 {
                            let Some(draws) = base.checked_add_signed(delta) else {
                                continue;
                            };
                            let Some(candidate) = simulated.particle_with_shape_draws(
                                particle.emit as usize,
                                particle.index,
                                draws,
                                k,
                            ) else {
                                continue;
                            };
                            let d = (local - Vec3::from_array(candidate.position)).length()
                                + (vel - Vec3::from_array(candidate.velocity)).length();
                            if delta == 0 {
                                at_zero = d;
                            }
                            if d < best.0 {
                                best = (d, delta);
                            }
                        }
                        let (before, accepted) = simulated
                            .record(particle.emit as usize)
                            .map_or((0, 0), |r| (r.count_before, r.accepted));
                        let emit = &simulated.emits()[particle.emit as usize];
                        println!(
                            "      emit frame {} count {} alive before {before} accepted {accepted}; shape stream {base} draws in: |d pos| + |d vel| {at_zero:.3e}, best {:+} draws at {:.3e}",
                            emit.frame, emit.count, best.1, best.0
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
    let Some(particles) =
        particle_system_entry(dump, BOMB_DEBRIS_PATH).map(|entry| &entry["particles"])
    else {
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
    // Unity's Euler angles in degrees, wrapped
    let angle_off = |a: f32, b: f32| (a - b + 180.0).rem_euclid(360.0) - 180.0;
    let (mut pos, mut vel, mut age, mut life, mut rot, mut size, mut matched) =
        (0f32, 0f32, 0f32, 0f32, 0f32, 0f32, 0);
    let mut shown = 0;
    for game_particle in &list {
        let game_seed = game_particle["seed"].as_u64().unwrap_or(u64::MAX);
        let Some(particle) = ours
            .iter()
            .find(|particle| u64::from(particle.random_seed) == game_seed)
        else {
            if shown < 4 {
                shown += 1;
                println!("    seed {game_seed}: none of ours");
            }
            continue;
        };
        matched += 1;
        let game_rot = vec3(&game_particle["rot3R"]);
        let our_rot = Vec3::from_array(particle.rotation).map(f32::to_degrees);
        let dp = (vec3(&game_particle["posR"]) - Vec3::from_array(particle.position))
            .abs()
            .max_element();
        let dv = (vec3(&game_particle["velR"]) - Vec3::from_array(particle.velocity))
            .abs()
            .max_element();
        // "age" is rounded to 0.1 ms
        let game_age = number(&game_particle["startLife"]) - number(&game_particle["remaining"]);
        let da = (game_age - particle.age()).abs();
        let dl = (number(&game_particle["startLife"]) - particle.lifetime).abs();
        let dr = (0..3)
            .map(|i| angle_off(game_rot[i], our_rot[i]).abs())
            .fold(0f32, f32::max);
        let ds = (number(&game_particle["size3"][0]) - system.size(particle)).abs();
        if pairs {
            // the start directions in the shape's frame (gravity along y only), as the point on
            // the cone's unit disc they lean out through
            let shape_frame = glam::Quat::from_rotation_x(30f32.to_radians());
            let disc = |v: Vec3, age: f32| {
                let d = shape_frame * (v + Vec3::Y * 9.81 * age);
                let t = 70f32.to_radians().tan();
                [d.x / d.z / t, d.y / d.z / t]
            };
            let game_disc = disc(vec3(&game_particle["velR"]), game_age);
            let our_disc = disc(Vec3::from_array(particle.velocity), particle.age());
            // the start offsets' difference (x and z exact; y's gravity terms cancel), on the disc
            let start = |pos: Vec3, vel: Vec3, age: f32| pos - vel * age;
            let offset = shape_frame
                * (start(
                    vec3(&game_particle["posR"]),
                    vec3(&game_particle["velR"]),
                    game_age,
                ) - start(
                    Vec3::from_array(particle.position),
                    Vec3::from_array(particle.velocity),
                    particle.age(),
                ))
                / 0.02;
            println!(
                "    seed {game_seed}: start direction's disc point game {game_disc:?} ours {our_disc:?}, d ({:+.5}, {:+.5}); start offset d ({:+.5}, {:+.5}, {:+.5}); speed game {} ours {}",
                game_disc[0] - our_disc[0],
                game_disc[1] - our_disc[1],
                offset.x,
                offset.y,
                offset.z,
                (vec3(&game_particle["velR"]) + Vec3::Y * 9.81 * game_age).length(),
                (Vec3::from_array(particle.velocity) + Vec3::Y * 9.81 * particle.age()).length(),
            );
        }
        if (dp > 1e-3 || dv > 1e-3 || dr > 0.1 || ds > 1e-3) && shown < 4 {
            shown += 1;
            println!(
                "    seed {game_seed} emit {} index {}: pos {:?} vs {:?}, vel {:?} vs {:?}, rot3 {:?} vs {:?}, size {} vs {}",
                particle.emit,
                particle.index,
                vec3(&game_particle["posR"]).to_array(),
                particle.position,
                vec3(&game_particle["velR"]).to_array(),
                particle.velocity,
                game_rot.to_array(),
                our_rot.to_array(),
                game_particle["size3"][0],
                system.size(particle),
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
        let fields: Vec<&str> = line.split(',').collect();
        let num = |i: usize| fields.get(i).and_then(|field| field.parse::<i64>().ok());
        match fields.first() {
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
    let systems: [(SparkSystem, &str, EmitCounts); 3] = [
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
        let simulated = sparks.system(system);
        let last = frames.len().saturating_sub(1);
        simulated.census_count(last);
        let ours: Vec<(usize, u32, u32)> = (0..simulated.emits().len())
            .filter_map(|i| {
                let frame = simulated.emits()[i].frame;
                simulated
                    .record(i)
                    .map(|r| (frame, r.count_before, r.accepted))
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
