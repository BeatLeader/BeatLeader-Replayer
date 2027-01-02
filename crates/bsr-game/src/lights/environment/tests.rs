use super::super::cinema::TheaterScreen;
use super::geometry::{parse_enum, SHADER_TYPES};
use super::lookup::{lookup, Lookups};
use super::*;
use crate::heck::{Heck, TrackFrame};
use crate::unity_math::euler_deg;
use glam::Vec3;
use serde_json::Value;

#[test]
fn geometry_materials() {
    use serde_json::json;
    assert_eq!(parse_enum(&SHADER_TYPES, &json!(" BTSPillar ")), Some(5));
    assert_eq!(parse_enum(&SHADER_TYPES, &json!("2")), Some(2));
    assert_eq!(parse_enum(&SHADER_TYPES, &json!("standard")), None);
    assert_eq!(parse_enum(&GEOMETRY_TYPES, &json!("11")), None);
    // the >=1.40.8 quirk: Standard with an explicit empty keyword list -> Glowing, alpha 0
    let m = GeometryMaterial::parse(
        &json!({"shader": "Standard", "color": [1, 1, 1], "shaderKeywords": [], "track": "t"}),
        false,
        None,
    )
    .unwrap();
    assert!(m.glowing);
    assert_eq!(m.color, Some([1.0, 1.0, 1.0, 0.0]));
    assert_eq!(m.tracks, vec!["t".to_string()]);
    let m = GeometryMaterial::parse(
        &json!({"_shader": "OpaqueLight", "_color": [2.5, 1.2, 0.3]}),
        true,
        Some("x".into()),
    )
    .unwrap();
    assert!(!m.glowing && is_light_shader(&m.shader) && m.keywords.is_none());
    assert_eq!(m.color, Some([2.5, 1.2, 0.3, 1.0]));
    assert!(GeometryMaterial::parse(&json!({"shader": "Obstacle"}), false, None).is_err());
    assert!(GeometryMaterial::parse(
        &json!({"shader": "Standard", "shaderKeywords": [1]}),
        false,
        None
    )
    .is_err());
}

#[test]
fn lookups() {
    let objs: Vec<EnvObject> = [
        "E.[0]Environment",
        "E.[0]Environment.[3]BackColumns.[1]BackColumn",
        "E.[0]Environment.[4]Laser (2)",
    ]
    .iter()
    .map(|s| EnvObject {
        id: s.to_string(),
        node: NodeRef::scene(0),
    })
    .collect();
    assert_eq!(lookup(&objs, 3, "BackColumn", "Contains"), Some(vec![1]));
    assert_eq!(
        lookup(&objs, 3, r"\[\d+\]Laser \(\d\)$", "Regex"),
        Some(vec![2])
    );
    assert_eq!(lookup(&objs, 3, "E.[0]Environment", "Exact"), Some(vec![0]));
    assert_eq!(
        lookup(&objs, 3, "E.[0]Environment", "StartsWith").map(|v| v.len()),
        Some(3)
    );
    assert_eq!(lookup(&objs, 3, "Laser (2)", "EndsWith"), Some(vec![2]));
    assert_eq!(lookup(&objs, 1, "Laser", "Contains"), Some(vec![]));
    assert_eq!(lookup(&objs, 3, "x", "Fuzzy"), None);
}

#[test]
fn lookups_across_entries() {
    let mut objs: Vec<EnvObject> = ["E.[0]Environment.[4]Laser (2)", "E.[0]Environment.[5]Ring"]
        .iter()
        .map(|s| EnvObject {
            id: s.to_string(),
            node: NodeRef::scene(0),
        })
        .collect();
    let mut cache = Lookups::default();
    let re = r"Laser \(\d\)";
    assert_eq!(cache.get(&objs, 2, re, "Regex"), Some(&[0][..]));
    objs.push(EnvObject {
        id: "E.[0]Environment.[6]Laser (2)(Clone)".into(),
        node: NodeRef::scene(0),
    });
    objs.push(EnvObject {
        id: "E.[0]Environment.[6]Laser (2)(Clone).[0]Laser (3)".into(),
        node: NodeRef::scene(0),
    });
    assert_eq!(
        cache.get(&objs, 3, re, "Regex"),
        lookup(&objs, 3, re, "Regex").as_deref()
    );
    assert_eq!(cache.get(&objs, 4, re, "Regex"), Some(&[0, 2, 3][..]));
    assert_eq!(cache.get(&objs, 4, "Ring", "EndsWith"), Some(&[1][..]));
    assert_eq!(cache.get(&objs, 4, "(", "Regex"), None);
}

