use glam::Quat;

use super::*;

#[test]
fn trs_compose() {
    let p = Trs {
        translation: Vec3::new(1.0, 0.0, 0.0),
        rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
        scale: Vec3::splat(2.0),
    };
    let c = Trs {
        translation: Vec3::new(0.0, 0.0, 1.0),
        ..Trs::IDENTITY
    };
    let w = p.then(&c);
    assert!(
        (w.translation - Vec3::new(3.0, 0.0, 0.0)).length() < 1e-5,
        "{:?}",
        w.translation
    );
}

#[test]
fn curve_eval() {
    let keys = [[0.0, 0.0, 0.0, 0.0], [1.0, 1.0, 0.0, 0.0]];
    assert_eq!(eval_curve(&keys, -1.0), 0.0);
    assert_eq!(eval_curve(&keys, 0.5), 0.5);
    assert_eq!(eval_curve(&keys, 2.0), 1.0);
    assert_eq!(eval_curve(&[], 0.3), 0.3);
}

/// Chroma's DuplicateInitializer on a ring manager copies the rings under the copied manager node
#[test]
fn duplicated_ring_manager_copies_its_rings() {
    let node = |name: &str, parent: Option<u32>, children: Vec<u32>, z: f32, extras: Value| {
        bsr_pack::Node {
            name: name.into(),
            parent,
            children,
            translation: [0.0, 0.0, z],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            mesh: None,
            extras,
        }
    };
    let nodes = vec![
        node("Environment", None, vec![1], 0.0, Value::Null),
        node(
            "RingsR",
            Some(0),
            vec![],
            10.0,
            serde_json::json!({"ringManager": 7, "ringSpawn": {"ringCount": 3, "ringPositionStep": 2.0, "spawnAsChildren": true}}),
        ),
        node(
            "Ring",
            None,
            vec![3],
            0.0,
            serde_json::json!({"prefabRoot": true, "ringTemplate": 7}),
        ),
        node("Cube", Some(2), vec![], 0.0, Value::Null),
    ];
    let lighting = serde_json::json!({"sceneName": "TestEnvironment", "rings": [{"id": 7,
        "rotation": {"eventType": 8, "rotation": 90.0, "step": 5.0, "stepType": 1, "propagationSpeed": 1, "flexySpeed": 2.0, "startupAngle": 45.0, "startupStep": 0.0, "startupPropagationSpeed": 1, "startupFlexySpeed": 10.0},
        "positionStep": {"eventType": 9, "minPositionStep": 1.0, "maxPositionStep": 2.0, "moveSpeed": 5.0}}]});
    let tables = EnvTables {
        nodes: &nodes,
        extras: None,
        meshes: &[],
        materials: &[],
        lighting: &lighting,
        light_id_table: None,
    };
    let info = r#"{"_version":"2.0.0","_songName":"r","_songSubName":"","_songAuthorName":"","_levelAuthorName":"","_beatsPerMinute":120,"_songTimeOffset":0,"_shuffle":0,"_shufflePeriod":0.5,"_previewStartTime":0,"_previewDuration":10,"_songFilename":"song.egg","_coverImageFilename":"cover.jpg","_environmentName":"DefaultEnvironment","_difficultyBeatmapSets":[{"_beatmapCharacteristicName":"Standard","_difficultyBeatmaps":[{"_difficulty":"Expert","_difficultyRank":7,"_beatmapFilename":"Expert.dat","_noteJumpMovementSpeed":16,"_noteJumpStartBeatOffset":0,"_customData":{"_requirements":["Chroma"]}}]}]}"#;
    let beatmap = r#"{"version":"3.2.0","colorNotes":[],"basicBeatmapEvents":[{"b":2,"et":8,"i":0,"f":1},{"b":3,"et":9,"i":0,"f":1},{"b":6,"et":8,"i":0,"f":1}],
            "customData":{"environment":[{"id":"RingsR$","lookupMethod":"Regex","duplicate":1,"position":[5,1,10],"scale":[2,-1,1]}]}}"#;
    let entry = |name: &str, data: &str| bsr_format::zip::ZipEntry {
        name: name.into(),
        data: data.as_bytes().to_vec(),
        crc_ok: true,
    };
    let map = bsr_format::package::MapFiles::from_entries(vec![
        entry("Info.dat", info),
        entry("Expert.dat", beatmap),
    ])
    .load("Standard", "Expert")
    .unwrap()
    .unwrap();
    let frames: Vec<f32> = (0..600).map(|i| i as f32 / 60.0).collect();
    let mut show = LightShow::from_tables(&map, &tables, &frames, &LightOptions::default());
    let rig = show.rig().clone();
    // the 3 ring clones, the copy (instance 4), its 3 rings under the copy's RingsR node
    assert_eq!(rig.instances.len(), 7, "{:?}", rig.instances);
    assert_eq!(
        (
            rig.instances[3].manager,
            rig.instances[3].template,
            rig.instances[3].parent_instance
        ),
        (u32::MAX, 1, 0)
    );
    for k in 0..3u32 {
        let c = &rig.instances[4 + k as usize];
        assert_eq!(
            (c.manager, c.index, c.template, c.parent, c.parent_instance),
            (1, k, 2, Some(1), 4)
        );
    }
    assert_eq!(rig.ring_managers.len(), 2);
    assert_eq!(
        (rig.ring_managers[1].id, &rig.ring_managers[1].instances[..]),
        (7, &[5u32, 6, 7][..])
    );
    // listed as Chroma's GameObjectInfos: after the copy's own children
    let (objs, errors) = show.env_objects();
    assert!(errors.is_empty(), "{errors:?}");
    let ids: Vec<&str> = objs.iter().map(|o| o.id.as_str()).collect();
    let copy = "TestEnvironment.[0]Environment.[1]RingsR(Clone)";
    let at = ids.iter().position(|&i| i == copy).expect("the copy");
    let want: Vec<String> = (0..3)
        .flat_map(|k| {
            [
                format!("{copy}.[{k}]Ring(Clone)"),
                format!("{copy}.[{k}]Ring(Clone).[0]Cube"),
            ]
        })
        .collect();
    assert_eq!(
        &ids[at + 1..at + 7],
        &want.iter().map(String::as_str).collect::<Vec<_>>()[..]
    );
    let pos_of = |r: NodeRef| {
        rig.transforms
            .iter()
            .position(|x| *x == r)
            .expect("a driven ring")
    };
    let mut f = LightFrame::default();
    for &t in &[0.5f64, 1.2, 1.6, 3.1, 4.0] {
        show.frame(t, &mut f);
        for k in 0..3u32 {
            let (a, b) = (
                f.transforms[pos_of(NodeRef {
                    instance: k + 1,
                    node: 2,
                })],
                f.transforms[pos_of(NodeRef {
                    instance: k + 5,
                    node: 2,
                })],
            );
            assert_eq!(a, b, "t {t} ring {k}");
        }
    }
    let r0 = f.transforms[pos_of(NodeRef {
        instance: 5,
        node: 2,
    })];
    assert!(r0.rotation.angle_between(Quat::IDENTITY) > 0.1, "{r0:?}");
}
