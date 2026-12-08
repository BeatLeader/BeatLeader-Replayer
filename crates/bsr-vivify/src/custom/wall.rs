//! InitWall copies the `_Box` (legacy `_CustomWall`) prefab's Core and Frame meshes and materials
//! onto the game's wall parts.

use super::*;
use crate::pack::{MeshRef, WallInfo};

enum Part {
    Game,
    Hidden,
    Custom(Vec<Node>),
}

pub(super) fn convert(bytes: &[u8], now: &dyn Fn() -> f64) -> Result<Vec<u8>, String> {
    let model = open(bytes, ModelKind::Wall)?;
    let prefab = root_prefab(
        &model.bundle,
        if model.legacy { "_CustomWall" } else { "_Box" },
    )?;
    let mut builder = Builder::new(&model.bundle, Some(&model.bundle_bytes), now);
    let mut info = WallInfo {
        name: model.name.clone(),
        author: model.author.clone(),
        scripts_ignored: scripts(&model.bundle),
        ..Default::default()
    };
    let flag = |key: &str| model.flag(key);
    if flag("disableFrame") {
        info.disable_frame = true;
    } else {
        info.disable_fake_glow = flag("disableFakeGlow");
        match part(
            &mut builder,
            &prefab,
            "Frame",
            "wall_frame",
            flag("replaceFrameMesh"),
            flag("replaceFrameMaterial"),
        )? {
            Part::Game => {}
            Part::Hidden => info.disable_frame = true,
            Part::Custom(nodes) => {
                builder
                    .out
                    .prefabs
                    .insert("custom-wall/frame".into(), nodes);
                info.frame = Some("custom-wall/frame".into());
            }
        }
    }
    if flag("disableCore") {
        info.disable_core = true;
    } else {
        match part(
            &mut builder,
            &prefab,
            "Core",
            "wall_core",
            flag("replaceCoreMesh"),
            flag("replaceCoreMaterial"),
        )? {
            Part::Game => {}
            Part::Hidden => info.disable_core = true,
            Part::Custom(nodes) => {
                builder.out.prefabs.insert("custom-wall/core".into(), nodes);
                info.core = Some("custom-wall/core".into());
            }
        }
    }
    // ColorVisuals.SetColor(obstaclesColor, black)
    for m in 0..builder.out.materials.len() {
        if colorable(&builder.out, m, Loader::CustomModels) {
            color_bindings(&builder.out, m, &mut info.color_bindings);
        }
    }
    finish(builder, bytes, "wall", |out| out.wall = Some(info))
}

/// SetMesh / SetMaterial from the model's `name` child; the mod fails without materials.
fn part(
    builder: &mut Builder,
    prefab: &Prefab,
    name: &str,
    game_mesh: &str,
    replace_mesh: bool,
    replace_material: bool,
) -> Result<Part, String> {
    if !replace_mesh && !replace_material {
        return Ok(Part::Game);
    }
    let found = child(prefab, 0, name);
    let renderer = found.and_then(|n| {
        prefab.nodes[n]
            .renderers
            .iter()
            .find(|r| matches!(r.kind, crate::assets::RendererKind::Mesh))
    });
    if replace_mesh && renderer.is_none_or(|r| r.mesh.is_none() && r.builtin_mesh.is_none()) {
        return Ok(Part::Hidden);
    }
    if !replace_material {
        builder.out.log.push(format!(
            "the wall's {name} mesh with the game's material is not drawn: the game's {name} stays"
        ));
        return Ok(Part::Game);
    }
    let n = found.ok_or_else(|| format!("the wall model has no {name} to take materials from"))?;
    let mut nodes = builder.prefab(prefab.nodes[n].game_object);
    if nodes.is_empty() {
        return Err(format!(
            "the wall's {name} could not be read: {}",
            builder.out.log.join("; ")
        ));
    }
    nodes.truncate(1);
    let node = &mut nodes[0];
    node.position = [0.0; 3];
    node.rotation = [0.0, 0.0, 0.0, 1.0];
    node.scale = [1.0; 3];
    node.active = true;
    node.animator = None;
    node.particle = None;
    node.lights.clear();
    node.camera = None;
    node.probe = None;
    let renderer = node
        .renderers
        .iter()
        .position(|r| r.kind == "mesh")
        .ok_or_else(|| format!("the wall's {name} has no MeshRenderer"))?;
    let mut r = node.renderers.swap_remove(renderer);
    node.renderers.clear();
    r.enabled = true;
    if !replace_mesh {
        r.mesh = Some(MeshRef::Game(game_mesh.to_owned()));
    }
    node.renderers.push(r);
    visual_only(&mut nodes);
    Ok(Part::Custom(nodes))
}
