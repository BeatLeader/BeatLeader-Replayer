//! CustomSabers AssetBundles through the same prefab, material and DXBC/GLES converter as Vivify. Only serialized
//! visual assets and passive descriptor/trail fields are read; MonoBehaviours and UnityEvents never execute.

use crate::{
    assets::Prefab,
    class,
    pack::{SaberInfo, SaberTrail},
    scene::{finish_tables, Builder},
    AssetBundle, ObjRef,
};
use glam::{Mat4, Quat, Vec3};

fn script(bundle: &AssetBundle, reference: ObjRef) -> Option<(String, crate::Value)> {
    let value = bundle.read(reference).ok()?;
    let reference = value.get("m_Script").and_then(|p| bundle.resolve(reference.0, p))?;
    let name = bundle.read(reference).ok()?.s("m_ClassName").to_owned();
    Some((name, value))
}

fn local_points(prefab: &Prefab, bundle: &AssetBundle, file: usize, value: &crate::Value, field: &str) -> Option<[f32; 3]> {
    let reference = bundle.resolve(file, value.get(field)?)?;
    let index = prefab.nodes.iter().position(|n| n.components.iter().any(|(class, r)| *class == crate::class::TRANSFORM && *r == reference))?;
    let mut world = Vec::with_capacity(prefab.nodes.len());
    for (i, n) in prefab.nodes.iter().enumerate() {
        let local = Mat4::from_scale_rotation_translation(Vec3::from(n.scale), Quat::from_array(n.rotation), if i == 0 { Vec3::ZERO } else { Vec3::from(n.position) });
        world.push(n.parent.map_or(local, |p| world[p] * local));
    }
    Some(world[index].transform_point3(Vec3::ZERO).to_array())
}

