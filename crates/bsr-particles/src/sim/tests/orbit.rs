use super::*;
use crate::rng::{generate_random, GAME_HASH_ORBITAL};
use crate::sim::stepped_path::{orbit_closed, orbit_step, orbit_turn};

/// Turned about y at pi/2 rad/s from 1 m/s: after 1 s at (2/pi, 0, 2/pi).
#[test]
fn orbital_velocity() {
    let mut t = tag(0.0, 1.0, 100.0, 10.0, 5.0);
    t["modules"]["InitialModule"]["startSpeed"] = json!({"m": 0, "s": 1.0});
    t["modules"]["VelocityModule"] =
        json!({"enabled": true, "orbitalY": {"m": 0, "s": std::f64::consts::FRAC_PI_2}});
    let mut s = Sim::new(&t, 1, Rc::new(GameStreams::default()));
    let ctx = SystemFrame::identity([0.0; 3]);
    let straight = s.state(0, 1.0, 1.0, 10.0, &ctx).position;
    s.orbital_on = true;
    let p = s.state(0, 1.0, 1.0, 10.0, &ctx).position;
    let len =
        (straight[0] * straight[0] + straight[1] * straight[1] + straight[2] * straight[2]).sqrt();
    assert!((len - 1.0).abs() < 1e-6, "{straight:?}");
    let k = 2.0 / std::f64::consts::PI;
    let pl = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
    assert!((pl - (2.0f64).sqrt() * k).abs() < 0.02, "{p:?} {pl}");
    let cos = (p[0] * straight[0] + p[1] * straight[1] + p[2] * straight[2]) / pl;
    assert!(
        (cos - std::f64::consts::FRAC_1_SQRT_2).abs() < 0.02,
        "{cos}"
    );
    // a World-space system orbits in the system's frame too; a Custom-space one keeps its line
    for (space, world, orbits) in [
        (1, false, true),
        (0, true, true),
        (1, true, true),
        (2, false, false),
    ] {
        let mut t2 = t.clone();
        t2["moveWithTransform"] = json!(space);
        t2["modules"]["VelocityModule"]["inWorldSpace"] = json!(world);
        let mut s2 = Sim::new(&t2, 1, Rc::new(GameStreams::default()));
        s2.orbital_on = true;
        let q = s2.state(0, 1.0, 1.0, 10.0, &ctx).position;
        let want = if orbits { p } else { straight };
        assert!(
            (0..3).all(|a| (q[a] - want[a]).abs() < 1e-9),
            "{space} {world}: {q:?} {want:?}"
        );
    }
    let mut t3 = t.clone();
    t3["modules"]["ExternalForcesModule"] = json!({"enabled": true});
    let mut s3 = Sim::new(&t3, 1, Rc::new(GameStreams::default()));
    s3.orbital_on = true;
    let q = s3.state(0, 1.0, 1.0, 10.0, &ctx).position;
    assert!((0..3).all(|a| (q[a] - p[a]).abs() < 1e-9), "{q:?} {p:?}");
}

/// The orbit core scales its dt by the speed modifier, as SimulateParticles does.
#[test]
fn speed_modifier_scales_the_orbit() {
    let mut t = tag(0.0, 1.0, 100.0, 10.0, 5.0);
    t["modules"]["InitialModule"]["startSpeed"] = json!({"m": 0, "s": 1.0});
    t["modules"]["VelocityModule"] = json!({"enabled": true, "orbitalY": {"m": 0, "s": std::f64::consts::FRAC_PI_2}, "radial": {"m": 0, "s": 0.5}});
    let mut plain = Sim::new(&t, 1, Rc::new(GameStreams::default()));
    t["modules"]["VelocityModule"]["speedModifier"] = json!({"m": 0, "s": 2.0});
    let mut doubled = Sim::new(&t, 1, Rc::new(GameStreams::default()));
    plain.orbital_on = true;
    doubled.orbital_on = true;
    let ctx = SystemFrame::identity([0.0; 3]);
    let want = plain.state(0, 1.0, 2.0, 10.0, &ctx).position;
    let got = doubled.state(0, 1.0, 1.0, 10.0, &ctx).position;
    assert!(
        (0..3).all(|a| (got[a] - want[a]).abs() < 0.05),
        "{got:?} {want:?}"
    );
}

