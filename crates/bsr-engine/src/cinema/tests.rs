use super::glow::{GLOW_FIRST_BLUR, GLOW_RESULT, PASS_BLIT_ADD, PASS_KAWASE, PASS_KAWASE_GAMMA};
use super::surface::{body_model, screen_model};
use super::*;

fn default_screen() -> Screen {
    // Theater's default placement
    Screen {
        position: Vec3::new(0.0, 12.4, 67.8),
        rotation: Vec3::new(-7.0, 0.0, 0.0),
        width: 25.0 * 16.0 / 9.0,
        height: 25.0,
        curvature: None,
        subsurfaces: None,
        curve_y: false,
        vignette: (false, 1.0, 0.005),
        body: false,
        cc: None,
        additional: Vec::new(),
        bloom: 1.0,
        light: (2.0, 15.0),
    }
}

#[test]
fn screen_light_direction() {
    let s = default_screen();
    let d = light_direction(screen_model(s.position, s.rotation), 15.0);
    assert!((d - Vec3::new(0.0, 0.375, 0.927)).length() < 2e-3, "{d:?}");
    let side = light_direction(
        screen_model(Vec3::new(50.0, 0.0, 0.0), Vec3::new(0.0, 90.0, 0.0)),
        55.0,
    );
    assert!(
        (side - Vec3::new(55f32.to_radians().cos(), 55f32.to_radians().sin(), 0.0)).length() < 2e-3,
        "{side:?}"
    );
}

#[test]
fn glow_blur_plan() {
    let plan = glow_plan();
    let kinds: Vec<u8> = plan.iter().map(|p| p.0).collect();
    assert_eq!(
        kinds,
        vec![
            PASS_KAWASE,
            PASS_KAWASE,
            PASS_KAWASE_GAMMA,
            PASS_KAWASE,
            PASS_KAWASE,
            PASS_KAWASE,
            PASS_KAWASE,
            PASS_KAWASE,
            PASS_KAWASE,
            PASS_KAWASE_GAMMA,
            PASS_KAWASE,
            PASS_KAWASE_GAMMA_ADD,
            PASS_BLIT_ADD
        ]
    );
    let offsets: Vec<f32> = plan.iter().map(|p| p.3).collect();
    assert_eq!(
        offsets,
        vec![0.5, 1.5, 2.5, 3.5, 4.5, 5.5, 7.5, 8.5, 9.5, 10.5, 2.5, 3.5, 0.0]
    );
    assert_eq!(
        (
            plan[0].1, plan[2].2, plan[3].1, plan[9].2, plan[10].1, plan[11].2, plan[12].1,
            plan[12].2
        ),
        (
            GLOW_SOURCE,
            GLOW_FIRST_BLUR,
            GLOW_FIRST_BLUR,
            GLOW_RESULT,
            GLOW_FIRST_BLUR,
            GLOW_RESULT,
            GLOW_RESULT,
            usize::MAX
        )
    );
    assert!(
        plan[..3].iter().all(|p| p.4 == 0)
            && plan[3..10].iter().all(|p| p.4 == 1)
            && plan[10..12].iter().all(|p| p.4 == 2)
    );
    assert!(plan.iter().all(|p| p.1 != p.2));
}

#[test]
fn glow_boost_formula() {
    let (eye, center) = (Vec3::new(0.0, 1.7, 0.0), Vec3::new(0.0, 12.4, 67.8));
    let fwd = (center - eye).normalize();
    let b = glow_boost((25.0 * 16.0 / 9.0, 25.0), center, eye, fwd, 60.0, 1.0);
    assert!((b - 0.03874).abs() < 2e-5, "{b}");
    let off = glow_boost(
        (25.0 * 16.0 / 9.0, 25.0),
        center,
        eye,
        Quat::from_rotation_x(30f32.to_radians()) * fwd,
        60.0,
        2.0,
    );
    assert!((off - b * 2f32.sqrt() / 1.7).abs() < 2e-5, "{off}");
    let near = glow_boost(
        (25.0 * 16.0 / 9.0, 25.0),
        center,
        eye,
        Quat::from_rotation_x(-10f32.to_radians()) * fwd,
        60.0,
        1.0,
    );
    assert!((near - b / (1.0 / 3.0 + 0.7)).abs() < 2e-5, "{near}");
}

#[test]
fn default_screen_arc() {
    let s = default_screen();
    let surf = surface(
        s.width,
        s.height,
        s.position.length(),
        s.curvature,
        s.subsurfaces,
        s.curve_y,
    );
    assert_eq!(surf.vertices.len(), 32 * 6);
    assert!((surf.arc * surf.radius - s.width).abs() < 1e-3);
    let ends: Vec<f32> = surf
        .vertices
        .iter()
        .filter(|v| v[3] == 0.0 || v[3] == 1.0)
        .map(|v| v[2])
        .collect();
    assert!(ends.iter().all(|&z| z < -1.0));
    let c = Cinema {
        screen: Some(s.clone()),
        ..Default::default()
    };
    let p = c.placed();
    assert_eq!(p.len(), 1);
    assert!(p[0]
        .model
        .abs_diff_eq(screen_model(s.position, s.rotation), 0.0));
    assert!((p[0].body.w_axis.truncate() - body_model(&s).0.w_axis.truncate()).length() < 1e-6);
    let flat = surface(10.0, 5.0, 20.0, Some(0.0), None, false);
    assert!(flat.vertices.iter().all(|v| v[2].abs() < 1e-3));
}

