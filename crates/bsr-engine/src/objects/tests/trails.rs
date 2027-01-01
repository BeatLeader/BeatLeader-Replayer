use super::*;

fn saber_skins(trail_top: f32) -> std::sync::Arc<crate::vivify::ObjectSkins> {
    use bsr_vivify::pack::{self, SaberInfo, SaberTrail, SaberTrailKind};
    let mut tables = pack::PackTables {
        version: pack::VERSION,
        ..Default::default()
    };
    let side = |hand: usize| format!("s-{hand}");
    for hand in 0..2 {
        tables.prefabs.insert(side(hand), Vec::new());
    }
    let trail = SaberTrail {
        material: None,
        bottom: [0.0; 3],
        top: [0.0, 0.0, trail_top],
        kind: SaberTrailKind {
            duration: 0.4,
            white_section: 0.0,
            color: TrailColor::Saber(0),
            multiplier: [1.0; 4],
            uv_crop: None,
        },
        tints: None,
    };
    tables.saber = Some(SaberInfo {
        name: "s".into(),
        sides: [0, 1].map(|hand| Some(side(hand))),
        trails: [0, 1].map(|_| vec![trail.clone()]),
        ..Default::default()
    });
    let mut pack =
        crate::vivify::Pack::from_vec(pack::PackWriter::default().finish(&tables)).unwrap();
    pack.load_all().unwrap();
    let show = crate::vivify::custom_show(&pack);
    std::sync::Arc::new(crate::vivify::ObjectSkins::new(&show, &pack, &mut Vec::new()).unwrap())
}

fn map_saber_skins(single: bool) -> crate::vivify::ObjectSkins {
    use bsr_vivify::pack;
    let mut tables = pack::PackTables {
        version: pack::VERSION,
        ..Default::default()
    };
    tables.prefabs.insert("map-saber".into(), Vec::new());
    let mut pack =
        crate::vivify::Pack::from_vec(pack::PackWriter::default().finish(&tables)).unwrap();
    pack.load_all().unwrap();
    let show = bsr_game::vivify::VivifyShow {
        assigns: vec![bsr_game::vivify::AssignEvent {
            time: 1.0,
            ord: 0,
            slot: bsr_game::vivify::PrefabSlot::SaberA,
            tracks: Vec::new(),
            asset: Some("map-saber".into()),
            single,
            trail: None,
        }],
        ..Default::default()
    };
    crate::vivify::ObjectSkins::new(&show, &pack, &mut Vec::new()).unwrap()
}

#[test]
fn drawn_saber_length_follows_the_drawn_blade() {
    use crate::vivify::{CustomKind, CustomParts as P, CustomSources};
    let length = 1.5;
    let additive = map_saber_skins(false);
    let replacing = map_saber_skins(true);
    let mut custom = CustomSources::default();
    custom.set(0, Some((CustomKind::Saber, saber_skins(2.0))));
    custom.set_parts(0, P::SABERS | P::TRAILS);
    let none = CustomSources::default();
    let shown = bsr_ext::HideVanilla::default();
    let hidden = bsr_ext::HideVanilla {
        sabers: [true, false],
        ..Default::default()
    };
    type Case<'a> = (
        &'a str,
        Option<&'a crate::vivify::ObjectSkins>,
        &'a CustomSources,
        &'a bsr_ext::HideVanilla,
        f32,
    );
    let cases: [Case; 10] = [
        ("no Vivify", None, &none, &shown, 2.0),
        ("additive map saber", Some(&additive), &none, &shown, 2.0),
        (
            "before the additive assignment",
            Some(&additive),
            &none,
            &shown,
            0.5,
        ),
        ("replacing map saber", Some(&replacing), &none, &shown, 2.0),
        ("custom saber", None, &custom, &shown, 2.0),
        (
            "additive map saber over a custom saber",
            Some(&additive),
            &custom,
            &shown,
            2.0,
        ),
        (
            "replacing map saber over a custom saber",
            Some(&replacing),
            &custom,
            &shown,
            2.0,
        ),
        ("ext-hidden saber", None, &none, &hidden, 2.0),
        (
            "ext-hidden saber with a custom saber",
            None,
            &custom,
            &hidden,
            2.0,
        ),
        (
            "ext-hidden saber with an additive map saber",
            Some(&additive),
            &none,
            &hidden,
            2.0,
        ),
    ];
    let got: Vec<(&str, [f32; 2])> = cases
        .iter()
        .map(|&(name, vivify, custom, ext_hide, song_time)| {
            (
                name,
                [0, 1].map(|hand| {
                    super::sabers::drawn_saber_length(
                        vivify, custom, ext_hide, length, hand, song_time,
                    )
                }),
            )
        })
        .collect();
    let want: Vec<(&str, [f32; 2])> = vec![
        ("no Vivify", [length; 2]),
        ("additive map saber", [length; 2]),
        ("before the additive assignment", [length; 2]),
        ("replacing map saber", [1.0, length]),
        ("custom saber", [length; 2]),
        ("additive map saber over a custom saber", [length; 2]),
        ("replacing map saber over a custom saber", [1.0, length]),
        ("ext-hidden saber", [1.0, length]),
        ("ext-hidden saber with a custom saber", [length; 2]),
        ("ext-hidden saber with an additive map saber", [1.0, length]),
    ];
    assert_eq!(got, want);
}

