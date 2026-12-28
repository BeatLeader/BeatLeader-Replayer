use super::*;

/// 6/s, lifetimes 5 - 25 s, a 25 s procedural prewarm, a 10 m sphere.
#[allow(clippy::approx_constant)]
fn sun_surface() -> Value {
    json!({
        "lengthInSec": 25.0, "looping": true, "playOnAwake": true, "prewarm": true, "autoRandomSeed": true,
        "modules": {
            "InitialModule": {"maxNumParticles": 200, "startLifetime": {"m": 3, "n": 5.0, "s": 25.0}, "startSpeed": {"m": 0, "s": 0.0}, "startSize": {"m": 0, "s": 12.0}, "startRotation": {"m": 3, "n": -3.141593, "s": 3.141593}},
            "EmissionModule": {"enabled": true, "rateOverTime": {"m": 0, "s": 6.0}, "rateOverDistance": {"m": 0, "s": 0.0}, "m_Bursts": []},
            "RotationModule": {"enabled": true, "curve": {"m": 3, "n": -0.261799, "s": 0.261799}},
            "ShapeModule": {"enabled": true, "type": 0, "radius": {"mode": 0, "spread": 0.0, "value": 10.0, "speed": {"m": 0, "s": 1.0}}, "radiusThickness": 0.0, "arc": {"mode": 0, "spread": 0.0, "value": 360.0, "speed": {"m": 0, "s": 1.0}}}
        }
    })
}

/// The game's freeze dump (ParticleSystem.time 1.6001, randomSeed 3369073367): 90 particles.
#[test]
fn procedural_prewarm_matches_the_game_dump() {
    let seed = 3_369_073_367u32;
    let mut s = Sim::new(&sun_surface(), 1, Rc::new(GameStreams::default()));
    assert!(s.procedural_prewarm() && !s.cap_binds && s.initial_block_len == 5);
    s.set_game_random(Some((seed, 0)));
    let tau = 25.0 + 1.6001;
    let mut out = Vec::new();
    s.alive(tau, &mut out);
    assert_eq!(out.len(), 90);
    let game = [
        (22.6001, 24.451, [5.85213, -0.39385, -8.09922]),
        (18.4335, 22.0019, [4.46561, 5.21318, 7.27194]),
        (17.4335, 17.4681, [0.68134, -9.93254, -0.93833]),
        (16.6001, 19.9214, [3.60843, 5.47614, -7.54925]),
        (4.1001, 22.1518, [9.56204, -2.91862, 0.22139]),
        (1.6001, 5.0889, [8.37799, -3.30505, -4.34579]),
        (0.6001, 14.2694, [-8.22172, -0.74572, 5.64334]),
        (0.2668, 9.6123, [3.57971, 9.20817, -1.54768]),
    ];
    let ctx = SystemFrame::identity([0.0; 3]);
    for (age, life, pos) in game {
        let a = out
            .iter()
            .find(|a| (a.age - age).abs() < 2e-3)
            .unwrap_or_else(|| panic!("age {age}"));
        assert!(
            (a.life - life).abs() < 2e-4,
            "age {age}: life {} vs {life}",
            a.life
        );
        let p = s.state(a.index, a.birth, a.age, a.life, &ctx).position;
        for i in 0..3 {
            assert!((p[i] - pos[i]).abs() < 1e-3, "age {age}: {p:?} vs {pos:?}");
        }
    }
}

