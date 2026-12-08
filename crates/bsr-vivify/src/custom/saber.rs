use super::*;
use crate::pack::{SaberInfo, SaberTrail, SaberTrailKind, TrailColor};

const HANDS: [&str; 2] = ["LeftSaber", "RightSaber"];

struct Hand {
    object: ObjRef,
    root: (Vec3, Quat, Vec3),
}

struct Trail {
    material: Option<ObjRef>,
    bottom: Vec3,
    top: Vec3,
    kind: SaberTrailKind,
}

struct Saber {
    loader: Loader,
    name: String,
    author: String,
    hands: [Option<Hand>; 2],
    trails: [Vec<Trail>; 2],
    auxiliary: Option<ObjRef>,
}

pub(super) fn convert(bytes: &[u8], now: &dyn Fn() -> f64) -> Result<Vec<u8>, String> {
    let model = if is_zip(bytes) {
        package(bytes, ModelKind::Saber)?
    } else {
        let bundle = parse(bytes, ModelKind::Saber)?;
        if !is_android(&bundle) {
            let saber = saber_factory(&bundle)?;
            return build(bytes, bytes, &bundle, saber, now);
        }
        legacy(bundle, bytes, ModelKind::Saber)?
    };
    let saber = custom_models(&model)?;
    build(bytes, &model.bundle_bytes, &model.bundle, saber, now)
}

/// SaberFactory: a missing RightSaber mirrors the left.
fn saber_factory(bundle: &AssetBundle) -> Result<Saber, String> {
    let root = load_asset(bundle, "_CustomSaber", class::GAME_OBJECT)
        .ok_or("the bundle has no _CustomSaber prefab")?;
    let prefab = Prefab::load(bundle, root).map_err(|e| e.to_string())?;
    let left = child(&prefab, 0, HANDS[0]).ok_or("the _CustomSaber prefab has no LeftSaber")?;
    let right = child(&prefab, 0, HANDS[1]);
    let at = |i: usize| {
        (
            Vec3::ZERO,
            Quat::IDENTITY,
            Vec3::from(prefab.nodes[i].scale),
        )
    };
    let hands = [
        Hand {
            object: prefab.nodes[left].game_object,
            root: at(left),
        },
        match right {
            Some(r) => Hand {
                object: prefab.nodes[r].game_object,
                root: at(r),
            },
            None => Hand {
                object: prefab.nodes[left].game_object,
                root: (
                    Vec3::ZERO,
                    Quat::from_array(prefab.nodes[left].rotation),
                    Vec3::new(-1.0, 1.0, 1.0),
                ),
            },
        },
    ];
    let mut saber = Saber {
        loader: Loader::SaberFactory,
        name: String::new(),
        author: String::new(),
        hands: [None, None],
        trails: [Vec::new(), Vec::new()],
        auxiliary: Some(root),
    };
    for &(kind, reference) in &prefab.nodes[0].components {
        if let Some(("SaberDescriptor", value)) = script(bundle, kind, reference)
            .as_ref()
            .map(|(n, v)| (n.as_str(), v))
        {
            saber.name = value.string("SaberName").to_owned();
            saber.author = value.string("AuthorName").to_owned();
        }
    }
    for (side, hand) in hands.into_iter().enumerate() {
        saber.trails[side] = factory_trails(bundle, &hand)?;
        saber.hands[side] = Some(hand);
    }
    Ok(saber)
}