fn staged_trails(r: &ObjectRenderer, frame: &bsr_game::FrameState) -> Vec<(usize, f32)> {
    let hilts = [frame.left_saber.position, frame.right_saber.position]
        .map(|p| frame.player.map_or(p, |m| m.transform_point3(p)));
    let mut out: Vec<(usize, f32)> = r
        .draws
        .iter()
        .filter(|d| matches!(d.kind, Kind::SaberTrail | Kind::SaberTrailLW))
        .map(|d| {
            let row = &r.trail_staging[d.instances.start as usize * TRAIL_VERTICES..][..3];
            let (top, bottom) = (
                Vec3::from_slice(&row[0][..3]),
                Vec3::from_slice(&row[2][..3]),
            );
            let hand = usize::from(bottom.distance(hilts[1]) < bottom.distance(hilts[0]));
            (hand, (top - bottom).length())
        })
        .collect();
    out.sort_by(|a, b| a.partial_cmp(b).unwrap());
    out
}

#[test]
fn each_hand_draws_one_trail() {
    use crate::viewer::HandTrail as H;
    use crate::vivify::{CustomKind, CustomParts as P};
    let Ok(gpu) = pollster::block_on(crate::Gpu::with_limits(
        crate::gpu::instance(),
        None,
        crate::gpu::LimitsChoice::SpecDefault,
    )) else {
        eprintln!("no adapter: skipped");
        return;
    };
    let (level, _) = preview_level(false);
    let mut game = bsr_game::Game::new(level);
    let mut r = crate::Renderer::new(&gpu.device, &gpu.queue, wgpu::TextureFormat::Rgba8UnormSrgb);
    r.objects.trails = Some(SaberTrails::new(game.level()));
    let mut frame = bsr_game::FrameState::default();
    game.frame(3.5, &mut frame);
    let skins = saber_skins(2.0);
    type Case<'a> = (
        &'a str,
        [H; 2],
        u32,
        f32,
        &'a [(usize, f32)],
        [Option<H>; 2],
        [bool; 2],
    );
    let cases: [Case; 9] = [
        (
            "bright",
            [H::Bright; 2],
            0,
            1.0,
            &[(0, 1.0), (1, 1.0)],
            [None; 2],
            [true; 2],
        ),
        ("none", [H::None; 2], 0, 1.0, &[], [None; 2], [false; 2]),
        (
            "left time dependence, right custom",
            [H::TimeDependence, H::Bright],
            P::SABER_RIGHT | P::TRAIL_RIGHT,
            1.0,
            &[(1, 2.0)],
            [Some(H::TimeDependence), None],
            [true; 2],
        ),
        (
            "left slim, right time dependence",
            [H::Slim, H::TimeDependence],
            0,
            1.0,
            &[],
            [Some(H::Slim), Some(H::TimeDependence)],
            [false; 2],
        ),
        (
            "none keeps the custom trails",
            [H::None; 2],
            P::SABERS | P::TRAILS,
            1.0,
            &[(0, 2.0), (1, 2.0)],
            [None; 2],
            [true; 2],
        ),
        (
            "bright beside a custom trail",
            [H::Bright; 2],
            P::TRAIL_RIGHT,
            1.0,
            &[(0, 1.0), (1, 2.0)],
            [None; 2],
            [true; 2],
        ),
        (
            "a styled hand beside a custom trail",
            [H::Dim; 2],
            P::TRAIL_LEFT,
            1.0,
            &[(0, 2.0)],
            [None, Some(H::Dim)],
            [true; 2],
        ),
        (
            "long game sabers",
            [H::Bright; 2],
            0,
            1.5,
            &[(0, 1.5), (1, 1.5)],
            [None; 2],
            [true; 2],
        ),
        (
            "long custom sabers",
            [H::Bright; 2],
            P::SABERS | P::TRAILS,
            1.5,
            &[(0, 3.0), (1, 3.0)],
            [None; 2],
            [true; 2],
        ),
    ];
    for (name, trails, parts, length, staged, styled, shown) in cases {
        r.objects
            .custom
            .set(0, (parts != 0).then(|| (CustomKind::Saber, skins.clone())));
        r.objects.custom.set_parts(0, parts);
        r.objects.viewer.trails = trails;
        r.objects.viewer.saber_length = length;
        r.objects
            .update(&gpu.device, &gpu.queue, game.level(), &frame);
        let got = staged_trails(&r.objects, &frame);
        assert_eq!(
            got.iter().map(|t| t.0).collect::<Vec<_>>(),
            staged.iter().map(|t| t.0).collect::<Vec<_>>(),
            "{name}: {got:?}"
        );
        for (g, s) in got.iter().zip(staged) {
            assert!((g.1 - s.1).abs() < 1e-3, "{name}: {got:?}");
        }
        assert_eq!(
            [0, 1].map(|hand| r.objects.styled_trail(hand)),
            styled,
            "{name}"
        );
        assert_eq!(r.objects.line_trails_shown, shown, "{name}");
        assert_eq!(
            [0, 1].map(|hand| r.objects.drawn_saber_length(hand, frame.song_time)),
            [length; 2],
            "{name}"
        );
    }
    r.objects.custom.set(0, None);
    r.objects.custom.set_parts(0, 0);
    r.objects.viewer.trails = [H::Bright; 2];
    r.objects.viewer.saber_length = 1.5;
    r.objects.ext_hide.sabers = [true, false];
    r.objects
        .update(&gpu.device, &gpu.queue, game.level(), &frame);
    let got = staged_trails(&r.objects, &frame);
    assert_eq!(got.len(), 2, "{got:?}");
    assert!(
        (got[0].1 - 1.0).abs() < 1e-3 && (got[1].1 - 1.5).abs() < 1e-3,
        "{got:?}"
    );
    assert_eq!(
        [0, 1].map(|hand| r.objects.drawn_saber_length(hand, frame.song_time)),
        [1.0, 1.5]
    );
}