/// The orbit curves are read at the particle's age before the step.
#[test]
fn orbit_curve_at_the_step_start() {
    let mut t = tag(0.0, 1.0, 100.0, 0.1, 5.0);
    let falling = json!({"c": {"k": [[0.0, 1.0, -1.0, -1.0, 0, 0.333333, 0.333333], [1.0, 0.0, -1.0, -1.0, 0, 0.333333, 0.333333]], "post": 2, "pre": 2}, "m": 1, "s": 20.0});
    t["modules"]["VelocityModule"] =
        json!({"enabled": true, "orbitalY": falling, "orbitalOffsetX": {"m": 0, "s": -1.0}});
    let mut s = Sim::new(&t, 1, Rc::new(GameStreams::default()));
    s.orbital_on = true;
    let h = s.path_step().unwrap();
    let p = s
        .state(0, 1.0, h, 0.1, &SystemFrame::identity([0.0; 3]))
        .position;
    let turned = p[2].atan2(p[0] + 1.0).abs();
    assert!((turned - 20.0 * h).abs() < 1e-4, "{turned} {}", 20.0 * h);
}

/// A game-stream particle's two-constant orbit takes output 2 of GenerateRandom(randomSeed +
/// 0xd1293bac) for z.
#[test]
fn orbital_random_is_the_particles_game_draw() {
    let mut t = tag(0.0, 2.0, 100.0, 10.0, 5.0);
    t["modules"]["VelocityModule"] = json!({"enabled": true, "orbitalZ": {"m": 3, "n": -0.1, "s": 0.1}, "orbitalOffsetX": {"m": 0, "s": 1.0}});
    let streams = Rc::new(GameStreams::default());
    let gseed = 12345u32;
    let mut s = Sim::new(&t, 1, streams.clone());
    let b = s.initial_block_len;
    let seeds: Vec<(f64, u32)> = (40..60)
        .map(|j: i64| {
            (
                30.0 - (j + 1) as f64 / 2.0,
                streams.raw(gseed, j * b).unwrap(),
            )
        })
        .collect();
    let parts: Vec<DumpParticle> = seeds
        .iter()
        .map(|&(age, rs)| DumpParticle {
            age,
            life: 10.0,
            random_seed: Some(rs),
            ..Default::default()
        })
        .collect();
    s.anchor_dump(gseed, 30.0, &parts, &[]).unwrap();
    s.orbital_on = true;
    let ctx = SystemFrame::identity([0.0; 3]);
    let mut alive = Vec::new();
    s.alive(30.0 + s.tau_shift, &mut alive);
    assert_eq!(alive.len(), 20);
    for a in &alive {
        let rs = seeds.iter().find(|x| (x.0 - a.age).abs() < 1e-6).unwrap().1;
        let w = -0.1 + 0.2 * generate_random(rs, GAME_HASH_ORBITAL, 2);
        let p = s.state(a.index, a.birth, a.age, a.life, &ctx).position;
        let turned = (-p[1]).atan2(1.0 - p[0]);
        assert!(
            (turned - w * a.age).abs() < 2e-3,
            "{turned} vs {}",
            w * a.age
        );
    }
}