/// SaberFactory's trails: the active CustomTrails with both points, by PointEnd z, highest first;
/// without a material SaberFactory draws its fallback (the game's material, 15 frames) instead of
/// any.
fn factory_trails(bundle: &AssetBundle, hand: &Hand) -> Result<Vec<Trail>, String> {
    let prefab = Prefab::load(bundle, hand.object).map_err(|e| e.to_string())?;
    let world = matrices(
        &prefab,
        Mat4::from_scale_rotation_translation(hand.root.2, hand.root.1, hand.root.0),
    );
    let mut found = Vec::new();
    for (i, node) in prefab.nodes.iter().enumerate() {
        if !active_in_hierarchy(&prefab, i) {
            continue;
        }
        for &(kind, reference) in &node.components {
            let Some((name, value)) = script(bundle, kind, reference) else {
                continue;
            };
            if name != "CustomTrail" {
                continue;
            }
            let point = |field: &str| {
                value
                    .get(field)
                    .and_then(|p| bundle.resolve(reference.0, p))
                    .and_then(|t| transform_node(&prefab, t))
                    .map(|n| world[n].w_axis.truncate())
            };
            let (Some(start), Some(end)) = (point("PointStart"), point("PointEnd")) else {
                continue;
            };
            let material = value
                .get("TrailMaterial")
                .and_then(|p| bundle.resolve(reference.0, p));
            found.push((
                end.z,
                Trail {
                    material,
                    bottom: start,
                    top: end,
                    kind: frames(value.int("Length"), 60, 0.0),
                },
            ));
        }
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut trails: Vec<Trail> = found.into_iter().map(|(_, t)| t).collect();
    if trails.first().is_none_or(|t| t.material.is_none()) {
        return Ok(vec![Trail {
            material: None,
            bottom: Vec3::ZERO,
            top: Vec3::Z,
            kind: frames(15, 70, 0.02),
        }]);
    }
    if let SaberTrailKind::Frames { granularity, .. } = &mut trails[0].kind {
        *granularity = 70;
    }
    trails.retain(|t| {
        t.material.is_some()
            && matches!(t.kind, SaberTrailKind::Frames { length, .. } if length >= 1)
    });
    Ok(trails)
}

fn frames(length: i64, granularity: u32, white_step: f32) -> SaberTrailKind {
    SaberTrailKind::Frames {
        length: length.clamp(0, 4096) as u32,
        granularity,
        white_step,
    }
}

/// CustomModels: `_Whacker` (legacy `_CustomSaber`) hands at unit scale (a missing hand keeps the
/// game's saber).
fn custom_models(model: &Model) -> Result<Saber, String> {
    let (bundle, legacy) = (&model.bundle, model.legacy);
    let object = if legacy { "_CustomSaber" } else { "_Whacker" };
    let prefab = root_prefab(bundle, object)?;
    let found = HANDS.map(|n| child(&prefab, 0, n));
    if found.iter().all(Option::is_none) {
        return Err(format!(
            "the {object} prefab has no LeftSaber or RightSaber"
        ));
    }
    let world = matrices(&prefab, local(&prefab.nodes[0]));
    let mut trails = [Vec::new(), Vec::new()];
    if model.flag("hasTrail") {
        if legacy {
            legacy_trails(bundle, &prefab, &world, found, &mut trails);
        } else {
            text_trails(bundle, &prefab, &world, found, &mut trails);
        }
    }
    let hands = found.map(|n| {
        n.map(|n| Hand {
            object: prefab.nodes[n].game_object,
            root: (Vec3::ZERO, Quat::IDENTITY, Vec3::ONE),
        })
    });
    Ok(Saber {
        loader: Loader::CustomModels,
        name: model.name.clone(),
        author: model.author.clone(),
        hands,
        trails,
        auxiliary: None,
    })
}

#[derive(serde::Deserialize)]
struct TrailInfo {
    #[serde(rename = "trailId")]
    id: i64,
    #[serde(rename = "colorType")]
    color_type: i64,
    #[serde(rename = "trailColor")]
    color: RgbaJson,
    #[serde(rename = "multiplierColor")]
    multiplier: RgbaJson,
    length: i64,
    #[serde(rename = "whiteStep")]
    #[allow(dead_code)]
    white_step: f32,
}

#[derive(serde::Deserialize)]
struct LegacyTrail {
    name: String,
    #[serde(flatten)]
    info: LegacyTrailInfo,
}

#[derive(serde::Deserialize)]
struct LegacyTrailInfo {
    #[serde(rename = "colorType")]
    color_type: i64,
    #[serde(rename = "trailColor")]
    color: RgbaJson,
    #[serde(rename = "multiplierColor")]
    multiplier: RgbaJson,
    length: i64,
    #[serde(rename = "whiteStep")]
    #[allow(dead_code)]
    white_step: f32,
}

#[derive(serde::Deserialize, Clone, Copy)]
struct RgbaJson {
    r: f32,
    g: f32,
    b: f32,
    a: f32,
}

impl RgbaJson {
    fn array(self) -> [f32; 4] {
        [self.r, self.g, self.b, self.a]
    }
}

/// CustomSaberTrail: length / 45 seconds (the default length setting), no white section (off by
/// default).
fn timed(color_type: i64, color: RgbaJson, multiplier: RgbaJson, length: i64) -> SaberTrailKind {
    let color = match color_type {
        0 => TrailColor::Saber(0),
        1 => TrailColor::Saber(1),
        _ => TrailColor::Fixed(color.array()),
    };
    SaberTrailKind::Timed {
        duration: length as f32 / 45.0,
        white_section: 0.0,
        color,
        multiplier: multiplier.array(),
    }
}

fn offset(world: &[Mat4], hand: usize, point: usize) -> Vec3 {
    world[point].w_axis.truncate() - world[hand].w_axis.truncate()
}

/// The mod fails on a trail without a MeshRenderer.
fn mesh_material(prefab: &Prefab, n: usize) -> Option<Option<ObjRef>> {
    prefab.nodes[n]
        .renderers
        .iter()
        .find(|r| matches!(r.kind, crate::assets::RendererKind::Mesh))
        .map(|r| r.materials.first().copied().flatten())
}

/// CustomModels' FindTrails: every Text (inactive too) under a hand holds JSON: a TrailInfo on the
/// node whose MeshRenderer has the material, or a {trailId, isTop} marker on a point. Ids are
/// unique across both hands.
fn text_trails(
    bundle: &AssetBundle,
    prefab: &Prefab,
    world: &[Mat4],
    hands: [Option<usize>; 2],
    out: &mut [Vec<Trail>; 2],
) {
    let mut ids = std::collections::HashSet::new();
    for (side, hand) in hands.into_iter().enumerate() {
        let Some(hand) = hand else { continue };
        let mut infos: Vec<(usize, TrailInfo)> = Vec::new();
        let mut points: std::collections::HashMap<i64, (Option<usize>, Option<usize>)> =
            Default::default();
        for (i, node) in prefab
            .nodes
            .iter()
            .enumerate()
            .filter(|(i, _)| descends(prefab, *i, hand))
        {
            for &(kind, reference) in &node.components {
                let Some((name, value)) = script(bundle, kind, reference) else {
                    continue;
                };
                if name != "Text" {
                    continue;
                }
                let json = value.string("m_Text");
                if json.contains("\"trailColor\"") {
                    if let Ok(info) = serde_json::from_str::<TrailInfo>(json) {
                        infos.push((i, info));
                    }
                } else if json.contains("\"isTop\"") {
                    let Ok(marker) = serde_json::from_str::<Json>(json) else {
                        continue;
                    };
                    let (Some(id), Some(top)) =
                        (marker["trailId"].as_i64(), marker["isTop"].as_bool())
                    else {
                        continue;
                    };
                    let entry = points.entry(id).or_default();
                    if top {
                        entry.0 = Some(i);
                    } else {
                        entry.1 = Some(i);
                    }
                }
            }
        }
        for (node, info) in infos {
            if let Some(&(Some(top), Some(bottom))) = points.get(&info.id) {
                if !ids.contains(&info.id) {
                    if let Some(material) = mesh_material(prefab, node) {
                        out[side].push(Trail {
                            material,
                            bottom: offset(world, hand, bottom),
                            top: offset(world, hand, top),
                            kind: timed(info.color_type, info.color, info.multiplier, info.length),
                        });
                    }
                }
            }
            ids.insert(info.id);
        }
    }
}

/// CustomModels' FindLegacyTrails: the config's leftTrails / rightTrails name transforms with
/// TrailEnd (top) and TrailStart (bottom) children.
fn legacy_trails(
    bundle: &AssetBundle,
    prefab: &Prefab,
    world: &[Mat4],
    hands: [Option<usize>; 2],
    out: &mut [Vec<Trail>; 2],
) {
    let Some(config) =
        text_asset(bundle, "config").and_then(|t| serde_json::from_str::<Json>(&t).ok())
    else {
        return;
    };
    let list = |key: &str| -> Option<Vec<LegacyTrail>> {
        config
            .get(key)
            .map_or(Some(Vec::new()), |v| serde_json::from_value(v.clone()).ok())
    };
    let (Some(left), Some(right)) = (list("leftTrails"), list("rightTrails")) else {
        return;
    };
    for (side, trails) in [left, right].into_iter().enumerate() {
        let Some(hand) = hands[side] else { continue };
        for trail in trails {
            let Some(node) = find_path(prefab, hand, &trail.name) else {
                continue;
            };
            let (Some(top), Some(bottom)) = (
                find_path(prefab, node, "TrailEnd"),
                find_path(prefab, node, "TrailStart"),
            ) else {
                continue;
            };
            let Some(material) = mesh_material(prefab, node) else {
                continue;
            };
            let i = &trail.info;
            out[side].push(Trail {
                material,
                bottom: offset(world, hand, bottom),
                top: offset(world, hand, top),
                kind: timed(i.color_type, i.color, i.multiplier, i.length),
            });
        }
    }
}

fn build(
    file: &[u8],
    bundle_bytes: &[u8],
    bundle: &AssetBundle,
    saber: Saber,
    now: &dyn Fn() -> f64,
) -> Result<Vec<u8>, String> {
    let mut info = SaberInfo {
        name: saber.name,
        author: saber.author,
        scripts_ignored: scripts(bundle),
        ..Default::default()
    };
    // Android bundles hold GLES programs only; Windows bundles fall back to GLES programs they also
    // carry.
    let mut builder = Builder::new(bundle, Some(bundle_bytes), now);
    for (side, hand) in saber.hands.iter().enumerate() {
        let Some(hand) = hand else { continue };
        let mut nodes = builder.prefab(hand.object);
        let Some(root) = nodes.first_mut() else {
            return Err(format!("{} could not be read", HANDS[side]));
        };
        root.position = hand.root.0.to_array();
        root.rotation = hand.root.1.to_array();
        root.scale = hand.root.2.to_array();
        visual_only(&mut nodes);
        if !nodes
            .iter()
            .any(|n| n.active && n.renderers.iter().any(|r| r.enabled && r.mesh.is_some()))
        {
            return Err(format!("{} has no renderable meshes", HANDS[side]));
        }
        let asset = format!("custom-saber/{}", if side == 0 { "left" } else { "right" });
        builder.out.prefabs.insert(asset.clone(), nodes);
        info.sides[side] = Some(asset);
    }
    for (side, trails) in saber.trails.into_iter().enumerate() {
        for (k, trail) in trails.into_iter().enumerate() {
            let material = match trail.material {
                Some(reference) => {
                    let Some(m) = builder.material(reference) else {
                        continue;
                    };
                    let asset = format!("custom-saber/trail/{side}/{k}");
                    builder.out.material_names.insert(asset.clone(), m);
                    Some(asset)
                }
                None => None,
            };
            info.trails[side].push(SaberTrail {
                material,
                bottom: trail.bottom.to_array(),
                top: trail.top.to_array(),
                kind: trail.kind,
            });
        }
    }
    // SaberFactory instantiates the whole prefab with the hands off; whether the rest shows in the
    // game is unverified (kept for cameras rendering trail textures).
    if let Some(root) = saber.auxiliary {
        let mut auxiliary = builder.prefab(root);
        for i in 0..auxiliary.len() {
            let parent = auxiliary[i].parent;
            if parent == Some(0) && HANDS.contains(&auxiliary[i].name.as_str())
                || parent.is_some_and(|p| !auxiliary[p].active)
            {
                auxiliary[i].active = false;
            }
        }
        visual_only(&mut auxiliary);
        if auxiliary
            .iter()
            .any(|n| n.active && n.camera.as_ref().is_some_and(|c| c.target.is_some()))
        {
            let asset = "custom-saber/auxiliary".to_owned();
            builder.out.prefabs.insert(asset.clone(), auxiliary);
            info.auxiliary.push(asset);
        }
    }
    for m in 0..builder.out.materials.len() {
        if !colorable(&builder.out, m, saber.loader) {
            continue;
        }
        match saber.loader {
            Loader::SaberFactory => info.color_bindings.push((m, "_Color".into())),
            Loader::CustomModels => color_bindings(&builder.out, m, &mut info.color_bindings),
        }
    }
    finish(builder, file, "saber", |out| out.saber = Some(info))
}