/// A Cinema + Chroma map's `^(.*CinemaScreen$|^.*DustPS$)` entries
#[test]
fn theater_screen_copies() {
    use crate::heck::providers::ProviderInputs;
    let node = |name: &str, parent: Option<u32>, children: Vec<u32>| bsr_pack::Node {
        name: name.into(),
        parent,
        children,
        translation: [0.0; 3],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
        mesh: None,
        extras: Value::Null,
    };
    let nodes = vec![
        node("Environment", None, vec![1]),
        node("DustPS", Some(0), vec![]),
    ];
    let lighting = Value::Null;
    let tables = super::super::env::EnvTables {
        nodes: &nodes,
        extras: None,
        meshes: &[],
        materials: &[],
        lighting: &lighting,
        light_id_table: None,
    };
    let re = r"^(.*CinemaScreen$|^.*DustPS$)";
    let entries = serde_json::json!([
        {"id": re, "lookupMethod": "Regex", "track": "cine1_4", "duplicate": 1},
        {"id": re, "lookupMethod": "Regex", "track": "cine1_3", "duplicate": 1},
        {"id": re, "lookupMethod": "Regex", "track": "cine1_1"},
        {"id": re, "lookupMethod": "Regex", "track": "cine1_2", "duplicate": 1},
        {"id": "DustPS", "lookupMethod": "Contains", "active": false}
    ]);
    let screen = TheaterScreen {
        position: Vec3::new(0.0, 3.5, 23.5),
        rotation: Vec3::ZERO,
    };
    let plan_of = |theater: Option<TheaterScreen>| {
        let mut env = super::super::env::Env::with_quality(
            &tables,
            &super::super::GraphicsQuality::default(),
        );
        let mut b = PlanBuilder::new(
            &mut env,
            Some(entries.clone()),
            None,
            None,
            false,
            "InterscopeEnvironment",
            theater,
            0,
        );
        while !b.step(&mut env, &mut || true) {}
        (b.finish(), env.instances.len())
    };
    let (p, dups) = plan_of(Some(screen));
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    assert!(p.cinema_touched && p.theater_root_active);
    // the screen and its three copies under the mod's root (the scene's second root)
    let tracks: Vec<&str> = p
        .cinema
        .iter()
        .map(|c| c.tracks.first().map_or("", String::as_str))
        .collect();
    assert_eq!(tracks, ["cine1_1", "cine1_4", "cine1_3", "cine1_2"]);
    assert_eq!(dups, 3);
    let ids: Vec<&str> = p
        .objects
        .iter()
        .filter(|o| o.node.instance == THEATER_INSTANCE)
        .map(|o| o.id.as_str())
        .collect();
    let root = "InterscopeEnvironment.[1]PlaybackManager";
    assert!(ids.contains(&format!("{root}.[0]CinemaScreen").as_str()));
    for k in 1..=3 {
        assert!(
            ids.contains(&format!("{root}.[{k}]CinemaScreen(Clone)").as_str()),
            "{ids:?}"
        );
        assert!(
            ids.contains(&format!("{root}.[{k}]CinemaScreen(Clone).[0]Body").as_str()),
            "{ids:?}"
        );
    }
    assert!(p
        .cinema
        .iter()
        .all(|c| c.active && (c.transform.translation - screen.position).length() < 1e-6));
    // the DustPS copies and the scene's DustPS are off (Contains matches "DustPS(Clone)")
    assert_eq!(p.active.values().filter(|&&on| !on).count(), 4);
    let (q, _) = plan_of(None);
    assert!(q.cinema.is_empty() && !q.cinema_touched);
    assert_eq!(q.objects.len() + 4 + 3 * 3, p.objects.len());

    let m = bsr_format::beatmap::Beatmap::parse(
        br#"{"version":"3.3.0","colorNotes":[],"customData":{"customEvents":[
              {"b":0,"t":"AnimateTrack","d":{"track":"cine1_1","duration":0,"scale":[[1,1,1,0]],"position":[[0,3.5,23.500021,0]],"rotation":[[-12.5,0,0,0]]}},
              {"b":0,"t":"AnimateTrack","d":{"track":"cine1_3","duration":0,"scale":[[1,1,1,0]],"position":[[23.500021,3.5,0,0]],"rotation":[[-12.5,90,0,0]]}},
              {"b":10,"t":"AnimateTrack","d":{"track":"cine1_3","duration":0,"scale":[[10,10,10,0]],"position":[[200,5,0,0]],"rotation":[[0,90,0,0]]}}
            ]}}"#,
        None,
        None,
    )
    .unwrap();
    let heck = Heck::new(&m, &bsr_format::BpmTimeline::new(&m, 60.0));
    let tracks = EnvTracks {
        cinema: p
            .cinema
            .iter()
            .enumerate()
            .map(|(k, c)| (k, c.tracks.clone(), c.transform))
            .collect(),
        ..EnvTracks::default()
    };
    let mut tf = TrackFrame::default();
    let replay = crate::replay::ReplayTrack::default();
    let mut poses = |t: f32| {
        heck.evaluate(t, &replay, &ProviderInputs::default(), &mut tf);
        let mut out: Vec<(Trs, bool)> = p.cinema.iter().map(|c| (c.transform, c.active)).collect();
        tracks.write(&heck, &tf, &mut [], &mut [], &mut out, &[]);
        out
    };
    let at1 = poses(1.0);
    // cine1_1 (the mod's screen) tilted back by its track; cine1_3 on the +x side; cine1_4
    assert!((at1[0].0.translation - Vec3::new(0.0, 3.5, 23.500021)).length() < 1e-5);
    assert!(at1[0].0.rotation.angle_between(euler_deg(-12.5, 0.0, 0.0)) < 1e-4);
    assert!((at1[2].0.translation - Vec3::new(23.500021, 3.5, 0.0)).length() < 1e-5);
    assert!(at1[2].0.rotation.angle_between(euler_deg(-12.5, 90.0, 0.0)) < 1e-4);
    assert!((at1[1].0.translation - screen.position).length() < 1e-6);
    let at11 = poses(11.0);
    assert!(
        (at11[2].0.translation - Vec3::new(200.0, 5.0, 0.0)).length() < 1e-4
            && (at11[2].0.scale - Vec3::splat(10.0)).length() < 1e-5
    );
}

