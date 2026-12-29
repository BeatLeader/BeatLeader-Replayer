use super::*;
use crate::rng::{generate_random, GAME_HASH_LIMIT_VELOCITY};
use crate::sim::limit_velocity::{LimitRandoms, LimitVelocity};

fn limited(speed: f64, life: f64, clamp: Value, gravity: f64) -> Sim {
    let mut t = tag(0.0, 1.0, 100.0, life, 5.0);
    t["modules"]["InitialModule"]["startSpeed"] = json!({"m": 0, "s": speed});
    t["modules"]["InitialModule"]["gravityModifier"] = json!({"m": 0, "s": gravity});
    t["modules"]["ClampVelocityModule"] = clamp;
    let mut s = Sim::new(&t, 1, Rc::new(GameStreams::default()));
    s.limit_velocity_on = true;
    s.field_step = 1.0 / 60.0;
    s
}

fn clamp(magnitude: Value, dampen: f64, drag: f64) -> Value {
    json!({"enabled": true, "magnitude": magnitude, "dampen": dampen, "drag": {"m": 0, "s": drag},
        "separateAxis": false, "inWorldSpace": false,
        "multiplyDragByParticleSize": false, "multiplyDragByParticleVelocity": false})
}

fn length(v: &Vector3) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

const GAME_FRAMES: [f64; 29] = [
    0.2027759,
    0.0166699979,
    0.0166708045,
    0.0166671,
    0.0166682974,
    0.016665902,
    0.0166641,
    0.0166693032,
    0.0166688,
    0.0166654,
    0.0166668016,
    0.0166655965,
    0.0166668016,
    0.0168126989,
    0.0166677013,
    0.016665902,
    0.0166713018,
    0.0166635,
    0.0166682974,
    0.0166641,
    0.0166654978,
    0.0166683029,
    0.0166708976,
    0.0166664049,
    0.016662797,
    0.0166673958,
    0.0166689064,
    0.016668098,
    0.0166652,
];

/// 4c645 ShardsPS (limit 0, dampen 0.1, gravity 0.01) between two freezes, the game's 29 frames:
/// gravity, then the limit, then the position step with the limited velocity.
#[test]
fn game_frames_between_freezes() {
    let limit = LimitVelocity::parse(&clamp(json!({"m": 0, "s": 0.0}), 0.1, 0.0)).unwrap();
    let randoms = LimitRandoms {
        limit: 0.5,
        drag: 0.5,
    };
    let frame = SystemFrame::identity([0.0, 0.0, -GRAVITY]);
    let mut v = [-3.83581018, -0.25085014, 12.04020405];
    let mut p = [-11.26923847, -0.73697329, 17.44128609];
    for h in GAME_FRAMES {
        v[2] += frame.gravity_local[2] * 0.01 * h;
        limit.apply(&mut v, &[0.0; 3], 0.5, randoms, 1.0, h, &frame, false);
        for a in 0..3 {
            p[a] += v[a] * h;
        }
    }
    let (game_v, game_p) = (
        [-0.46203825, -0.03021587, 1.42457843],
        [-12.15922737, -0.79517597, 20.22332573],
    );
    assert!((0..3).all(|a| (v[a] - game_v[a]).abs() < 2e-6), "{v:?}");
    assert!((0..3).all(|a| (p[a] - game_p[a]).abs() < 2e-5), "{p:?}");
}

#[test]
fn run_frames_are_the_limited_paths_steps() {
    let shards = || clamp(json!({"m": 0, "s": 0.0}), 0.1, 0.0);
    let life = 1000.0;
    let mut s = limited(12.0, life, shards(), 0.01);
    let frame = SystemFrame::identity([0.0, 0.0, -GRAVITY]);
    let ends: Vec<f64> = GAME_FRAMES
        .iter()
        .scan(0.0, |t, h| {
            *t += h;
            Some(*t)
        })
        .collect();
    let end = ends[ends.len() - 1];
    let grid = s.state(0, 0.0, end, life, &frame).position;
    let (mut p, mut v) = {
        let e = &s.entries[0];
        (e.position, e.direction.map(|d| d * e.speed))
    };
    let limit = LimitVelocity::parse(&shards()).unwrap();
    let randoms = LimitRandoms {
        limit: 0.5,
        drag: 0.5,
    };
    for h in GAME_FRAMES {
        v[2] += frame.gravity_local[2] * 0.01 * h;
        limit.apply(&mut v, &[0.0; 3], 0.0, randoms, 1.0, h, &frame, false);
        for a in 0..3 {
            p[a] += v[a] * h;
        }
    }
    let off = |x: &Vector3| (0..3).map(|a| (x[a] - p[a]).abs()).fold(0.0, f64::max);
    s.step_schedule.set_run_frames((0.0, 0.0), &ends);
    let stepped = s.state(0, 0.0, end, life, &frame).position;
    assert!(off(&stepped) < 1e-5, "{stepped:?} {p:?}");
    assert!(off(&grid) > 0.1, "{grid:?} {p:?}");
    s.step_schedule.set((0.0, 0.0), &ends, true);
    assert_eq!(s.state(0, 0.0, end, life, &frame).position, grid);
}

