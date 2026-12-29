use super::*;
use crate::rng::{generate_random, GAME_HASH_ROTATION};

/// The game drew emission j from block j + 3 of seed 12345, its clock 0.13 s ahead of ours.
#[test]
#[allow(clippy::approx_constant)]
fn anchor_dump_finds_the_game_stream() {
    let mut t = tag(0.0, 2.0, 100.0, 10.0, 5.0);
    t["modules"]["RotationModule"] =
        json!({"enabled": true, "curve": {"m": 3, "n": 0.0, "s": 0.785398}});
    let streams = Rc::new(GameStreams::default());
    let (gseed, lead, extra) = (12345u32, 0.13, 3i64);
    let probe = Sim::new(&t, 1, streams.clone());
    let b = probe.initial_block_len;
    let (r, w) = (2.0, 0.785398);
    let truth: Vec<(f64, u32, f64)> = (40..60)
        .map(|j: i64| {
            let age = 30.0 + lead - (j + 1) as f64 / r;
            let rs = streams.raw(gseed, (j + extra) * b).unwrap();
            (
                age,
                rs,
                (w * generate_random(rs, GAME_HASH_ROTATION, 0) * age).to_degrees(),
            )
        })
        .collect();
    for with_seeds in [true, false] {
        let mut s = Sim::new(&t, 1, streams.clone());
        let parts: Vec<DumpParticle> = truth
            .iter()
            .map(|&(age, rs, deg)| DumpParticle {
                age,
                life: 10.0,
                random_seed: with_seeds.then_some(rs),
                size: Some(1.0),
                rotation_3d: Some([0.0, 0.0, deg]),
                start_color: None,
                ..Default::default()
            })
            .collect();
        let log = s.anchor_dump(gseed, 30.0, &parts, &[]).unwrap();
        assert!((s.tau_shift - lead).abs() < 1e-9, "{log}");
        assert!(log.contains("20 of 20 listed found"), "{log}");
        let mut out = Vec::new();
        s.alive(30.0 + s.tau_shift, &mut out);
        assert_eq!(out.len(), 20);
        let ctx = SystemFrame::identity([0.0, -GRAVITY, 0.0]);
        for a in &out {
            let st = s.state(a.index, a.birth, a.age, a.life, &ctx);
            let g = truth
                .iter()
                .find(|x| (x.0 - a.age).abs() < 1e-6)
                .expect("the game's age");
            assert!(
                (st.rotation.to_degrees() - g.2).abs() < 1e-6,
                "{} vs {} ({log})",
                st.rotation.to_degrees(),
                g.2
            );
        }
    }
    // nothing the dump shows identifies the draws: hashed, nothing kept
    let mut s = Sim::new(&t, 1, streams.clone());
    let parts = [DumpParticle {
        age: 1.0,
        life: 10.0,
        random_seed: None,
        size: None,
        rotation_3d: None,
        start_color: None,
        ..Default::default()
    }];
    assert!(s.anchor_dump(gseed, 30.0, &parts, &[]).is_err());
    assert!(s.game_sequence.is_none());
}

#[test]
fn anchor_dump_holds_one_grid_at_a_half_step_phase() {
    let t = tag(0.0, 2.0, 100.0, 10.0, 5.0);
    let streams = Rc::new(GameStreams::default());
    let (gseed, lead) = (12345u32, 0.25);
    let mut s = Sim::new(&t, 1, streams.clone());
    let b = s.initial_block_len;
    let parts: Vec<DumpParticle> = (40..60)
        .map(|j: i64| DumpParticle {
            age: 30.0 + lead - (j + 1) as f64 / 2.0 + if j % 2 == 0 { 4e-5 } else { -4e-5 },
            life: 10.0,
            random_seed: streams.raw(gseed, j * b),
            ..Default::default()
        })
        .collect();
    let log = s.anchor_dump(gseed, 30.0, &parts, &[]).unwrap();
    assert!(log.contains("20 of 20 listed found"), "{log}");
    assert!((s.tau_shift - lead).abs() < 1e-4, "{log}");
}

#[test]
fn anchor_dump_finds_the_stream_from_start_colors() {
    let mut t = tag(0.0, 2.0, 100.0, 10.0, 5.0);
    t["modules"]["InitialModule"]["startColor"] = json!({"m": 4, "g": {"a": [[0.0, 1.0], [1.0, 1.0]], "c": [[0.0, 1.0, 0.0, 0.0], [0.5, 0.0, 1.0, 1.0], [1.0, 1.0, 0.0, 0.0]], "mode": 0}});
    let streams = Rc::new(GameStreams::default());
    let (gseed, lead, extra) = (12345u32, 0.13, 3i64);
    let mut truth_sim = Sim::new(&t, 1, streams.clone());
    let b = truth_sim.initial_block_len;
    let seeded: Vec<DumpParticle> = (40..60)
        .map(|j: i64| DumpParticle {
            age: 30.0 + lead - (j + 1) as f64 / 2.0,
            life: 10.0,
            random_seed: streams.raw(gseed, (j + extra) * b),
            ..Default::default()
        })
        .collect();
    truth_sim.anchor_dump(gseed, 30.0, &seeded, &[]).unwrap();
    let ctx = SystemFrame::identity([0.0, -GRAVITY, 0.0]);
    let mut alive = Vec::new();
    truth_sim.alive(30.0 + truth_sim.tau_shift, &mut alive);
    let colored: Vec<DumpParticle> = alive
        .iter()
        .map(|a| DumpParticle {
            age: a.age,
            life: 10.0,
            start_color: Some(
                truth_sim
                    .state(a.index, a.birth, a.age, a.life, &ctx)
                    .start_color32,
            ),
            ..Default::default()
        })
        .collect();
    assert_eq!(colored.len(), 20);
    let mut s = Sim::new(&t, 1, streams.clone());
    let log = s.anchor_dump(gseed, 30.0, &colored, &[]).unwrap();
    assert!((s.tau_shift - lead).abs() < 1e-9, "{log}");
    assert!(log.contains("20 of 20 listed found"), "{log}");
}

