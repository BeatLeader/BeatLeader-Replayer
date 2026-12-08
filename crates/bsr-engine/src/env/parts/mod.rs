//! Every renderable node of a pack in exactly one named part; a part hides its own renderables only
//! (a light on a hidden building keeps shining). The classic environment keeps its pack's own tags.

use std::collections::HashMap;

use serde_json::Value;

mod names;
#[cfg(test)]
mod tests;

use names::{is_generic, tagged};
pub use names::{norm, pretty, stem};

pub const NO_PART: u16 = u16::MAX;

#[derive(Clone, Debug, PartialEq)]
pub struct EnvPart {
    /// Stable within its environment (the viewer stores hidden keys per environment).
    pub key: String,
    pub name: String,
    pub group: &'static str,
    /// 0 for the frame-wide ones.
    pub count: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Classified {
    pub parts: Vec<EnvPart>,
    pub node_part: Vec<u16>,
}

const EVENT_NAMES: [&str; 5] = [
    "Back lasers",
    "Ring lights",
    "Left lasers",
    "Right lasers",
    "Center lights",
];
const NO_DRAW_CLASSES: [&str; 4] = [
    "DirectionalLightWithIds",
    "LightmapLightsWithIds",
    "LightmapLightWithIds",
    "BloomPrePassBackgroundColorsGradientTintColorWithLightId",
];
const GENERIC: [&str; 11] = [
    "lightgroup",
    "static batch component container",
    "static",
    "group",
    "groups",
    "container",
    "wrapper",
    "root",
    "lights",
    "light",
    "environment",
];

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
    let mut stack: Vec<usize> = (0..nodes.len())
        .filter(|&i| nodes[i].parent.is_none())
        .rev()
        .collect();
    while let Some(i) = stack.pop() {
        order.push(i);
        stack.extend(nodes[i].children.iter().rev().map(|&c| c as usize));
    }
    order
}

/// The game's HUD, a prefab source other than a ring template, or under one.
fn unscened(nodes: &[bsr_pack::Node], order: &[usize]) -> Vec<bool> {
    let mut fixed = vec![false; nodes.len()];
    for &i in order {
        let ex = &nodes[i].extras;
        fixed[i] = nodes[i].parent.is_some_and(|p| fixed[p as usize])
            || ex["gameHud"].as_bool() == Some(true)
            || (ex["prefabRoot"].as_bool() == Some(true) && !tagged(&ex["ringTemplate"]));
    }
    fixed
}

