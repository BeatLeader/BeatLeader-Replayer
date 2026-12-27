use super::*;
use crate::rng::{generate_random, GAME_HASH_ROTATION_BY_SPEED};
use crate::sim::animated::AnimatedValues;
use crate::sim::limit_velocity::{LimitRandoms, LimitVelocity};
use crate::sim::rotation_by_speed::RotationBySpeed;

/// 4c645 ShardsPS: x 0.994838 x (0 -> 1), y 3.490659 x (0 -> -1) over the speed 0 .. 1.
fn shards_module() -> Value {
    json!({"enabled": true, "range": [0.0, 1.0], "separateAxes": true,
        "curve": {"m": 1, "s": 0.0, "c": {"k": [[0.0, 1.0, 0.0, 0.0, 0, 0.0, 0.0], [1.0, 1.0, 0.0, 0.0, 0, 0.0, 0.0]], "pre": 2, "post": 0}},
        "x": {"m": 1, "s": 0.994838, "c": {"k": [[0.0, 0.0, 1.0, 1.0, 0, 0.0, 0.0], [1.0, 1.0, 1.0, 1.0, 0, 0.0, 0.0]], "pre": 2, "post": 2}},
        "y": {"m": 1, "s": 3.490659, "c": {"k": [[0.0, 0.0, -1.0, -1.0, 0, 0.0, 0.333333], [1.0, -1.0, -1.0, -1.0, 0, 0.333333, 0.0]], "pre": 2, "post": 2}}})
}

fn shards_clamp() -> Value {
    json!({"enabled": true, "magnitude": {"m": 0, "s": 0.0}, "dampen": 0.1, "drag": {"m": 0, "s": 0.0},
        "separateAxis": false, "inWorldSpace": false,
        "multiplyDragByParticleSize": false, "multiplyDragByParticleVelocity": false})
}

fn length(v: &Vector3) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

/// The game's frames from the 113 s freeze to 114 s, then the 9 the harness ran before the dump.
#[test]
fn shards_turn_between_freezes() {
    let mut frames = vec![
        0.1571962, 0.0166637, 0.0166679, 0.0166657, 0.0166685, 0.0166664, 0.0166688, 0.0166682,
        0.016808, 0.0176618, 0.016667, 0.0166675, 0.0166743, 0.0171335, 0.0166663, 0.0166778,
        0.0166614, 0.0166644, 0.0166714, 0.0166628, 0.0239962, 0.0166665, 0.0166661, 0.0166671,
        0.016666, 0.0166666, 0.0166677, 0.0166842, 0.0166615, 0.0166665, 0.0166674, 0.0166669,
        0.0166677, 0.0166666, 0.0166659, 0.0166701, 0.0166608, 0.0166698, 0.0166651, 0.0166708,
        0.0166638, 0.0166686, 0.0166646, 0.0166666, 0.0167503, 0.0166684, 0.016666, 0.0166661,
        0.0166699, 0.0166665, 0.0166673, 0.016665,
    ];
    frames.extend([1.0 / 60.0; 9]);
    let rbs = RotationBySpeed::parse(&shards_module()).unwrap();
    let limit = LimitVelocity::parse(&shards_clamp()).unwrap();
    let randoms = LimitRandoms {
        limit: 0.5,
        drag: 0.5,
    };
    let frame = SystemFrame::identity([0.0, 0.0, -GRAVITY]);
    let mut v = [-0.46203825, -0.03021587, 1.42457843];
    let mut rot = [111.59609f64.to_radians(), -143.27924f64.to_radians()];
    for h in frames {
        v[2] += frame.gravity_local[2] * 0.01 * h;
        limit.apply(&mut v, &[0.0; 3], 0.5, randoms, 1.0, h, &frame, false);
        let w = rbs.angular_velocity(length(&v), 0.5, None);
        rot[0] += w[0] * h;
        rot[1] += w[1] * h;
    }
    let game = [133.73868, -220.9725];
    for a in 0..2 {
        assert!((rot[a].to_degrees() - game[a]).abs() < 0.01, "{rot:?}");
    }
}