/// 100/s at 50 frames/s: two emissions a frame, the younger on lane 0, the older on lane 1.
#[test]
#[allow(clippy::approx_constant)]
fn anchor_dump_finds_lanes_of_multi_emission_frames() {
    let mut t = tag(0.0, 100.0, 1000.0, 5.0, 5.0);
    t["modules"]["RotationModule"] =
        json!({"enabled": true, "curve": {"m": 3, "n": 0.0, "s": 0.785398}});
    let streams = Rc::new(GameStreams::default());
    let (gseed, extra) = (12345u32, 7i64);
    let probe = Sim::new(&t, 1, streams.clone());
    let b = probe.initial_block_len;
    let (r, w) = (100.0, 0.785398);
    let parts: Vec<DumpParticle> = (2900..2932)
        .map(|j: i64| {
            let age = 30.0 - (j + 1) as f64 / r;
            let lane = 1 - (j % 2) as u32;
            let rs = streams
                .raw(gseed.wrapping_add(367 * lane), (j / 2 + extra) * b)
                .unwrap();
            DumpParticle {
                age,
                life: 5.0,
                rotation_3d: Some([
                    0.0,
                    0.0,
                    (w * generate_random(rs, GAME_HASH_ROTATION, 0) * age).to_degrees(),
                ]),
                ..Default::default()
            }
        })
        .collect();
    let mut s = Sim::new(&t, 1, streams.clone());
    let log = s.anchor_dump(gseed, 30.0, &parts, &[]).unwrap();
    assert!(log.contains("32 of 32 listed found"), "{log}");
    assert!(log.contains("16 on lanes 1-3"), "{log}");
}

#[test]
#[allow(clippy::approx_constant)]
fn anchor_dump_follows_the_blocks_across_a_listed_gap() {
    let mut t = tag(0.0, 100.0, 1000.0, 5.0, 5.0);
    t["modules"]["RotationModule"] =
        json!({"enabled": true, "curve": {"m": 3, "n": 0.0, "s": 0.785398}});
    let streams = Rc::new(GameStreams::default());
    let (gseed, extra) = (12345u32, 7i64);
    let b = Sim::new(&t, 1, streams.clone()).initial_block_len;
    let (r, w) = (100.0, 0.785398);
    let parts: Vec<DumpParticle> = (2900..2916)
        .chain(2990..3006)
        .map(|j: i64| {
            let age = 30.0 - (j + 1) as f64 / r;
            let lane = 1 - (j % 2) as u32;
            let rs = streams
                .raw(gseed.wrapping_add(367 * lane), (j / 2 + extra) * b)
                .unwrap();
            DumpParticle {
                age,
                life: 5.0,
                rotation_3d: Some([
                    0.0,
                    0.0,
                    (w * generate_random(rs, GAME_HASH_ROTATION, 0) * age).to_degrees(),
                ]),
                ..Default::default()
            }
        })
        .collect();
    let mut s = Sim::new(&t, 1, streams.clone());
    let log = s.anchor_dump(gseed, 30.0, &parts, &[]).unwrap();
    assert!(log.contains("32 of 32 listed found"), "{log}");
}

