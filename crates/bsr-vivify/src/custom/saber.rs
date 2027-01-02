use super::*;
use crate::pack::{SaberInfo, SaberTrail, SaberTrailKind, SchemeTint, TrailColor};

pub(super) const HANDS: [&str; 2] = ["LeftSaber", "RightSaber"];

pub(super) struct Hand {
    pub object: ObjRef,
    pub root: (Vec3, Quat, Vec3),
    /// the tints of a renderer's material slots
    pub tints: Vec<SlotTint>,
}

pub(super) struct SlotTint {
    pub renderer: ObjRef,
    pub slot: usize,
    pub tint: SchemeTint,
}

pub(super) struct Trail {
    pub material: Option<ObjRef>,
    pub bottom: Vec3,
    pub top: Vec3,
    pub kind: SaberTrailKind,
    pub tints: Option<Vec<SchemeTint>>,
}

pub(super) struct Saber {
    pub loader: Loader,
    pub name: String,
    pub author: String,
    pub hands: [Option<Hand>; 2],
    pub trails: [Vec<Trail>; 2],
    pub auxiliary: Option<ObjRef>,
    /// OnLevelStart's SetActive calls in order
    pub level_start: Vec<(ObjRef, bool)>,
}

pub(super) fn convert(bytes: &[u8], now: &dyn Fn() -> f64) -> Result<Vec<u8>, String> {
    let model = if is_zip(bytes) {
        if let Some(package) = saber2::open(bytes)? {
            return build(bytes, &package.bundle_bytes, &package.bundle, package.saber, now);
        }
        package(bytes, ModelKind::Saber)?
    } else {
        let bundle = parse(bytes, ModelKind::Saber)?;
        if !is_android(&bundle) {
            let saber = custom_sabers_lite(&bundle)?;
            return build(bytes, bytes, &bundle, saber, now);
        }
        legacy(bundle, bytes, ModelKind::Saber)?
    };
    let saber = custom_models(&model)?;
    build(bytes, &model.bundle_bytes, &model.bundle, saber, now)
}

/// CustomSabersLite (CustomLiteSaber, SaberInstanceSet): both hands at the saber's origin and
/// rotation with their own scale; the rest of the prefab stays where it was instantiated.
fn custom_sabers_lite(bundle: &AssetBundle) -> Result<Saber, String> {
    let root = load_asset(bundle, "_CustomSaber", class::GAME_OBJECT)
        .ok_or("the bundle has no _CustomSaber prefab")?;
    let prefab = Prefab::load(bundle, root).map_err(|e| e.to_string())?;
    let found = HANDS.map(|name| child(&prefab, 0, name));
    let world = matrices(&prefab, local(&prefab.nodes[0]));
    let mut saber = Saber {
        loader: Loader::CustomSabersLite,
        name: String::new(),
        author: String::new(),
        hands: [None, None],
        trails: [Vec::new(), Vec::new()],
        auxiliary: Some(root),
        level_start: Vec::new(),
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
    for (side, name) in HANDS.iter().enumerate() {
        let n = found[side].ok_or_else(|| format!("the _CustomSaber prefab has no {name}"))?;
        let scale = Vec3::from(prefab.nodes[n].scale);
        saber.trails[side] = lite_trails(bundle, &prefab, &world, n, scale);
        saber
            .level_start
            .extend(level_start(bundle, &prefab.nodes[n], "OnLevelStart"));
        saber.hands[side] = Some(Hand {
            object: prefab.nodes[n].game_object,
            root: (Vec3::ZERO, Quat::IDENTITY, scale),
            tints: Vec::new(),
        });
    }
    Ok(saber)
}

/// GetTrailsFromCustomSaber: every active CustomTrail with both points, Length / 30 · 0.4 s, no
/// white section (DisableWhiteTrail), saber A's or B's color unless CustomColor; the points'
/// prefab offsets from the hand become positions under the scaled hand.
fn lite_trails(
    bundle: &AssetBundle,
    prefab: &Prefab,
    world: &[Mat4],
    hand: usize,
    scale: Vec3,
) -> Vec<Trail> {
    let mut trails = Vec::new();
    for (i, node) in prefab.nodes.iter().enumerate() {
        if !descends(prefab, i, hand) || !active_in_hierarchy(prefab, i) {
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
                    .and_then(|t| transform_node(prefab, t))
                    .map(|n| offset(world, hand, n) * scale)
            };
            let (Some(bottom), Some(top)) = (point("PointStart"), point("PointEnd")) else {
                continue;
            };
            let length = value.get("Length").map_or(20, Value::as_i64);
            let duration = length as f32 / 30.0 * 0.4;
            if duration.abs() < 1e-6 {
                continue;
            }
            let color = |field: &str| value.get(field).map_or([1.0; 4], Value::color);
            trails.push(Trail {
                material: value
                    .get("TrailMaterial")
                    .and_then(|p| bundle.resolve(reference.0, p)),
                bottom,
                top,
                kind: SaberTrailKind {
                    duration,
                    white_section: 0.0,
                    color: match value.get("colorType").map_or(2, Value::as_i64) {
                        0 => TrailColor::Saber(0),
                        1 => TrailColor::Saber(1),
                        _ => TrailColor::Fixed(color("TrailColor")),
                    },
                    multiplier: color("MultiplierColor"),
                    uv_crop: None,
                },
                tints: None,
            });
        }
    }
    trails
}