/// 1/s, at most 10, lifetimes 5 - 15 s, a 30 s procedural prewarm.
#[allow(clippy::approx_constant)]
fn prominence() -> Value {
    json!({
        "lengthInSec": 30.0, "looping": true, "playOnAwake": true, "prewarm": true, "autoRandomSeed": true,
        "modules": {
            "InitialModule": {"maxNumParticles": 10, "startLifetime": {"m": 3, "n": 5.0, "s": 15.0}, "startSpeed": {"m": 0, "s": 0.0}, "startSize": {"m": 3, "n": 15.0, "s": 40.0}, "startRotation": {"m": 3, "n": -3.141593, "s": 3.141593}},
            "EmissionModule": {"enabled": true, "rateOverTime": {"m": 0, "s": 1.0}, "rateOverDistance": {"m": 0, "s": 0.0}, "m_Bursts": []},
            "RotationModule": {"enabled": true, "curve": {"m": 3, "n": -0.174533, "s": 0.174533}},
            "ShapeModule": {"enabled": true, "type": 0, "radius": {"mode": 0, "spread": 0.0, "value": 8.0, "speed": {"m": 0, "s": 1.0}}, "radiusThickness": 0.0, "arc": {"mode": 0, "spread": 0.0, "value": 360.0, "speed": {"m": 0, "s": 1.0}}}
        }
    })
}

/// The game's freeze dump (time 1.6001, randomSeed 3516572326): the cap rejects emissions;
/// a clock 3 s ahead finds the same schedule.
#[test]
fn binding_cap_anchors_in_schedule_order() {
    let seed = 3_516_572_326u32;
    let mut s = Sim::new(&prominence(), 1, Rc::new(GameStreams::default()));
    assert!(s.procedural_prewarm() && s.cap_binds);
    // age, life, size, rotation z (degrees), local position
    let game = [
        [8.6, 11.6937, 33.0426, -22.87461, 5.05319, 2.14026, 5.82104],
        [7.6, 11.7951, 23.1591, 75.92438, -3.18143, 7.33192, 0.3484],
        [6.6, 8.0985, 32.3869, -64.1147, -0.48959, -3.00559, 7.39775],
        [
            12.6001, 13.7379, 36.1757, 194.24666, -1.12816, 5.31843, 5.8687,
        ],
        [
            11.6001, 13.1438, 31.3652, -238.14488, -3.58608, -4.3799, -5.65301,
        ],
        [
            10.6, 14.7254, 24.3213, 88.55409, -4.90319, -6.2723, -0.78552,
        ],
        [9.6, 13.772, 25.1759, -18.19601, 7.97304, -0.35138, -0.55416],
        [
            0.6001, 6.9127, 33.8497, -44.70936, 0.31572, -7.95058, 0.82984,
        ],
    ];
    let parts: Vec<DumpParticle> = game
        .iter()
        .map(|g| DumpParticle {
            age: g[0],
            life: g[1],
            random_seed: None,
            size: Some(g[2]),
            rotation_3d: Some([0.0, 0.0, g[3]]),
            start_color: Some([255; 4]),
            ..Default::default()
        })
        .collect();
    let tau = 1.6001 + s.prewarm_span;
    let mut late = Sim::new(&prominence(), 1, Rc::new(GameStreams::default()));
    let log = late.anchor_dump(seed, tau + 3.0, &parts, &[]);
    assert!(log.as_ref().is_ok_and(|l| l.contains("8 of 8")), "{log:?}");
    assert!((late.tau_shift + 3.0).abs() < 1e-6, "{log:?}");
    let log = s.anchor_dump(seed, tau, &parts, &[]);
    assert!(log.as_ref().is_ok_and(|l| l.contains("8 of 8")), "{log:?}");
    let mut out = Vec::new();
    s.alive(tau + s.tau_shift, &mut out);
    assert_eq!(out.len(), 8);
    let ctx = SystemFrame::identity([0.0; 3]);
    for g in game {
        let (age, life, pos) = (g[0], g[1], [g[4], g[5], g[6]]);
        let a = out
            .iter()
            .find(|a| (a.age - age).abs() < 2e-3)
            .unwrap_or_else(|| panic!("age {age}"));
        assert!(
            (a.life - life).abs() < 2e-4,
            "age {age}: life {} vs {life}",
            a.life
        );
        let p = s.state(a.index, a.birth, a.age, a.life, &ctx).position;
        for i in 0..3 {
            assert!((p[i] - pos[i]).abs() < 1e-3, "age {age}: {p:?} vs {pos:?}");
        }
    }
}