/// 230/s over uneven frames, half the youngest 64 listed: the run's frames place the unlisted ones.
#[test]
#[allow(clippy::approx_constant)]
fn anchor_dump_batches_rate_emissions_by_the_run_frames() {
    let mut t = tag(0.0, 230.0, 1000.0, 0.4, 5.0);
    t["modules"]["RotationModule"] =
        json!({"enabled": true, "curve": {"m": 3, "n": 0.0, "s": 0.785398}});
    let streams = Rc::new(GameStreams::default());
    let (gseed, extra, r, w) = (12345u32, 5i64, 230.0, 0.785398);
    let (mut frames, mut end) = (Vec::new(), 0.0f64);
    for n in 0.. {
        end += [1.0 / 60.0, 1.0 / 90.0, 0.023, 0.0131, 1.0 / 45.0][n % 5];
        if end > 10.0 {
            break;
        }
        frames.push(end);
    }
    let tau = *frames.last().unwrap();
    let (mut placed, mut k, mut block) = (Vec::new(), 0i64, extra);
    for &end in &frames {
        let n = ((end * r).floor() as i64 - k).max(0);
        for q in 0..n {
            placed.push((k + n - 1 - q, (q % 4) as u32, block + q / 4));
        }
        block += (n + 3) / 4;
        k += n;
    }
    placed.sort_by_key(|p| -p.0);
    let b = Sim::new(&t, 1, streams.clone()).initial_block_len;
    let raw = |lane: u32, block: i64| {
        streams
            .raw(gseed.wrapping_add(367 * lane), block * b)
            .unwrap()
    };
    let alive: Vec<(i64, u32, i64)> = placed
        .iter()
        .copied()
        .filter(|&(j, _, _)| tau - (j + 1) as f64 / r < 0.4)
        .collect();
    let parts: Vec<DumpParticle> = alive[..64]
        .iter()
        .step_by(2)
        .map(|&(j, lane, block)| {
            let age = tau - (j + 1) as f64 / r;
            DumpParticle {
                age,
                life: 0.4,
                rotation_3d: Some([
                    0.0,
                    0.0,
                    (w * generate_random(raw(lane, block), GAME_HASH_ROTATION, 0) * age)
                        .to_degrees(),
                ]),
                ..Default::default()
            }
        })
        .collect();
    let drawn = |s: &mut Sim| {
        alive
            .iter()
            .filter(|&&(j, lane, block)| {
                s.random_seed_of(j as u64, (j + 1) as f64 / r) == raw(lane, block)
            })
            .count()
    };
    let mut s = Sim::new(&t, 1, streams.clone());
    let log = s.anchor_dump(gseed, tau, &parts, &frames).unwrap();
    assert!(log.contains("32 of 32 listed found"), "{log}");
    assert!(log.contains("the run's frames place 32,"), "{log}");
    assert_eq!(drawn(&mut s), alive.len(), "{log}");
    let mut s = Sim::new(&t, 1, streams.clone());
    let log = s.anchor_dump(gseed, tau, &parts, &[]).unwrap();
    assert!(log.contains("32 of 32 listed found"), "{log}");
    assert!(drawn(&mut s) < alive.len(), "{log}");
}

fn uneven_frames() -> Vec<f64> {
    let (mut frames, mut end) = (Vec::new(), 0.0f64);
    for n in 0.. {
        end += [1.0 / 60.0, 1.0 / 90.0, 0.023, 0.0131, 1.0 / 45.0][n % 5];
        if end > 10.0 {
            break;
        }
        frames.push(end);
    }
    frames
}

#[allow(clippy::approx_constant)]
fn frame_batched_dump(game_frames: &[f64], run_frames: &[f64]) -> (String, Vec<(i64, bool)>) {
    let mut t = tag(0.0, 230.0, 1000.0, 0.4, 5.0);
    t["modules"]["RotationModule"] =
        json!({"enabled": true, "curve": {"m": 3, "n": 0.0, "s": 0.785398}});
    let streams = Rc::new(GameStreams::default());
    let (gseed, extra, r, w) = (12345u32, 5i64, 230.0, 0.785398);
    let tau = *game_frames.last().unwrap();
    let (mut placed, mut k, mut block) = (Vec::new(), 0i64, extra);
    for &end in game_frames {
        let n = ((end * r).floor() as i64 - k).max(0);
        for q in 0..n {
            placed.push((k + n - 1 - q, (q % 4) as u32, block + q / 4));
        }
        block += (n + 3) / 4;
        k += n;
    }
    placed.sort_by_key(|p| -p.0);
    let b = Sim::new(&t, 1, streams.clone()).initial_block_len;
    let raw = |lane: u32, block: i64| {
        streams
            .raw(gseed.wrapping_add(367 * lane), block * b)
            .unwrap()
    };
    let alive: Vec<(i64, u32, i64)> = placed
        .iter()
        .copied()
        .filter(|&(j, _, _)| tau - (j + 1) as f64 / r < 0.4)
        .collect();
    let parts: Vec<DumpParticle> = alive[..64]
        .iter()
        .step_by(2)
        .map(|&(j, lane, block)| {
            let age = tau - (j + 1) as f64 / r;
            DumpParticle {
                age,
                life: 0.4,
                rotation_3d: Some([
                    0.0,
                    0.0,
                    (w * generate_random(raw(lane, block), GAME_HASH_ROTATION, 0) * age)
                        .to_degrees(),
                ]),
                ..Default::default()
            }
        })
        .collect();
    let mut s = Sim::new(&t, 1, streams.clone());
    let log = s.anchor_dump(gseed, tau, &parts, run_frames).unwrap();
    let drawn = alive
        .iter()
        .map(|&(j, lane, block)| {
            let rs = s.random_seed_of(j as u64, (j + 1) as f64 / r);
            (j, rs == raw(lane, block))
        })
        .collect();
    (log, drawn)
}

#[test]
fn anchor_dump_moves_a_frame_edge_to_the_found_lanes() {
    let game = uneven_frames();
    let tau = *game.last().unwrap();
    let r = 230.0;
    let f = (0..game.len())
        .rev()
        .find(|&f| {
            let (k0, k1) = ((game[f - 1] * r).floor(), (game[f] * r).floor());
            game[f] < tau - 0.12 && k1 - k0 >= 3.0 && (k1 - k0) as i64 % 4 == 1
        })
        .unwrap();
    let mut run = game.clone();
    run[f] = (game[f] * r).floor() / r - 1e-4;
    let (log, drawn) = frame_batched_dump(&game, &run);
    assert!(log.contains("32 of 32 listed found"), "{log}");
    assert!(log.contains("the run's frames place 32,"), "{log}");
    assert!(drawn.iter().all(|d| d.1), "{log}");
}

