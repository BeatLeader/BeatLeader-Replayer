use super::*;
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
fn orbit_closed_form_matches_the_steps() {
    let ctx = SystemFrame::identity([0.0; 3]);
    let mut t = tag(0.0, 1.0, 100.0, 120.0, 5.0);
    t["modules"]["InitialModule"]["startSpeed"] = json!({"m": 3, "n": 0.5, "s": 3.0});
    t["modules"]["VelocityModule"] = json!({"enabled": true, "orbitalX": {"m": 0, "s": 0.05}, "orbitalY": {"m": 3, "n": 0.2, "s": 0.9}, "orbitalZ": {"m": 0, "s": 0.002}, "orbitalOffsetX": {"m": 0, "s": 6.0}, "orbitalOffsetZ": {"m": 0, "s": -2.5}});
    let mut a = Sim::new(&t, 7, Rc::new(GameStreams::default()));
    a.orbital_on = true;
    let mut b = Sim::new(&t, 7, Rc::new(GameStreams::default()));
    b.orbital_on = true;
    b.orbital.as_mut().unwrap().constant = false;
    // the table keeps its offsets in f32: they drift by ~1e-4 of the radius
    for k in 0..6u64 {
        for &age in &[0.0, 0.004, 1.3, 17.77, 90.5, 119.99, 120.0] {
            let (p, q) = (
                a.state(k, 2.0, age, 120.0, &ctx).position,
                b.state(k, 2.0, age, 120.0, &ctx).position,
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
