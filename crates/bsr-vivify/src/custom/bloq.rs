//! CustomNotes' `_CustomNote` prefab: each part as SiraPrefabContainer instantiates it (in prefab
//! space, so its world rotation stays) under the note cube, at InitNote's 0.4 scale.
use std::collections::{BTreeMap, HashMap};

use super::note::{empty, graft};
use super::*;
use crate::pack::{GameMaterial, MaterialEntry, NoteInfo};

const INSTANCE_SCALE: f32 = 0.4;

struct Descriptor {
    name: String,
    author: String,
    no_arrows: bool,
    uses_color: bool,
    strength: f32,
}

struct Part {
    asset: String,
    nodes: Vec<Node>,
    /// per node: DisableNoteColorOnGameobject
    keep_color: Vec<bool>,
}

pub(super) fn convert(
    bytes: &[u8],
    bundle: &AssetBundle,
    now: &dyn Fn() -> f64,
) -> Result<Vec<u8>, String> {
    let root = load_asset(bundle, "_CustomNote", class::GAME_OBJECT)
        .ok_or("not a CustomNotes, CustomModels or Qosmetics note: no _CustomNote prefab")?;
    let prefab = Prefab::load(bundle, root).map_err(|e| e.to_string())?;
    let descriptor = descriptor(bundle, &prefab);
    let find = |name: &str| child(&prefab, 0, name);
    let required =
        |name: &str| find(name).ok_or_else(|| format!("the _CustomNote prefab has no {name}"));
    let arrows = [required("NoteLeft")?, required("NoteRight")?];
    let dots = [
        find("NoteDotLeft").unwrap_or(arrows[0]),
        find("NoteDotRight").unwrap_or(arrows[1]),
    ];
    let heads = [find("BurstSliderHeadLeft"), find("BurstSliderHeadRight")];
    let head_dots = [
        find("BurstSliderHeadDotLeft")
            .or(heads[0])
            .unwrap_or(dots[0]),
        find("BurstSliderHeadDotRight")
            .or(heads[1])
            .unwrap_or(dots[1]),
    ];
    let heads = [heads[0].unwrap_or(arrows[0]), heads[1].unwrap_or(arrows[1])];
    let links = [find("BurstSliderLeft"), find("BurstSliderRight")];
    let bomb = find("NoteBomb");

    let world = matrices(&prefab, local(&prefab.nodes[0]));
    let mut builder = Builder::new(bundle, Some(bytes), now);
    let mut parts: Vec<Part> = Vec::new();
    let mut by_node: HashMap<usize, String> = HashMap::new();
    let mut part =
        |builder: &mut Builder, parts: &mut Vec<Part>, n: usize| -> Result<String, String> {
            if let Some(asset) = by_node.get(&n) {
                return Ok(asset.clone());
            }
            let (nodes, keep_color) = instance(bundle, builder, &prefab, &world, n)?;
            let asset = format!("custom-note/{}", prefab.nodes[n].name);
            parts.push(Part {
                asset: asset.clone(),
                nodes,
                keep_color,
            });
            by_node.insert(n, asset.clone());
            Ok(asset)
        };
    let mut info = NoteInfo {
        name: descriptor.name,
        author: descriptor.author,
        show_arrows: !descriptor.no_arrows,
        color_strength: descriptor.uses_color.then_some(descriptor.strength),
        scripts_ignored: scripts(bundle),
        ..Default::default()
    };
    for (k, &n) in [arrows[0], arrows[1], dots[0], dots[1]].iter().enumerate() {
        info.notes[k] = Some(part(&mut builder, &mut parts, n)?);
    }
    for side in 0..2 {
        info.chains[side] = Some(part(&mut builder, &mut parts, heads[side])?);
        info.chain_dots[side] = Some(part(&mut builder, &mut parts, head_dots[side])?);
        info.chains[side + 2] = Some(match links[side] {
            Some(n) => part(&mut builder, &mut parts, n)?,
            None => {
                let name = ["BurstSliderLeft", "BurstSliderRight"][side];
                let (nodes, keep_color) =
                    synthesized_link(bundle, &mut builder, &prefab, &world, dots[side], name)?;
                let asset = format!("custom-note/{name}");
                parts.push(Part {
                    asset: asset.clone(),
                    nodes,
                    keep_color,
                });
                asset
            }
        });
    }
    let bomb_asset = match bomb {
        Some(n) => Some(part(&mut builder, &mut parts, n)?),
        None => None,
    };
    info.bomb = bomb_asset.clone();
    info.game_materials = swap_materials(&mut builder, &mut parts);
    if descriptor.uses_color {
        colorize(&mut builder, &mut parts, bomb_asset.as_deref(), &mut info);
    }
    for p in parts {
        builder.out.prefabs.insert(p.asset, p.nodes);
    }
    // the trim keeps only what a material's programs read; the engine reads these
    let game_values: Vec<(usize, Vec<(String, [f32; 4])>)> = info
        .game_materials
        .iter()
        .map(|&(m, _)| (m, builder.out.materials[m].colors.clone()))
        .collect();
    finish(builder, bytes, "note", |out| {
        for (m, colors) in game_values {
            out.materials[m].colors = colors;
        }
        out.note = Some(info);
    })
}