#[test]
fn anchor_dump_holds_the_found_blocks_before_the_run_frames() {
    let game = uneven_frames();
    let tau = *game.last().unwrap();
    let run: Vec<f64> = game.iter().copied().filter(|&e| e > tau - 0.2).collect();
    let (log, drawn) = frame_batched_dump(&game, &run);
    assert!(log.contains("32 of 32 listed found"), "{log}");
    assert!(
        log.contains("born before its first frame") && !log.contains("only"),
        "{log}"
    );
    let framed = (run[0] * 230.0).floor() as i64;
    assert!(drawn.iter().filter(|d| d.0 >= framed).all(|d| d.1), "{log}");
    assert!(drawn.iter().filter(|d| d.0 >= framed).count() > 40, "{log}");
}

#[test]
fn anchor_dump_takes_each_run_of_found_blocks_around_a_merged_frame() {
    let run = uneven_frames();
    let tau = *run.last().unwrap();
    let r = 230.0;
    let f = run.iter().rposition(|&e| e < tau - 0.15).unwrap();
    let mut game = run.clone();
    let merged = game.drain(f - 4..f).count();
    assert_eq!(merged, 4);
    let blocks = |ends: &[f64], from: f64| {
        let mut k = (from * r).floor() as i64;
        ends.iter()
            .filter(|&&e| e > from && e <= run[f])
            .map(|&e| {
                let n = (e * r).floor() as i64 - k;
                k += n;
                (n + 3) / 4
            })
            .sum::<i64>()
    };
    assert_ne!(blocks(&game, run[f - 5]), blocks(&run, run[f - 5]));
    let (log, drawn) = frame_batched_dump(&game, &run);
    assert!(
        log.contains("the run's frames place") && !log.contains("only"),
        "{log}"
    );
    let (lo, hi) = ((run[f - 5] * r).floor() as i64, (run[f] * r).floor() as i64);
    let outside = drawn.iter().filter(|d| d.0 < lo || d.0 >= hi);
    assert!(outside.clone().all(|d| d.1), "{log}");
    assert!(outside.count() > 70, "{log}");
}

/// An Animator writes the rate (0 in the prefab): emission j still takes block j, off a fixed grid.
#[test]
#[allow(clippy::approx_constant)]
fn anchor_dump_follows_an_animator_rate() {
    let mut t = tag(0.0, 0.0, 100.0, 3.0, 5.0);
    t["modules"]["RotationModule"] =
        json!({"enabled": true, "curve": {"m": 3, "n": 0.0, "s": 0.785398}});
    let streams = Rc::new(GameStreams::default());
    let gseed = 4242u32;
    let rates = [2.0, 2.0, 6.0, 6.0, 3.0, 3.0, 3.0, 3.0, 8.0, 8.0, 8.0, 8.0];
    let times: Vec<f64> = (0..rates.len()).map(|i| i as f64).collect();
    let mut probe = Sim::new(&t, 1, streams.clone());
    probe.set_rate_profile(0.0, &times, &rates);
    let seg = probe.segments()[0];
    let (b, w, tau) = (probe.initial_block_len, 0.785398, 10.5);
    let births: Vec<(i64, f64)> = (0..)
        .map(|j| (j, probe.rate_birth(seg, j)))
        .take_while(|&(_, t0)| t0 <= tau)
        .filter(|&(_, t0)| tau - t0 < 3.0)
        .collect();
    let parts: Vec<DumpParticle> = births
        .iter()
        .map(|&(j, t0)| {
            let age = tau - t0;
            let rs = streams.raw(gseed, j * b).unwrap();
            DumpParticle {
                age,
                life: 3.0,
                rotation_3d: Some([
                    0.0,
                    0.0,
                    (w * generate_random(rs, GAME_HASH_ROTATION, 0) * age).to_degrees(),
                ]),
                ..Default::default()
            }
        })
        .collect();
    let n = parts.len();
    assert!(n > 10);
    let mut s = Sim::new(&t, 1, streams.clone());
    s.set_rate_profile(0.0, &times, &rates);
    let log = s.anchor_dump(gseed, tau, &parts, &[]).unwrap();
    assert!(log.contains(&format!("{n} of {n} listed found")), "{log}");
    assert!(s.tau_shift.abs() < 1e-9, "{log}");
}