pub fn convert(bytes: &[u8], now: &dyn Fn() -> f64) -> Result<Vec<u8>, String> {
    if bytes.len() > 64 << 20 {
        return Err("saber bundle exceeds 64 MiB".into());
    }
    let decoded = crate::bundle::Bundle::parse_nodes_limited(bytes, &crate::keep_drawable, 256 << 20).map_err(|e| format!("Saber bundle: {e}"))?;
    let bundle = AssetBundle::from_bundle(decoded, &crate::keep_drawable).map_err(|e| format!("Saber assets: {e}"))?;
    let mut candidates = Vec::new();
    for (name, file, path) in &bundle.container {
        let root = (*file, *path);
        if bundle.class_of(root) != class::GAME_OBJECT {
            continue;
        }
        if let Ok(prefab) = Prefab::load(&bundle, root) {
            let hand = |name: &str| prefab.nodes.iter().find(|n| n.name.eq_ignore_ascii_case(name)).map(|n| n.game_object);
            if let (Some(left), Some(right)) = (hand("LeftSaber"), hand("RightSaber")) {
                candidates.push((name.clone(), root, [left, right]));
            }
        }
    }
    candidates.sort_by_key(|(name, _, _)| (!name.to_ascii_lowercase().ends_with("_customsaber.prefab"), name.clone()));
    let (_, root, hands) = candidates.first().ok_or("bundle has no prefab with LeftSaber and RightSaber children")?;
    let mut info = SaberInfo { sides: ["custom-saber/left".into(), "custom-saber/right".into()], ..Default::default() };
    for (file, object) in bundle.objects().filter(|(_, o)| o.class_id == class::MONO_BEHAVIOUR) {
        info.scripts_ignored += 1;
        if let Some((name, value)) = script(&bundle, (file, object.path_id)) {
            if name == "SaberDescriptor" {
                info.name = value.s("SaberName").to_owned();
                info.author = value.s("AuthorName").to_owned();
            }
        }
    }
    // Some .saber bundles carry GLES programs beside D3D11. The ordinary Vivify fallback can read those from the
    // same bundle; no second file and no saber-specific shader source is needed.
    let mut builder = Builder::new(&bundle, Some(bytes), now);
    for (hand, &root) in hands.iter().enumerate() {
        let prefab = Prefab::load(&bundle, root).map_err(|e| e.to_string())?;
        let mut nodes = builder.prefab(root);
        if let Some(root) = nodes.first_mut() {
            root.position = [0.0; 3];
        }
        for node in &mut nodes {
            node.video = None;
            node.force_field = None;
            node.colliders.clear();
        }
        if !nodes.iter().any(|n| n.active && n.renderers.iter().any(|r| r.enabled && r.mesh.is_some())) {
            return Err(format!("{} has no renderable meshes", info.sides[hand]));
        }
        builder.out.prefabs.insert(info.sides[hand].clone(), nodes);
        for node in &prefab.nodes {
            for &(kind, reference) in &node.components {
                if kind != class::MONO_BEHAVIOUR {
                    continue;
                }
                let Some((name, value)) = script(&bundle, reference) else { continue };
                if name != "CustomTrail" || value.i("m_Enabled") == 0 {
                    continue;
                }
                let Some(material) = value.get("TrailMaterial").and_then(|p| bundle.resolve(reference.0, p)).and_then(|r| builder.material(r)) else { continue };
                let asset = format!("custom-saber/trail/{hand}");
                builder.out.material_names.insert(asset.clone(), material);
                info.trails[hand] = Some(SaberTrail {
                    material: asset,
                    bottom: local_points(&prefab, &bundle, reference.0, &value, "PointStart").unwrap_or([0.0; 3]),
                    top: local_points(&prefab, &bundle, reference.0, &value, "PointEnd").unwrap_or([0.0, 0.0, 1.0]),
                    duration: (value.get("Length").map_or(16.0, |v| v.as_f64() as f32) / 60.0).clamp(0.01, 1.0),
                });
            }
        }
    }
    // Auxiliary visual cameras can generate trail textures outside the hand subtrees. Keep that serialized scene,
    // with the hands disabled there so each model is still drawn exactly once under its recorded controller pose.
    let mut auxiliary = builder.prefab(*root);
    for i in 0..auxiliary.len() {
        let parent_off = auxiliary[i].parent.is_some_and(|p| !auxiliary[p].active);
        if matches!(auxiliary[i].name.to_ascii_lowercase().as_str(), "leftsaber" | "rightsaber") || parent_off {
            auxiliary[i].active = false;
        }
        auxiliary[i].video = None;
        auxiliary[i].force_field = None;
        auxiliary[i].colliders.clear();
    }
    if auxiliary.iter().any(|n| n.active && n.camera.as_ref().is_some_and(|c| c.target.is_some())) {
        let asset = "custom-saber/auxiliary".to_owned();
        builder.out.prefabs.insert(asset.clone(), auxiliary);
        info.auxiliary.push(asset);
    }
    for (index, material) in builder.out.materials.iter().enumerate() {
        let custom = material.floats.iter().any(|(name, v)| name.eq_ignore_ascii_case("_CustomColors") && *v > 0.0)
            || material.keywords.iter().any(|k| k.replace('_', "").eq_ignore_ascii_case("customcolorson"));
        if custom {
            info.color_bindings.push((index, "_Color".into()));
        }
        if let Some(shader) = material.shader.and_then(|i| builder.out.shaders.get(i)) {
            for prop in &shader.props {
                if matches!(prop.name.as_str(), "_SaberColor" | "_CustomColor") {
                    info.color_bindings.push((index, prop.name.clone()));
                }
            }
        }
    }
    builder.resolve_casters();
    finish_tables(&mut builder.out);
    if builder.out.stats.materials_drawn == 0 {
        return Err(format!("no saber shaders could be translated: {}", builder.out.log.join("; ")));
    }
    builder.out.saber = Some(info);
    builder.out.windows_crc = Some(crate::crc32(bytes));
    let Builder { out, writer, .. } = builder;
    Ok(writer.finish(&out))
}