/// SaberEventService.InitializeEventManager invokes the hand's OnLevelStart; only its
/// GameObject.SetActive calls are kept.
pub(super) fn level_start(
    bundle: &AssetBundle,
    hand: &crate::assets::PrefabNode,
    event: &str,
) -> Vec<(ObjRef, bool)> {
    let mut out = Vec::new();
    for &(kind, reference) in &hand.components {
        let Some((name, value)) = script(bundle, kind, reference) else {
            continue;
        };
        if name != "EventManager" {
            continue;
        }
        let Some(calls) = value.path(&format!("{event}.m_PersistentCalls.m_Calls")) else {
            continue;
        };
        for call in calls.as_array() {
            if call.int("m_CallState") == 0 || call.string("m_MethodName") != "SetActive" {
                continue;
            }
            let Some(target) = call
                .get("m_Target")
                .and_then(|p| bundle.resolve(reference.0, p))
                .filter(|&t| bundle.class_of(t) == class::GAME_OBJECT)
            else {
                continue;
            };
            let on = call
                .path("m_Arguments.m_BoolArgument")
                .is_some_and(|v| v.as_i64() != 0);
            out.push((target, on));
        }
    }
    out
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
            tints: Vec::new(),
        })
    });
    Ok(Saber {
        loader: Loader::CustomModels,
        name: model.name.clone(),
        author: model.author.clone(),
        hands,
        trails,
        auxiliary: None,
        level_start: Vec::new(),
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
/// default), uv y cropped at 0.98.
fn timed(color_type: i64, color: RgbaJson, multiplier: RgbaJson, length: i64) -> SaberTrailKind {
    let color = match color_type {
        0 => TrailColor::Saber(0),
        1 => TrailColor::Saber(1),
        _ => TrailColor::Fixed(color.array()),
    };
    SaberTrailKind {
        duration: length as f32 / 45.0,
        white_section: 0.0,
        color,
        multiplier: multiplier.array(),
        uv_crop: Some(0.98),
    }
}

pub(super) fn offset(world: &[Mat4], hand: usize, point: usize) -> Vec3 {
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
                            tints: None,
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
                tints: None,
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
    builder.universal = saber.loader == Loader::Saber2;
    for (side, hand) in saber.hands.iter().enumerate() {
        let Some(hand) = hand else { continue };
        let mut nodes = builder.prefab(hand.object);
        set_active(bundle, hand.object, &mut nodes, &saber.level_start);
        let Some(root) = nodes.first_mut() else {
            return Err(format!("{} could not be read", HANDS[side]));
        };
        root.position = hand.root.0.to_array();
        root.rotation = hand.root.1.to_array();
        root.scale = hand.root.2.to_array();
        visual_only(&mut nodes);
        tint_slots(&mut builder, hand, &mut nodes, &mut info.tints);
        if saber.trails[side].is_empty() && !can_draw(&nodes) {
            return Err(format!("{} has nothing to draw", HANDS[side]));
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
                tints: trail.tints,
            });
        }
    }
    if let Some(root) = saber.auxiliary {
        let mut auxiliary = builder.prefab(root);
        set_active(bundle, root, &mut auxiliary, &saber.level_start);
        let hands = nodes_of(
            bundle,
            root,
            saber.hands.iter().flatten().map(|hand| hand.object),
        );
        for i in 0..auxiliary.len() {
            let parent = auxiliary[i].parent;
            if hands.contains(&i) || parent.is_some_and(|p| !auxiliary[p].active) {
                auxiliary[i].active = false;
            }
        }
        visual_only(&mut auxiliary);
        if can_draw(&auxiliary)
            || auxiliary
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
            Loader::CustomSabersLite | Loader::Saber2 => {
                info.color_bindings.push((m, "_Color".into()))
            }
            Loader::CustomModels => color_bindings(&builder.out, m, &mut info.color_bindings),
        }
    }
    finish(builder, file, "saber", |out| out.saber = Some(info))
}