#[test]
fn perl_regex_lookups() {
    let objs: Vec<EnvObject> = [
        "PanicEnvironment.[0]Environment",
        "PanicEnvironment.[0]Environment.[2]NarrowGameHUD",
        "PanicEnvironment.[0]Environment.[3]PlayersPlace",
        "PanicEnvironment.[0]Environment.[4]PlayersPlace.[0]Construction",
        "PanicEnvironment.[0]Environment.[5]TopLaser",
        "PanicEnvironment.[0]Environment.[17]Window",
    ]
    .iter()
    .map(|s| EnvObject {
        id: s.to_string(),
        node: NodeRef::scene(0),
    })
    .collect();
    let re = r"^PanicEnvironment\.\[0\]Environment\.(?!\[\d*\]NarrowGameHUD|\[\d*\]PlayersPlace|\[\d*\]Window).*$";
    assert!(regex::Regex::new(re).is_err());
    assert_eq!(lookup(&objs, objs.len(), re, "Regex"), Some(vec![4]));
    assert_eq!(
        lookup(&objs, objs.len(), r"\[(\d)\]Players.*\.\[\1\]", "Regex"),
        Some(vec![])
    );
    assert_eq!(
        lookup(&objs, objs.len(), r"(?<=\]Players)Place$", "Regex"),
        Some(vec![2])
    );
    let mut cache = Lookups::default();
    assert_eq!(cache.get(&objs, 3, re, "Regex"), Some(&[][..]));
    assert_eq!(cache.get(&objs, 6, re, "Regex"), Some(&[4][..]));
    assert_eq!(lookup(&objs, objs.len(), r"(?<!", "Regex"), None);
}

