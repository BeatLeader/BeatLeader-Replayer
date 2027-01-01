use super::*;
use bsr_vivify::pack::{NoteInfo, SaberInfo, SaberTrail, SaberTrailKind, TrailColor};
use std::sync::Arc;

fn trail(z: f32) -> SaberTrail {
    SaberTrail {
        material: None,
        bottom: [0.0, 0.0, 0.0],
        top: [0.0, 0.0, z],
        kind: SaberTrailKind {
            duration: 0.4,
            white_section: 0.0,
            color: TrailColor::Saber(0),
            multiplier: [1.0; 4],
            uv_crop: None,
        },
        tints: None,
    }
}

fn pack_of(tables: pack::PackTables) -> Pack {
    let mut pack = Pack::from_vec(pack::PackWriter::default().finish(&tables)).unwrap();
    pack.load_all().unwrap();
    pack
}

fn saber_file(name: &str, sides: [bool; 2], trails: [usize; 2]) -> (Pack, Arc<ObjectSkins>) {
    let mut tables = pack::PackTables {
        version: pack::VERSION,
        ..Default::default()
    };
    let side = |hand: usize| format!("{name}-{hand}");
    for hand in 0..2 {
        tables.prefabs.insert(side(hand), Vec::new());
    }
    tables.saber = Some(SaberInfo {
        name: name.into(),
        sides: [0, 1].map(|hand| sides[hand].then(|| side(hand))),
        trails: [0, 1].map(|hand| (0..trails[hand]).map(|k| trail(1.0 + k as f32)).collect()),
        ..Default::default()
    });
    let pack = pack_of(tables);
    let show = custom_show(&pack);
    let skins = ObjectSkins::new(&show, &pack, &mut Vec::new()).unwrap();
    (pack, Arc::new(skins))
}

fn note_file(name: &str, bomb: bool, debris: bool) -> (Pack, Arc<ObjectSkins>) {
    let mut tables = pack::PackTables {
        version: pack::VERSION,
        ..Default::default()
    };
    let p = |part: &str| format!("{name}-{part}");
    for part in ["left", "right", "bomb", "debris"] {
        tables.prefabs.insert(p(part), Vec::new());
    }
    tables.note = Some(NoteInfo {
        name: name.into(),
        notes: [Some(p("left")), Some(p("right")), None, None],
        bomb: bomb.then(|| p("bomb")),
        debris: std::array::from_fn(|_| std::array::from_fn(|_| debris.then(|| p("debris")))),
        ..Default::default()
    });
    let pack = pack_of(tables);
    let skins = ObjectSkins::new(&custom_show(&pack), &pack, &mut Vec::new()).unwrap();
    (pack, Arc::new(skins))
}

fn drawn(sources: &CustomSources, hand: usize) -> Option<(usize, Vec<String>)> {
    let (k, skins) = sources.part(CustomParts::saber(hand))?;
    let mut out = Vec::new();
    skins.saber(
        hand,
        Mat4::IDENTITY,
        Mat4::IDENTITY,
        [1.0; 4],
        [1.0; 4],
        0.0,
        &mut out,
    );
    Some((
        k,
        out.iter()
            .map(|o| skins.prefabs[o.prefab].clone())
            .collect(),
    ))
}

#[test]
fn each_hand_from_its_own_source() {
    let (_, a) = saber_file("a", [true, true], [1, 1]);
    let (_, b) = saber_file("b", [true, true], [2, 2]);
    let mut s = CustomSources::default();
    s.set(0, Some((CustomKind::Saber, a)));
    s.set(1, Some((CustomKind::Saber, b)));
    s.set_parts(0, CustomParts::SABER_LEFT | CustomParts::TRAIL_LEFT);
    s.set_parts(1, CustomParts::SABER_RIGHT | CustomParts::TRAIL_RIGHT);
    assert_eq!(drawn(&s, 0), Some((0, vec!["a-0".to_string()])));
    assert_eq!(drawn(&s, 1), Some((1, vec!["b-1".to_string()])));
    assert_eq!(s.trails(0).map(|(k, l)| (k, l.len())), Some((0, 1)));
    assert_eq!(s.trails(1).map(|(k, l)| (k, l.len())), Some((1, 2)));
    assert!(s.instantiates(0) && s.instantiates(1));
}

#[test]
fn a_trail_only_source_leaves_the_game_saber() {
    let (_, a) = saber_file("a", [true, true], [0, 0]);
    let (_, c) = saber_file("c", [true, true], [1, 3]);
    let mut s = CustomSources::default();
    s.set(0, Some((CustomKind::Saber, a)));
    s.set(2, Some((CustomKind::Saber, c)));
    s.set_parts(0, CustomParts::SABER_LEFT);
    s.set_parts(2, CustomParts::TRAILS);
    assert_eq!(drawn(&s, 0), Some((0, vec!["a-0".to_string()])));
    assert_eq!(drawn(&s, 1), None, "no source draws the right hand");
    assert_eq!(s.trails(0).map(|(k, l)| (k, l.len())), Some((2, 1)));
    assert_eq!(s.trails(1).map(|(k, l)| (k, l.len())), Some((2, 3)));
    assert!(
        !s.instantiates(2),
        "a source without a hand keeps its other objects hidden"
    );
    s.set_parts(2, CustomParts::TRAIL_RIGHT);
    assert!(s.trails(0).is_none(), "the viewer's own trail");
    s.set_parts(0, CustomParts::SABER_LEFT | CustomParts::TRAIL_LEFT);
    assert_eq!(
        s.trails(0).map(|(k, l)| (k, l.len())),
        Some((0, 0)),
        "a file without trails draws none"
    );
}

