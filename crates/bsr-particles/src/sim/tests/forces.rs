use super::*;
use crate::sim::stepped_path::{orbit_step, orbit_turn};

/// Falling onto a floor 1 below: free fall 1 = g t² / 2, t = 0.4515 s; resting at its radius.
#[test]
fn world_collisions_kill_and_rest() {
    use crate::collide::{ColliderInstance, CollisionWorld, Geom};
    use crate::field::Affine;
    let floor = vec![
        [
            [-50.0, -1.0, -50.0],
            [-50.0, -1.0, 50.0],
            [50.0, -1.0, 50.0],
        ],
        [
            [-50.0, -1.0, -50.0],
            [50.0, -1.0, 50.0],
            [50.0, -1.0, -50.0],
        ],
    ];
    let id = Affine([
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
    ]);
    let world = Rc::new(CollisionWorld::new(&[ColliderInstance {
        geom: Rc::new(Geom::Tris(floor)),
        world: id,
        layer: 0,
        id: 1,
    }]));
    let falling = |loss: f64, dampen: f64| {
        let mut t = tag(0.0, 1.0, 100.0, 5.0, 5.0);
        t["modules"]["InitialModule"]["gravityModifier"] = json!({"m": 0, "s": 1.0});
        t["modules"]["InitialModule"]["startSize"] = json!({"m": 0, "s": 0.2});
        t["modules"]["CollisionModule"] = json!({"enabled": true, "type": 1, "m_Dampen": {"m": 0, "s": dampen}, "m_Bounce": {"m": 0, "s": 0.0}, "m_EnergyLossOnCollision": {"m": 0, "s": loss}, "minKillSpeed": 0.0, "maxKillSpeed": 10000.0, "radiusScale": 1.0, "collidesWith": {"m_Bits": 4294967295u32}});
        let mut s = Sim::new(&t, 3, Rc::new(GameStreams::default()));
        s.set_collision_world(Some(world.clone()));
        s.set_collision_frame(SystemFrame::identity([0.0, -GRAVITY, 0.0]));
        s
    };
    let mut kill = falling(1.0, 0.0);
    assert!(kill.collides() && kill.path_step().is_some());
    // births at 1, 2, 3 ...: at 3.0 the ones born at 1.0 and 2.0 are dead
    let mut out = Vec::new();
    kill.alive(3.0, &mut out);
    assert_eq!(out.len(), 1, "{out:?}");
    let k1 = kill.kill_age(0, 1.0, 2.0, 5.0);
    let h = kill.field_step;
    assert!(
        k1 > 0.4 && k1 < 0.5 + h && (k1 / h - (k1 / h).round()).abs() < 1e-9,
        "{k1}"
    );
    let mut hits = Vec::new();
    kill.collision_hits(0, 1.0, 2.0, 5.0, &mut hits);
    assert_eq!(hits.len(), 1);
    assert!(
        (hits[0].1[1] + 1.0 - 0.1).abs() < 0.02,
        "the response puts it at its radius above the floor: {hits:?}"
    );
    let mut child = Sim::new(
        &tag(3.0, 0.0, 100.0, 1.0, 5.0),
        4,
        Rc::new(GameStreams::default()),
    );
    child.attach_to_parent(&json!({"type": 1, "properties": 0, "emitProbability": 1.0}));
    let mut c = Vec::new();
    child.alive_collision(1.8, &[(0, 1.0, 5.0, hits[0].0)], &mut c);
    assert_eq!(c.len(), 3);
    assert!(c
        .iter()
        .all(|a| (a.birth - (1.0 + hits[0].0)).abs() < 1e-12));
    let mut rest = falling(0.0, 0.4);
    let st = rest.state(
        0,
        1.0,
        2.0,
        5.0,
        &SystemFrame::identity([0.0, -GRAVITY, 0.0]),
    );
    assert!(
        (st.position[1] + 1.0 - 0.1).abs() < 0.02,
        "{:?}",
        st.position
    );
    assert!(rest.kill_age(0, 1.0, 2.0, 5.0).is_infinite());
}