/// Something in `nodes` draws, now or once their Animators enable its renderers.
fn can_draw(nodes: &[Node]) -> bool {
    let animated = nodes.iter().any(|n| n.active && n.animator.is_some());
    nodes.iter().any(|n| {
        n.active
            && (n.particle.is_some()
                || n.renderers.iter().any(|r| {
                    (r.enabled || animated)
                        && (r.mesh.is_some() || r.skinned.is_some() || r.trail.is_some())
                }))
    })
}

/// `nodes` converted from `object`, in Prefab::load's order.
fn set_active(bundle: &AssetBundle, object: ObjRef, nodes: &mut [Node], calls: &[(ObjRef, bool)]) {
    if calls.is_empty() {
        return;
    }
    let Ok(source) = Prefab::load(bundle, object) else {
        return;
    };
    for &(target, on) in calls {
        if let Some(i) = source.nodes.iter().position(|n| n.game_object == target) {
            if let Some(node) = nodes.get_mut(i) {
                node.active = on;
            }
        }
    }
}

/// Where `objects` are in the nodes converted from `root`.
fn nodes_of(
    bundle: &AssetBundle,
    root: ObjRef,
    objects: impl Iterator<Item = ObjRef> + Clone,
) -> Vec<usize> {
    let Ok(source) = Prefab::load(bundle, root) else {
        return Vec::new();
    };
    source
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| objects.clone().any(|o| o == n.game_object))
        .map(|(i, _)| i)
        .collect()
}

/// A MaterialPropertyBlock belongs to one renderer slot, a pack's values to a material: the slot
/// gets a copy of its material.
fn tint_slots(
    builder: &mut Builder,
    hand: &Hand,
    nodes: &mut [Node],
    out: &mut Vec<(usize, SchemeTint)>,
) {
    if hand.tints.is_empty() {
        return;
    }
    let Ok(source) = Prefab::load(builder.win, hand.object) else {
        return;
    };
    let mut copies: std::collections::HashMap<(ObjRef, usize), usize> = Default::default();
    for SlotTint {
        renderer,
        slot,
        tint,
    } in &hand.tints
    {
        let Some((n, r)) = source.nodes.iter().enumerate().find_map(|(n, node)| {
            let r = node.renderers.iter().position(|r| r.reference == *renderer)?;
            Some((n, r))
        }) else {
            continue;
        };
        let Some(material) = nodes
            .get_mut(n)
            .and_then(|n| n.renderers.get_mut(r))
            .and_then(|r| r.materials.get_mut(*slot))
        else {
            continue;
        };
        let Some(original) = *material else { continue };
        let copy = *copies.entry((*renderer, *slot)).or_insert_with(|| {
            let entry = builder.out.materials[original].clone();
            builder.out.materials.push(entry);
            builder.out.materials.len() - 1
        });
        *material = Some(copy);
        out.push((copy, tint.clone()));
    }
}