pub fn classify(nodes: &[bsr_pack::Node], lighting: &Value) -> Classified {
    let regs: HashMap<i64, &Value> = lighting["registration"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| Some((r["reg"].as_i64()?, r)))
        .collect();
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
        .filter_map(|g| {
            Some((
                g["groupId"].as_i64()?,
                g["startLightId"].as_i64()?,
                g["count"].as_i64()? * g["sameIdElements"].as_i64().unwrap_or(1).max(1),
            ))
        })
        .collect();
    let v3 = !groups.is_empty();
    let classic = nodes.iter().any(|n| n.extras["part"].is_string());
    let mut ring_names: HashMap<i64, String> = HashMap::new();
    for n in nodes {
        if let Some(id) = n.extras["ringManager"].as_i64() {
            ring_names
                .entry(id)
                .or_insert_with(|| pretty(&stem(&n.name)));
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
            Some(r) => r["ids"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_i64)
                .collect(),
            None => match ex["lightId"].as_i64() {
                Some(id) if !NO_DRAW_CLASSES.contains(&ex["class"].as_str().unwrap_or("")) => {
                    vec![id]
                }
                _ => return None,
            },
        };
        for &lid in &ids {
            if let Some(&(gid, _, _)) = groups
                .iter()
                .find(|&&(_, start, count)| start <= lid && lid < start + count)
            {
                return Some((true, gid));
            }
        }
        ids.iter()
            .flat_map(|lid| switches.get(lid).into_iter().flatten().copied())
            .min()
            .map(|et| (false, et))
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
        let gfx_smoke = ex["gfxActivator"]["type"].as_str() == Some("smoke")
            && ex["gfxActivator"]["activateOnFalse"].as_bool() != Some(true);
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
        } else if let Some((g, id)) = (!classic && (renderable(n) || !ex["reg"].is_null()))
            .then(|| light_key(ex))
            .flatten()
        {
            Raw::Light(g, id)
        } else if tagged(&ex["ringManager"]) || tagged(&ex["ringTemplate"]) {
            let id = ex["ringManager"]
                .as_i64()
                .or_else(|| ex["ringTemplate"].as_i64())
                .or_else(|| ex["ringTemplate"][0].as_i64());
            Raw::Obj(
                id.and_then(|id| ring_names.get(&id).cloned())
                    .unwrap_or_else(|| "Rings".into()),
                true,
            )
        } else if ["specTex", "spec", "specRow", "specFlat", "specGlobal"]
            .iter()
            .any(|k| tagged(&ex[*k]))
        {
            Raw::Obj("Spectrograms".into(), true)
        } else if tagged(&ex["mirror"])
            || ex["disableWhenMirror"].as_bool() == Some(true)
            || tagged(&ex["mirrorPlane"])
        {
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
            let best = counts.iter().fold(None::<(&str, usize)>, |b, &c| {
                if b.is_none_or(|b| c.1 > b.1) {
                    Some(c)
                } else {
                    b
                }
            });
            best.map_or_else(|| format!("Lights {}", k.1), |(t, _)| pretty(t))
        };
        light_name.insert(*k, name);
    }

    // lights (v2 event types, then v3 groups, by id), objects and atmosphere as met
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
    let mut add =
        |parts: &mut Vec<EnvPart>, group: &'static str, key: String, name: String| -> u16 {
            *index.entry(key.clone()).or_insert_with(|| {
                parts.push(EnvPart {
                    key,
                    name,
                    group,
                    count: 0,
                });
                (parts.len() - 1) as u16
            })
        };
    for k in &light_order {
        let name = light_name[k].clone();
        add(&mut parts, "lights", format!("light:{}", norm(&name)), name);
    }
    let mut node_part = vec![NO_PART; nodes.len()];
    for &i in &order {
        let Some((group, key, name)) = &resolved[i] else {
            continue;
        };
        if fixed[i] || !renderable(&nodes[i]) {
            continue;
        }
        let p = add(&mut parts, group, key.clone(), name.clone());
        parts[p as usize].count += 1;
    }
    // its children's positions too: a tube's box / sprite nodes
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
    if nodes.iter().any(|n| tagged(&n.extras["dirLight"])) {
        parts.push(EnvPart {
            key: "lighting".into(),
            name: "Scene lighting".into(),
            group: "atmosphere",
            count: 0,
        });
    }
    if lighting["background"].is_object() {
        parts.push(EnvPart {
            key: "sky".into(),
            name: "Sky".into(),
            group: "atmosphere",
            count: 0,
        });
    }
    let mut insert_light = |key: &str, name: &str| {
        let at = parts
            .iter()
            .position(|p| p.group != "lights")
            .unwrap_or(parts.len());
        parts.insert(
            at,
            EnvPart {
                key: key.into(),
                name: name.into(),
                group: "lights",
                count: 0,
            },
        );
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

/// 0 when every part hidden leaves no environment geometry.
pub fn renderables_without_part(nodes: &[bsr_pack::Node], c: &Classified) -> usize {
    let order = preorder(nodes);
    let fixed = unscened(nodes, &order);
    order
        .iter()
        .filter(|&&i| !fixed[i] && renderable(&nodes[i]) && c.node_part[i] == NO_PART)
        .count()
}

/// [{key, name, group, count}]
pub fn to_json(parts: &[EnvPart]) -> String {
    Value::Array(parts.iter().map(|p| serde_json::json!({"key": p.key, "name": p.name, "group": p.group, "count": p.count})).collect()).to_string()
}
