use super::*;
use crate::curve::curve_at;
use crate::noise;
use crate::rng::{generate_random, GAME_HASH_NOISE_STRENGTH};

fn noisy(max: f64) -> Sim {
    let mut t = tag(0.0, 1.0, max, 20.0, 5.0);
    t["modules"]["InitialModule"]["startSpeed"] = json!({"m": 0, "s": 0.8});
    t["modules"]["NoiseModule"] = json!({"enabled": true, "strength": {"m": 3, "n": 0.5, "s": 1.5},
        "frequency": 0.5, "damping": true, "quality": 2, "octaves": 1,
        "positionAmount": {"m": 0, "s": 1.0}, "rotationAmount": {"m": 0, "s": 0.0}, "scrollSpeed": {"m": 0, "s": 0.0}});
    Sim::new(&t, 3, Rc::new(GameStreams::default()))
}

fn euler(s: &mut Sim, k: u64, birth: f64, ends: &[f64], age: f64, frame: &SystemFrame) -> Vector3 {
    let world = s.simulation_space == 1;
    let entry = s.particle_init(k, birth, s.loop_time(birth));
    let e = &s.entries[entry];
    let n = s.noise.as_ref().unwrap();
    let o = [0, 1, 2].map(|i| 100.0 * generate_random(s.seed, 0, i));
    let r = generate_random(e.random_seed, GAME_HASH_NOISE_STRENGTH, 0);
    let v = e.direction.map(|d| d * e.speed);
    let at = |a: f64, d: &Vector3| [0, 1, 2].map(|i| e.position[i] + v[i] * a + d[i]);
    let (mut a0, mut d) = (0.0, [0.0; 3]);
    for &end in ends.iter().filter(|&&end| end > birth) {
        let a1 = end - birth;
        if a0 >= age {
            break;
        }
        let q = at(a0, &d);
        let q = if world { frame.point_to_world(&q) } else { q };
        let f = noise::field(&n.params, q[0] + o[0], q[1] + o[1], q[2] + o[2], 0.0);
        let f = if world { frame.vector_to_frame(&f) } else { f };
        let strength = curve_at(n.strength.as_ref(), a0 / 20.0, r) * 2.0;
        let next = [0, 1, 2].map(|i| (d[i] + f[i] * strength * (a1 - a0)) as f32 as f64);
        if a1 >= age {
            let t = (age - a0) / (a1 - a0);
            return at(age, &[0, 1, 2].map(|i| d[i] + (next[i] - d[i]) * t));
        }
        (a0, d) = (a1, next);
    }
    at(age, &d)
}

#[test]
fn noise_steps_from_where_the_particle_starts_each_update() {
    let frame = SystemFrame::identity([0.0; 3]);
    let mut s = noisy(100.0);
    let h = s.field_step;
    let grid: Vec<f64> = (1..4000).map(|j| 0.25 + j as f64 * h).collect();
    let frames: Vec<f64> = (1..1500)
        .map(|j| j as f64 * 0.0137 + 0.004 * (j as f64).sin())
        .collect();
    let off = |a: Vector3, b: Vector3| (0..3).map(|i| (a[i] - b[i]).abs()).fold(0.0, f64::max);
    for k in 0..4u64 {
        for &age in &[0.003, 0.5, 4.444, 13.0] {
            let got = s.state(k, 0.25, age, 20.0, &frame).position;
            let want = euler(&mut s, k, 0.25, &grid, age, &frame);
            assert!(
                off(got, want) < 1e-5,
                "grid k {k} age {age}: {got:?} {want:?}"
            );
        }
    }
    s.step_schedule.set_run_frames((0.0, 0.0), &frames);
    for k in 0..4u64 {
        for &age in &[0.003, 0.5, 4.444, 13.0] {
            let got = s.state(k, 0.25, age, 20.0, &frame).position;
            let want = euler(&mut s, k, 0.25, &frames, age, &frame);
            assert!(
                off(got, want) < 1e-5,
                "frames k {k} age {age}: {got:?} {want:?}"
            );
        }
    }
    let placed = SystemFrame {
        rotation: [0.0, 0.3826834, 0.0, 0.9238795],
        position: [3.0, -1.0, 7.0],
        scale: [2.0; 3],
        ..frame
    };
    let mut world = noisy(100.0);
    world.simulation_space = 1;
    for k in 0..4u64 {
        let got = world.state(k, 0.25, 4.444, 20.0, &placed).position;
        let want = euler(&mut world, k, 0.25, &grid, 4.444, &placed);
        assert!(off(got, want) < 1e-5, "world k {k}: {got:?} {want:?}");
        let local = euler(&mut world, k, 0.25, &grid, 4.444, &frame);
        assert!(off(got, local) > 1e-3, "world k {k}: {got:?} {local:?}");
    }
}

