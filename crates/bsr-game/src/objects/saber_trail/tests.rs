use super::*;

#[test]
fn indices_cover_every_segment() {
    let i: Vec<u16> = trail_indices_for(GRANULARITY)
        .into_iter()
        .map(|i| i as u16)
        .collect();
    assert_eq!(i.len(), (GRANULARITY - 1) * 12);
    assert_eq!(*i.iter().max().unwrap() as usize, VERTICES - 1);
}

fn sweep() -> SaberTrails {
    let times: Vec<f32> = (0..180).map(|k| k as f32 / 90.0).collect();
    let frames = times
        .iter()
        .map(|&t| {
            [[
                Vec3::new(t, 1.0, 0.0),
                Vec3::new(t, 1.0, 1.0),
                Vec3::new(t + 1.0, 1.0, 0.0),
            ]; 2]
        })
        .collect();
    SaberTrails {
        times,
        frames,
        time_scale: 1.0,
        ..Default::default()
    }
}

#[test]
fn viewer_length_and_cover() {
    let t = sweep();
    let now = 1.5;
    let pose = crate::replay::Pose {
        position: Vec3::new(now, 1.0, 0.0),
        rotation: glam::Quat::IDENTITY,
    };
    let (mut a, mut b) = (Vec::new(), Vec::new());
    // the game's options are `frame` exactly
    assert!(t.frame(0, now, pose, None, Vec4::ONE, &mut a));
    assert!(t.frame_styled(0, now, pose, None, Vec4::ONE, TRAIL_DURATION, 1.0, &mut b));
    assert_eq!(a, b);
    let extent = |v: &[TrailVertex]| {
        v.iter().map(|p| p.position.x).fold(f32::MIN, f32::max)
            - v.iter().map(|p| p.position.x).fold(f32::MAX, f32::min)
    };
    let rows = (GRANULARITY - 1) as f32 / GRANULARITY as f32;
    assert!(
        (extent(&a) - 50.0 / 120.0 * rows).abs() < 0.002,
        "{}",
        extent(&a)
    );
    t.frame_styled(0, now, pose, None, Vec4::ONE, 0.8, 1.0, &mut b);
    assert!(
        (extent(&b) - 98.0 / 120.0 * rows).abs() < 0.002,
        "{}",
        extent(&b)
    );
    assert!((b.last().unwrap().uv.y - 1.0).abs() < 0.05);
    t.frame_styled(0, now, pose, None, Vec4::ONE, TRAIL_DURATION, 0.25, &mut b);
    for (ra, rb) in a.chunks(3).zip(b.chunks(3)) {
        assert!((ra[0].position - rb[0].position).length() < 1e-6);
        assert!(((rb[0].position - rb[2].position).length() - 0.25).abs() < 1e-4);
    }
}

#[test]
fn followed_trail_params() {
    let t = sweep();
    let now = 1.5;
    let pose = crate::replay::Pose {
        position: Vec3::new(now, 1.0, 0.0),
        rotation: glam::Quat::IDENTITY,
    };
    let (mut a, mut b) = (Vec::new(), Vec::new());
    let own = TrailParams {
        duration: TRAIL_DURATION,
        sampling_frequency: SAMPLING_FREQUENCY,
        granularity: GRANULARITY,
        white_section: WHITE_SECTION_MAX_DURATION,
        bottom: Vec3::ZERO,
        top: Vec3::Z,
    };
    assert!(t.frame(0, now, pose, None, Vec4::ONE, &mut a));
    assert!(t.frame_params(0, now, pose, None, Vec4::ONE, &own, &mut b));
    assert_eq!(a, b);
    // Vivify's defaults: 60 rows over 50 Hz snapshots; offsets along the blade (0.1 .. 1.1)
    let p = TrailParams {
        duration: 0.2,
        sampling_frequency: 100.0,
        granularity: 60,
        white_section: 0.1,
        bottom: Vec3::new(0.0, 0.0, 0.1),
        top: Vec3::new(0.0, 0.0, 1.1),
    };
    assert!(t.frame_params(0, now, pose, None, Vec4::ONE, &p, &mut b));
    assert_eq!(b.len(), 180);
    assert!(
        (b[0].position.z - 1.1).abs() < 1e-5 && (b[2].position.z - 0.1).abs() < 1e-5,
        "{:?} {:?}",
        b[0].position,
        b[2].position
    );
    assert_eq!(trail_indices_for(60).len(), 59 * 12);
    assert!(!t.frame_params(
        0,
        now,
        pose,
        None,
        Vec4::ONE,
        &TrailParams { duration: 0.0, ..p },
        &mut b
    ));
    let side = TrailParams {
        bottom: Vec3::new(0.0, 0.2, 0.5),
        top: Vec3::new(0.0, 0.2, 1.0),
        ..p
    };
    assert!(t.frame_params(0, now, pose, None, Vec4::ONE, &side, &mut b));
    assert!(
        (b[0].position - Vec3::new(now, 1.2, 1.0)).length() < 1e-5
            && (b[2].position - Vec3::new(now, 1.2, 0.5)).length() < 1e-5,
        "{:?} {:?}",
        b[0].position,
        b[2].position
    );
}

