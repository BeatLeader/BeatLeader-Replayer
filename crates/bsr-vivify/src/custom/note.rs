//! The `_Cyoob` (legacy `_CustomBloq`) prefab's child groups as Note::PostLoad leaves them, each
//! instantiated as InitNote does (origin, 0.4 scale) with the children NoteVisuals / DebrisVisuals
//! hide switched off.
use std::collections::{BTreeMap, HashMap};

use super::*;
use crate::convert::materials::MaterialPatch;
use crate::pack::NoteInfo;

const NOTE_CHILDREN: [&str; 4] = ["LeftArrow", "RightArrow", "LeftDot", "RightDot"];
const CHAIN_CHILDREN: [&str; 4] = ["LeftHead", "RightHead", "LeftLink", "RightLink"];
const DEBRIS_GROUPS: [&str; 3] = ["Debris", "ChainHeadDebris", "ChainLinkDebris"];
const DEBRIS_CHILDREN: [&str; 2] = ["LeftDebris", "RightDebris"];
/// InitNote's instance scale.
const INSTANCE_SCALE: f32 = 0.4;

/// SetMirrorableProperties(material, false), written by CreateMirrors into the groups it copies.
const MIRRORABLE: MaterialPatch = MaterialPatch {
    label: "mirrorable",
    floats: &[
        ("_Alpha", 1.0),
        ("_StencilRefID", 0.0),
        ("_StencilComp", 8.0),
        ("_StencilOp", 0.0),
        ("_BlendDstFactor", 0.0),
        ("_BlendDstFactorA", 0.0),
        ("_BlendSrcFactor", 1.0),
        ("_BlendSrcFactorA", 0.0),
    ],
    queue: 2004,
};

struct Group {
    name: String,
    nodes: Vec<Node>,
    mirrorable: bool,
}

