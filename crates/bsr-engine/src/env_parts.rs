//! The environment's parts: every renderable node of an environment pack in exactly one named part, so the viewer can
//! hide any of them and hiding every part leaves no environment geometry.
//! - lights: a light belongs to the group of its ids: a v3 light group or a v2 switch's event type (v2 event types 0-4
//!   named as the game does). Other groups are named after the object their lights sit in; same names merge.
//! - objects: the other renderables by the environment's top-level objects, plus Platform, Floor, rings, Spectrograms
//!   and Logos.
//! - atmosphere: Smoke, Dust, and the frame-wide Scene lighting and Sky.
//!
//! A part hides its own renderables only: a light mounted on a hidden building keeps shining. The classic environment
//! keeps its pack's own tags.

use std::collections::HashMap;

use serde_json::Value;

pub const NO_PART: u16 = u16::MAX;

#[derive(Clone, Debug, PartialEq)]
pub struct EnvPart {
    /// Stable within its environment (the viewer stores hidden keys per environment).
    pub key: String,
    pub name: String,
    /// "lights", "objects" or "atmosphere".
    pub group: &'static str,
    /// Renderable nodes in the part (0 for the frame-wide ones).
    pub count: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Classified {
    pub parts: Vec<EnvPart>,
    pub node_part: Vec<u16>,
}

const EVENT_NAMES: [&str; 5] = ["Back lasers", "Ring lights", "Left lasers", "Right lasers", "Center lights"];
const NO_DRAW_CLASSES: [&str; 4] = ["DirectionalLightWithIds", "LightmapLightsWithIds", "LightmapLightWithIds", "BloomPrePassBackgroundColorsGradientTintColorWithLightId"];
const GENERIC: [&str; 11] = ["lightgroup", "static batch component container", "static", "group", "groups", "container", "wrapper", "root", "lights", "light", "environment"];

fn tagged(v: &Value) -> bool {
    !v.is_null() && *v != Value::Bool(false)
}

fn is_generic(s: &str) -> bool {
    GENERIC.contains(&s.to_lowercase().as_str())
}

fn lower_at(c: &[char], i: usize) -> bool {
    c.get(i).is_some_and(|c| c.is_ascii_lowercase())
}

/// A GameObject name without its copy number, numeric suffix and left / right marks ("NearBuildingLeft (2)" ->
/// "NearBuilding", "RearPillarAL" -> "RearPillar", "LeftRail" -> "Rail").
pub fn stem(name: &str) -> String {
    let mut s = name.trim().to_string();
    loop {
        let before = s.clone();
        for suffix in [" (Clone)", "(Clone)"] {
            if let Some(t) = s.strip_suffix(suffix) {
                s = t.trim_end().to_string();
            }
        }
        // " (12)"
        if s.ends_with(')') {
            if let Some(open) = s.rfind('(') {
                let inner = &s[open + 1..s.len() - 1];
                if !inner.is_empty() && inner.chars().all(|c| c.is_ascii_digit()) {
                    s = s[..open].trim_end().to_string();
                }
            }
        }
        // trailing digits (and the separators before them)
        let t = s.trim_end_matches(|c: char| c.is_ascii_digit());
        if t.len() != s.len() && !t.is_empty() {
            s = t.trim_end_matches([' ', '_']).to_string();
        }
        let c: Vec<char> = s.chars().collect();
        let n = c.len();
        // ...Left / ...Right / ...L / ...R after a lowercase letter or digit
        let mut cut = None;
        for w in ["Left", "Right", "L", "R"] {
            let wl = w.len();
            if n > wl && s.ends_with(w) && (lower_at(&c, n - wl - 1) || c[n - wl - 1].is_ascii_digit()) {
                cut = Some(n - wl);
                break;
            }
        }
        // ...AL / ...BR (a variant letter and a side) after a lowercase letter
        if cut.is_none() && n >= 3 && (c[n - 1] == 'L' || c[n - 1] == 'R') && c[n - 2].is_ascii_uppercase() && lower_at(&c, n - 3) {
            cut = Some(n - 2);
        }
        // ..._L / ... Left after a separator
        if cut.is_none() {
            for w in ["Left", "Right", "L", "R"] {
                let wl = w.len();
                if n > wl + 1 && s.ends_with(w) && (c[n - wl - 1] == ' ' || c[n - wl - 1] == '_') {
                    let mut k = n - wl;
                    while k > 0 && (c[k - 1] == ' ' || c[k - 1] == '_') {
                        k -= 1;
                    }
                    if k > 0 && c[k - 1].is_ascii_alphanumeric() {
                        cut = Some(k);
                    }
                    break;
                }
            }
        }
        // a variant letter A-D after a lowercase letter ("RearPillarA")
        if cut.is_none() && n >= 2 && ('A'..='D').contains(&c[n - 1]) {
            let mut k = n - 1;
            while k > 0 && (c[k - 1] == ' ' || c[k - 1] == '_') {
                k -= 1;
            }
            if k > 0 && lower_at(&c, k - 1) {
                cut = Some(k);
            }
        }
        if let Some(k) = cut {
            s = c[..k].iter().collect();
        }
        // a particle system's "PS" (and its side): "DragonsSidePSL" -> "DragonsSide", "StarSkyPS" -> "StarSky"
        for ps in ["PSL", "PSR", "PS"] {
            if let Some(t) = s.strip_suffix(ps) {
                if t.chars().last().is_some_and(|c| c.is_ascii_lowercase()) {
                    s = t.to_string();
                    break;
                }
            }
        }
        for v in ["TPVariant", "ReflProbeVariant", "Variant"] {
            if let Some(t) = s.strip_suffix(v) {
                if !t.is_empty() {
                    s = t.to_string();
                }
                break;
            }
        }
        for w in ["Left", "Right"] {
            if let Some(t) = s.strip_prefix(w) {
                if t.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                    s = t.to_string();
                }
            }
        }
        s = s.trim_end_matches([' ', '_']).to_string();
        if s == before {
            break;
        }
    }
    if s == "Static Batch Component Container" || s == "Static" {
        return "Construction".into();
    }
    if s.is_empty() {
        name.trim().to_string()
    } else {
        s
    }
}