/// A store that keeps few steps steps them again from its marks, bit for bit.
#[test]
fn noise_paths_are_order_free_in_bounded_memory() {
    let frame = SystemFrame::identity([0.0; 3]);
    let ages: Vec<f64> = (0..900).map(|i| i as f64 / 90.0).collect();
    let picks = [0usize, 1, 64, 65, 300, 640, 899];
    let mut dense = noisy(100.0);
    let mut want = Vec::new();
    for k in 0..3u64 {
        for (i, &age) in ages.iter().enumerate() {
            let p = dense.state(k, 0.5, age, 20.0, &frame).position;
            if picks.contains(&i) {
                want.push(p);
            }
        }
    }
    let mut lean = noisy(1.0e6);
    let mut n = 0;
    for k in 0..3u64 {
        let late = lean.state(k, 0.5, ages[899], 20.0, &frame).position;
        assert_eq!(late, want[n + picks.len() - 1], "k {k}");
        for &i in picks.iter().rev() {
            let mut fresh = noisy(100.0);
            let p = lean.state(k, 0.5, ages[i], 20.0, &frame).position;
            assert_eq!(
                p,
                fresh.state(k, 0.5, ages[i], 20.0, &frame).position,
                "k {k} age {}",
                ages[i]
            );
        }
        for (j, &i) in picks.iter().enumerate() {
            assert_eq!(
                lean.state(k, 0.5, ages[i], 20.0, &frame).position,
                want[n + j]
            );
        }
        n += picks.len();
    }
}

#[test]
fn low_quality_noise_is_one_dimensional() {
    let params = noise::NoiseParams {
        frequency: 1.0,
        octaves: 1,
        octave_multiplier: 0.5,
        octave_scale: 2.0,
        quality: 0,
    };
    let at = |x: f64, y: f64, z: f64| noise::field(&params, x, y, z, 0.0);
    let base = at(0.3, 1.0, 5.0);
    assert_eq!(base[0], 2.0);
    assert_eq!(base[1], -2.0);
    assert_eq!(at(7.9, 1.0, -3.2)[0], 2.0);
    assert_eq!(at(0.3, 6.5, 5.0)[0], 1.75);
    let scrolled = noise::field(&params, 0.3, 0.5, 4.5, 0.5);
    assert_eq!([scrolled[0], scrolled[1]], [base[0], base[1]]);
}

#[test]
fn fast_noise_is_seek_pure_and_keeps_the_spread() {
    let frame = SystemFrame::identity([0.0; 3]);
    let fast = || {
        let mut s = noisy(100.0);
        s.set_precise(false);
        s
    };
    let ages = [0.003, 0.5, 4.444, 13.0];
    let mut walker = fast();
    for k in 0..8u64 {
        let jumped: Vec<Vector3> = ages
            .iter()
            .map(|&age| fast().state(k, 0.25, age, 20.0, &frame).position)
            .collect();
        let mut walked = Vec::new();
        let mut a = 0.0;
        for &age in &ages {
            while a < age {
                walker.state(k, 0.25, a, 20.0, &frame);
                a += 1.0 / 60.0;
            }
            walked.push(walker.state(k, 0.25, age, 20.0, &frame).position);
        }
        assert_eq!(walked, jumped, "k {k}: walked");
        for (i, &age) in ages.iter().enumerate().rev() {
            let back = walker.state(k, 0.25, age, 20.0, &frame).position;
            assert_eq!(back, jumped[i], "k {k}: back to {age}");
        }
    }
    let spread_out = || {
        let mut t = tag(0.0, 1.0, 100.0, 20.0, 5.0);
        t["modules"]["InitialModule"]["startSpeed"] = json!({"m": 0, "s": 0.8});
        t["modules"]["ShapeModule"] = json!({"enabled": true, "type": 0, "radius": {"mode": 0, "spread": 0.0, "value": 6.0, "speed": {"m": 0, "s": 1.0}}, "radiusThickness": 1.0, "arc": {"mode": 0, "spread": 0.0, "value": 360.0, "speed": {"m": 0, "s": 1.0}}});
        t["modules"]["NoiseModule"] = json!({"enabled": true, "strength": {"m": 3, "n": 0.5, "s": 1.5},
            "frequency": 0.5, "damping": true, "quality": 2, "octaves": 1,
            "positionAmount": {"m": 0, "s": 1.0}, "rotationAmount": {"m": 0, "s": 0.0}, "scrollSpeed": {"m": 0, "s": 0.0}});
        Sim::new(&t, 3, Rc::new(GameStreams::default()))
    };
    let (mut precise, mut quick, mut plain) = (spread_out(), spread_out(), spread_out());
    quick.set_precise(false);
    assert!(quick
        .fast_noise_step
        .is_some_and(|step| step > 2.0 * quick.field_step));
    plain.noise = None;
    let mut moved = |s: &mut Sim, k: u64| {
        let p = s.state(k, 0.25, 4.444, 20.0, &frame).position;
        let base = plain.state(k, 0.25, 4.444, 20.0, &frame).position;
        [0, 1, 2]
            .map(|i| (p[i] - base[i]).powi(2))
            .iter()
            .sum::<f64>()
            .sqrt()
    };
    let (mut spread, mut quick_spread) = (0.0, 0.0);
    for k in 0..2000u64 {
        spread += moved(&mut precise, k);
        quick_spread += moved(&mut quick, k);
    }
    assert!(
        spread > 2.0 * 2000.0,
        "the noise moves the particles: {spread}"
    );
    assert!(
        (quick_spread / spread - 1.0).abs() < 0.03,
        "spread {quick_spread} vs {spread}"
    );
}