/// 43999 StarCrash at 140 s (angularVelocity3D z in degrees, the particles' randomSeed).
#[test]
#[allow(clippy::approx_constant)]
fn two_constants_draw_the_modules_random() {
    let crash = RotationBySpeed::parse(&json!({"enabled": true, "range": [0.0, 1.0],
        "separateAxes": false, "curve": {"m": 3, "n": -0.785398, "s": 0.785398}}))
    .unwrap();
    for (seed, game) in [
        (2118546705u32, -11.41549015),
        (56671453, -23.95992279),
        (1519546289, 0.81206167),
        (3928245331, -3.04788661),
        (2893553593, 17.96035767),
    ] {
        let random = generate_random(seed, GAME_HASH_ROTATION_BY_SPEED, 0);
        let w = crash.angular_velocity(0.0, random, None);
        assert!((w[2].to_degrees() - game).abs() < 1e-4, "{seed}: {w:?}");
        assert_eq!((w[0], w[1]), (0.0, 0.0));
    }
}

/// 4968d Drop/81-85/Particles 4 at 34.9 s: the Drop clip's minScalar at the frame, scalar 0.
#[test]
fn animated_two_constants_read_the_frames_values() {
    let d = 34.9 - 77.0 * 60.0 / 145.0 - 2.5;
    let min = ((32.043724 * d - 39.253563) * d) * d + 8.726646;
    let profile = |z: f64| SampledProfile::new(1.0, vec![[0.0, 0.0, z]; 2]).unwrap();
    let values = AnimatedValues {
        scalar: profile(0.0),
        min_scalar: profile(min),
    };
    let module = RotationBySpeed::parse(&json!({"enabled": true, "range": [0.0, 1.0],
        "separateAxes": false, "curve": {"m": 3, "n": 0.0, "s": 0.0}}))
    .unwrap();
    for (seed, game) in [
        (2373562524u32, 18.13327789),
        (2994912873, 84.74160004),
        (3092780104, 63.88164139),
        (3191220083, 42.09750366),
        (2678126236, 83.79479980),
    ] {
        let random = generate_random(seed, GAME_HASH_ROTATION_BY_SPEED, 0);
        let w = module.angular_velocity(0.0, random, Some((&values, 0.0)));
        assert!((w[2].to_degrees() - game).abs() < 0.01, "{seed}: {w:?}");
    }
}

fn with_module(module: Value) -> Sim {
    let mut t = tag(0.0, 1.0, 100.0, 5.0, 5.0);
    t["modules"]["RotationBySpeedModule"] = module;
    Sim::new(&t, 1, Rc::new(GameStreams::default()))
}

#[test]
fn constant_modes_turn_by_the_age() {
    let mut s = with_module(json!({"enabled": true, "range": [0.0, 1.0],
        "separateAxes": false, "curve": {"m": 3, "n": -2.0, "s": 3.0}}));
    let frame = SystemFrame::identity([0.0; 3]);
    let at = s.state(4, 1.0, 1.5, 5.0, &frame);
    let p = &s.entries[0];
    let rate = p.rotation_sign * (-2.0 + 5.0 * p.rotation_by_speed_random);
    assert!((at.rotation - p.rotation - rate * 1.5).abs() < 1e-12);
    assert!(!at.has_3d);
}

#[test]
fn animated_constant_integrates_the_samples() {
    let mut s = with_module(json!({"enabled": true, "range": [0.0, 1.0],
        "separateAxes": false, "curve": {"m": 0, "s": 0.0}}));
    let ramp: Vec<[f64; 3]> = (0..=120)
        .map(|i| [0.0, 0.0, 6.0 * i as f64 / 60.0])
        .collect();
    s.set_animated(
        AnimatedProperty::RotationBySpeed,
        1.0 / 60.0,
        &ramp,
        &vec![[0.0; 3]; 121],
    )
    .unwrap();
    let frame = SystemFrame::identity([0.0; 3]);
    let at = s.state(0, 0.2, 0.5, 5.0, &frame);
    let p = &s.entries[0];
    let want = p.rotation_sign * 3.0 * (0.7f64.powi(2) - 0.2f64.powi(2));
    assert!(
        (at.rotation - p.rotation - want).abs() < 1e-9,
        "{}",
        at.rotation
    );
}