/// UnityPlayer.dll 1.44.1: R = Ry(a.y) Rx(a.x) Rz(a.z), a 90 Hz frame x simulationSpeed.
#[test]
fn orbital_step_is_unitys() {
    let (wh, r): (Vector3, Vector3) = ([0.556, -0.33, 0.043], [3.0, -1.5, 2.25]);
    let (cx, sx, cy, sy, cz, sz) = (
        wh[0].cos(),
        wh[0].sin(),
        wh[1].cos(),
        wh[1].sin(),
        wh[2].cos(),
        wh[2].sin(),
    );
    // the disassembly's rows
    let m = [
        (sx * sy * sz + cz * cy) * r[0] + (sx * sy * cz - sz * cy) * r[1] + sy * cx * r[2],
        sz * cx * r[0] + cz * cx * r[1] - sx * r[2],
        (sx * cy * sz - cz * sy) * r[0] + (sx * cy * cz + sy * sz) * r[1] + cx * cy * r[2],
    ];
    let mut v = r;
    quat_rotate(&orbit_turn(&wh).unwrap(), &mut v);
    assert!((0..3).all(|a| (v[a] - m[a]).abs() < 1e-12), "{v:?} {m:?}");
    assert!(
        (orbit_step(1.0) - 1.0 / 90.0).abs() < 1e-15
            && (orbit_step(1.587) - 1.587 / 90.0).abs() < 1e-15
    );
    // 39x: 0.433 s per frame, two sub-steps
    assert!(
        (orbit_step(39.0) - 39.0 / 180.0).abs() < 1e-12,
        "{}",
        orbit_step(39.0)
    );
    // the table equals the map p' = c + R (p - c) + radial h n + v h stepped by hand
    let mut t = tag(0.0, 1.0, 100.0, 10.0, 5.0);
    t["moveWithTransform"] = json!(1);
    t["simulationSpeed"] = json!(1.6);
    t["modules"]["InitialModule"]["startSpeed"] = json!({"m": 0, "s": 9.3});
    t["modules"]["VelocityModule"] = json!({"enabled": true, "inWorldSpace": true, "orbitalX": {"m": 0, "s": 5.56}, "orbitalY": {"m": 0, "s": -3.3}, "orbitalZ": {"m": 0, "s": 0.43}, "orbitalOffsetX": {"m": 0, "s": 39.48}, "orbitalOffsetY": {"m": 0, "s": 7.92}, "orbitalOffsetZ": {"m": 0, "s": 6.59}, "radial": {"m": 0, "s": -2.0}});
    let mut s = Sim::new(&t, 3, Rc::new(GameStreams::default()));
    s.orbital_on = true;
    let ctx = SystemFrame::identity([0.0; 3]);
    let h = orbit_step(1.6);
    let n = 40;
    let got = s.state(0, 1.0, n as f64 * h, 10.0, &ctx).position;
    let lin = |age: f64| {
        let mut p = [0.0; 3];
        let mut v = [0.0; 3];
        s.motion(
            &s.entries[0],
            s.loop_time(1.0),
            age,
            10.0,
            &ctx,
            &mut p,
            &mut v,
        );
        p
    };
    let (c, q) = (
        [39.48, 7.92, 6.59],
        orbit_turn(&[5.56 * h, -3.3 * h, 0.43 * h]).unwrap(),
    );
    let mut p = lin(0.0);
    for j in 0..n {
        let mut rel = [p[0] - c[0], p[1] - c[1], p[2] - c[2]];
        quat_rotate(&q, &mut rel);
        let len = (rel[0] * rel[0] + rel[1] * rel[1] + rel[2] * rel[2]).sqrt();
        let (a, b) = (lin(j as f64 * h), lin((j + 1) as f64 * h));
        p = [0, 1, 2].map(|i| c[i] + rel[i] - 2.0 * h * rel[i] / len + b[i] - a[i]);
    }
    assert!(
        (0..3).all(|a| (got[a] - p[a]).abs() < 1e-3),
        "{got:?} {p:?}"
    );
}