/// NoteDescriptor's fields; a field the bundle lacks keeps the class default.
fn descriptor(bundle: &AssetBundle, prefab: &Prefab) -> Descriptor {
    let mut d = Descriptor {
        name: String::new(),
        author: String::new(),
        no_arrows: false,
        uses_color: false,
        strength: 1.0,
    };
    for &(kind, reference) in &prefab.nodes[0].components {
        let Some((name, v)) = script(bundle, kind, reference) else {
            continue;
        };
        if name != "NoteDescriptor" {
            continue;
        }
        d.name = v.string("NoteName").to_owned();
        d.author = v.string("AuthorName").to_owned();
        d.no_arrows = v.int("DisableBaseNoteArrows") != 0;
        d.uses_color = v.int("UsesNoteColor") != 0;
        d.strength = v
            .get("NoteColorStrength")
            .map_or(1.0, |s| s.as_f64() as f32);
    }
    d
}

fn keeps_color(bundle: &AssetBundle, node: &crate::assets::PrefabNode) -> bool {
    node.components.iter().any(|&(kind, reference)| {
        script(bundle, kind, reference)
            .is_some_and(|(name, _)| name == "DisableNoteColorOnGameobject")
    })
}

fn converted(
    bundle: &AssetBundle,
    builder: &mut Builder,
    prefab: &Prefab,
    n: usize,
) -> Result<(Vec<Node>, Vec<bool>), String> {
    let object = prefab.nodes[n].game_object;
    let nodes = builder.prefab(object);
    let source = Prefab::load(bundle, object).map_err(|e| e.to_string())?;
    if nodes.is_empty() || nodes.len() != source.nodes.len() {
        return Err(format!(
            "{} could not be read: {}",
            prefab.nodes[n].name,
            builder.out.log.join("; ")
        ));
    }
    let keep = source
        .nodes
        .iter()
        .map(|s| keeps_color(bundle, s))
        .collect();
    Ok((nodes, keep))
}

/// SiraPrefabContainer's Instantiate keeps the part's prefab-space rotation; SpawnThenParent
/// zeroes its position, scales it and activates it.
fn instance(
    bundle: &AssetBundle,
    builder: &mut Builder,
    prefab: &Prefab,
    world: &[Mat4],
    n: usize,
) -> Result<(Vec<Node>, Vec<bool>), String> {
    let (mut nodes, keep) = converted(bundle, builder, prefab, n)?;
    let (_, rotation, _) = world[n].to_scale_rotation_translation();
    nodes[0].position = [0.0; 3];
    nodes[0].rotation = rotation.to_array();
    nodes[0].scale = [INSTANCE_SCALE; 3];
    nodes[0].active = true;
    visual_only(&mut nodes);
    Ok((nodes, keep))
}

/// GetBurstSlider without the object: an empty parent holding a world-space copy of the dot at its
/// origin, a quarter as tall.
fn synthesized_link(
    bundle: &AssetBundle,
    builder: &mut Builder,
    prefab: &Prefab,
    world: &[Mat4],
    dot: usize,
    name: &str,
) -> Result<(Vec<Node>, Vec<bool>), String> {
    let (mut copy, keep) = converted(bundle, builder, prefab, dot)?;
    let (scale, rotation, _) = world[dot].to_scale_rotation_translation();
    copy[0].position = [0.0; 3];
    copy[0].rotation = rotation.to_array();
    copy[0].scale = [scale.x, scale.y / 4.0, scale.z];
    let mut nodes = vec![empty(name)];
    nodes[0].scale = [INSTANCE_SCALE; 3];
    graft(&mut nodes, 0, copy);
    visual_only(&mut nodes);
    let mut keep_color = vec![false];
    keep_color.extend(keep);
    Ok((nodes, keep_color))
}

