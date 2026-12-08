use super::*;

#[test]
fn map_saber_ownership_follows_assignments() {
    let mut tables = pack::PackTables {
        version: pack::VERSION,
        ..Default::default()
    };
    tables.prefabs.insert("map-saber".into(), Vec::new());
    let mut pack = Pack::from_vec(pack::PackWriter::default().finish(&tables)).unwrap();
    pack.load_all().unwrap();
    let mut show = VivifyShow::default();
    show.assigns = vec![
        bsr_game::vivify::AssignEvent {
            time: 2.0,
            ord: 0,
            slot: PrefabSlot::SaberA,
            tracks: Vec::new(),
            asset: Some("map-saber".into()),
            single: false,
            trail: None,
        },
        bsr_game::vivify::AssignEvent {
            time: 4.0,
            ord: 1,
            slot: PrefabSlot::SaberA,
            tracks: Vec::new(),
            asset: None,
            single: true,
            trail: None,
        },
    ];
    let skins = ObjectSkins::new(&show, &pack, &mut Vec::new()).unwrap();
    assert!(!skins.owns_saber(0, 1.0));
    assert!(
        skins.owns_saber(0, 2.0),
        "additive map sabers still take priority over uploaded sabers"
    );
    assert!(
        !skins.hides_saber(0, 2.0),
        "an additive assignment retains the default model"
    );
    assert!(
        !skins.owns_saber(1, 2.0),
        "each hand is resolved independently"
    );
    assert!(
        !skins.owns_saber(0, 4.0),
        "returning to the default permits the uploaded model"
    );
}

#[test]
fn object_skins_rules() {
    let text = r#"{"version":"3.2.0","customData":{"customEvents":[
            {"b":0,"t":"AssignObjectPrefab","d":{"colorNotes":{"track":["a","b"],"asset":"n.prefab"},"saber":{"type":"Both","asset":"missing.prefab"}}},
            {"b":2,"t":"AssignObjectPrefab","d":{"loadMode":"Additive","colorNotes":{"track":"b","asset":null}}}]}}"#;
    let map = bsr_format::beatmap::Beatmap::parse(text.as_bytes(), None, None).unwrap();
    let show = VivifyShow::new(&map, &bsr_format::timing::BpmTimeline::new(&map, 120.0));
    let mut tables = pack::PackTables {
        version: pack::VERSION,
        ..Default::default()
    };
    tables.prefabs.insert("n.prefab".into(), Vec::new());
    let mut p = Pack::from_vec(pack::PackWriter::default().finish(&tables)).unwrap();
    p.load_all().unwrap();
    let s = ObjectSkins::new(&show, &p, &mut Vec::new()).unwrap();
    assert_eq!(s.prefabs, vec!["n.prefab".to_string()]);
    assert_eq!(
        s.resolve(PrefabSlot::SaberA, std::iter::once(""), 1.0).1,
        false
    );
    assert_eq!(
        s.resolve(PrefabSlot::ColorNote, ["a"].into_iter(), 0.5),
        (vec![0], true, 0.0)
    );
    assert_eq!(
        s.resolve(PrefabSlot::ColorNote, ["b"].into_iter(), 1.5),
        (vec![0], false, 1.0)
    );
    assert_eq!(
        s.resolve(PrefabSlot::ColorNote, ["a", "b"].into_iter(), 1.5),
        (vec![0], true, 1.0)
    );
    assert_eq!(
        s.resolve(PrefabSlot::AnyDirectionNote, ["a"].into_iter(), 0.5),
        (vec![], false, 0.0)
    );
}