/// A stem as a plain English name ("BGConstructions" -> "Background constructions", "Cube2dFront" -> "Cube 2D front").
pub fn pretty(s: &str) -> String {
    let s = s.replace("TrackLaneRings", "Rings").replace("TrackLaneRing", "Ring").replace('_', " ");
    let c: Vec<char> = s.chars().collect();
    let mut spaced = String::new();
    for i in 0..c.len() {
        if i > 0 && c[i].is_ascii_uppercase() {
            let prev = c[i - 1];
            let next_lower = c.get(i + 1).is_some_and(|x| x.is_ascii_lowercase());
            if prev.is_ascii_lowercase() || prev.is_ascii_digit() || (prev.is_ascii_uppercase() && next_lower) {
                spaced.push(' ');
            }
        }
        spaced.push(c[i]);
    }
    let words: Vec<String> = spaced
        .split_whitespace()
        .enumerate()
        .map(|(i, w)| {
            if w == "BG" {
                "background".to_string()
            } else if i == 0 || (w.len() > 1 && w.chars().all(|c| !c.is_ascii_lowercase())) {
                w.to_string()
            } else {
                w.to_lowercase()
            }
        })
        .collect();
    let mut words: Vec<String> = words
        .into_iter()
        .flat_map(|w| match w.strip_suffix("2d") {
            Some(p) if !p.is_empty() => vec![p.to_string(), "2D".to_string()],
            _ => vec![w],
        })
        .collect();
    // container words say nothing to a viewer
    while words.len() > 1 && words.last().is_some_and(|w| w == "wrapper" || w == "global") {
        words.pop();
    }
    let t = words.join(" ");
    let mut out = String::new();
    for (i, ch) in t.chars().enumerate() {
        if i == 0 {
            out.extend(ch.to_uppercase());
        } else {
            out.push(ch);
        }
    }
    out
}