struct Output {
    asset: String,
    nodes: Vec<Node>,
    shown: Option<usize>,
    sliced: bool,
    mirrorable: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Use {
    color: bool,
    offset: Option<[u32; 3]>,
}

pub(super) fn convert(bytes: &[u8], now: &dyn Fn() -> f64) -> Result<Vec<u8>, String> {
    let model = if is_zip(bytes) {
        package(bytes, ModelKind::Note)?
    } else {
        let bundle = parse(bytes, ModelKind::Note)?;
        if !is_android(&bundle) {
            return super::bloq::convert(bytes, &bundle, now);
        }
        legacy(bundle, bytes, ModelKind::Note)?
    };
    let prefab = root_prefab(
        &model.bundle,
        if model.legacy {
            "_CustomBloq"
        } else {
            "_Cyoob"
        },
    )?;
    let mut builder = Builder::new(&model.bundle, Some(&model.bundle_bytes), now);
    let groups = post_load(&model, &prefab, &mut builder)?;
    let mut info = NoteInfo {
        name: model.name.clone(),
        author: model.author.clone(),
        show_arrows: model.flag("showArrows"),
        scripts_ignored: scripts(&model.bundle),
        ..Default::default()
    };
    let mut outputs = Vec::new();
    let notes = shown(
        &groups,
        "Notes",
        &NOTE_CHILDREN,
        "custom-note/notes",
        false,
        &mut outputs,
    )?;
    info.notes = [0, 1, 2, 3].map(|k| notes[k].clone());
    let chains = shown(
        &groups,
        "Chains",
        &CHAIN_CHILDREN,
        "custom-note/chains",
        false,
        &mut outputs,
    )?;
    info.chains = [0, 1, 2, 3].map(|k| chains[k].clone());
    if let Some(g) = find(&groups, "Bomb") {
        let mut nodes = groups[g].nodes.clone();
        instance_root(&mut nodes);
        let asset = "custom-note/bomb".to_owned();
        outputs.push(Output {
            asset: asset.clone(),
            nodes,
            shown: None,
            sliced: false,
            mirrorable: groups[g].mirrorable,
        });
        info.bomb = Some(asset);
    }
    for (g, name) in DEBRIS_GROUPS.iter().enumerate() {
        let sides = shown(
            &groups,
            name,
            &DEBRIS_CHILDREN,
            &format!("custom-note/debris/{g}"),
            true,
            &mut outputs,
        )?;
        info.debris[g] = [sides[0].clone(), sides[1].clone()];
    }
    if outputs.is_empty() {
        return Err("the note model has no Notes, Chains, Bomb or Debris".into());
    }
    materials(&mut builder, &mut outputs, &mut info);
    for out in outputs {
        builder.out.prefabs.insert(out.asset, out.nodes);
    }
    finish(builder, bytes, "note", |out| out.note = Some(info))
}

/// Note::PostLoad: FixLegacyObjects (legacy), CreateChains (without hasSlider), CreateMirrors'
/// material patch (isMirrorable), ResetObjectPositions; the groups it adds come last.
fn post_load(model: &Model, prefab: &Prefab, builder: &mut Builder) -> Result<Vec<Group>, String> {
    let mut moved = Vec::new();
    let mut added = Vec::new();
    if model.legacy {
        let mut notes = vec![empty("Notes")];
        for name in NOTE_CHILDREN {
            let n =
                child(prefab, 0, name).ok_or_else(|| format!("the legacy note has no {name}"))?;
            graft(&mut notes, 0, builder.prefab(prefab.nodes[n].game_object));
            moved.push(n);
        }
        added.push(Group {
            name: "Notes".into(),
            nodes: notes,
            mirrorable: false,
        });
        if let [Some(left), Some(right)] = DEBRIS_CHILDREN.map(|name| child(prefab, 0, name)) {
            let mut debris = vec![empty("Debris")];
            for n in [left, right] {
                graft(&mut debris, 0, builder.prefab(prefab.nodes[n].game_object));
                moved.push(n);
            }
            added.push(Group {
                name: "Debris".into(),
                nodes: debris,
                mirrorable: false,
            });
        }
    }
    let mut groups: Vec<Group> = prefab
        .nodes
        .iter()
        .enumerate()
        .filter(|&(i, n)| n.parent == Some(0) && !moved.contains(&i))
        .map(|(_, n)| Group {
            name: n.name.clone(),
            nodes: builder.prefab(n.game_object),
            mirrorable: false,
        })
        .collect();
    groups.extend(added);
    if groups.iter().any(|g| g.nodes.is_empty()) {
        return Err(format!(
            "the note prefab could not be read: {}",
            builder.out.log.join("; ")
        ));
    }
    if !model.flag("hasSlider") {
        create_chains(model, &mut groups, &mut builder.out.log)?;
    }
    if model.flag("isMirrorable") {
        for (base, target) in [
            ("Notes", "MirrorNotes"),
            ("Bomb", "MirrorBomb"),
            ("Chains", "MirrorChains"),
        ] {
            if find(&groups, target).is_none() {
                match find(&groups, base) {
                    Some(g) => groups[g].mirrorable = true,
                    None => builder
                        .out
                        .log
                        .push(format!("base object {base} for mirror not found")),
                }
            }
        }
    }
    for g in &mut groups {
        for n in g.nodes.iter_mut().filter(|n| n.parent == Some(0)) {
            n.position = [0.0; 3];
            n.rotation = [0.0, 0.0, 0.0, 1.0];
            n.scale = [1.0; 3];
        }
    }
    Ok(groups)
}

/// CreateChains: heads 0.125 up at 0.75 height, links 0.2 height; with debris also the chain
/// debris.
fn create_chains(
    model: &Model,
    groups: &mut Vec<Group>,
    log: &mut Vec<String>,
) -> Result<(), String> {
    let chains = match find(groups, "Chains") {
        Some(g) => g,
        None => {
            groups.push(Group {
                name: "Chains".into(),
                nodes: vec![empty("Chains")],
                mirrorable: false,
            });
            groups.len() - 1
        }
    };
    let notes =
        find(groups, "Notes").ok_or("the note model has no Notes to make its chains from")?;
    for (k, part) in CHAIN_CHILDREN.iter().enumerate() {
        if named(&groups[chains].nodes, part).is_some() {
            continue;
        }
        match named(&groups[notes].nodes, NOTE_CHILDREN[k]) {
            Some(base) => {
                let copy = extract(&groups[notes].nodes, base);
                chain_part(&mut groups[chains].nodes, part, copy, k >= 2, false);
            }
            None => log.push(format!("base note for chain {part} not found")),
        }
    }
    if !model.flag("hasDebris") {
        return Ok(());
    }
    let Some(debris) = find(groups, "Debris") else {
        log.push("expected debris was not found".into());
        return Ok(());
    };
    let [Some(left), Some(right)] = DEBRIS_CHILDREN
        .map(|n| named(&groups[debris].nodes, n).map(|k| extract(&groups[debris].nodes, k)))
    else {
        log.push("debris children not found".into());
        return Ok(());
    };
    for (name, link) in [("ChainHeadDebris", false), ("ChainLinkDebris", true)] {
        if find(groups, name).is_none() {
            let mut nodes = vec![empty(name)];
            chain_part(&mut nodes, "LeftDebris", left.clone(), link, true);
            chain_part(&mut nodes, "RightDebris", right.clone(), link, true);
            groups.push(Group {
                name: name.into(),
                nodes,
                mirrorable: false,
            });
        }
    }
    Ok(())
}

/// CreateChain
fn chain_part(nodes: &mut Vec<Node>, name: &str, mut copy: Vec<Node>, link: bool, debris: bool) {
    let mut wrapper = empty(name);
    wrapper.parent = Some(0);
    nodes.push(wrapper);
    let at = nodes.len() - 1;
    copy[0].name = name.to_owned();
    copy[0].position = [0.0, if link || debris { 0.0 } else { 0.125 }, 0.0];
    copy[0].rotation = [0.0, 0.0, 0.0, 1.0];
    copy[0].scale = [1.0, if link { 0.2 } else { 0.75 }, 1.0];
    graft(nodes, at, copy);
}

/// The mod fails on a group lacking a named child.
fn shown(
    groups: &[Group],
    group: &str,
    names: &[&str],
    asset: &str,
    sliced: bool,
    outputs: &mut Vec<Output>,
) -> Result<Vec<Option<String>>, String> {
    let Some(g) = find(groups, group) else {
        return Ok(vec![None; names.len()]);
    };
    let g = &groups[g];
    let found = names
        .iter()
        .map(|n| named(&g.nodes, n).ok_or_else(|| format!("{group} has no {n}")))
        .collect::<Result<Vec<usize>, String>>()?;
    let mut assets = Vec::new();
    for (k, &keep) in found.iter().enumerate() {
        let mut nodes = g.nodes.clone();
        for &other in found.iter().filter(|&&o| o != keep) {
            nodes[other].active = false;
        }
        instance_root(&mut nodes);
        let name = format!("{asset}/{k}");
        outputs.push(Output {
            asset: name.clone(),
            nodes,
            shown: Some(keep),
            sliced,
            mirrorable: g.mirrorable,
        });
        assets.push(Some(name));
    }
    Ok(assets)
}

/// InitNote
fn instance_root(nodes: &mut [Node]) {
    nodes[0].position = [0.0; 3];
    nodes[0].rotation = [0.0, 0.0, 0.0, 1.0];
    nodes[0].scale = [INSTANCE_SCALE; 3];
    visual_only(nodes);
}

/// CreateMirrors' patch, then per renderer ColorVisuals' colors and DebrisVisuals' slice
/// (_TransformOffset baked).
fn materials(builder: &mut Builder, outputs: &mut [Output], info: &mut NoteInfo) {
    let source: HashMap<usize, ObjRef> = builder
        .material_index
        .iter()
        .map(|(&r, &m)| (m, r))
        .collect();
    let mut uses = Vec::new();
    for (o, out) in outputs.iter_mut().enumerate() {
        for n in 0..out.nodes.len() {
            let inside = out
                .shown
                .is_some_and(|s| descends_by(|i| out.nodes[i].parent, n, s));
            for r in 0..out.nodes[n].renderers.len() {
                for k in 0..out.nodes[n].renderers[r].materials.len() {
                    let Some(mut m) = out.nodes[n].renderers[r].materials[k] else {
                        continue;
                    };
                    if out.mirrorable {
                        if let Some(patched) = source
                            .get(&m)
                            .and_then(|&r| builder.material_patched(r, Some(&MIRRORABLE)))
                        {
                            m = patched;
                        }
                    }
                    let t = &builder.out;
                    let offset = (inside && out.sliced && slicable(t, m))
                        .then(|| out.nodes[n].position.map(f32::to_bits));
                    uses.push((
                        o,
                        n,
                        r,
                        k,
                        m,
                        Use {
                            color: inside && colorable(t, m, Loader::CustomModels),
                            offset,
                        },
                    ));
                }
            }
        }
    }
    let plain = Use {
        color: false,
        offset: None,
    };
    let mut distinct: BTreeMap<usize, Vec<Use>> = BTreeMap::new();
    for &(.., m, u) in &uses {
        let list = distinct.entry(m).or_default();
        if !list.contains(&u) {
            list.push(u);
        }
    }
    let mut variant: HashMap<(usize, Use), usize> = HashMap::new();
    for (m, list) in distinct {
        let mut in_place = !list.contains(&plain);
        for u in list {
            let index = if u == plain {
                m
            } else if std::mem::take(&mut in_place) {
                m
            } else {
                let copy = builder.out.materials[m].clone();
                builder.out.materials.push(copy);
                builder.out.materials.len() - 1
            };
            if u.color {
                color_bindings(&builder.out, index, &mut info.color_bindings);
            }
            if let Some(offset) = u.offset {
                let value = [
                    f32::from_bits(offset[0]),
                    f32::from_bits(offset[1]),
                    f32::from_bits(offset[2]),
                    0.0,
                ];
                let colors = &mut builder.out.materials[index].colors;
                match colors.iter_mut().find(|(n, _)| n == "_TransformOffset") {
                    Some(e) => e.1 = value,
                    None => colors.push(("_TransformOffset".into(), value)),
                }
                info.slice_materials.push(index);
            }
            variant.insert((m, u), index);
        }
    }
    for (o, n, r, k, m, u) in uses {
        outputs[o].nodes[n].renderers[r].materials[k] = Some(variant[&(m, u)]);
    }
    info.color_bindings.sort();
    info.color_bindings.dedup();
    info.slice_materials.sort();
    info.slice_materials.dedup();
}

/// GetSlicableMaterials
fn slicable(t: &PackTables, m: usize) -> bool {
    ["_SlicePos", "_CutPlane", "_TransformOffset"]
        .iter()
        .all(|p| prop(t, m, p).is_some_and(|(kind, _)| matches!(kind, 0 | 1)))
}

pub(super) fn empty(name: &str) -> Node {
    Node {
        name: name.to_owned(),
        active: true,
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
        ..Default::default()
    }
}

/// Transform.Find on the prefab's root
fn find(groups: &[Group], name: &str) -> Option<usize> {
    groups.iter().position(|g| g.name == name)
}

fn named(nodes: &[Node], name: &str) -> Option<usize> {
    nodes
        .iter()
        .position(|n| n.parent == Some(0) && n.name == name)
}

pub(super) fn graft(nodes: &mut Vec<Node>, parent: usize, sub: Vec<Node>) {
    let offset = nodes.len();
    for mut n in sub {
        n.parent = Some(n.parent.map_or(parent, |p| p + offset));
        renumber(&mut n, |i| i + offset);
        nodes.push(n);
    }
}

fn extract(nodes: &[Node], at: usize) -> Vec<Node> {
    let mut map: HashMap<usize, usize> = HashMap::new();
    for i in at..nodes.len() {
        if descends_by(|k| nodes[k].parent, i, at) {
            map.insert(i, map.len());
        }
    }
    let mut out: Vec<Node> = Vec::with_capacity(map.len());
    for i in at..nodes.len() {
        if !map.contains_key(&i) {
            continue;
        }
        let mut n = nodes[i].clone();
        n.parent = if i == at {
            None
        } else {
            n.parent.map(|p| map[&p])
        };
        for r in &mut n.renderers {
            if let Some(s) = &mut r.skinned {
                s.bones
                    .iter_mut()
                    .for_each(|b| *b = b.and_then(|b| map.get(&b).copied()));
                s.root = s.root.and_then(|b| map.get(&b).copied());
            }
        }
        if let Some(a) = &mut n.animator {
            a.paths
                .retain_mut(|(_, node)| map.get(node).map(|&k| *node = k).is_some());
        }
        out.push(n);
    }
    out
}

fn renumber(n: &mut Node, f: impl Fn(usize) -> usize) {
    for r in &mut n.renderers {
        if let Some(s) = &mut r.skinned {
            s.bones.iter_mut().for_each(|b| *b = b.map(&f));
            s.root = s.root.map(&f);
        }
    }
    if let Some(a) = &mut n.animator {
        a.paths.iter_mut().for_each(|(_, node)| *node = f(*node));
    }
}
