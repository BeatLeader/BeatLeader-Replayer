use super::super::NodeRef;
use super::{index_of, Edit};
use glam::Vec3;
use std::collections::HashMap;

/// DefaultSceneModifications' per-environment cases.
pub(super) fn defaults(edit: &mut Edit, scene: &str, movement: &mut HashMap<NodeRef, Vec3>) {
    let v = Vec3::new;
    match scene {
        "NiceEnvironment" | "BigMirrorEnvironment" => {
            for r in edit.find(true, |n, _| n.contains("DoubleColorLaser")) {
                let name = edit.name_of(r).to_owned();
                let name = if name == "DoubleColorLaser" {
                    "DoubleColorLaser (0)".to_owned()
                } else {
                    name
                };
                let Some(i) = index_of(&name, "DoubleColorLaser") else {
                    continue;
                };
                let sign = if i % 2 == 0 { -1.0 } else { 1.0 };
                let p = edit.position(r);
                edit.set_position(r, v(p.x + 18.0 * sign, p.y, p.z - 28.5));
            }
            for pair in edit.find(true, |n, _| n.contains("RotatingLasersPair")) {
                for c in edit.children(pair) {
                    edit.spread_x(c, 20.0);
                }
            }
        }
        "BTSEnvironment" => {
            if let Some(r) = edit.last("MagicDoorSprite") {
                edit.set_active(r, false);
            }
            for pair in edit.find(true, |n, _| n.contains("PillarPair")) {
                let pair_name = edit.name_of(pair).to_owned();
                let indexed = if pair_name == "PillarPair" || pair_name == "SmallPillarPair" {
                    format!("{pair_name} (0)")
                } else {
                    pair_name.clone()
                };
                // Regex "PillarPair \(([0-9])\)$" (unanchored start)
                let Some(i) = indexed
                    .rfind("PillarPair")
                    .and_then(|k| index_of(&indexed[k..], "PillarPair"))
                else {
                    continue;
                };
                let kids = edit.find(true, |n, p| {
                    n.contains("Pillar") && p == Some(pair_name.as_str())
                });
                for c in kids {
                    let p = edit.position(c);
                    let sign = if edit.name_of(c) == "PillarL" {
                        -1.0
                    } else {
                        1.0
                    };
                    let x = (16.0 + i as f32 * 2.3) * sign;
                    edit.set_position(c, v(x, p.y, p.z));
                    if indexed.contains("SmallPillarPair") {
                        // PillarsMovementEffect._startLocalPositions: (newX, 0, 0)
                        movement.insert(c, v(x, 0.0, 0.0));
                    }
                }
                let p = edit.position(pair);
                edit.set_position(pair, v(p.x, p.y - 2.0, p.z));
            }
        }
        "OriginsEnvironment" => {
            for r in edit.find(true, |n, _| n == "Spectrogram") {
                edit.spread_x(r, 12.0);
            }
        }
        "KDAEnvironment" => {
            if let Some(&r) = edit
                .find(true, |n, p| {
                    n == "Construction" && p != Some("PlayersPlace")
                })
                .last()
            {
                edit.set_scale(r, v(1.0, 2.0, 1.0));
            }
            for r in edit.find(true, |n, _| n.contains("Tentacle")) {
                let p = edit.position(r);
                let rot = edit.euler(r);
                let sign = if p.x < 0.0 { -1.0 } else { 1.0 };
                edit.set_position(r, v(15.0 * sign, p.y, p.z));
                edit.set_euler(r, v(rot.x, -135.0 * sign, rot.z));
            }
            for r in edit.find(true, |n, _| {
                n.contains("Laser") && !n.contains("RotatingLasersPair")
            }) {
                edit.spread_x(r, 10.0);
            }
            for r in edit.find(true, |n, _| n.contains("GlowTopLine")) {
                let p = edit.position(r);
                edit.set_position(r, v(p.x, 20.0, p.z));
            }
            for pair in edit.find(true, |n, _| n.contains("RotatingLasersPair")) {
                for c in edit.children(pair) {
                    edit.spread_x(c, 18.0);
                }
            }
        }
        "RocketEnvironment" => {
            for r in edit.find(true, |n, _| n.contains("RocketCar")) {
                edit.spread_x(r, 16.0);
            }
            if let Some(r) = edit.last("RocketArena") {
                edit.set_scale(r, v(2.38, 2.0, 1.0));
            }
            if let Some(r) = edit.last("RocketArenaLight") {
                edit.set_position(r, v(0.0, 5.8, 42.4));
                edit.set_scale(r, v(2.38, 1.0, 1.0));
                edit.set_euler(r, v(90.0, 180.0, 0.0));
            }
            if let Some(r) = edit.last("RocketGateLight") {
                edit.set_position(r, v(0.0, -3.0, 64.0));
                edit.set_scale(r, v(2.6, 1.0, 4.5));
            }
        }
        "DragonsEnvironment" => {
            for r in edit.find(true, |n, _| n == "Spectrogram") {
                edit.spread_x(r, 16.0);
            }
            for pair in edit.find(true, |n, _| n.contains("RotatingLasersPair")) {
                for c in edit.children(pair) {
                    edit.spread_x(c, 20.0);
                }
            }
            for r in edit.find(true, |n, _| n.contains("TopConstruction")) {
                let p = edit.position(r);
                edit.set_position(r, v(p.x, 27.0, p.z));
            }
            if let Some(r) = edit.last("HallConstruction") {
                let p = edit.position(r);
                edit.set_position(r, v(p.x, 22.0, p.z));
            }
            for r in edit.find(true, |n, _| n.contains("PanelsTrackLaneRing")) {
                edit.set_active(r, false);
            }
        }
        "Dragons2Environment" => {
            for name in ["Left", "Right"] {
                if let Some(&r) = edit
                    .find(false, |n, p| n == name && p == Some("CoreLighting"))
                    .last()
                {
                    edit.set_active(r, false);
                }
            }
            for r in edit.find(true, |n, _| n == "Spectrogram") {
                let p = edit.position(r);
                let (x, yaw) = if p.x < 0.0 {
                    (-18.0, 170.0)
                } else {
                    (18.0, 10.0)
                };
                edit.set_position(r, v(x, p.y, p.z));
                edit.set_euler(r, v(0.0, yaw, 0.0));
            }
            if let Some(r) = edit.last("HallConstruction") {
                let p = edit.position(r);
                edit.set_position(r, v(p.x, 17.2, p.z));
                edit.set_scale(r, v(1.0, 0.7, 1.0));
            }
            for r in edit.find(true, |n, _| n.contains("PanelsTrackLaneRing")) {
                edit.set_active(r, false);
            }
        }
        "LinkinParkEnvironment" => {
            if let Some(&r) = edit
                .find(true, |n, p| n == "Logo" && p == Some("Environment"))
                .last()
            {
                edit.set_active(r, false);
            }
            let scale = v(4.0, 3.0, 3.0);
            let inv = v(1.0 / scale.x, 1.0 / scale.y, 1.0 / scale.z);
            if let Some(r) = edit.last("Environment") {
                edit.set_scale(r, scale);
            }
            for (name, pos) in [
                ("TrackConstruction", Some(v(0.9, 0.0, 106.5))),
                ("TrackMirror", Some(v(0.3, 0.0, 6.55))),
                ("TrackShadow", Some(v(0.0, -0.3, 126.1))),
                ("PlayersPlace", None),
                ("PlayersPlaceShadow", None),
            ] {
                if let Some(r) = edit.last(name) {
                    if let Some(p) = pos {
                        edit.set_position(r, p);
                    }
                    edit.set_scale(r, inv);
                }
            }
        }
        "KaleidoscopeEnvironment" => {
            if let Some(&r) = edit
                .find(true, |n, p| {
                    n == "Construction" && p != Some("PlayersPlace")
                })
                .last()
            {
                edit.set_active(r, false);
            }
            if let Some(r) = edit.last("TrackMirror") {
                edit.set_active(r, false);
            }
            for (name, dy) in [("Cone", 2.5), ("Cone (1)", -2.5)] {
                for r in edit.find(true, |n, p| n == name && p == Some("ConeRing(Clone)")) {
                    let l = edit.local(r).translation;
                    edit.set_local_position(r, v(l.x, l.y + dy, l.z));
                }
            }
        }
        "InterscopeEnvironment" => {
            for name in ["Plane (1)", "Plane (4)"] {
                if let Some(r) = edit.last(name) {
                    edit.set_active(r, false);
                }
            }
            for r in edit.find(true, |n, _| n.contains("NeonTop")) {
                edit.set_active(r, false);
            }
        }
        "CrabRaveEnvironment" | "MonstercatEnvironment" => {
            for r in edit.find(true, |n, _| n == "SmallTrackLaneRing(Clone)") {
                edit.set_scale(r, v(3.0, 3.0, 1.0));
            }
            for (name, p) in [
                ("GlowLineL", v(-10.0, -1.5, 9.5)),
                ("GlowLineR", v(10.0, -1.5, 9.5)),
                ("GlowLineL (1)", v(-12.0, 1.5, -20.0)),
                ("GlowLineR (1)", v(12.0, 1.5, -20.0)),
            ] {
                if let Some(r) = edit.last(name) {
                    edit.set_position(r, p);
                }
            }
            for r in edit.find(true, |n, _| n.contains("MonstercatLogo")) {
                edit.set_active(r, false);
            }
            for r in edit.find(true, |n, _| n.contains("GlowTopLine")) {
                edit.set_scale(r, v(2.0, 2.0, 2.0));
            }
            for (name, p) in [
                ("GlowTopLine (5)", v(0.0, 12.0, 0.0)),
                ("GlowTopLine (6)", v(-3.0, 12.0, 0.0)),
                ("GlowTopLine (7)", v(3.0, 12.0, 0.0)),
                ("GlowTopLine (8)", v(-6.0, 12.0, 0.0)),
                ("GlowTopLine (9)", v(6.0, 12.0, 0.0)),
                ("GlowTopLine (10)", v(-9.0, 12.0, 1.0)),
                ("GlowTopLine (11)", v(9.0, 12.0, 1.0)),
            ] {
                if let Some(r) = edit.last(name) {
                    edit.set_position(r, p);
                }
            }
            for r in edit.find(true, |n, _| n.contains("RotatingLasersPair")) {
                edit.set_euler(r, v(-15.0, 0.0, 180.0));
            }
            if let Some(r) = edit.last("FarBuildings") {
                edit.set_scale(r, v(1.1, 1.0, 1.0));
                edit.set_position(r, v(0.0, -5.0, -30.0));
            }
            if let Some(&r) = edit
                .find(true, |n, p| {
                    n == "Construction" && p != Some("PlayersPlace")
                })
                .last()
            {
                edit.set_position(r, v(0.0, -1.0, 2.0));
                edit.set_scale(r, v(1.5, 1.0, 1.0));
            }
            if let Some(r) = edit.last("VConstruction") {
                edit.set_position(r, v(0.0, 2.0, -1.0));
                edit.set_scale(r, v(1.0, 1.0, 0.7));
            }
            if let Some(r) = edit.last("TrackMirror") {
                edit.set_position(r, v(0.0, -1.0, 9.75));
                edit.set_scale(r, v(1.8, 1.0, 1.0));
            }
            for (name, z, side) in [
                ("Laser (4)", 9.9, 1.0),
                ("Laser (5)", 9.9, -1.0),
                ("Laser (7)", 9.7, 1.0),
                ("Laser (8)", 9.7, -1.0),
                ("Laser (9)", 9.5, 1.0),
                ("Laser (10)", 9.5, -1.0),
                ("Laser (11)", 9.3, 1.0),
                ("Laser (12)", 9.3, -1.0),
            ] {
                if let Some(r) = edit.last(name) {
                    edit.set_position(r, v(12.4 * side, 10.0, z));
                    edit.set_euler(r, v(0.0, 0.0, -30.0 * side));
                }
            }
        }
        "SkrillexEnvironment" => {
            for (name, y) in [("SkrillexLogo", 15.5), ("SkrillexLogo (1)", -15.5)] {
                if let Some(r) = edit.last(name) {
                    edit.set_position(r, v(-0.23, y, 60.0));
                }
            }
        }
        "PyroEnvironment" => {
            if let Some(r) = edit.last("PyroLogo") {
                edit.set_active(r, false);
            }
            for (name, x) in [("LightGroupLeft", -11.1), ("LightGroupRight", 11.1)] {
                if let Some(r) = edit.last(name) {
                    edit.set_position(r, v(x, 0.99, 59.0));
                    edit.set_scale(r, Vec3::splat(0.7));
                }
            }
            if let Some(r) = edit.last("Video") {
                edit.set_active(r, false);
            }
            for r in edit.find(true, |n, _| n.contains("ScreenSetup")) {
                edit.set_active(r, false);
            }
            for (name, p) in [
                ("LightBoxesScaffoldingLeft", v(-37.65, -2.92, 50.54)),
                ("LightBoxesScaffoldingRight", v(37.65, -2.92, 50.54)),
                ("LightGroupCloserLeft", v(-35.13, -0.02, 66.74)),
                ("LightGroupCloserRight", v(35.13, -0.02, 66.74)),
                ("Stairs", v(0.0, -1.0, 51.31)),
                ("CrowdFlipbookGroup", v(-4.83, -0.40, -1.80)),
            ] {
                if let Some(r) = edit.last(name) {
                    edit.set_position(r, p);
                }
            }
            edit.applied
                .skipped
                .push("Pyro: ScafoldTriangularLeft / Right copies (cloning not ported)".into());
        }
        "LizzoEnvironment" => {
            for (name, p) in [
                ("Rainbow", v(0.0, 2.1, 65.51)),
                ("BehindRainbowSpotlights", v(0.0, 2.1, 62.24)),
            ] {
                if let Some(r) = edit.last(name) {
                    edit.set_position(r, p);
                    edit.set_scale(r, Vec3::splat(2.0));
                }
            }
        }
        "WeaveEnvironment" => {
            for (name, x) in [("LightGroup14", -3.85), ("LightGroup15", 3.85)] {
                if let Some(r) = edit.last(name) {
                    edit.set_position(r, v(x, 1.50, 20.90));
                }
            }
        }
        "EDMEnvironment" => {
            if let Some(r) = edit.last("Spectrograms") {
                edit.set_position(r, v(0.0, -2.0, 1.2));
            }
        }
        "GlassDesertEnvironment" => edit.applied.skipped.push(
            "GlassDesert: the screen's soft parent to the HUD (360 follow) not ported".into(),
        ),
        _ => {}
    }
}

/// TranslateNameForBackwardsCompatibility.
pub(super) fn translate(scene: &str, name: &str, parent: Option<&str>) -> (String, Option<String>) {
    let name = match (scene, name) {
        ("BigMirrorEnvironment", "GlowLineL") => "NeonTubeDirectionalL",
        ("BigMirrorEnvironment", "GlowLineL2") => "NeonTubeDirectionalFL",
        ("BigMirrorEnvironment", "GlowLineR") => "NeonTubeDirectionalR",
        ("BigMirrorEnvironment", "GlowLineR2") => "NeonTubeDirectionalFR",
        ("NiceEnvironment", "TrackLaneRing(Clone)") => "SmallTrackLaneRing(Clone)",
        _ => name,
    };
    let parent = match (scene, parent) {
        ("BigMirrorEnvironment", Some("Buildings")) => Some("Environment"),
        _ => parent,
    };
    (name.to_owned(), parent.map(str::to_owned))
}
