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

#[test]
fn note_prefabs_read_the_arrow_cutout() {
    let beatmap = r#"{"version":"3.3.0",
        "colorNotes":[{"b":8,"x":1,"y":0,"c":0,"d":1,"customData":{"track":"t"}},
            {"b":8,"x":3,"y":2,"c":1,"d":1,"customData":{"track":"t"}}],
        "bombNotes":[{"b":8,"x":0,"y":0,"customData":{"track":"t"}}],
        "burstSliders":[{"b":8,"x":3,"y":2,"c":1,"d":1,"tb":8.5,"tx":3,"ty":0,"sc":3,"s":1,"customData":{"track":"t"}}],
        "obstacles":[],"sliders":[],"basicBeatmapEvents":[],
        "customData":{"customEvents":[{"b":0,"t":"AssignObjectPrefab","d":{
            "colorNotes":{"track":"t","asset":"n.prefab"},"bombNotes":{"track":"t","asset":"n.prefab"},
            "burstSliders":{"track":"t","asset":"n.prefab"},"burstSliderElements":{"track":"t","asset":"n.prefab"}}}]}}"#;
    let info = r#"{"_version":"2.0.0","_songName":"t","_songSubName":"","_songAuthorName":"","_levelAuthorName":"","_beatsPerMinute":120,
        "_songTimeOffset":0,"_shuffle":0,"_shufflePeriod":0.5,"_previewStartTime":0,"_previewDuration":10,"_songFilename":"song.egg",
        "_coverImageFilename":"cover.jpg","_environmentName":"DefaultEnvironment","_difficultyBeatmapSets":[{"_beatmapCharacteristicName":"Standard",
        "_difficultyBeatmaps":[{"_difficulty":"Expert","_difficultyRank":7,"_beatmapFilename":"Expert.dat","_noteJumpMovementSpeed":16,
        "_noteJumpStartBeatOffset":0,"_customData":{"_requirements":["Noodle Extensions","Vivify"]}}]}]}"#;
    let entry = |name: &str, data: &str| bsr_format::zip::ZipEntry {
        name: name.into(),
        data: data.as_bytes().to_vec(),
        crc_ok: true,
    };
    let files = bsr_format::package::MapFiles::from_entries(vec![
        entry("Info.dat", info),
        entry("Expert.dat", beatmap),
    ]);
    let map = files.load("Standard", "Expert").unwrap().unwrap();
    let replay = bsr_game::replay::preview::replay(&map, "Standard");
    let level = bsr_game::Level::new(
        &map,
        &replay,
        &bsr_game::Options {
            preview: true,
            ..Default::default()
        },
    );
    let show = VivifyShow::new(
        &map.beatmap,
        &bsr_format::timing::BpmTimeline::new(&map.beatmap, 120.0),
    );
    let mut tables = pack::PackTables {
        version: pack::VERSION,
        ..Default::default()
    };
    tables.prefabs.insert("n.prefab".into(), Vec::new());
    let mut p = Pack::from_vec(pack::PackWriter::default().finish(&tables)).unwrap();
    p.load_all().unwrap();
    let s = ObjectSkins::new(&show, &p, &mut Vec::new()).unwrap();
    use bsr_game::GameplayType as G;
    let mut seen = Vec::new();
    for (i, def) in level.notes.iter().enumerate() {
        let n = bsr_game::NoteState {
            note: i as u32,
            gameplay: def.gameplay,
            color: def.color,
            cut_direction: def.cut_direction,
            ..Default::default()
        };
        for cutout in [0.0, 0.4, -1.0] {
            let mut out = Vec::new();
            s.note(
                &level,
                &n,
                [1.0; 4],
                [[0.0; 4], [1.0, 2.0, 3.0, cutout]],
                4.5,
                &mut out,
            );
            assert_eq!(out.len(), 1, "{:?}", def.gameplay);
            let get = |name: &str| out[0].mpb.iter().find(|e| e.0 == name).map(|e| e.1);
            let expected = matches!(def.gameplay, G::Normal | G::BurstSliderHead) && cutout != 0.0;
            assert_eq!(
                (get("_ArrowCutout"), get("_ArrowCutoutTexOffset")),
                if expected {
                    (Some([cutout, 0.0, 0.0, 0.0]), Some([1.0, 2.0, 3.0, 0.0]))
                } else {
                    (None, None)
                },
                "{:?} {cutout}",
                def.gameplay
            );
        }
        seen.push(def.gameplay);
    }
    for g in [
        G::Normal,
        G::BurstSliderHead,
        G::BurstSliderElement,
        G::Bomb,
    ] {
        assert!(seen.contains(&g), "{g:?}");
    }
}