#[test]
fn counted_trail_spans_its_frames() {
    let t = sweep();
    let now = 135.0 / 90.0;
    let pose = crate::replay::Pose {
        position: Vec3::new(now, 1.0, 0.0),
        rotation: glam::Quat::IDENTITY,
    };
    let p = FrameTrailParams {
        length: 16,
        granularity: 70,
        white_step: 0.0,
        bottom: Vec3::ZERO,
        top: Vec3::Z,
    };
    let mut v = Vec::new();
    assert!(t.frame_counted(
        0,
        now,
        pose,
        None,
        Vec4::new(0.5, 0.25, 1.0, 1.0),
        &p,
        &mut v
    ));
    assert_eq!(v.len(), 210);
    // the head row: PointEnd side (uv x 0) at the tip, the center, PointStart side
    assert!(
        (v[0].position - Vec3::new(now, 1.0, 1.0)).length() < 1e-5
            && (v[2].position - Vec3::new(now, 1.0, 0.0)).length() < 1e-5
    );
    assert_eq!((v[0].uv, v[3].uv.y), (Vec2::new(0.0, 0.0), 1.0 / 70.0));
    let tail = v[v.len() - 2].position.x;
    let span = 13.0 / 90.0;
    assert!(
        (now - tail - span * 69.0 / 70.0).abs() < 2e-3,
        "{}",
        now - tail
    );
    assert!(v.iter().all(|x| x.color == Vec4::new(0.5, 0.25, 1.0, 1.0)));
    let white = FrameTrailParams {
        white_step: 0.02,
        ..p
    };
    assert!(t.frame_counted(
        0,
        now,
        pose,
        None,
        Vec4::new(0.5, 0.25, 1.0, 1.0),
        &white,
        &mut v
    ));
    assert_eq!(v[0].color, Vec4::ONE);
    assert!(
        v[3].color.x > 0.5 && v[3].color.x < 1.0 && v[6].color == Vec4::new(0.5, 0.25, 1.0, 1.0)
    );
    let early = crate::replay::Pose {
        position: Vec3::new(2.0 / 90.0, 1.0, 0.0),
        rotation: glam::Quat::IDENTITY,
    };
    assert!(t.frame_counted(0, 2.0 / 90.0, early, None, Vec4::ONE, &p, &mut v));
    assert!(v
        .iter()
        .all(|x| x.position.x >= -1e-6 && x.position.x <= 2.0 / 90.0 + 1e-6));
    assert!(!t.frame_counted(
        0,
        now,
        pose,
        None,
        Vec4::ONE,
        &FrameTrailParams { length: 1, ..p },
        &mut v
    ));
}

#[test]
fn spline_passes_through_its_points() {
    let (a, b, c, d) = (
        Vec3::ZERO,
        Vec3::X,
        Vec3::new(2.0, 1.0, 0.0),
        Vec3::new(3.0, 1.0, 0.0),
    );
    assert!((spline(a, b, c, d, 0.0) - b).length() < 1e-6);
    assert!((spline(a, b, c, d, 1.0) - c).length() < 1e-6);
}
