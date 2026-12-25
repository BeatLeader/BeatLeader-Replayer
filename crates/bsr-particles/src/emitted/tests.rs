use super::lanes::{cos_sin, cube_root};
use super::vector::squared_length;
use super::*;

fn sparkles() -> SystemSettings {
    SystemSettings {
        max_particles: 500,
        start_lifetime: [0.8, 1.2],
        start_speed: [5.0, 15.0],
        start_size: [0.015; 2],
        gravity: 0.0,
        size_over_lifetime: None,
        rotation_over_lifetime: None,
        start_color: [255; 4],
        shape: EmitShape::BurstArc {
            radius: 0.5,
            radius_thickness: 1.0,
            arc_degrees: 130.0,
        },
        align_to_direction: true,
        random_direction: 0.05,
        color_over_lifetime: vec![(0, 0.0), (1966, 1.0), (65535, 0.0)],
        color_by_speed: None,
        limit_velocity: Some(LimitVelocity {
            magnitude: 1.0,
            dampen: 0.3,
            drag: 0.0,
        }),
        noise: Some(Noise {
            strength: 1.0,
            position_amount: 1.0,
            scroll_speed: 0.1,
            frequency: 1.0,
            octaves: 1,
            octave_multiplier: 0.5,
            octave_scale: 2.0,
            quality: 1,
        }),
        seed: 0,
    }
}

fn explosion() -> SystemSettings {
    SystemSettings {
        start_lifetime: [0.3, 0.6],
        start_speed: [8.0, 10.0],
        shape: EmitShape::Sphere {
            radius: 0.25,
            radius_thickness: 1.0,
        },
        random_direction: 0.0,
        color_over_lifetime: vec![(2699, 0.0), (4433, 1.0), (65535, 0.0)],
        limit_velocity: Some(LimitVelocity {
            magnitude: 1.0,
            dampen: 0.5,
            drag: 1.0,
        }),
        noise: None,
        ..sparkles()
    }
}

fn emit(frame: usize, count: u32, k: u32) -> Emit {
    let a = k as f32 * 0.7;
    Emit {
        frame,
        after_update: false,
        position: [a.sin() * 0.5, 1.0 + a.cos() * 0.3, 0.8],
        shape_rotation: Some([
            [a.cos(), a.sin(), 0.0],
            [-a.sin(), a.cos(), 0.0],
            [0.0, 0.0, 1.0],
        ]),
        count,
        color: Some([130, 0, 0, 128]),
        lifetime: Some([0.8, 1.2 + 0.1 * (k % 5) as f32]),
        tag: k,
    }
}

fn system(settings: SystemSettings) -> EmittedSystem {
    let dts = (0..900)
        .map(|k| 1.0 / 90.0 + 0.0004 * (k % 3) as f32)
        .collect();
    let mut s = EmittedSystem::new(settings, dts);
    for k in 0..40u32 {
        s.push_emit(emit(
            10 + 17 * k as usize,
            if k % 3 == 0 { 50 } else { 150 },
            k,
        ));
    }
    s
}

#[test]
fn sincos_and_cube_root_track_libm() {
    for i in -400..400 {
        let theta = i as f32 * 0.0371;
        let (c, s) = cos_sin(theta);
        assert!((c as f64 - (theta as f64).cos()).abs() < 2e-6, "{theta}");
        assert!((s as f64 - (theta as f64).sin()).abs() < 2e-6, "{theta}");
    }
    for i in 1..1000 {
        let v = i as f32 / 997.0;
        let r = cube_root(v) as f64 / (v as f64).cbrt();
        assert!((0.999..1.0056).contains(&r), "{v} {r}");
    }
    assert_eq!(cube_root(1.0), 1.0);
}

#[test]
fn lanes_are_generate_random_streams() {
    let mut lanes = Lanes::new(0);
    lanes.next();
    let second = lanes.next();
    for (l, w) in second.iter().enumerate() {
        assert_eq!(
            crate::rng::uniform(*w),
            crate::rng::generate_random(367 * l as u32, 0, 1)
        );
    }
}

#[test]
fn burst_arc_spreads_evenly() {
    let mut settings = sparkles();
    settings.random_direction = 0.0;
    settings.noise = None;
    settings.limit_velocity = None;
    let mut s = EmittedSystem::new(settings, vec![0.01; 4]);
    let mut e = emit(1, 6, 0);
    e.shape_rotation = None;
    e.after_update = true;
    s.push_emit(e);
    let mut out = Vec::new();
    s.particles_at(1, 0.0, &mut out);
    assert_eq!(out.len(), 6);
    for (i, p) in out.iter().enumerate() {
        let angle = (i as f64 / 5.0) * 130f64.to_radians();
        let v = p.velocity;
        let speed = squared_length(v).sqrt() as f64;
        assert!((v[0] as f64 / speed - angle.cos()).abs() < 1e-5);
        assert!((v[1] as f64 / speed - angle.sin()).abs() < 1e-5);
        let r = ((p.position[0] - e.position[0]).powi(2) + (p.position[1] - e.position[1]).powi(2))
            .sqrt();
        assert!(r <= 0.5);
    }
}