/// ColorizeCustomNote: on every active transform but those with DisableNoteColorOnGameobject, the
/// renderer's first material (an instance) gets `_Color`; bombs are not colored.
fn colorize(builder: &mut Builder, parts: &mut [Part], bomb: Option<&str>, info: &mut NoteInfo) {
    let mut uses: Vec<(usize, usize, bool, bool)> = Vec::new();
    for (p, part) in parts.iter().enumerate() {
        let nodes = &part.nodes;
        let shown = |mut i: usize| loop {
            if !nodes[i].active {
                return false;
            }
            match nodes[i].parent {
                Some(parent) => i = parent,
                None => return true,
            }
        };
        let tinted = Some(part.asset.as_str()) != bomb;
        for n in 0..nodes.len() {
            let colored = tinted && !part.keep_color[n] && shown(n);
            if nodes[n]
                .renderers
                .first()
                .is_some_and(|r| r.materials.first().is_some_and(Option::is_some))
            {
                uses.push((p, n, false, colored));
            } else if nodes[n]
                .particle
                .as_ref()
                .is_some_and(|ps| ps.material.is_some())
            {
                uses.push((p, n, true, colored));
            }
        }
    }
    let mut kinds: BTreeMap<usize, (bool, bool)> = BTreeMap::new();
    for &(p, n, particle, colored) in &uses {
        let m = first_material(parts, (p, n, particle)).unwrap();
        let entry = kinds.entry(m).or_default();
        if colored {
            entry.1 = true;
        } else {
            entry.0 = true;
        }
    }
    let mut tinted_of: HashMap<usize, usize> = HashMap::new();
    for (&m, &(plain, colored)) in &kinds {
        if !colored {
            continue;
        }
        let index = if plain {
            let copy = builder.out.materials[m].clone();
            builder.out.materials.push(copy);
            let index = builder.out.materials.len() - 1;
            if let Some(&(_, game)) = info.game_materials.iter().find(|g| g.0 == m) {
                info.game_materials.push((index, game));
            }
            index
        } else {
            m
        };
        tinted_of.insert(m, index);
        info.color_bindings.push((index, "_Color".into()));
    }
    for (p, n, particle, colored) in uses {
        if colored {
            let slot = first_material(parts, (p, n, particle));
            *slot = slot.map(|m| tinted_of[&m]);
        }
    }
    info.color_bindings.sort();
}

/// MaterialSwapper.ReplaceMaterialsForGameObject on each part, inactive renderers included.
fn swap_materials(builder: &mut Builder, parts: &mut [Part]) -> Vec<(usize, GameMaterial)> {
    let mut swapped: HashMap<usize, usize> = HashMap::new();
    let mut out = Vec::new();
    for slot in parts
        .iter_mut()
        .flat_map(|p| p.nodes.iter_mut())
        .flat_map(|n| n.renderers.iter_mut())
        .flat_map(|r| r.materials.iter_mut())
    {
        let Some(m) = *slot else { continue };
        if let Some(&s) = swapped.get(&m) {
            *slot = Some(s);
            continue;
        }
        let name = &builder.out.materials[m].name;
        let Some(game) = GameMaterial::ALL
            .into_iter()
            .find(|g| *name == format!("{}_replace", g.name().to_lowercase()))
        else {
            continue;
        };
        let entry = game_entry(builder, m, game);
        builder.out.materials.push(entry);
        let s = builder.out.materials.len() - 1;
        swapped.insert(m, s);
        out.push((s, game));
        *slot = Some(s);
    }
    out
}

/// CustomNotes sets the placeholder's `_Color` on the game's shared material, which the game's
/// arrows draw with too; here each slot keeps its own.
fn game_entry(builder: &Builder, placeholder: usize, game: GameMaterial) -> MaterialEntry {
    let source = &builder.out.materials[placeholder];
    let color = source
        .colors
        .iter()
        .find(|(n, _)| n == "_Color")
        .map(|(_, c)| *c)
        .or_else(|| {
            let shader = builder.out.shaders.get(source.shader?)?;
            shader
                .props
                .iter()
                .find(|p| p.name == "_Color")
                .map(|p| p.default)
        })
        .unwrap_or([0.0; 4]);
    let mut entry = source.clone();
    entry.name = game.name().into();
    entry.shader = None;
    entry.queue = game.queue();
    entry.passes.clear();
    entry.textures.clear();
    entry.floats.clear();
    entry.colors = vec![("_Color".into(), color)];
    entry.keywords.clear();
    entry.problem = None;
    entry.grabs.clear();
    entry.caster = None;
    entry.switches.clear();
    entry.add.clear();
    entry.cube_caster = None;
    entry.vertex_lit.clear();
    entry
}

fn first_material(
    parts: &mut [Part],
    (p, n, particle): (usize, usize, bool),
) -> &mut Option<usize> {
    let node = &mut parts[p].nodes[n];
    if particle {
        &mut node.particle.as_mut().unwrap().material
    } else {
        &mut node.renderers[0].materials[0]
    }
}