/// A non-procedural (World-space) system takes the speed modifier all along.
#[test]
fn procedural_prewarm_ignores_the_speed_modifier() {
    let ctx = SystemFrame::identity([0.0; 3]);
    let mut t = tag(0.0, 4.0, 100.0, 5.0, 5.0);
    t["prewarm"] = json!(true);
    t["modules"]["VelocityModule"] = json!({"enabled": true, "z": {"m": 1, "s": 5.0, "c": {"k": [[0.0, -0.27, 0.0, -1.1, 0, 0.333333, 0.333333], [0.664, -1.0, -1.1, 0.0, 0, 0.333333, 0.333333]], "pre": 2, "post": 2}}, "speedModifier": {"m": 0, "s": 24.55}});
    let mut s = Sim::new(&t, 3, Rc::new(GameStreams::default()));
    assert!(s.procedural_prewarm() && (s.prewarm_span - 5.0).abs() < 1e-12);
    let (birth, age) = (0.5, 5.0 - 0.01);
    let z = s.state(0, birth, age, 5.0, &ctx).position[2];
    let (zp, zt) = (
        s.state(0, birth, 4.5, 5.0, &ctx).position[2],
        s.state(0, birth, 0.0, 5.0, &ctx).position[2],
    );
    let mut w = t.clone();
    w["moveWithTransform"] = json!(1);
    let mut sw = Sim::new(&w, 3, Rc::new(GameStreams::default()));
    assert!(!sw.procedural_prewarm());
    let zw = sw.state(0, birth, age, 5.0, &ctx).position[2];
    // the prewarm part: the velocity alone (|z| ~ 16); after the Play x 24.55 (~ -60)
    assert!((zp - zt) < -10.0 && (zp - zt) > -25.0, "{zp} {zt}");
    assert!((z - zp) < -50.0 && (z - zp) > -70.0, "{z} {zp}");
    assert!(zw < -300.0, "{zw}");
    let born_after =
        s.state(1, 5.5, 0.5, 5.0, &ctx).position[2] - s.state(1, 5.5, 0.0, 5.0, &ctx).position[2];
    let world_after =
        sw.state(1, 5.5, 0.5, 5.0, &ctx).position[2] - sw.state(1, 5.5, 0.0, 5.0, &ctx).position[2];
    assert!(
        (born_after - world_after).abs() < 1e-9,
        "{born_after} {world_after}"
    );
}

/// Against a direct step loop in the game's module order, World and Local space.
#[test]
fn force_field_steps_are_unitys() {
    use crate::field::{Affine, FieldParams};
    // a mild pull keeps the f32 table and this f64 loop together
    let params = Rc::new(FieldParams::parse(
        &json!({"m_Shape": 0, "m_StartRange": 0.0, "m_EndRange": 5.9, "m_GravityFocus": 0.2, "m_GravityCurve": {"m": 0, "s": 0.02}}),
    ));
    let (c, s) = (0.6f64.cos(), 0.6f64.sin());
    let world = Affine([
        [8.0 * c, 0.0, 8.0 * s, -12.0],
        [0.0, 8.0, 0.0, 1.0],
        [-8.0 * s, 0.0, 8.0 * c, 20.0],
    ]);
    let field = ActingField {
        params: params.clone(),
        world,
        inv: world.inverse().unwrap(),
    };
    let mut ctx = SystemFrame::identity([0.0; 3]);
    ctx.position = [3.0, 5.0, 26.0];
    ctx.rotation = crate::vecmath::quat_from_euler_deg([20.0, 50.0, -10.0]);
    ctx.scale = [2.0, 2.0, 2.0];
    for space in [1, 0] {
        let mut t = tag(0.0, 1.0, 100.0, 12.0, 5.0);
        t["moveWithTransform"] = json!(space);
        t["simulationSpeed"] = json!(1.6);
        t["modules"]["InitialModule"]["startSpeed"] = json!({"m": 0, "s": 3.0});
        t["modules"]["VelocityModule"] = json!({"enabled": true, "orbitalY": {"m": 0, "s": 2.5}, "orbitalOffsetX": {"m": 0, "s": 1.5}, "radial": {"m": 0, "s": 0.3}});
        t["modules"]["ExternalForcesModule"] =
            json!({"enabled": true, "multiplierCurve": {"m": 0, "s": 1.3}, "influenceFilter": 0});
        let mut sim = Sim::new(&t, 3, Rc::new(GameStreams::default()));
        sim.orbital_on = true;
        sim.set_fields(vec![field.clone()], vec![1]);
        let h = orbit_step(1.6);
        let n = 300;
        let got = sim.state(0, 1.0, n as f64 * h, 12.0, &ctx);
        let lin = |sim: &Sim, age: f64| {
            let (mut p, mut v) = ([0.0; 3], [0.0; 3]);
            sim.motion(
                &sim.entries[0],
                sim.loop_time(1.0),
                age,
                12.0,
                &ctx,
                &mut p,
                &mut v,
            );
            p
        };
        let q = orbit_turn(&[0.0, 2.5 * h, 0.0]).unwrap();
        let cen = [1.5, 0.0, 0.0];
        let (mut p, mut u) = (lin(&sim, 0.0), [0.0f64; 3]);
        let mut inside = 0;
        for j in 0..n {
            let pw = ctx.point_to_world(&p);
            let pf = field.inv.point(&pw);
            let d = (pf[0] * pf[0] + pf[1] * pf[1] + pf[2] * pf[2]).sqrt();
            if d <= 5.9 {
                inside += 1;
                let qw = world.vector(&pf);
                let dir = if space == 1 {
                    let l = (qw[0] * qw[0] + qw[1] * qw[1] + qw[2] * qw[2]).sqrt();
                    ctx.vector_to_frame(&[qw[0] / l, qw[1] / l, qw[2] / l])
                } else {
                    let v = ctx.vector_to_frame(&qw);
                    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                    [v[0] / l, v[1] / l, v[2] / l]
                };
                let sign = if d < 0.2 * 5.9 { -1.0 } else { 1.0 };
                for a in 0..3 {
                    u[a] += -0.02 * 1.3 * h * 30.0 * sign * dir[a];
                }
            }
            let mut rel = [p[0] - cen[0], p[1] - cen[1], p[2] - cen[2]];
            quat_rotate(&q, &mut rel);
            let len = (rel[0] * rel[0] + rel[1] * rel[1] + rel[2] * rel[2]).sqrt();
            let (a0, a1) = (lin(&sim, j as f64 * h), lin(&sim, (j + 1) as f64 * h));
            p = [0, 1, 2]
                .map(|i| cen[i] + rel[i] + 0.3 * h * rel[i] / len + a1[i] - a0[i] + u[i] * h);
        }
        assert!(
            inside > 50,
            "space {space}: the path stays outside the field ({inside} steps in)"
        );
        let d = (0..3)
            .map(|a| (got.position[a] - p[a]).abs())
            .fold(0.0, f64::max);
        assert!(d < 2e-3, "space {space}: {:?} vs {p:?}", got.position);
        let lv = {
            let (mut q0, mut v) = ([0.0; 3], [0.0; 3]);
            sim.motion(
                &sim.entries[0],
                sim.loop_time(1.0),
                n as f64 * h,
                12.0,
                &ctx,
                &mut q0,
                &mut v,
            );
            v
        };
        assert!(
            (0..3).all(|a| (got.velocity[a] - (lv[a] + u[a])).abs() < 1e-3),
            "space {space}: velocity {:?} vs {:?} + {u:?}",
            got.velocity,
            lv
        );
        // the same set keeps the table; another set (none) restarts it
        sim.set_fields(vec![field.clone()], vec![1]);
        assert_eq!(
            sim.state(0, 1.0, n as f64 * h, 12.0, &ctx).position,
            got.position
        );
        sim.set_fields(Vec::new(), Vec::new());
        let mut plain = Sim::new(&t, 3, Rc::new(GameStreams::default()));
        plain.orbital_on = true;
        assert_eq!(
            sim.state(0, 1.0, n as f64 * h, 12.0, &ctx).position,
            plain.state(0, 1.0, n as f64 * h, 12.0, &ctx).position
        );
    }
}