#[test]
fn the_cap_admits_the_rest() {
    let mut s = EmittedSystem::new(explosion(), vec![0.011; 50]);
    for k in 0..12u32 {
        let mut e = emit(2, 50, k);
        e.lifetime = None;
        s.push_emit(e);
    }
    let mut out = Vec::new();
    s.particles_at(2, 0.0, &mut out);
    assert_eq!(out.len(), 500);
    let r = *s.record(10).unwrap();
    assert_eq!((r.count_before, r.accepted), (500, 0));
    assert_eq!(s.record(9).unwrap().accepted, 50);
    // the shape stream stands still for a refused emit, the initial one runs on
    let r11 = *s.record(11).unwrap();
    assert_eq!(r11.shape, r.shape);
    assert_ne!(r11.initial, r.initial);
}

#[test]
fn seeks_match_playback() {
    for settings in [sparkles(), explosion()] {
        let mut played = system(settings.clone());
        let mut out = Vec::new();
        let mut at = Vec::new();
        for k in 0..900 {
            played.particles_at(k, 0.004, &mut out);
            at.push(out.clone());
        }
        let mut seeking = system(settings.clone());
        for &k in &[600, 20, 899, 300, 301, 302, 450, 5] {
            seeking.particles_at(k, 0.004, &mut out);
            assert_eq!(out, at[k], "frame {k}");
        }
        // the ordered simulation holds the same particles
        let mut ordered = system(settings);
        let mut all = ordered.ordered_at(455);
        played.particles_at(455, 0.0, &mut out);
        all.sort_unstable_by_key(|p| (p.emit, p.index));
        assert_eq!(all, out);
        assert!(!out.is_empty());
        for k in (0..900).step_by(7) {
            played.particles_at(k, 0.0, &mut out);
            assert_eq!(played.census_count(k), out.len(), "frame {k}");
        }
    }
}

#[test]
fn a_view_aside_leaves_playback_where_it_is() {
    for settings in [sparkles(), explosion()] {
        let mut alone = system(settings.clone());
        let mut played = system(settings);
        let (mut a, mut b, mut aside) = (Vec::new(), Vec::new(), Vec::new());
        for k in 0..600 {
            // behind playback, ahead of it, and past what playback would catch up on
            let other = [k / 2, k + 40, 899 - k][k % 3];
            played.particles_aside(other, 0.004, &mut aside);
            let kept = played.cache.as_ref().map(|s| s.frame);
            assert_eq!(kept, k.checked_sub(1), "frame {k}");
            alone.particles_at(k, 0.004, &mut a);
            played.particles_at(k, 0.004, &mut b);
            assert_eq!(a, b, "frame {k}");
            let mut seeked = Vec::new();
            alone.particles_aside(other, 0.004, &mut seeked);
            assert_eq!(aside, seeked, "aside at {other}");
        }
    }
}

#[test]
fn streamed_frames_match_the_whole_grid() {
    let whole = system(sparkles());
    let dts = whole.dts.clone();
    let mut streamed = EmittedSystem::new(sparkles(), dts[..400].to_vec());
    let early = |e: &&Emit| e.frame < 400;
    for e in whole.emits().iter().filter(early) {
        streamed.push_emit(*e);
    }
    let mut out = Vec::new();
    streamed.particles_at(399, 0.0, &mut out);
    // a provisional emit at the old last frame, moved by the frames streaming in
    let mut provisional = emit(399, 150, 99);
    provisional.after_update = true;
    streamed.push_emit(provisional);
    streamed.particles_at(399, 0.0, &mut out);
    streamed.remove_emits_from(399);
    streamed.replace_frames(400, &dts[400..]);
    for e in whole.emits().iter().filter(|e| e.frame >= 399) {
        streamed.push_emit(*e);
    }
    let mut whole = whole;
    let mut expected = Vec::new();
    for k in [380, 399, 420, 700] {
        whole.particles_at(k, 0.002, &mut expected);
        streamed.particles_at(k, 0.002, &mut out);
        assert_eq!(out, expected, "frame {k}");
    }
}

#[test]
fn particles_age_out() {
    let mut s = system(explosion());
    let mut out = Vec::new();
    s.particles_at(680, 0.0, &mut out);
    assert!(!out.is_empty());
    for p in &out {
        assert!(p.percent <= 100.0 && p.age() <= p.lifetime);
    }
    let c = s.color(&out[0]);
    assert_eq!((c[0], c[1], c[2]), (130, 0, 0));
    s.particles_at(899, 0.0, &mut out);
    assert!(out.is_empty());
    assert_eq!(s.census_count(899), 0);
}