/// Frame by frame, a seek back and forth, or a fresh simulation per age, bit for bit.
#[test]
fn tables_are_order_free() {
    let ctx = SystemFrame::identity([0.0; 3]);
    let mut t = tag(0.0, 4.0, 100.0, 12.0, 5.0);
    t["modules"]["InitialModule"]["startSpeed"] = json!({"m": 3, "n": 0.5, "s": 3.0});
    t["modules"]["VelocityModule"] = json!({"enabled": true, "orbitalY": {"m": 0, "s": 0.8}, "orbitalOffsetX": {"m": 0, "s": 2.0}, "radial": {"m": 3, "n": -0.5, "s": 1.5}});
    t["modules"]["NoiseModule"] = json!({"enabled": true, "strength": {"m": 0, "s": 1.5}, "frequency": 0.7, "quality": 2, "octaves": 1, "positionAmount": {"m": 0, "s": 1.0}, "rotationAmount": {"m": 0, "s": 0.5}, "scrollSpeed": {"m": 0, "s": 0.3}});
    let ages: Vec<f64> = (0..1000).map(|i| i as f64 / 90.0).collect();
    let picks = [0usize, 7, 9, 10, 333, 512, 900, 999];
    let mut seq = Sim::new(&t, 3, Rc::new(GameStreams::default()));
    seq.orbital_on = true;
    let mut want = Vec::new();
    for k in 0..5u64 {
        for (i, &age) in ages.iter().enumerate() {
            let st = seq.state(k, 1.0, age, 12.0, &ctx);
            if picks.contains(&i) {
                want.push((st.position, st.rotation));
            }
        }
    }
    let mut back = Sim::new(&t, 3, Rc::new(GameStreams::default()));
    back.orbital_on = true;
    let mut n = 0;
    for k in 0..5u64 {
        for &i in &picks {
            let mut fresh = Sim::new(&t, 3, Rc::new(GameStreams::default()));
            fresh.orbital_on = true;
            let a = fresh.state(k, 1.0, ages[i], 12.0, &ctx);
            assert_eq!(
                (a.position, a.rotation),
                want[n],
                "fresh k {k} age {}",
                ages[i]
            );
            let mut lone = Sim::new(&t, 3, Rc::new(GameStreams::default()));
            lone.orbital_on = true;
            assert_eq!(lone.position_at(k, 1.0, ages[i], 12.0, &ctx), a.position);
            n += 1;
        }
        for (j, &i) in picks.iter().enumerate().rev() {
            let b = back.state(k, 1.0, ages[i], 12.0, &ctx);
            assert_eq!(
                (b.position, b.rotation),
                want[k as usize * picks.len() + j],
                "backwards k {k} age {}",
                ages[i]
            );
        }
    }
}

#[test]
fn long_lives_orbit_at_the_update_step() {
    let ctx = SystemFrame::identity([0.0; 3]);
    let mut t = tag(0.0, 1.0, 100.0, 1000.0, 5.0);
    t["modules"]["InitialModule"]["startSpeed"] = json!({"m": 0, "s": 3.0});
    t["modules"]["VelocityModule"] = json!({"enabled": true, "orbitalY": {"m": 0, "s": 0.9}, "orbitalOffsetX": {"m": 0, "s": 6.0}});
    let sim = |constant: bool| {
        let mut s = Sim::new(&t, 7, Rc::new(GameStreams::default()));
        s.orbital_on = true;
        s.orbital.as_mut().unwrap().constant = constant;
        s
    };
    let (mut long, mut short, mut table) = (sim(true), sim(true), sim(false));
    for k in 0..3u64 {
        for &age in &[0.5, 20.0, 44.0] {
            let p = long.state(k, 2.0, age, 1000.0, &ctx).position;
            assert_eq!(
                p,
                short.state(k, 2.0, age, 60.0, &ctx).position,
                "k {k} age {age}"
            );
            let q = table.state(k, 2.0, age, 1000.0, &ctx).position;
            let d = (0..3).map(|i| (p[i] - q[i]).abs()).fold(0.0, f64::max);
            assert!(d < 1e-3, "k {k} age {age}: closed {p:?} steps {q:?}");
        }
    }
}