#[test]
fn chroma_copies_placed() {
    let s = Screen {
        body: true,
        ..default_screen()
    };
    let mut c = Cinema {
        screen: Some(s.clone()),
        ..Default::default()
    };
    let single = c.placed();
    assert_eq!(single.len(), 1);
    let placed = bsr_game::Trs {
        translation: s.position,
        rotation: bsr_game::unity_math::euler_deg(-7.0, 0.0, 0.0),
        scale: Vec3::ONE,
    };
    let far = bsr_game::Trs {
        translation: Vec3::new(200.0, 5.0, 0.0),
        rotation: bsr_game::unity_math::euler_deg(0.0, 90.0, 0.0),
        scale: Vec3::splat(10.0),
    };
    c.set_copies(&[(placed, true), (placed, false), (far, true)]);
    let p = c.placed();
    assert_eq!(p.len(), 3);
    assert!(!p[1].active && p[0].active && p[2].active);
    assert!(
        p[0].model.abs_diff_eq(single[0].model, 1e-4),
        "{:?} vs {:?}",
        p[0].model,
        single[0].model
    );
    assert!((p[2].dist - far.translation.length()).abs() < 1e-3);
    assert!((p[2].model.w_axis.truncate() - far.translation).length() < 1e-3);
    assert!((p[2].model.x_axis.truncate().length() - 10.0).abs() < 1e-4);
    let d = (s.position.length() / 250.0).max(0.05);
    assert!(
        (p[2].body.w_axis.truncate()
            - (far.translation + far.rotation * Vec3::new(0.0, 0.0, d * 10.0)))
        .length()
            < 1e-3
    );
    assert!((p[0].body.w_axis.truncate() - body_model(&s).0.w_axis.truncate()).length() < 1e-4);
    assert_eq!(
        slot_offset(2, SLOT_MIRROR_BODY, SLOTS),
        ((2 * SLOTS + 3) * UNIFORM_SLOT) as u32
    );
    assert_eq!(
        slot_offset(3, 1, SIDE_SLOTS),
        ((3 * SIDE_SLOTS + 1) * UNIFORM_SLOT) as u32
    );
}

#[test]
fn additional_screens_placed() {
    let wall = [
        Vec3::new(-6.0, 1.5, -3.86),
        Vec3::new(0.0, 270.0, 0.0),
        Vec3::splat(0.2),
    ];
    let end = [
        Vec3::new(0.0, 1.5, 151.2),
        Vec3::ZERO,
        Vec3::new(0.2, 0.2, 0.48),
    ];
    let s = Screen {
        position: Vec3::new(0.0, 50.0, 0.5),
        rotation: Vec3::new(0.0, 180.0, 0.0),
        curvature: Some(0.0),
        vignette: (false, 1.0, 0.0),
        body: true,
        additional: vec![wall, end],
        ..default_screen()
    };
    let c = Cinema {
        screen: Some(s.clone()),
        ..Default::default()
    };
    let p = c.placed();
    assert_eq!(p.len(), 3);
    let alone = Cinema {
        screen: Some(Screen {
            additional: Vec::new(),
            ..s.clone()
        }),
        ..Default::default()
    };
    assert!(
        p[0].model.abs_diff_eq(alone.placed()[0].model, 0.0)
            && p[0].body.abs_diff_eq(alone.placed()[0].body, 0.0)
    );
    assert!((p[1].model.w_axis.truncate() - wall[0]).length() < 1e-4);
    let along = p[1].model.transform_vector3(Vec3::X * s.width);
    assert!(
        (along.z.abs() - 25.0 * 16.0 / 9.0 * 0.2).abs() < 1e-3 && along.x.abs() < 1e-3,
        "{along:?}"
    );
    let up = p[1].model.transform_vector3(Vec3::Y * s.height);
    assert!(
        (up - Vec3::new(0.0, 25.0 * 0.2, 0.0)).length() < 1e-3,
        "{up:?}"
    );
    let b = p[1].body.w_axis.truncate();
    assert!(
        (b - (wall[0] + Vec3::new(-0.4 * 0.2, 0.0, 0.0))).length() < 1e-4,
        "{b:?}"
    );
    assert!(
        (p[2].body.w_axis.truncate() - (end[0] + Vec3::new(0.0, 0.0, 0.4 * 0.48))).length() < 1e-4
    );
    assert!((p[2].dist - end[0].length()).abs() < 1e-3);
    let mut c = c;
    let far = bsr_game::Trs {
        translation: Vec3::new(200.0, 5.0, 0.0),
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };
    c.set_copies(&[(far, true), (far, false)]);
    let p = c.placed();
    assert_eq!(p.len(), 4);
    assert!(
        (p[0].model.w_axis.truncate() - far.translation).length() < 1e-4
            && !p[3].active
            && p[1].active
            && p[2].active
    );
    let many = Cinema {
        screen: Some(Screen {
            additional: vec![wall; MAX_SCREENS + 5],
            ..s
        }),
        ..Default::default()
    };
    assert_eq!(many.placed().len(), MAX_SCREENS);
}

#[test]
fn picture_choice() {
    let mut c = Cinema::default();
    assert!(c.picture().is_none() && c.shows().is_none());
    c.set_still_shown(true);
    assert!(c.picture().is_none());
    c.set_still_shown(false);
    c.video_ready = true;
    assert!(c.picture().is_none());
    c.clear_still();
    assert!(!c.still_ready);
}

#[test]
fn color_scale_is_the_linearized_screen_colour() {
    // Material.color linearizes 0.92: full white over black stores 0.92 encoded (235)
    let k = color_scale(0.92);
    assert!((k - 0.8277).abs() < 1e-3);
    let enc = |l: f32| {
        if l <= 0.0031308 {
            l * 12.92
        } else {
            1.055 * l.powf(1.0 / 2.4) - 0.055
        }
    };
    assert!((enc(k) * 255.0 - 234.6).abs() < 0.1);
    assert_eq!(color_scale(0.0), 0.0);
}
