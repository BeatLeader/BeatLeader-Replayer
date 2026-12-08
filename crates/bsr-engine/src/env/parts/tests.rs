use super::*;

#[test]
fn names() {
    assert_eq!(stem("NearBuildingLeft (2)"), "NearBuilding");
    assert_eq!(stem("RearPillarAL"), "RearPillar");
    assert_eq!(stem("LeftRail"), "Rail");
    assert_eq!(stem("TrackBL"), "Track");
    assert_eq!(stem("LightGroup12"), "LightGroup");
    assert_eq!(stem("Tunnel (10)"), "Tunnel");
    assert_eq!(stem("Static Batch Component Container"), "Construction");
    assert_eq!(stem("Cube2dFrontTPVariant"), "Cube2dFront");
    assert_eq!(stem("SideLasersGroupRight"), "SideLasersGroup");
    assert_eq!(stem("Laser (Clone)"), "Laser");
    assert_eq!(stem("GlowLineL (13)"), "GlowLine");
    assert_eq!(stem("DragonsSidePSL"), "DragonsSide");
    assert_eq!(stem("StarSkyPS"), "StarSky");
    assert_eq!(pretty("NearBuilding"), "Near building");
    assert_eq!(pretty("BGConstructions"), "Background constructions");
    assert_eq!(pretty("PillarsBG"), "Pillars background");
    assert_eq!(pretty("SmallTrackLaneRings"), "Small rings");
    assert_eq!(pretty("Cube2dFront"), "Cube 2D front");
    assert_eq!(pretty("SpheresWrapper"), "Spheres");
    assert_eq!(pretty("ChevronGlobal"), "Chevron");
    assert_eq!(pretty("RunwayLasersWrapper"), "Runway lasers");
    assert_eq!(norm("Spectrograms"), "spectrogram");
    assert_eq!(norm("Near building"), "near-building");
}

fn node(
    name: &str,
    parent: Option<u32>,
    children: Vec<u32>,
    mesh: Option<u32>,
    extras: Value,
) -> bsr_pack::Node {
    bsr_pack::Node {
        name: name.into(),
        parent,
        children,
        translation: [0.0; 3],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
        mesh,
        extras,
    }
}

#[test]
fn every_renderable_one_part() {
    // Environment / (PlayersPlace / Feet light), (NearBuildingLeft: a mesh with a left-laser
    // tube), BackLaser tube, DustPS, BigSmokePS, TrackMirror
    let nodes = vec![
        node(
            "Environment",
            None,
            vec![1, 3, 5, 6, 7, 8],
            None,
            Value::Null,
        ),
        node("PlayersPlace", Some(0), vec![2], Some(0), Value::Null),
        node(
            "Feet",
            Some(1),
            vec![],
            Some(0),
            serde_json::json!({"reg": 1}),
        ),
        node("NearBuildingLeft", Some(0), vec![4], Some(0), Value::Null),
        node(
            "NeonTube",
            Some(3),
            vec![],
            None,
            serde_json::json!({"reg": 2, "tube": {}}),
        ),
        node(
            "DoubleColorLaser (3)",
            Some(0),
            vec![],
            None,
            serde_json::json!({"reg": 3, "tube": {}}),
        ),
        node(
            "DustPS",
            Some(0),
            vec![],
            None,
            serde_json::json!({"psys": {}}),
        ),
        node(
            "BigSmokePS",
            Some(0),
            vec![],
            None,
            serde_json::json!({"psys": {}, "gfxActivator": {"type": "smoke", "activateOnFalse": false}}),
        ),
        node(
            "TrackMirror",
            Some(0),
            vec![],
            Some(0),
            serde_json::json!({"mirror": {}}),
        ),
    ];
    let lighting = serde_json::json!({
        "registration": [{"reg": 1, "ids": [5], "cls": "SpriteLightWithId"}, {"reg": 2, "ids": [3], "cls": "TubeBloomPrePassLightWithId"}, {"reg": 3, "ids": [1, 5], "cls": "TubeBloomPrePassLightWithId"}],
        "switches": [{"eventType": 0, "lightsId": 1}, {"eventType": 2, "lightsId": 3}, {"eventType": 4, "lightsId": 5}],
        "background": {"elements": []},
    });
    let c = classify(&nodes, &lighting);
    let names: Vec<(&str, &str, u32)> = c
        .parts
        .iter()
        .map(|p| (p.key.as_str(), p.name.as_str(), p.count))
        .collect();
    assert_eq!(
        names,
        vec![
            ("light:back-laser", "Back lasers", 1),
            ("light:left-laser", "Left lasers", 1),
            ("obj:platform", "Platform", 2),
            ("obj:near-building", "Near building", 1),
            ("obj:floor", "Floor", 1),
            ("dust", "Dust", 1),
            ("smoke", "Smoke", 1),
            ("sky", "Sky", 0),
        ]
    );
    assert_eq!(c.parts[c.node_part[4] as usize].key, "light:left-laser");
    assert_eq!(c.parts[c.node_part[3] as usize].key, "obj:near-building");
    assert_eq!(c.parts[c.node_part[2] as usize].key, "obj:platform");
    assert_eq!(c.node_part[0], NO_PART);
    assert_eq!(renderables_without_part(&nodes, &c), 0);
}

#[test]
fn every_pack() {
    use std::io::Read;
    let web = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web");
    let Ok(dir) = std::fs::read_dir(web.join("envs")) else {
        return;
    };
    let mut packs: Vec<std::path::PathBuf> = dir
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.to_string_lossy().ends_with(".bsenv.gz"))
        .collect();
    packs.push(web.join("assets/classic.bsenv.gz"));
    let mut checked = 0;
    for p in packs {
        let Ok(gz) = std::fs::read(&p) else { continue };
        let mut bytes = Vec::new();
        flate2::read::GzDecoder::new(&gz[..])
            .read_to_end(&mut bytes)
            .unwrap();
        let pack = bsr_pack::Pack::read(&bytes).unwrap();
        let c = classify(&pack.nodes, &pack.env_data["lighting"]);
        assert_eq!(renderables_without_part(&pack.nodes, &c), 0, "{p:?}");
        let mut keys: Vec<&str> = c.parts.iter().map(|x| x.key.as_str()).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), c.parts.len(), "{p:?}: duplicate keys");
        for x in &c.parts {
            assert!(
                x.count > 0
                    || ["lighting", "sky", "beat-lines", "floor-tiles"].contains(&x.key.as_str()),
                "{p:?}: {} empty",
                x.key
            );
            assert!(
                !x.name.contains('(') && !x.name.ends_with(char::is_numeric),
                "{p:?}: name {}",
                x.name
            );
        }
        checked += 1;
    }
    assert!(checked == 0 || checked >= 50, "{checked} packs");
}