#[test]
fn orbit_closed_form_matches_the_steps() {
    let ctx = SystemFrame::identity([0.0; 3]);
    let mut t = tag(0.0, 1.0, 100.0, 90.0, 5.0);
    t["modules"]["InitialModule"]["startSpeed"] = json!({"m": 3, "n": 0.5, "s": 3.0});
    t["modules"]["VelocityModule"] = json!({"enabled": true, "orbitalX": {"m": 0, "s": 0.05}, "orbitalY": {"m": 3, "n": 0.2, "s": 0.9}, "orbitalZ": {"m": 0, "s": 0.002}, "orbitalOffsetX": {"m": 0, "s": 6.0}, "orbitalOffsetZ": {"m": 0, "s": -2.5}});
    let mut a = Sim::new(&t, 7, Rc::new(GameStreams::default()));
    a.orbital_on = true;
    let mut b = Sim::new(&t, 7, Rc::new(GameStreams::default()));
    b.orbital_on = true;
    b.orbital.as_mut().unwrap().constant = false;
    // the table keeps its offsets in f32: they drift by ~1e-4 of the radius
    for k in 0..6u64 {
        for &age in &[0.0, 0.004, 1.3, 17.77, 60.5, 89.99, 90.0] {
            let (p, q) = (
                a.state(k, 2.0, age, 90.0, &ctx).position,
                b.state(k, 2.0, age, 90.0, &ctx).position,
            );
            let d = (0..3).map(|i| (p[i] - q[i]).abs()).fold(0.0, f64::max);
            let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2]).sqrt();
            assert!(
                d < 1e-3 * len.max(1.0),
                "k {k} age {age}: closed {p:?} steps {q:?}"
            );
        }
    }
    let (p0, v, h, c, w): (Vector3, Vector3, f64, Vector3, Vector3) = (
        [3.0, -1.0, 7.5],
        [0.4, 2.0, -1.1],
        1.0 / 90.0,
        [6.0, 0.5, -2.5],
        [0.05 / 90.0, 0.7 / 90.0, 0.002 / 90.0],
    );
    let ang = (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt();
    let (s, cs) = ((0.5 * ang).sin() / ang, (0.5 * ang).cos());
    let q = [w[0] * s, w[1] * s, w[2] * s, cs];
    let mut pp = p0;
    for n in 1..=9000 {
        let mut rel = [0, 1, 2].map(|i| pp[i] - c[i]);
        quat_rotate(&q, &mut rel);
        pp = [0, 1, 2].map(|i| c[i] + rel[i] + v[i] * h);
        if n % 1500 == 0 {
            let off = orbit_closed(n as f64, &p0, &v, h, &c, &w, ang, Some(&q));
            let lin = [0, 1, 2].map(|i| p0[i] + n as f64 * v[i] * h);
            let d = (0..3)
                .map(|i| (lin[i] + off[i] - pp[i]).abs())
                .fold(0.0, f64::max);
            assert!(d < 1e-9, "n {n}: {d}");
        }
    }
    t["modules"]["VelocityModule"]["radial"] = json!({"m": 3, "n": -2.0, "s": 4.0});
    let mut a = Sim::new(&t, 7, Rc::new(GameStreams::default()));
    a.orbital_on = true;
    let mut b = Sim::new(&t, 7, Rc::new(GameStreams::default()));
    b.orbital_on = true;
    b.orbital.as_mut().unwrap().constant = false;
    for k in 0..4u64 {
        for &age in &[0.5, 33.3, 119.0] {
            assert_eq!(
                a.state(k, 2.0, age, 120.0, &ctx).position,
                b.state(k, 2.0, age, 120.0, &ctx).position,
                "k {k} age {age}"
            );
        }
    }
}

#[test]
fn scheduled_steps_follow_the_frames() {
    let mut t = tag(0.0, 1.0, 100.0, 10.0, 5.0);
    t["modules"]["InitialModule"]["startSpeed"] = json!({"m": 0, "s": 9.3});
    t["modules"]["VelocityModule"] = json!({"enabled": true, "orbitalY": {"m": 0, "s": -3.3}, "orbitalOffsetX": {"m": 0, "s": 3.0}, "radial": {"m": 0, "s": -2.0}});
    let mut s = Sim::new(&t, 3, Rc::new(GameStreams::default()));
    s.orbital_on = true;
    s.step_schedule
        .set((0.0, 0.0), &[1.0, 2.7, 2.75, 2.8, 2.85, 2.9], true);
    let ctx = SystemFrame::identity([0.0; 3]);
    let (birth, age) = (1.0, 1.9);
    let got = s.state(0, birth, age, 10.0, &ctx).position;
    let lin = |age: f64| {
        let mut p = [0.0; 3];
        let mut v = [0.0; 3];
        s.motion(
            &s.entries[0],
            s.loop_time(birth),
            age,
            10.0,
            &ctx,
            &mut p,
            &mut v,
        );
        p
    };
    let c = [3.0, 0.0, 0.0];
    let (mut p, mut a) = (lin(0.0), 0.0);
    for h in [1.7 / 6.0; 6].into_iter().chain([0.05; 4]) {
        let mut rel = [p[0] - c[0], p[1] - c[1], p[2] - c[2]];
        quat_rotate(&orbit_turn(&[0.0, -3.3 * h, 0.0]).unwrap(), &mut rel);
        let len = (rel[0] * rel[0] + rel[1] * rel[1] + rel[2] * rel[2]).sqrt();
        let (from, to) = (lin(a), lin(a + h));
        p = [0, 1, 2].map(|i| c[i] + rel[i] - 2.0 * h * rel[i] / len + to[i] - from[i]);
        a += h;
    }
    let off = |x: &Vector3| (0..3).map(|i| (x[i] - p[i]).abs()).fold(0.0, f64::max);
    assert!(off(&got) < 1e-6, "{got:?} {p:?}");
    s.step_schedule.clear();
    let uniform = s.state(0, birth, age, 10.0, &ctx).position;
    assert!(off(&uniform) > 0.05, "{uniform:?} {p:?}");
}