#[test]
fn animated_two_constants_turn_by_the_random() {
    let mut s = with_module(json!({"enabled": true, "range": [0.0, 1.0],
        "separateAxes": false, "curve": {"m": 3, "n": 0.0, "s": 0.0}}));
    s.set_animated(
        AnimatedProperty::RotationBySpeed,
        1.0 / 60.0,
        &vec![[0.0; 3]; 121],
        &vec![[0.0, 0.0, 2.0]; 121],
    )
    .unwrap();
    let frame = SystemFrame::identity([0.0; 3]);
    let at = s.state(0, 0.2, 0.5, 5.0, &frame);
    let p = &s.entries[0];
    let want = p.rotation_sign * 2.0 * (1.0 - p.rotation_by_speed_random) * 0.5;
    assert!(
        (at.rotation - p.rotation - want).abs() < 1e-9,
        "{} {want}",
        at.rotation - p.rotation
    );
}

fn shards_like() -> Sim {
    let mut t = tag(0.0, 1.0, 100.0, 50.0, 5.0);
    t["modules"]["InitialModule"]["startSpeed"] = json!({"m": 0, "s": 12.6});
    t["modules"]["InitialModule"]["gravityModifier"] = json!({"m": 0, "s": 0.01});
    t["modules"]["ClampVelocityModule"] = shards_clamp();
    t["modules"]["RotationBySpeedModule"] = shards_module();
    let mut s = Sim::new(&t, 1, Rc::new(GameStreams::default()));
    s.limit_velocity_on = true;
    s.field_step = 1.0 / 60.0;
    s
}

#[test]
fn speed_read_turn_follows_the_limited_steps() {
    let mut s = shards_like();
    let frame = SystemFrame::identity([0.0, 0.0, -GRAVITY]);
    let h = 1.0 / 60.0;
    let steps = 150;
    let at = s.state(2, 1.0, steps as f64 * h, 50.0, &frame);
    assert!(at.has_3d);
    let p = &s.entries[0];
    let rbs = RotationBySpeed::parse(&shards_module()).unwrap();
    let limit = LimitVelocity::parse(&shards_clamp()).unwrap();
    let randoms = LimitRandoms {
        limit: generate_random(p.random_seed, crate::rng::GAME_HASH_LIMIT_VELOCITY, 0),
        drag: generate_random(p.random_seed, crate::rng::GAME_HASH_DRAG, 0),
    };
    let mut v = p.direction.map(|d| d * p.speed);
    let mut turn = [0.0; 2];
    for _ in 0..steps {
        v[2] += frame.gravity_local[2] * 0.01 * h;
        limit.apply(&mut v, &[0.0; 3], 0.5, randoms, 1.0, h, &frame, false);
        let w = rbs.angular_velocity(length(&v), p.rotation_by_speed_random, None);
        turn[0] += p.rotation_sign * w[0] * h;
        turn[1] += p.rotation_sign * w[1] * h;
    }
    let got = [
        at.rotation_3d[0] - p.rotation_x,
        at.rotation_3d[1] - p.rotation_y,
    ];
    for a in 0..2 {
        assert!((got[a] - turn[a]).abs() < 1e-5, "{got:?} {turn:?}");
    }
    assert!((at.rotation - p.rotation).abs() < 1e-12);
}

#[test]
fn speed_read_turn_is_seek_pure() {
    let ages = [0.0, 0.01, 0.3, 1.0, 2.5, 7.77, 40.0];
    let frame = SystemFrame::identity([0.0, 0.0, -GRAVITY]);
    let (mut forward, mut backward) = (shards_like(), shards_like());
    let a: Vec<Vector3> = ages
        .iter()
        .map(|&t| forward.state(3, 2.0, t, 50.0, &frame).rotation_3d)
        .collect();
    let mut b: Vec<Vector3> = ages
        .iter()
        .rev()
        .map(|&t| backward.state(3, 2.0, t, 50.0, &frame).rotation_3d)
        .collect();
    b.reverse();
    assert_eq!(a, b);
}