#[test]
fn a_file_of_trails_alone() {
    let (pack, c) = saber_file("c", [false, false], [1, 0]);
    assert_eq!(c.supplies(&pack), CustomParts::TRAIL_LEFT);
    let mut s = CustomSources::default();
    s.set(0, Some((CustomKind::Saber, c)));
    assert_eq!(drawn(&s, 0).map(|(_, p)| p), Some(Vec::new()));
    assert!(!s
        .part(CustomParts::SABER_LEFT)
        .unwrap()
        .1
        .owns_saber(0, 0.0));
}

#[test]
fn bombs_from_a_second_note_source() {
    let (pack_n, n) = note_file("n", true, true);
    let (pack_m, m) = note_file("m", true, false);
    assert_eq!(
        n.supplies(&pack_n),
        CustomParts::NOTES | CustomParts::BOMBS | CustomParts::DEBRIS
    );
    assert_eq!(m.supplies(&pack_m), CustomParts::NOTES | CustomParts::BOMBS);
    let mut s = CustomSources::default();
    s.set(1, Some((CustomKind::Note, n)));
    s.set(4, Some((CustomKind::Note, m)));
    s.set_parts(1, CustomParts::NOTES | CustomParts::DEBRIS);
    s.set_parts(4, CustomParts::BOMBS);
    let bomb = |s: &CustomSources| {
        s.note(bsr_game::GameplayType::Bomb).map(|(k, skins)| {
            let c = skins.custom_notes.as_ref().unwrap();
            (k, skins.prefabs[c.bomb.unwrap()].clone())
        })
    };
    assert_eq!(bomb(&s), Some((4, "m-bomb".to_string())));
    for g in [
        bsr_game::GameplayType::Normal,
        bsr_game::GameplayType::BurstSliderHead,
        bsr_game::GameplayType::BurstSliderElement,
    ] {
        assert_eq!(s.note(g).map(|(k, _)| k), Some(1));
    }
    assert_eq!(s.part(CustomParts::DEBRIS).map(|(k, _)| k), Some(1));
    s.set_parts(4, 0);
    assert!(bomb(&s).is_none(), "the game's bomb");
}

#[test]
fn the_lowest_claim_wins() {
    let (_, a) = saber_file("a", [true, true], [1, 1]);
    let (_, b) = saber_file("b", [true, true], [1, 1]);
    let (_, n) = note_file("n", true, true);
    let mut s = CustomSources::default();
    s.set(0, Some((CustomKind::Note, n)));
    s.set(2, Some((CustomKind::Saber, a)));
    s.set(5, Some((CustomKind::Saber, b)));
    s.set_parts(0, u32::MAX);
    s.set_parts(2, CustomParts::SABER_LEFT);
    s.set_parts(5, CustomParts::SABERS);
    assert_eq!(
        s.parts(0),
        CustomKind::Note.parts(),
        "a kind's own parts only"
    );
    assert_eq!(drawn(&s, 0), Some((2, vec!["a-0".to_string()])));
    assert_eq!(drawn(&s, 1), Some((5, vec!["b-1".to_string()])));
    s.set(2, None);
    assert_eq!(drawn(&s, 0), Some((5, vec!["b-0".to_string()])));
    assert_eq!(s.parts(2), 0);
    let (_, a) = saber_file("a", [true, true], [1, 1]);
    s.set(2, Some((CustomKind::Saber, a)));
    assert_eq!(
        drawn(&s, 0).map(|(k, _)| k),
        Some(2),
        "the mask stays with the source"
    );
}

#[test]
fn a_source_draws_its_kind_until_told_otherwise() {
    let (pack, a) = saber_file("a", [true, false], [2, 0]);
    assert_eq!(a.trail_counts(), [2, 0]);
    assert_eq!(
        a.supplies(&pack),
        CustomParts::SABER_LEFT | CustomParts::TRAIL_LEFT
    );
    let mut s = CustomSources::default();
    s.set(3, Some((CustomKind::Saber, a)));
    assert_eq!(s.parts(3), CustomKind::Saber.parts());
    assert_eq!(
        drawn(&s, 1).map(|(k, p)| (k, p.is_empty())),
        Some((3, true))
    );
    assert_eq!(s.trails(1).map(|(k, l)| (k, l.len())), Some((3, 0)));
    assert!(s.any(CustomParts::TRAILS) && !s.any(CustomParts::NOTES));
}