/// 100/s into a cap of 50 over float32-exact frames, no death within 0.1 ms of a step end, 0.375 s
/// run as two steps; the game's draws start 3 blocks after ours.
#[test]
#[allow(clippy::approx_constant)]
fn binding_cap_steps_the_run_frames() {
    let mut t = tag(0.0, 100.0, 50.0, 1.003, 5.0);
    t["modules"]["RotationModule"] =
        json!({"enabled": true, "curve": {"m": 3, "n": 0.0, "s": 0.785398}});
    let streams = Rc::new(GameStreams::default());
    let (gseed, extra, w) = (12345u32, 3i64, 0.785398);
    let life = 1.003f32 as f64;
    let (mut frames, mut end) = (Vec::new(), 0.0f64);
    for n in 0.. {
        end += match n % 10 {
            3 => 0.0625,
            7 => 0.125,
            _ if n % 97 == 50 => 0.375,
            _ => 1.0 / 64.0,
        };
        if end > 30.0 {
            break;
        }
        frames.push(end);
    }
    let tau = *frames.last().unwrap();
    let (mut alive, mut placed): (Vec<f64>, Vec<(f64, u32, i64)>) = (Vec::new(), Vec::new());
    let (mut prev, mut count, mut block) = (0.0f64, 0i64, extra);
    for &end in &frames {
        let parts = ((end - prev) / 0.3).ceil() as usize;
        for p in 1..=parts {
            let at = prev + (end - prev) * p as f64 / parts as f64;
            alive.retain(|&b| at - b <= life);
            let n = (at * 100.0).floor() as i64 - count;
            let k = n.min(50 - alive.len() as i64);
            for lane in 0..k {
                let birth = (count + n - lane) as f64 / 100.0;
                alive.push(birth);
                placed.push((birth, (lane % 4) as u32, block + lane / 4));
            }
            block += (k + 3) / 4;
            count += n;
        }
        prev = end;
    }
    placed.sort_by(|a, b| b.0.total_cmp(&a.0));
    let b = Sim::new(&t, 1, streams.clone()).initial_block_len;
    let parts: Vec<DumpParticle> = placed[..32]
        .iter()
        .map(|&(birth, lane, block)| {
            let age = tau - birth;
            let rs = streams
                .raw(gseed.wrapping_add(367 * lane), block * b)
                .unwrap();
            DumpParticle {
                age,
                life,
                rotation_3d: Some([
                    0.0,
                    0.0,
                    (w * generate_random(rs, GAME_HASH_ROTATION, 0) * age).to_degrees(),
                ]),
                ..Default::default()
            }
        })
        .collect();
    let mut s = Sim::new(&t, 1, streams.clone());
    let log = s.anchor_dump(gseed, tau, &parts, &frames).unwrap();
    assert!(log.contains("32 of 32 listed found"), "{log}");
    assert!(log.contains("float32 frame steps"), "{log}");
    assert!(log.contains("draws +3 blocks"), "{log}");
    assert!(s.tau_shift.abs() < 1e-9, "{log}");
    let mut out = Vec::new();
    s.alive(tau + s.tau_shift, &mut out);
    let mut ours: Vec<f64> = out.iter().map(|a| a.birth).collect();
    ours.sort_by(f64::total_cmp);
    alive.sort_by(f64::total_cmp);
    assert_eq!(ours.len(), alive.len());
    assert!(ours.iter().zip(&alive).all(|(a, b)| (a - b).abs() < 1e-9));
    let mut s = Sim::new(&t, 1, streams.clone());
    let log = s.anchor_dump(gseed, tau, &parts, &[]);
    assert!(!matches!(&log, Ok(l) if l.contains("32 of 32")), "{log:?}");
}

/// A world-space prewarm: one update over the lifetime (whole seconds while more than 5 s remain).
#[test]
#[allow(clippy::approx_constant)]
fn binding_cap_steps_a_prewarm() {
    let (short, life) = (2.0, 19.0 + 3.0 / 1024.0);
    let mut t = tag(0.0, 100.0, 50.0, life, 5.0);
    t["modules"]["InitialModule"]["startLifetime"] = json!({"m": 3, "n": short, "s": life});
    t["prewarm"] = json!(true);
    t["moveWithTransform"] = json!(1);
    t["modules"]["RotationModule"] =
        json!({"enabled": true, "curve": {"m": 3, "n": 0.0, "s": 0.785398}});
    let streams = Rc::new(GameStreams::default());
    let (gseed, extra, w) = (12345u32, 3i64, 0.785398);
    let probe = Sim::new(&t, 1, streams.clone());
    assert!(probe.prewarm && !probe.procedural_prewarm() && probe.prewarm_span == life);
    let sub = life / 64.0;
    let mut ats: Vec<f64> = (1..=15).map(f64::from).collect();
    ats.extend((1..=13).map(|j| 15.0 + sub * j as f64));
    ats.push(life);
    let frames: Vec<f64> = (0..48).map(|k| life + 0.003 + k as f64 / 16.0).collect();
    ats.extend(&frames);
    let tau = *frames.last().unwrap();
    let b = probe.initial_block_len;
    let (mut alive, mut placed) = (Vec::new(), Vec::new());
    let (mut count, mut block) = (0i64, extra);
    for &at in &ats {
        alive.retain(|&(b, l)| at - b <= l);
        let n = (at * 100.0).floor() as i64 - count;
        let k = n.min(50 - alive.len() as i64);
        for lane in 0..k {
            let birth = (count + n - lane) as f64 / 100.0;
            let (seed, base) = (
                gseed.wrapping_add(367 * (lane % 4) as u32),
                (block + lane / 4) * b,
            );
            let l = short + (life - short) * streams.draw(seed, base + 1);
            alive.push((birth, l));
            placed.push((birth, l, seed, base));
        }
        block += (k + 3) / 4;
        count += n;
    }
    placed.retain(|&(birth, life, _, _)| tau - birth <= life);
    placed.sort_by(|a, b| b.0.total_cmp(&a.0));
    let parts: Vec<DumpParticle> = placed[..32]
        .iter()
        .map(|&(birth, life, seed, base)| {
            let age = tau - birth;
            let rs = streams.raw(seed, base).unwrap();
            DumpParticle {
                age,
                life,
                rotation_3d: Some([
                    0.0,
                    0.0,
                    (w * generate_random(rs, GAME_HASH_ROTATION, 0) * age).to_degrees(),
                ]),
                ..Default::default()
            }
        })
        .collect();
    let mut s = Sim::new(&t, 1, streams.clone());
    let log = s.anchor_dump(gseed, tau, &parts, &frames).unwrap();
    assert!(log.contains("32 of 32 listed found"), "{log}");
    assert!(log.contains("float32 frame steps"), "{log}");
    assert!(log.contains("draws +3 blocks"), "{log}");
    assert!(s.tau_shift.abs() < 1e-9, "{log}");
    let mut out = Vec::new();
    s.alive(tau + s.tau_shift, &mut out);
    let mut ours: Vec<f64> = out.iter().map(|a| a.birth).collect();
    ours.sort_by(f64::total_cmp);
    let mut alive: Vec<f64> = alive.iter().map(|a| a.0).collect();
    alive.sort_by(f64::total_cmp);
    assert_eq!(ours.len(), alive.len());
    assert!(ours.iter().zip(&alive).all(|(a, b)| (a - b).abs() < 1e-9));
}