/// A ramp from 0.015 to -10 over 0.083 s; births before, during and after it.
#[test]
fn force_profile_matches_integration() {
    let step = 1.0 / 60.0;
    let force = |t: f64| -> [f64; 3] {
        let r = ((t - 1.0) / 0.083).clamp(0.0, 1.0);
        [0.015 * (1.0 - r), 0.2 * r, 0.02 + (-10.02) * r]
    };
    let samples: Vec<[f64; 3]> = (0..240).map(|i| force(i as f64 * step)).collect();
    let fp = SampledProfile::new(step, samples.clone()).unwrap();
    let lin = |t: f64| -> [f64; 3] {
        if t <= 0.0 {
            return samples[0];
        }
        let x = t / step;
        let i = (x as usize).min(samples.len() - 2);
        if i + 1 >= samples.len() || x >= (samples.len() - 1) as f64 {
            return samples[samples.len() - 1];
        }
        let u = x - i as f64;
        std::array::from_fn(|c| samples[i][c] + (samples[i + 1][c] - samples[i][c]) * u)
    };
    for &(tb, age) in &[
        (-0.5, 0.4),
        (-0.2, 3.0),
        (0.5, 0.6),
        (0.98, 0.2),
        (1.03, 1.7),
        (3.5, 2.0),
        (4.5, 0.25),
    ] {
        let (d, v) = fp.effect(tb, age);
        let n = 200_000;
        let h = age / n as f64;
        let (mut p, mut w) = ([0.0f64; 3], [0.0f64; 3]);
        for k in 0..n {
            let f0 = lin(tb + k as f64 * h);
            let f1 = lin(tb + (k + 1) as f64 * h);
            for c in 0..3 {
                let w1 = w[c] + 0.5 * (f0[c] + f1[c]) * h;
                p[c] += 0.5 * (w[c] + w1) * h;
                w[c] = w1;
            }
        }
        for c in 0..3 {
            assert!(
                (d[c] - p[c]).abs() < 1e-6,
                "birth {tb} age {age} axis {c}: displacement {} vs {}",
                d[c],
                p[c]
            );
            assert!(
                (v[c] - w[c]).abs() < 1e-6,
                "birth {tb} age {age} axis {c}: velocity {} vs {}",
                v[c],
                w[c]
            );
        }
    }
    // a constant force: v = F t, d = F t² / 2
    let c = SampledProfile::new(step, vec![[0.0, -10.0, 0.0]; 3]).unwrap();
    let (d, v) = c.effect(0.3, 1.2);
    assert!(
        (d[1] + 7.2).abs() < 1e-9 && (v[1] + 12.0).abs() < 1e-9,
        "{d:?} {v:?}"
    );
}