/// Bimbo Limbo (35742): a FrontLights copy's tubes are moved, then duplicated inside the copy
#[test]
fn duplicates_inside_a_copy() {
    let node = |name: &str, parent: Option<u32>, children: Vec<u32>| bsr_pack::Node {
        name: name.into(),
        parent,
        children,
        translation: [0.0; 3],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
        mesh: None,
        extras: Value::Null,
    };
    let nodes = vec![
        node("Environment", None, vec![1]),
        node("FrontLights", Some(0), vec![2, 3]),
        node("NeonTube", Some(1), vec![]),
        node("NeonTube (1)", Some(1), vec![]),
    ];
    let lighting = Value::Null;
    let tables = super::super::env::EnvTables {
        nodes: &nodes,
        extras: None,
        meshes: &[],
        materials: &[],
        lighting: &lighting,
        light_id_table: None,
    };
    let entries = serde_json::json!([
        {"_id": "FrontLights", "_lookupMethod": "EndsWith", "_duplicate": 1},
        {"_id": "[1]FrontLights(Clone).[0]NeonTube", "_lookupMethod": "EndsWith", "_lightID": 100, "_localPosition": [-2, 2, 0]},
        {"_id": "[1]FrontLights(Clone).[0]NeonTube", "_lookupMethod": "EndsWith", "_lightID": 102, "_duplicate": 1, "_localPosition": [-2, -2, 0]},
        {"_id": "[1]FrontLights(Clone).[1]NeonTube (1)", "_lookupMethod": "EndsWith", "_lightID": 103, "_duplicate": 1, "_localPosition": [2, -2, 0]}
    ]);
    let mut env =
        super::super::env::Env::with_quality(&tables, &super::super::GraphicsQuality::default());
    let mut b = PlanBuilder::new(
        &mut env,
        Some(entries),
        None,
        None,
        true,
        "DefaultEnvironment",
        None,
        0,
    );
    while !b.step(&mut env, &mut || true) {}
    let p = b.finish();
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    let copies: Vec<(u32, Option<u32>, u32)> = env
        .instances
        .iter()
        .map(|i| (i.template, i.parent, i.parent_instance))
        .collect();
    assert_eq!(copies, [(1, Some(0), 0), (2, Some(1), 1), (3, Some(1), 1)]);
    for (suffix, r) in [
        (
            "[1]FrontLights(Clone).[2]NeonTube(Clone)",
            NodeRef {
                instance: 2,
                node: 2,
            },
        ),
        (
            "[1]FrontLights(Clone).[3]NeonTube (1)(Clone)",
            NodeRef {
                instance: 3,
                node: 3,
            },
        ),
    ] {
        assert!(
            p.objects
                .iter()
                .any(|o| o.id.ends_with(suffix) && o.node == r),
            "{suffix}: {:?}",
            p.objects.iter().map(|o| &o.id).collect::<Vec<_>>()
        );
    }
    let ids: Vec<(NodeRef, Option<i32>)> = p
        .light_custom
        .iter()
        .map(|c| (c.target, c.light_id))
        .collect();
    assert_eq!(
        ids,
        [
            (
                NodeRef {
                    instance: 1,
                    node: 2
                },
                Some(100)
            ),
            (
                NodeRef {
                    instance: 2,
                    node: 2
                },
                Some(102)
            ),
            (
                NodeRef {
                    instance: 3,
                    node: 3
                },
                Some(103)
            ),
        ]
    );
    let moved = p.rest[&NodeRef {
        instance: 1,
        node: 2,
    }]
        .translation;
    let copy = p.rest[&NodeRef {
        instance: 2,
        node: 2,
    }]
        .translation;
    assert!(moved.x < 0.0 && moved.y > 0.0);
    assert!(
        (copy - Vec3::new(moved.x, -moved.y, 0.0)).length() < 1e-6,
        "{copy}"
    );
}