#[test]
fn uploaded_sabers_under_map_sabers() {
    use crate::vivify::{CustomKind, CustomParts as P, ObjectSkins, SkinnedObject};
    use std::sync::Arc;
    let Ok(gpu) = pollster::block_on(crate::Gpu::with_limits(
        crate::gpu::instance(),
        None,
        crate::gpu::LimitsChoice::SpecDefault,
    )) else {
        eprintln!("no adapter: skipped");
        return;
    };
    let (level, _) = preview_level(false);
    let mut game = bsr_game::Game::new(level);
    let mut r = crate::Renderer::new(&gpu.device, &gpu.queue, wgpu::TextureFormat::Rgba8UnormSrgb);
    let mut frame = bsr_game::FrameState::default();
    game.frame(3.5, &mut frame);
    let skins = saber_skins(2.0);
    let additive = Arc::new(map_saber_skins(false));
    let replacing = Arc::new(map_saber_skins(true));
    let hands = |objects: &[SkinnedObject]| -> Vec<usize> {
        objects
            .iter()
            .filter_map(|o| o.follow.map(|(hand, _)| hand))
            .collect()
    };
    type Case<'a> = (
        &'a str,
        Option<&'a Arc<ObjectSkins>>,
        u32,
        &'a [usize],
        &'a [usize],
        usize,
    );
    let cases: [Case; 4] = [
        ("additive map saber", Some(&additive), 0, &[0], &[], 2),
        (
            "additive map saber over uploaded sabers",
            Some(&additive),
            P::SABERS,
            &[0],
            &[0, 1],
            0,
        ),
        (
            "replacing map saber over uploaded sabers",
            Some(&replacing),
            P::SABERS,
            &[0],
            &[1],
            0,
        ),
        ("uploaded sabers", None, P::SABERS, &[], &[0, 1], 0),
    ];
    for hd in [true, false] {
        r.objects.post_process_enabled = hd;
        for (name, map, parts, map_hands, uploaded_hands, game_sabers) in cases {
            r.objects.vivify = map.cloned();
            r.objects
                .custom
                .set(0, (parts != 0).then(|| (CustomKind::Saber, skins.clone())));
            r.objects.custom.set_parts(0, parts);
            r.objects
                .update(&gpu.device, &gpu.queue, game.level(), &frame);
            let count = |kinds: &[Kind]| -> usize {
                r.objects
                    .draws
                    .iter()
                    .filter(|d| kinds.contains(&d.kind))
                    .map(|d| d.instances.len())
                    .sum()
            };
            let at = format!("{name}, post process {hd}");
            assert_eq!(hands(&r.objects.vivify_objects), map_hands, "{at}");
            assert_eq!(hands(&r.objects.custom_objects[0]), uploaded_hands, "{at}");
            assert_eq!(
                count(&[Kind::SaberBlade, Kind::SaberBladeOff]),
                game_sabers,
                "{at}"
            );
            assert_eq!(
                count(&[Kind::SaberFakeGlow]),
                if hd { 0 } else { 2 * game_sabers },
                "{at}"
            );
        }
    }
}