/// An Animator-written rate: the continuous schedule, each run frame's accepted emissions drawn
/// youngest first, four lanes a block.
#[test]
#[allow(clippy::approx_constant)]
fn binding_cap_batches_an_animator_rate_by_frame() {
    let mut t = tag(0.0, 100.0, 50.0, 1.0, 5.0);
    t["modules"]["RotationModule"] =
        json!({"enabled": true, "curve": {"m": 3, "n": 0.0, "s": 0.785398}});
    let streams = Rc::new(GameStreams::default());
    let (gseed, extra, w) = (12345u32, 3i64, 0.785398);
    let mut frames = vec![0.003];
    for n in 0.. {
        let dt = match n % 10 {
            5 => 0.07,
            9 => 0.113,
            _ => 1.0 / 60.0,
        };
        let end = *frames.last().unwrap() + dt;
        if end > 30.0 {
            break;
        }
        frames.push(end);
    }
    let tau = *frames.last().unwrap();
    let animated = || {
        let mut s = Sim::new(&t, 1, streams.clone());
        s.set_rate_profile(0.0, &[0.0], &[100.0]);
        s
    };
    let mut probe = animated();
    assert!(probe.cap_binds);
    probe.ensure_schedule(tau);
    let b = probe.initial_block_len;
    let births = probe.schedule.as_ref().unwrap().births.clone();
    let mut placed = Vec::new();
    let (mut block, mut i) = (extra, 0);
    for &end in &frames {
        let j = i + births[i..].partition_point(|&x| x <= end);
        for (q, x) in (i..j).rev().enumerate() {
            placed.push((births[x], (q % 4) as u32, block + (q / 4) as i64));
        }
        block += (j - i).div_ceil(4) as i64;
        i = j;
    }
    placed.sort_by(|a, b| b.0.total_cmp(&a.0));
    let parts: Vec<DumpParticle> = placed[..32]
        .iter()
        .map(|&(birth, lane, block)| {
            let age = tau - birth;
            let rs = streams
                .raw(gseed.wrapping_add(367 * lane), block * b)
                .unwrap();
            DumpParticle {
                age,
                life: 1.0,
                rotation_3d: Some([
                    0.0,
                    0.0,
                    (w * generate_random(rs, GAME_HASH_ROTATION, 0) * age).to_degrees(),
                ]),
                ..Default::default()
            }
        })
        .collect();
    let mut s = animated();
    let log = s.anchor_dump(gseed, tau, &parts, &frames).unwrap();
    assert!(log.contains("32 of 32 listed found"), "{log}");
    assert!(log.contains("schedule order"), "{log}");
    assert!(log.contains("draws +3 blocks"), "{log}");
    assert!(s.tau_shift.abs() < 1e-9, "{log}");
    let mut s = animated();
    let log = s.anchor_dump(gseed, tau, &parts, &[]);
    assert!(!matches!(&log, Ok(l) if l.contains("32 of 32")), "{log:?}");
}

#[test]
fn trail_updates_follow_the_run_frames() {
    let mut s = Sim::new(
        &tag(0.0, 10.0, 50.0, 1.0, 5.0),
        1,
        Rc::new(GameStreams::default()),
    );
    s.field_step = 1.0 / 60.0;
    let frames = [0.1, 0.12, 0.3, 0.32, 0.8, 0.81, 0.9];
    let close = |got: Option<Vec<f64>>, want: &[f64]| {
        let got = got.unwrap();
        assert!(
            got.len() == want.len() && got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-12),
            "{got:?} {want:?}"
        );
    };
    let tail = [0.32, 0.56, 0.8, 0.81];
    let mut want = vec![3.0 / 60.0, 4.0 / 60.0, 5.0 / 60.0, 0.1, 0.12, 0.3];
    want.extend(tail);
    close(s.run_updates(&frames, 0.05, 0.81), &want);
    close(s.run_updates(&frames, 0.31, 0.81), &tail);
    close(
        s.run_updates(&frames, 0.31, 0.815),
        &[0.32, 0.56, 0.8, 0.81, 0.815],
    );
    assert!(s.run_updates(&frames[..6], 0.05, 0.85).is_none());
    assert!(s.run_updates(&[], 0.05, 0.81).is_none());
}