#[test]
fn lifetime_velocity_is_a_left_sum_on_the_orbit_steps() {
    let mut t = tag(0.0, 1.0, 100.0, 10.0, 5.0);
    t["modules"]["VelocityModule"] = json!({"enabled": true, "orbitalOffsetX": {"m": 0, "s": -3.0}, "radial": {"m": 0, "s": 2.0}, "x": {"m": 0, "s": 0.0}, "y": {"c": {"k": [[0.0, 0.0, -1.0, -1.0, 0, 0.333333, 0.333333], [1.0, -1.0, -1.0, -1.0, 0, 0.333333, 0.333333]], "post": 2, "pre": 2}, "m": 1, "s": 2.0}, "z": {"m": 0, "s": 0.0}});
    let ctx = SystemFrame::identity([0.0; 3]);
    let h = orbit_step(1.0);
    let uniform = vec![h; 120];
    let scheduled: Vec<f64> = [1.7 / 6.0; 6].into_iter().chain([0.05; 4]).collect();
    for (steps, frames) in [
        (uniform, None),
        (scheduled, Some([1.0, 2.7, 2.75, 2.8, 2.85, 2.9])),
    ] {
        let mut s = Sim::new(&t, 3, Rc::new(GameStreams::default()));
        s.orbital_on = true;
        if let Some(f) = frames {
            s.step_schedule.set((0.0, 0.0), &f, true);
        }
        let age: f64 = steps.iter().sum();
        let got = s.state(0, 1.0, age, 10.0, &ctx).position;
        let c = [-3.0, 0.0, 0.0];
        let mut p = s.entries[0].position;
        let mut exact = p;
        let mut a = 0.0;
        for &h in &steps {
            for (q, left) in [(&mut p, true), (&mut exact, false)] {
                let rel = [0, 1, 2].map(|i| q[i] - c[i]);
                let len = (rel[0] * rel[0] + rel[1] * rel[1] + rel[2] * rel[2]).sqrt();
                *q = [0, 1, 2].map(|i| c[i] + rel[i] + 2.0 * h * rel[i] / len);
                q[1] += if left {
                    -0.2 * a * h
                } else {
                    -0.1 * ((a + h) * (a + h) - a * a)
                };
            }
            a += h;
        }
        let off = |x: &Vector3| (0..3).map(|i| (x[i] - p[i]).abs()).fold(0.0, f64::max);
        assert!(off(&got) < 2e-5, "{got:?} {p:?}");
        assert!(off(&exact) > 1e-3, "{exact:?} {p:?}");
    }
    let mut s = Sim::new(&t, 3, Rc::new(GameStreams::default()));
    let n = 300;
    let got = s.state(0, 1.0, n as f64 * h, 10.0, &ctx).position;
    let p = s.entries[0].position;
    let left: f64 = (0..n).map(|j| -0.2 * j as f64 * h * h).sum();
    assert!((got[1] - p[1] - left).abs() < 1e-3, "{got:?} {p:?} {left}");
}