#[test]
fn limited_path_settles_at_gravitys_balance() {
    let mut s = limited(
        100.0,
        1000.0,
        clamp(json!({"m": 0, "s": 0.0}), 0.1, 0.0),
        0.01,
    );
    let frame = SystemFrame::identity([0.0, 0.0, -GRAVITY]);
    let h = 1.0 / 60.0;
    let d = 1.0 - 0.9f64.powf(30.0 * h);
    let balance = GRAVITY * 0.01 * h * (1.0 - d) / d;
    let late = s.state(0, 1.0, 600.0, 1000.0, &frame);
    assert!(
        (late.velocity[2] + balance).abs() < 1e-6,
        "{:?} {balance}",
        late.velocity
    );
    let later = s.state(0, 1.0, 700.0, 1000.0, &frame);
    assert!((later.position[2] - late.position[2] + 100.0 * balance).abs() < 1e-4);
    // the game's dumps at rest: -0.03018 .. -0.03019
    assert!((balance - 0.03019).abs() < 5e-5, "{balance}");
}

#[test]
fn limited_path_is_seek_pure() {
    let ages = [0.0, 0.01, 0.3, 1.0, 2.5, 7.77, 40.0];
    let frame = SystemFrame::identity([0.0, -GRAVITY, 0.0]);
    let mut forward = limited(
        1664.9,
        50.0,
        clamp(json!({"m": 0, "s": 1.0}), 0.07, 0.0),
        0.3,
    );
    let mut backward = limited(
        1664.9,
        50.0,
        clamp(json!({"m": 0, "s": 1.0}), 0.07, 0.0),
        0.3,
    );
    let a: Vec<Vector3> = ages
        .iter()
        .map(|&t| forward.state(3, 2.0, t, 50.0, &frame).position)
        .collect();
    let mut b: Vec<Vector3> = ages
        .iter()
        .rev()
        .map(|&t| backward.state(3, 2.0, t, 50.0, &frame).position)
        .collect();
    b.reverse();
    assert_eq!(a, b);
}

/// 43a1f "particles": 1664.9 m/s limited to 1 by dampen 0.07; the game dumps 866.7 m/s at 0.3 s
/// (its frames: 0.3 s of particle time) and 359.9 m from the emitter.
#[test]
fn world_space_limits_world_speeds() {
    let mut s = limited(5.0, 10.0, clamp(json!({"m": 0, "s": 0.25}), 0.05, 0.0), 0.0);
    s.simulation_space = 1;
    let frame = SystemFrame {
        scale: [4.0; 3],
        ..SystemFrame::identity([0.0; 3])
    };
    let p0 = s.state(0, 1.0, 0.0, 10.0, &frame).position;
    let p = s.state(0, 1.0, 1.0, 10.0, &frame).position;
    let h = 1.0 / 60.0;
    let damp = 1.0 - 0.95f64.powf(30.0 * h);
    let (mut speed, mut moved) = (20.0, 0.0);
    for _ in 0..60 {
        speed += (0.25 - speed) * damp;
        moved += speed * h;
    }
    let local = length(&[0, 1, 2].map(|a| p[a] - p0[a]));
    assert!(
        (4.0 * local - moved).abs() < 1e-6 * moved,
        "{} {moved}",
        4.0 * local
    );
}

#[test]
fn magnitude_limit_decays_the_excess() {
    let mut s = limited(
        1664.9,
        3.0,
        clamp(json!({"m": 0, "s": 1.0}), 0.07, 0.0),
        0.0,
    );
    let frame = SystemFrame::identity([0.0; 3]);
    let at = s.state(0, 1.0, 0.3 - 1e-9, 3.0, &frame);
    let speed = length(&at.velocity);
    assert!((speed - 866.7).abs() < 2.0, "{speed}");
    let from = length(&at.position);
    assert!((from - 359.9).abs() < 2.0, "{from}");
}

/// Limit 0, dampen 0.2 from 30 m/s: the game dumps 20.04 m/s at 0.0603 s.
#[test]
fn dampen_decays_the_speed_by_the_age() {
    let mut s = limited(30.0, 0.181, clamp(json!({"m": 0, "s": 0.0}), 0.2, 0.0), 0.0);
    let frame = SystemFrame::identity([0.0; 3]);
    let speed = length(&s.state(0, 1.0, 0.0603, 0.181, &frame).velocity);
    assert!((speed - 20.04).abs() < 0.05, "{speed}");
}

#[test]
fn drag_slows_by_drag_per_second() {
    let mut s = limited(
        30.0,
        5.0,
        clamp(json!({"m": 0, "s": 100.0}), 0.0, 1.53),
        0.0,
    );
    let frame = SystemFrame::identity([0.0; 3]);
    let age = 2.0 + 0.5 / 60.0;
    let speed = length(&s.state(0, 1.0, age, 5.0, &frame).velocity);
    assert!((speed - (30.0 - 1.53 * age)).abs() < 1e-3, "{speed}");
    s.limit_velocity_on = false;
    let free = length(&s.state(0, 1.0, age, 5.0, &frame).velocity);
    assert!((free - 30.0).abs() < 1e-9, "{free}");
}

#[test]
fn two_constant_limit_draws_the_modules_random() {
    let mut s = limited(
        50.0,
        5.0,
        clamp(json!({"m": 3, "n": 1.0, "s": 5.0}), 1.0, 0.0),
        0.0,
    );
    let frame = SystemFrame::identity([0.0; 3]);
    let v = s.state(9, 1.0, 1.0, 5.0, &frame).velocity;
    let rs = s.entries[0].random_seed;
    let want = 1.0 + 4.0 * generate_random(rs, GAME_HASH_LIMIT_VELOCITY, 0);
    assert!((length(&v) - want).abs() < 1e-9, "{v:?} {want}");
}