/// Nothing else drawn: a cone's start velocities, a rectangle's start positions show the draws.
#[test]
fn anchor_dump_finds_the_stream_from_start_velocities_and_positions() {
    let streams = Rc::new(GameStreams::default());
    let (gseed, lead, extra) = (12345u32, 0.13, 3i64);
    let cone = json!({"type": 4, "angle": 20.0, "radius": {"value": 1.0}, "arc": {"value": 360.0}});
    let rect = json!({"type": 18, "m_Scale": [17.0, 4.0, 0.0]});
    for (shape, speed, by_velocity) in [(cone, 5.0, true), (rect, 9.63, false)] {
        let mut t = tag(0.0, 2.0, 100.0, 10.0, 5.0);
        t["modules"]["ShapeModule"] = shape;
        t["modules"]["InitialModule"]["startSpeed"] = json!({"m": 0, "s": speed});
        let mut truth_sim = Sim::new(&t, 1, streams.clone());
        let b = truth_sim.initial_block_len;
        let seeded: Vec<DumpParticle> = (40..60)
            .map(|j: i64| DumpParticle {
                age: 30.0 + lead - (j + 1) as f64 / 2.0,
                life: 10.0,
                random_seed: streams.raw(gseed, (j + extra) * b),
                ..Default::default()
            })
            .collect();
        truth_sim.anchor_dump(gseed, 30.0, &seeded, &[]).unwrap();
        let ctx = SystemFrame::identity([0.0, -GRAVITY, 0.0]);
        let mut alive = Vec::new();
        truth_sim.alive(30.0 + truth_sim.tau_shift, &mut alive);
        let shown: Vec<DumpParticle> = alive
            .iter()
            .map(|a| {
                let st = truth_sim.state(a.index, a.birth, a.age, a.life, &ctx);
                DumpParticle {
                    age: a.age,
                    life: 10.0,
                    velocity: by_velocity.then_some(st.velocity),
                    position: (!by_velocity).then_some(st.position),
                    ..Default::default()
                }
            })
            .collect();
        assert_eq!(shown.len(), 20);
        let mut s = Sim::new(&t, 1, streams.clone());
        let log = s.anchor_dump(gseed, 30.0, &shown, &[]).unwrap();
        assert!((s.tau_shift - lead).abs() < 1e-9, "{log}");
        assert!(log.contains("20 of 20 listed found"), "{log}");
        let mut blind = Sim::new(&t, 1, streams.clone());
        let constant: Vec<DumpParticle> = shown
            .iter()
            .map(|p| DumpParticle {
                position: None,
                velocity: Some([0.0, 0.0, speed]),
                ..*p
            })
            .collect();
        assert!(blind.anchor_dump(gseed, 30.0, &constant, &[]).is_err());
        let shifted: Vec<DumpParticle> = shown
            .iter()
            .map(|p| DumpParticle {
                position: p.position.map(|q| [q[0] + 0.05, q[1], q[2]]),
                ..*p
            })
            .collect();
        let mut off = Sim::new(&t, 1, streams.clone());
        assert!(by_velocity || off.anchor_dump(gseed, 30.0, &shifted, &[]).is_err());
    }
}

/// A box's start positions, moved by an orbit and a radial velocity, show the draws.
#[test]
fn anchor_dump_finds_the_stream_from_orbiting_positions() {
    let streams = Rc::new(GameStreams::default());
    let (gseed, lead, extra) = (12345u32, 0.01, 3i64);
    let mut t = tag(0.0, 20.0, 100.0, 0.5, 5.0);
    t["modules"]["ShapeModule"] = json!({"type": 5, "m_Scale": [0.2, 0.2, 0.1]});
    t["modules"]["InitialModule"]["startSpeed"] = json!({"m": 0, "s": 0.0});
    t["modules"]["VelocityModule"] = json!({"enabled": true, "orbitalZ": {"m": 0, "s": 1.0}, "radial": {"m": 0, "s": 20.0}, "z": {"m": 0, "s": 10.0}});
    let mut truth_sim = Sim::new(&t, 1, streams.clone());
    truth_sim.orbital_on = true;
    let b = truth_sim.initial_block_len;
    let seeded: Vec<DumpParticle> = (590..600)
        .map(|j: i64| DumpParticle {
            age: 30.0 + lead - (j + 1) as f64 / 20.0,
            life: 0.5,
            random_seed: streams.raw(gseed, (j + extra) * b),
            ..Default::default()
        })
        .collect();
    truth_sim.anchor_dump(gseed, 30.0, &seeded, &[]).unwrap();
    let ctx = SystemFrame::identity([0.0, -GRAVITY, 0.0]);
    let mut alive = Vec::new();
    truth_sim.alive(30.0 + truth_sim.tau_shift, &mut alive);
    let shown: Vec<DumpParticle> = alive
        .iter()
        .map(|a| DumpParticle {
            age: a.age,
            life: 0.5,
            velocity: Some([0.0; 3]),
            position: Some(
                truth_sim
                    .state(a.index, a.birth, a.age, a.life, &ctx)
                    .position,
            ),
            ..Default::default()
        })
        .collect();
    assert_eq!(shown.len(), 10);
    let mut s = Sim::new(&t, 1, streams.clone());
    s.orbital_on = true;
    let log = s.anchor_dump(gseed, 30.0, &shown, &[]).unwrap();
    assert!((s.tau_shift - lead).abs() < 1e-9, "{log}");
    assert!(log.contains("10 of 10 listed found"), "{log}");
    let mut off = Sim::new(&t, 1, streams.clone());
    assert!(off.anchor_dump(gseed, 30.0, &shown, &[]).is_err());
}