/// The part key of a name: its slug, a plural's s dropped (Floor / Floors are one part).
pub fn norm(name: &str) -> String {
    let mut k = String::new();
    for ch in name.to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            k.push(ch);
        } else if !k.is_empty() && !k.ends_with('-') {
            k.push('-');
        }
    }
    let k = k.trim_end_matches('-').to_string();
    if k.len() > 3 && k.ends_with('s') {
        k[..k.len() - 1].to_string()
    } else {
        k
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Raw {
    None,
    /// (v3 group, its id)
    Light(bool, i64),
    /// (name, special: a part children inherit whatever object they are in)
    Obj(String, bool),
    Atmos(&'static str, &'static str),
}

fn renderable(n: &bsr_pack::Node) -> bool {
    let ex = &n.extras;
    n.mesh.is_some() || tagged(&ex["tube"]) || tagged(&ex["psys"]) || tagged(&ex["fakeGlow"])
}

fn preorder(nodes: &[bsr_pack::Node]) -> Vec<usize> {
    let mut order = Vec::with_capacity(nodes.len());
    let mut stack: Vec<usize> = (0..nodes.len()).filter(|&i| nodes[i].parent.is_none()).rev().collect();
    while let Some(i) = stack.pop() {
        order.push(i);
        stack.extend(nodes[i].children.iter().rev().map(|&c| c as usize));
    }
    order
}

/// Per node: not drawn by the scene (the game's HUD, a prefab source other than a ring template, or under one).
fn unscened(nodes: &[bsr_pack::Node], order: &[usize]) -> Vec<bool> {
    let mut fixed = vec![false; nodes.len()];
    for &i in order {
        let ex = &nodes[i].extras;
        fixed[i] = nodes[i].parent.is_some_and(|p| fixed[p as usize]) || ex["gameHud"].as_bool() == Some(true) || (ex["prefabRoot"].as_bool() == Some(true) && !tagged(&ex["ringTemplate"]));
    }
    fixed
}

/// The parts of a pack's nodes (extras still on them) and its lighting.json.
pub fn classify(nodes: &[bsr_pack::Node], lighting: &Value) -> Classified {
    let regs: HashMap<i64, &Value> = lighting["registration"].as_array().into_iter().flatten().filter_map(|r| Some((r["reg"].as_i64()?, r))).collect();
    let mut switches: HashMap<i64, Vec<i64>> = HashMap::new();
    for s in lighting["switches"].as_array().into_iter().flatten() {
        if let (Some(id), Some(et)) = (s["lightsId"].as_i64(), s["eventType"].as_i64()) {
            switches.entry(id).or_default().push(et);
        }
    }
    let groups: Vec<(i64, i64, i64)> = lighting["groups"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|g| Some((g["groupId"].as_i64()?, g["startLightId"].as_i64()?, g["count"].as_i64()? * g["sameIdElements"].as_i64().unwrap_or(1).max(1))))
        .collect();
    let v3 = !groups.is_empty();
    let classic = nodes.iter().any(|n| n.extras["part"].is_string());
    let mut ring_names: HashMap<i64, String> = HashMap::new();
    for n in nodes {
        if let Some(id) = n.extras["ringManager"].as_i64() {
            ring_names.entry(id).or_insert_with(|| pretty(&stem(&n.name)));
        }
    }
    let light_key = |ex: &Value| -> Option<(bool, i64)> {
        let r = ex["reg"].as_i64().and_then(|r| regs.get(&r));
        if let Some(r) = r {
            if NO_DRAW_CLASSES.contains(&r["cls"].as_str().unwrap_or("")) {
                return None;
            }
        }
        let ids: Vec<i64> = match r {
            Some(r) => r["ids"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect(),
            None => match ex["lightId"].as_i64() {
                Some(id) if !NO_DRAW_CLASSES.contains(&ex["class"].as_str().unwrap_or("")) => vec![id],
                _ => return None,
            },
        };
        for &lid in &ids {
            if let Some(&(gid, _, _)) = groups.iter().find(|&&(_, start, count)| start <= lid && lid < start + count) {
                return Some((true, gid));
            }
        }
        ids.iter().flat_map(|lid| switches.get(lid).into_iter().flatten().copied()).min().map(|et| (false, et))
    };

    let order = preorder(nodes);
    let fixed = unscened(nodes, &order);
    let mut raw = vec![Raw::None; nodes.len()];
    let mut top: Vec<Option<String>> = vec![None; nodes.len()];
    for &i in &order {
        let n = &nodes[i];
        let ex = &n.extras;
        let par = n.parent.map(|p| p as usize);
        top[i] = match par {
            None => (n.name != "Environment").then(|| stem(&n.name)),
            Some(p) => match &top[p] {
                Some(t) if !is_generic(t) => Some(t.clone()),
                parent_top => {
                    let st = stem(&n.name);
                    if !is_generic(&st) {
                        Some(st)
                    } else {
                        Some(parent_top.clone().unwrap_or(st))
                    }
                }
            },
        };
        let pp = par.map_or(Raw::None, |p| raw[p].clone());
        let gfx_smoke = ex["gfxActivator"]["type"].as_str() == Some("smoke") && ex["gfxActivator"]["activateOnFalse"].as_bool() != Some(true);
        raw[i] = if let Some(tag) = ex["part"].as_str() {
            let name = match tag {
                "lasers" => "Lasers".to_string(),
                "twister" => "Twister".to_string(),
                "audioColumns" => "Audio columns".to_string(),
                "platform" => "Platform".to_string(),
                "floor" => "Floor".to_string(),
                other => pretty(other),
            };
            Raw::Obj(name, true)
        } else if classic && pp != Raw::None {
            pp.clone()
        } else if matches!(&pp, Raw::Obj(name, true) if name == "Platform") {
            pp.clone()
        } else if n.name.starts_with("PlayersPlace") {
            Raw::Obj("Platform".into(), true)
        } else if tagged(&ex["psys"]) && n.name.starts_with("Dust") {
            // before the lights: some Dust systems are registered as lights too
            Raw::Atmos("dust", "Dust")
        } else if let Some((g, id)) = (!classic && (renderable(n) || !ex["reg"].is_null())).then(|| light_key(ex)).flatten() {
            Raw::Light(g, id)
        } else if tagged(&ex["ringManager"]) || tagged(&ex["ringTemplate"]) {
            let id = ex["ringManager"].as_i64().or_else(|| ex["ringTemplate"].as_i64()).or_else(|| ex["ringTemplate"][0].as_i64());
            Raw::Obj(id.and_then(|id| ring_names.get(&id).cloned()).unwrap_or_else(|| "Rings".into()), true)
        } else if ["specTex", "spec", "specRow", "specFlat", "specGlobal"].iter().any(|k| tagged(&ex[*k])) {
            Raw::Obj("Spectrograms".into(), true)
        } else if tagged(&ex["mirror"]) || ex["disableWhenMirror"].as_bool() == Some(true) || tagged(&ex["mirrorPlane"]) {
            Raw::Obj("Floor".into(), true)
        } else if (tagged(&ex["psys"]) && n.name.contains("Smoke")) || gfx_smoke {
            Raw::Atmos("smoke", "Smoke")
        } else if ex["branding"].as_str() == Some("object") {
            Raw::Obj("Logos".into(), true)
        } else {
            let own = top[i].as_deref().map(pretty);
            match (&pp, own) {
                (Raw::None, Some(name)) => Raw::Obj(name, false),
                (Raw::Obj(pname, false), Some(name)) if *pname != name => Raw::Obj(name, false),
                _ => pp.clone(),
            }
        };
    }

    // the light groups' names
    let mut members: Vec<((bool, i64), Vec<usize>)> = Vec::new();
    for &i in &order {
        if let Raw::Light(g, id) = raw[i] {
            match members.iter_mut().find(|m| m.0 == (g, id)) {
                Some(m) => m.1.push(i),
                None => members.push(((g, id), vec![i])),
            }
        }
    }
    let mut light_name: HashMap<(bool, i64), String> = HashMap::new();
    for (k, mem) in &members {
        let name = if !k.0 && !v3 && (0..5).contains(&k.1) {
            EVENT_NAMES[k.1 as usize].to_string()
        } else {
            // the object most of its lights sit in (the first one on a tie)
            let mut counts: Vec<(&str, usize)> = Vec::new();
            for &i in mem {
                if let Some(t) = top[i].as_deref() {
                    match counts.iter_mut().find(|c| c.0 == t) {
                        Some(c) => c.1 += 1,
                        None => counts.push((t, 1)),
                    }
                }
            }
            let best = counts.iter().fold(None::<(&str, usize)>, |b, &c| if b.is_none_or(|b| c.1 > b.1) { Some(c) } else { b });
            best.map_or_else(|| format!("Lights {}", k.1), |(t, _)| pretty(t))
        };
        light_name.insert(*k, name);
    }

    // the parts in order: lights (v2 event types, then v3 groups, by id), objects and atmosphere as met
    let resolved: Vec<Option<(&'static str, String, String)>> = raw
        .iter()
        .map(|r| match r {
            Raw::None => None,
            Raw::Light(g, id) => {
                let name = light_name[&(*g, *id)].clone();
                Some(("lights", format!("light:{}", norm(&name)), name))
            }
            Raw::Obj(name, _) => Some(("objects", format!("obj:{}", norm(name)), name.clone())),
            Raw::Atmos(key, name) => Some(("atmosphere", key.to_string(), name.to_string())),
        })
        .collect();
    let mut light_order: Vec<(bool, i64)> = members.iter().map(|m| m.0).collect();
    light_order.sort();
    let mut parts: Vec<EnvPart> = Vec::new();
    let mut index: HashMap<String, u16> = HashMap::new();
    let mut add = |parts: &mut Vec<EnvPart>, group: &'static str, key: String, name: String| -> u16 {
        *index.entry(key.clone()).or_insert_with(|| {
            parts.push(EnvPart { key, name, group, count: 0 });
            (parts.len() - 1) as u16
        })
    };
    for k in &light_order {
        let name = light_name[k].clone();
        add(&mut parts, "lights", format!("light:{}", norm(&name)), name);
    }
    let mut node_part = vec![NO_PART; nodes.len()];
    for &i in &order {
        let Some((group, key, name)) = &resolved[i] else { continue };
        if fixed[i] || !renderable(&nodes[i]) {
            continue;
        }
        let p = add(&mut parts, group, key.clone(), name.clone());
        parts[p as usize].count += 1;
    }
    // every node with a part that draws (its children's positions too: a tube's box / sprite nodes)
    for &i in &order {
        if let Some((_, key, _)) = &resolved[i] {
            if let Some(&p) = index.get(key) {
                node_part[i] = p;
            }
        }
    }
    // the light groups without a renderable (registered ids only) are no parts
    let keep: Vec<bool> = parts.iter().map(|p| p.count > 0).collect();
    let mut remap = vec![NO_PART; parts.len()];
    let mut kept = Vec::new();
    for (i, p) in parts.into_iter().enumerate() {
        if keep[i] {
            remap[i] = kept.len() as u16;
            kept.push(p);
        }
    }
    for p in node_part.iter_mut() {
        if *p != NO_PART {
            *p = remap[*p as usize];
        }
    }
    // lights, objects, atmosphere
    let rank = |g: &str| match g {
        "lights" => 0,
        "objects" => 1,
        _ => 2,
    };
    let mut perm: Vec<usize> = (0..kept.len()).collect();
    perm.sort_by_key(|&i| (rank(kept[i].group), i));
    let mut new_index = vec![0u16; kept.len()];
    for (new, &old) in perm.iter().enumerate() {
        new_index[old] = new as u16;
    }
    let mut parts: Vec<EnvPart> = perm.iter().map(|&i| kept[i].clone()).collect();
    for p in node_part.iter_mut() {
        if *p != NO_PART {
            *p = new_index[*p as usize];
        }
    }
    // the frame-wide parts the environment has
    if nodes.iter().any(|n| tagged(&n.extras["dirLight"])) {
        parts.push(EnvPart { key: "lighting".into(), name: "Scene lighting".into(), group: "atmosphere", count: 0 });
    }
    if lighting["background"].is_object() {
        parts.push(EnvPart { key: "sky".into(), name: "Sky".into(), group: "atmosphere", count: 0 });
    }
    // the frame-wide light parts go after the other lights
    let mut insert_light = |key: &str, name: &str| {
        let at = parts.iter().position(|p| p.group != "lights").unwrap_or(parts.len());
        parts.insert(at, EnvPart { key: key.into(), name: name.into(), group: "lights", count: 0 });
        for p in node_part.iter_mut() {
            if *p != NO_PART && *p >= at as u16 {
                *p += 1;
            }
        }
    };
    if lighting["spawnRotation"]["beatLines"]["tube"].is_object() {
        insert_light("beat-lines", "Beat lines");
    }
    if nodes.iter().any(|n| tagged(&n.extras["floorLightTiles"])) {
        insert_light("floor-tiles", "Floor light tiles");
    }
    Classified { parts, node_part }
}

/// The renderable nodes the scene draws left without a part (0 when every part hidden leaves no environment geometry).
pub fn renderables_without_part(nodes: &[bsr_pack::Node], c: &Classified) -> usize {
    let order = preorder(nodes);
    let fixed = unscened(nodes, &order);
    order.iter().filter(|&&i| !fixed[i] && renderable(&nodes[i]) && c.node_part[i] == NO_PART).count()
}

/// The parts as the viewer's JSON: [{key, name, group, count}].
pub fn to_json(parts: &[EnvPart]) -> String {
    Value::Array(parts.iter().map(|p| serde_json::json!({"key": p.key, "name": p.name, "group": p.group, "count": p.count})).collect()).to_string()
}

#[cfg(test)]
mod tests {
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

    fn node(name: &str, parent: Option<u32>, children: Vec<u32>, mesh: Option<u32>, extras: Value) -> bsr_pack::Node {
        bsr_pack::Node { name: name.into(), parent, children, translation: [0.0; 3], rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], mesh, extras }
    }

    #[test]
    fn every_renderable_one_part() {
        // Environment / (PlayersPlace / Feet light), (NearBuildingLeft: a mesh with a left-laser tube), BackLaser tube,
        // DustPS, BigSmokePS, TrackMirror
        let nodes = vec![
            node("Environment", None, vec![1, 3, 5, 6, 7, 8], None, Value::Null),
            node("PlayersPlace", Some(0), vec![2], Some(0), Value::Null),
            node("Feet", Some(1), vec![], Some(0), serde_json::json!({"reg": 1})),
            node("NearBuildingLeft", Some(0), vec![4], Some(0), Value::Null),
            node("NeonTube", Some(3), vec![], None, serde_json::json!({"reg": 2, "tube": {}})),
            node("DoubleColorLaser (3)", Some(0), vec![], None, serde_json::json!({"reg": 3, "tube": {}})),
            node("DustPS", Some(0), vec![], None, serde_json::json!({"psys": {}})),
            node("BigSmokePS", Some(0), vec![], None, serde_json::json!({"psys": {}, "gfxActivator": {"type": "smoke", "activateOnFalse": false}})),
            node("TrackMirror", Some(0), vec![], Some(0), serde_json::json!({"mirror": {}})),
        ];
        let lighting = serde_json::json!({
            "registration": [{"reg": 1, "ids": [5], "cls": "SpriteLightWithId"}, {"reg": 2, "ids": [3], "cls": "TubeBloomPrePassLightWithId"}, {"reg": 3, "ids": [1, 5], "cls": "TubeBloomPrePassLightWithId"}],
            "switches": [{"eventType": 0, "lightsId": 1}, {"eventType": 2, "lightsId": 3}, {"eventType": 4, "lightsId": 5}],
            "background": {"elements": []},
        });
        let c = classify(&nodes, &lighting);
        let names: Vec<(&str, &str, u32)> = c.parts.iter().map(|p| (p.key.as_str(), p.name.as_str(), p.count)).collect();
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
        // the tube on the building is the left lasers', the building the object's
        assert_eq!(c.parts[c.node_part[4] as usize].key, "light:left-laser");
        assert_eq!(c.parts[c.node_part[3] as usize].key, "obj:near-building");
        assert_eq!(c.parts[c.node_part[2] as usize].key, "obj:platform");
        assert_eq!(c.node_part[0], NO_PART);
        assert_eq!(renderables_without_part(&nodes, &c), 0);
    }

    /// Every environment pack in web/envs and the classic one (skipped when absent): every renderable has a part, keys
    /// are unique, every part but the frame-wide ones holds a renderable, and the names are plain (no copy numbers).
    #[test]
    fn every_pack() {
        use std::io::Read;
        let web = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web");
        let Ok(dir) = std::fs::read_dir(web.join("envs")) else { return };
        let mut packs: Vec<std::path::PathBuf> = dir.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.to_string_lossy().ends_with(".bsenv.gz")).collect();
        packs.push(web.join("assets/classic.bsenv.gz"));
        let mut checked = 0;
        for p in packs {
            let Ok(gz) = std::fs::read(&p) else { continue };
            let mut bytes = Vec::new();
            flate2::read::GzDecoder::new(&gz[..]).read_to_end(&mut bytes).unwrap();
            let pack = bsr_pack::Pack::read(&bytes).unwrap();
            let c = classify(&pack.nodes, &pack.env_data["lighting"]);
            assert_eq!(renderables_without_part(&pack.nodes, &c), 0, "{p:?}");
            let mut keys: Vec<&str> = c.parts.iter().map(|x| x.key.as_str()).collect();
            keys.sort();
            keys.dedup();
            assert_eq!(keys.len(), c.parts.len(), "{p:?}: duplicate keys");
            for x in &c.parts {
                assert!(x.count > 0 || ["lighting", "sky", "beat-lines", "floor-tiles"].contains(&x.key.as_str()), "{p:?}: {} empty", x.key);
                assert!(!x.name.contains('(') && !x.name.ends_with(char::is_numeric), "{p:?}: name {}", x.name);
            }
            checked += 1;
        }
        assert!(checked == 0 || checked >= 50, "{checked} packs");
    }
}