#[test]
fn anchor_dump_finds_the_stream_from_noisy_positions() {
    let streams = Rc::new(GameStreams::default());
    let (gseed, lead, extra) = (12345u32, 0.13, 3i64);
    let mut t = tag(0.0, 2.0, 100.0, 10.0, 5.0);
    t["modules"]["ShapeModule"] = json!({"type": 5, "m_Scale": [10.0, 1.0, 3.0]});
    t["modules"]["NoiseModule"] = json!({"damping": true, "enabled": true, "frequency": 0.5, "octaveMultiplier": 0.5, "octaveScale": 2.0, "octaves": 1, "positionAmount": {"m": 0, "s": 1.0}, "quality": 0, "remapEnabled": false, "rotationAmount": {"m": 0, "s": 0.0}, "scrollSpeed": {"m": 0, "s": 0.0}, "separateAxes": false, "sizeAmount": {"m": 0, "s": 0.0}, "strength": {"m": 3, "n": 0.0, "s": 0.05}, "strengthY": {"m": 3, "n": 1.0, "s": 1.0}, "strengthZ": {"m": 3, "n": 1.0, "s": 1.0}});
    t["modules"]["VelocityModule"] = json!({"enabled": true, "x": {"m": 0, "s": 0.0}, "y": {"m": 3, "n": 0.5, "s": 1.0}, "z": {"m": 3, "n": 0.0, "s": 0.05}});
    let mut truth_sim = Sim::new(&t, 1, streams.clone());
    truth_sim.set_noise_stepped(true);
    let b = truth_sim.initial_block_len;
    let seeded: Vec<DumpParticle> = (40..60)
        .map(|j: i64| DumpParticle {
            age: 30.0 + lead - (j + 1) as f64 / 2.0,
            life: 10.0,
            random_seed: streams.raw(gseed, (j + extra) * b),
            ..Default::default()
        })
        .collect();
    truth_sim.anchor_dump(gseed, 30.0, &seeded, &[]).unwrap();
    let ctx = SystemFrame::identity([0.0, -GRAVITY, 0.0]);
    let mut alive = Vec::new();
    truth_sim.alive(30.0 + truth_sim.tau_shift, &mut alive);
    let shown: Vec<DumpParticle> = alive
        .iter()
        .map(|a| DumpParticle {
            age: a.age,
            life: 10.0,
            velocity: Some([0.0; 3]),
            position: Some(
                truth_sim
                    .state(a.index, a.birth, a.age, a.life, &ctx)
                    .position,
            ),
            ..Default::default()
        })
        .collect();
    assert_eq!(shown.len(), 20);
    let mut s = Sim::new(&t, 1, streams.clone());
    s.set_noise_stepped(true);
    let log = s.anchor_dump(gseed, 30.0, &shown, &[]).unwrap();
    assert!((s.tau_shift - lead).abs() < 1e-9, "{log}");
    assert!(log.contains("20 of 20 listed found"), "{log}");
    let shifted: Vec<DumpParticle> = shown
        .iter()
        .map(|p| DumpParticle {
            position: p.position.map(|q| [q[0] + 0.05, q[1], q[2]]),
            ..*p
        })
        .collect();
    let mut off = Sim::new(&t, 1, streams.clone());
    off.set_noise_stepped(true);
    assert!(off.anchor_dump(gseed, 30.0, &shifted, &[]).is_err());
}

/// A Loop arc: the game's stream does not place the particles, so their positions show no draw.
#[test]
#[allow(clippy::approx_constant)]
fn anchor_dump_ignores_positions_off_the_stream() {
    let mut t = tag(0.0, 2.0, 100.0, 10.0, 5.0);
    t["modules"]["RotationModule"] =
        json!({"enabled": true, "curve": {"m": 3, "n": 0.0, "s": 0.785398}});
    t["modules"]["ShapeModule"] =
        json!({"type": 0, "radius": {"value": 1.0}, "arc": {"value": 360.0, "mode": 1}});
    let streams = Rc::new(GameStreams::default());
    let (gseed, lead, extra) = (12345u32, 0.13, 3i64);
    let b = Sim::new(&t, 1, streams.clone()).initial_block_len;
    let parts: Vec<DumpParticle> = (40..60)
        .map(|j: i64| {
            let age = 30.0 + lead - (j + 1) as f64 / 2.0;
            let rs = streams.raw(gseed, (j + extra) * b).unwrap();
            let deg = (0.785398 * generate_random(rs, GAME_HASH_ROTATION, 0) * age).to_degrees();
            DumpParticle {
                age,
                life: 10.0,
                size: Some(1.0),
                rotation_3d: Some([0.0, 0.0, deg]),
                position: Some([9.0, 9.0, 9.0]),
                ..Default::default()
            }
        })
        .collect();
    let mut s = Sim::new(&t, 1, streams.clone());
    let log = s.anchor_dump(gseed, 30.0, &parts, &[]).unwrap();
    assert!(log.contains("20 of 20 listed found"), "{log}");
}
