//! Custom saber files through Vivify's prefab, material and DXBC/GLES-to-WGSL converter, read the way their mods read
//! them: SaberFactory's .saber bundles, CustomModels' .whacker zips and its legacy .qsaber bundles. Only serialized
//! visual assets and passive descriptor, trail and text fields are read; MonoBehaviours and UnityEvents never execute.

use crate::{
    assets::Prefab,
    class,
    pack::{NodeT, PackTables, SaberInfo, SaberTrail, SaberTrailKind, TrailColor},
    scene::{finish_tables, Builder},
    AssetBundle, ObjRef, Value,
};
use glam::{Mat4, Quat, Vec3};
use serde_json::Value as Json;

const MAX_FILE: usize = 64 << 20;
const MAX_BUNDLE: usize = 256 << 20;
/// BuildTarget.Android: the platform of CustomModels' Quest bundles.
const ANDROID: i32 = 13;
const HANDS: [&str; 2] = ["LeftSaber", "RightSaber"];

/// The mod whose rules a file follows.
#[derive(Clone, Copy, PartialEq)]
enum Loader {
    SaberFactory,
    CustomModels,
}

/// A hand's model: its GameObject and the transform the mod gives the instance's root.
struct Hand {
    object: ObjRef,
    root: (Vec3, Quat, Vec3),
}

/// A trail before its material is converted; points in the saber's space.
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
    /// SaberFactory instantiates the whole prefab with the hands switched off.
    auxiliary: Option<ObjRef>,
}

pub fn convert(bytes: &[u8], now: &dyn Fn() -> f64) -> Result<Vec<u8>, String> {
    if bytes.len() > MAX_FILE {
        return Err("saber file exceeds 64 MiB".into());
    }
    if bytes.starts_with(b"PK\x03\x04") {
        return whacker(bytes, now);
    }
    let bundle = parse(bytes)?;
    let saber = if bundle.files.first().is_some_and(|(_, f)| f.target_platform == ANDROID) { qsaber(&bundle)? } else { saber_factory(&bundle)? };
    build(bytes, bytes, &bundle, saber, now)
}

fn parse(bytes: &[u8]) -> Result<AssetBundle, String> {
    let decoded = crate::bundle::Bundle::parse_nodes_limited(bytes, &crate::keep_drawable, MAX_BUNDLE).map_err(|e| format!("Saber bundle: {e}"))?;
    AssetBundle::from_bundle(decoded, &crate::keep_drawable).map_err(|e| format!("Saber assets: {e}"))
}

/// CustomModels' .whacker: package.json and the Android bundle it names.
fn whacker(bytes: &[u8], now: &dyn Fn() -> f64) -> Result<Vec<u8>, String> {
    let entry = |name: &str| match bsr_format::zip::read_zip_entry(bytes, name, MAX_BUNDLE) {
        Ok(Some(e)) if !e.crc_ok => Err(format!("Saber zip: {name} fails its checksum")),
        other => other.map_err(|e| format!("Saber zip: {e}")),
    };
    let package = entry("package.json")?.ok_or("the .whacker has no package.json")?;
    let manifest: Json = serde_json::from_slice(&package.data).map_err(|e| format!("package.json: {e}"))?;
    let file = manifest["androidFileName"].as_str().ok_or("package.json has no androidFileName")?;
    let config = manifest.get("config").filter(|c| c.is_object()).ok_or("package.json has no saber config")?;
    let flag = |key: &str| config[key].as_bool().unwrap_or(false);
    let inner = entry(file)?.ok_or_else(|| format!("the .whacker has no {file}"))?.data;
    let bundle = parse(&inner)?;
    let descriptor = &manifest["descriptor"];
    let text = |key: &str| descriptor[key].as_str().unwrap_or_default().to_owned();
    let saber = custom_models(&bundle, text("objectName"), text("author"), flag("isLegacy"), flag("hasTrail"))?;
    build(bytes, &inner, &bundle, saber, now)
}

/// A legacy Qosmetics .qsaber, as CustomModels converts it: its "descriptor" and "config" text assets.
fn qsaber(bundle: &AssetBundle) -> Result<Saber, String> {
    let (name, author) = match text_asset(bundle, "descriptor") {
        Some(text) => {
            let d: Json = serde_json::from_str(&text).map_err(|e| format!("legacy descriptor: {e}"))?;
            (d["objectName"].as_str().unwrap_or_default().to_owned(), d["authorName"].as_str().unwrap_or_default().to_owned())
        }
        None => Default::default(),
    };
    let config = text_asset(bundle, "config").and_then(|text| serde_json::from_str::<Json>(&text).ok());
    let has_trail = config.as_ref().and_then(|c| c["hasCustomTrails"].as_bool()).unwrap_or(false);
    custom_models(bundle, name, author, true, has_trail)
}

/// SaberFactory: the `_CustomSaber` prefab's LeftSaber and RightSaber (a missing RightSaber mirrors the left), its
/// SaberDescriptor and the CustomTrails.
fn saber_factory(bundle: &AssetBundle) -> Result<Saber, String> {
    let root = load_asset(bundle, "_CustomSaber", class::GAME_OBJECT).ok_or("the bundle has no _CustomSaber prefab")?;
    let prefab = Prefab::load(bundle, root).map_err(|e| e.to_string())?;
    let left = child(&prefab, 0, HANDS[0]).ok_or("the _CustomSaber prefab has no LeftSaber")?;
    let right = child(&prefab, 0, HANDS[1]);
    let at = |i: usize| (Vec3::ZERO, Quat::IDENTITY, Vec3::from(prefab.nodes[i].scale));
    let hands = [
        Hand { object: prefab.nodes[left].game_object, root: at(left) },
        match right {
            Some(r) => Hand { object: prefab.nodes[r].game_object, root: at(r) },
            None => Hand { object: prefab.nodes[left].game_object, root: (Vec3::ZERO, Quat::from_array(prefab.nodes[left].rotation), Vec3::new(-1.0, 1.0, 1.0)) },
        },
    ];
    let mut saber = Saber { loader: Loader::SaberFactory, name: String::new(), author: String::new(), hands: [None, None], trails: [Vec::new(), Vec::new()], auxiliary: Some(root) };
    for &(kind, reference) in &prefab.nodes[0].components {
        if let Some(("SaberDescriptor", value)) = script(bundle, kind, reference).as_ref().map(|(n, v)| (n.as_str(), v)) {
            saber.name = value.s("SaberName").to_owned();
            saber.author = value.s("AuthorName").to_owned();
        }
    }
    for (side, hand) in hands.into_iter().enumerate() {
        saber.trails[side] = factory_trails(bundle, &hand)?;
        saber.hands[side] = Some(hand);
    }
    Ok(saber)
}

/// SaberFactory's trails on an instance of the hand: its active CustomTrails with both points, by PointEnd z, highest
/// first. The first is the main trail; without a material there is no trail data and SaberFactory draws its fallback
/// (the game's material, 15 frames) instead of any.
fn factory_trails(bundle: &AssetBundle, hand: &Hand) -> Result<Vec<Trail>, String> {
    let prefab = Prefab::load(bundle, hand.object).map_err(|e| e.to_string())?;
    let world = matrices(&prefab, Mat4::from_scale_rotation_translation(hand.root.2, hand.root.1, hand.root.0));
    let mut found = Vec::new();
    for (i, node) in prefab.nodes.iter().enumerate() {
        if !active_in_hierarchy(&prefab, i) {
            continue;
        }
        for &(kind, reference) in &node.components {
            let Some((name, value)) = script(bundle, kind, reference) else { continue };
            if name != "CustomTrail" {
                continue;
            }
            let point = |field: &str| value.get(field).and_then(|p| bundle.resolve(reference.0, p)).and_then(|t| transform_node(&prefab, t)).map(|n| world[n].w_axis.truncate());
            let (Some(start), Some(end)) = (point("PointStart"), point("PointEnd")) else { continue };
            let material = value.get("TrailMaterial").and_then(|p| bundle.resolve(reference.0, p));
            found.push((end.z, Trail { material, bottom: start, top: end, kind: frames(value.i("Length"), 60, 0.0) }));
        }
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut trails: Vec<Trail> = found.into_iter().map(|(_, t)| t).collect();
    if trails.first().is_none_or(|t| t.material.is_none()) {
        return Ok(vec![Trail { material: None, bottom: Vec3::ZERO, top: Vec3::Z, kind: frames(15, 70, 0.02) }]);
    }
    if let SaberTrailKind::Frames { granularity, .. } = &mut trails[0].kind {
        *granularity = 70;
    }
    trails.retain(|t| t.material.is_some() && matches!(t.kind, SaberTrailKind::Frames { length, .. } if length >= 1));
    Ok(trails)
}

fn frames(length: i64, granularity: u32, white_step: f32) -> SaberTrailKind {
    SaberTrailKind::Frames { length: length.clamp(0, 4096) as u32, granularity, white_step }
}

/// CustomModels: the `_Whacker` (legacy: `_CustomSaber`) prefab's LeftSaber and RightSaber at unit scale (a missing
/// hand keeps the game's saber) and, when the config has trails, the trails its text components describe (legacy: the
/// config's named transforms).
fn custom_models(bundle: &AssetBundle, name: String, author: String, legacy: bool, has_trail: bool) -> Result<Saber, String> {
    let object = if legacy { "_CustomSaber" } else { "_Whacker" };
    let root = load_asset(bundle, object, class::GAME_OBJECT).ok_or_else(|| format!("the bundle has no {object} prefab"))?;
    let prefab = Prefab::load(bundle, root).map_err(|e| e.to_string())?;
    let found = HANDS.map(|n| child(&prefab, 0, n));
    if found.iter().all(Option::is_none) {
        return Err(format!("the {object} prefab has no LeftSaber or RightSaber"));
    }
    let world = matrices(&prefab, local(&prefab.nodes[0]));
    let mut trails = [Vec::new(), Vec::new()];
    if has_trail {
        if legacy {
            legacy_trails(bundle, &prefab, &world, found, &mut trails);
        } else {
            text_trails(bundle, &prefab, &world, found, &mut trails);
        }
    }
    let hands = found.map(|n| n.map(|n| Hand { object: prefab.nodes[n].game_object, root: (Vec3::ZERO, Quat::IDENTITY, Vec3::ONE) }));
    Ok(Saber { loader: Loader::CustomModels, name, author, hands, trails, auxiliary: None })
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

/// CustomSaberTrail: length / 45 seconds (the default trail length setting), no white section (the white step
/// setting is off by default).
fn timed(color_type: i64, color: RgbaJson, multiplier: RgbaJson, length: i64) -> SaberTrailKind {
    let color = match color_type {
        0 => TrailColor::Saber(0),
        1 => TrailColor::Saber(1),
        _ => TrailColor::Fixed(color.array()),
    };
    SaberTrailKind::Timed { duration: length as f32 / 45.0, white_section: 0.0, color, multiplier: multiplier.array() }
}

/// CustomModels' trail points: their offsets from the hand in the prefab, unrotated, under the unrotated instance.
fn offset(world: &[Mat4], hand: usize, point: usize) -> Vec3 {
    world[point].w_axis.truncate() - world[hand].w_axis.truncate()
}

/// The first material of the MeshRenderer on node `n` (Some(None): none, the game's trail material). None without a
/// MeshRenderer (the mod fails on that trail).
fn mesh_material(prefab: &Prefab, n: usize) -> Option<Option<ObjRef>> {
    prefab.nodes[n].renderers.iter().find(|r| matches!(r.kind, crate::assets::RendererKind::Mesh)).map(|r| r.materials.first().copied().flatten())
}

/// CustomModels' FindTrails: every Text (inactive too) under a hand holds JSON, a TrailInfo on the node whose
/// MeshRenderer has the material, or a {trailId, isTop} marker on a point. Trail ids are unique across both hands.
fn text_trails(bundle: &AssetBundle, prefab: &Prefab, world: &[Mat4], hands: [Option<usize>; 2], out: &mut [Vec<Trail>; 2]) {
    let mut ids = std::collections::HashSet::new();
    for (side, hand) in hands.into_iter().enumerate() {
        let Some(hand) = hand else { continue };
        let mut infos: Vec<(usize, TrailInfo)> = Vec::new();
        let mut points: std::collections::HashMap<i64, (Option<usize>, Option<usize>)> = Default::default();
        for (i, node) in prefab.nodes.iter().enumerate().filter(|(i, _)| descends(prefab, *i, hand)) {
            for &(kind, reference) in &node.components {
                let Some((name, value)) = script(bundle, kind, reference) else { continue };
                if name != "Text" {
                    continue;
                }
                let json = value.s("m_Text");
                if json.contains("\"trailColor\"") {
                    if let Ok(info) = serde_json::from_str::<TrailInfo>(json) {
                        infos.push((i, info));
                    }
                } else if json.contains("\"isTop\"") {
                    let Ok(marker) = serde_json::from_str::<Json>(json) else { continue };
                    let (Some(id), Some(top)) = (marker["trailId"].as_i64(), marker["isTop"].as_bool()) else { continue };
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
                        out[side].push(Trail { material, bottom: offset(world, hand, bottom), top: offset(world, hand, top), kind: timed(info.color_type, info.color, info.multiplier, info.length) });
                    }
                }
            }
            ids.insert(info.id);
        }
    }
}

/// CustomModels' FindLegacyTrails: the config's leftTrails / rightTrails name transforms under the hands, each with
/// TrailEnd (top) and TrailStart (bottom) children and the material on its MeshRenderer.
fn legacy_trails(bundle: &AssetBundle, prefab: &Prefab, world: &[Mat4], hands: [Option<usize>; 2], out: &mut [Vec<Trail>; 2]) {
    let Some(config) = text_asset(bundle, "config").and_then(|t| serde_json::from_str::<Json>(&t).ok()) else { return };
    let list = |key: &str| -> Option<Vec<LegacyTrail>> { config.get(key).map_or(Some(Vec::new()), |v| serde_json::from_value(v.clone()).ok()) };
    let (Some(left), Some(right)) = (list("leftTrails"), list("rightTrails")) else { return };
    for (side, trails) in [left, right].into_iter().enumerate() {
        let Some(hand) = hands[side] else { continue };
        for trail in trails {
            let Some(node) = find_path(prefab, hand, &trail.name) else { continue };
            let (Some(top), Some(bottom)) = (find_path(prefab, node, "TrailEnd"), find_path(prefab, node, "TrailStart")) else { continue };
            let Some(material) = mesh_material(prefab, node) else { continue };
            let i = &trail.info;
            out[side].push(Trail { material, bottom: offset(world, hand, bottom), top: offset(world, hand, top), kind: timed(i.color_type, i.color, i.multiplier, i.length) });
        }
    }
}

fn build(file: &[u8], bundle_bytes: &[u8], bundle: &AssetBundle, saber: Saber, now: &dyn Fn() -> f64) -> Result<Vec<u8>, String> {
    let mut info = SaberInfo { name: saber.name, author: saber.author, ..Default::default() };
    info.scripts_ignored = bundle.objects().filter(|(_, o)| o.class_id == class::MONO_BEHAVIOUR).count();
    // Android bundles hold GLES programs only; Windows bundles fall back to GLES programs they also carry.
    let mut builder = Builder::new(bundle, Some(bundle_bytes), now);
    for (side, hand) in saber.hands.iter().enumerate() {
        let Some(hand) = hand else { continue };
        let mut nodes = builder.prefab(hand.object);
        let Some(root) = nodes.first_mut() else { return Err(format!("{} could not be read", HANDS[side])) };
        root.position = hand.root.0.to_array();
        root.rotation = hand.root.1.to_array();
        root.scale = hand.root.2.to_array();
        visual_only(&mut nodes);
        if !nodes.iter().any(|n| n.active && n.renderers.iter().any(|r| r.enabled && r.mesh.is_some())) {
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
                    let Some(m) = builder.material(reference) else { continue };
                    let asset = format!("custom-saber/trail/{side}/{k}");
                    builder.out.material_names.insert(asset.clone(), m);
                    Some(asset)
                }
                None => None,
            };
            info.trails[side].push(SaberTrail { material, bottom: trail.bottom.to_array(), top: trail.top.to_array(), kind: trail.kind });
        }
    }
    // SaberFactory instantiates the whole prefab with the hands off. Kept only for cameras that render trail textures
    // outside the hands: whether the rest of that instance is visible in the game is unverified.
    if let Some(root) = saber.auxiliary {
        let mut auxiliary = builder.prefab(root);
        for i in 0..auxiliary.len() {
            let parent = auxiliary[i].parent;
            if parent == Some(0) && HANDS.contains(&auxiliary[i].name.as_str()) || parent.is_some_and(|p| !auxiliary[p].active) {
                auxiliary[i].active = false;
            }
        }
        visual_only(&mut auxiliary);
        if auxiliary.iter().any(|n| n.active && n.camera.as_ref().is_some_and(|c| c.target.is_some())) {
            let asset = "custom-saber/auxiliary".to_owned();
            builder.out.prefabs.insert(asset.clone(), auxiliary);
            info.auxiliary.push(asset);
        }
    }
    for m in 0..builder.out.materials.len() {
        if !colorable(&builder.out, m, saber.loader) {
            continue;
        }
        info.color_bindings.push((m, "_Color".into()));
        if saber.loader == Loader::CustomModels && prop(&builder.out, m, "_OtherColor").is_some_and(|(kind, _)| kind == 0) {
            info.color_bindings.push((m, "_OtherColor".into()));
        }
    }
    builder.resolve_casters();
    finish_tables(&mut builder.out);
    if builder.out.stats.materials_drawn == 0 {
        return Err(format!("no saber shaders could be translated: {}", builder.out.log.join("; ")));
    }
    builder.out.saber = Some(info);
    builder.out.windows_crc = Some(crate::crc32(file));
    let Builder { out, writer, .. } = builder;
    Ok(writer.finish(&out))
}

/// Video players, force fields and colliders do nothing for a saber.
fn visual_only(nodes: &mut [NodeT]) {
    for node in nodes {
        node.video = None;
        node.force_field = None;
        node.colliders.clear();
    }
}

/// Material.HasProperty and GetFloat: the shader's property (kind, value), the value the material saved or the
/// shader's default. Without the shader, the material's saved floats and colors.
fn prop(t: &PackTables, m: usize, name: &str) -> Option<(i64, f32)> {
    let material = &t.materials[m];
    let saved = material.floats.iter().find(|(n, _)| n == name).map(|(_, v)| *v);
    match material.shader.and_then(|s| t.shaders.get(s)) {
        Some(shader) => shader.props.iter().find(|p| p.name == name).map(|p| (p.kind, saved.unwrap_or(p.default[0]))),
        None => saved.map(|v| (2, v)).or_else(|| material.colors.iter().any(|(n, _)| n == name).then_some((0, 0.0))),
    }
}

/// Whether the mod sets the saber color on a material: it needs _Color; SaberFactory then reads _CustomColors when
/// the shader has it, else _Glow, else _Bloom; CustomModels the first of those floats the shader has.
fn colorable(t: &PackTables, m: usize, loader: Loader) -> bool {
    if prop(t, m, "_Color").is_none() {
        return false;
    }
    let float = |name: &str| prop(t, m, name).filter(|(kind, _)| matches!(kind, 2 | 3)).map(|(_, v)| v);
    match loader {
        Loader::SaberFactory => match prop(t, m, "_CustomColors") {
            Some((_, v)) => v > 0.0,
            None => float("_Glow").is_some_and(|v| v > 0.0) || float("_Bloom").is_some_and(|v| v > 0.0),
        },
        Loader::CustomModels => ["_CustomColors", "_Glow", "_Bloom"].iter().find_map(|p| float(p)).is_some_and(|v| v > 0.0),
    }
}

/// AssetBundle.LoadAsset(name): the container entry of `class_id` whose file name without extension is `name`.
fn load_asset(bundle: &AssetBundle, name: &str, class_id: i32) -> Option<ObjRef> {
    bundle.container.iter().map(|(path, f, p)| (path, (*f, *p))).find_map(|(path, r)| {
        let file = path.rsplit('/').next().unwrap_or(path);
        let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
        (stem.eq_ignore_ascii_case(name) && bundle.class_of(r) == class_id).then_some(r)
    })
}

fn text_asset(bundle: &AssetBundle, name: &str) -> Option<String> {
    let value = bundle.read(load_asset(bundle, name, class::TEXT_ASSET)?).ok()?;
    match value.get("m_Script")? {
        Value::Str(s) => Some(s.clone()),
        Value::Bytes(b) => Some(String::from_utf8_lossy(b).into_owned()),
        _ => None,
    }
}

/// A MonoBehaviour's script class name and fields.
fn script(bundle: &AssetBundle, kind: i32, reference: ObjRef) -> Option<(String, Value)> {
    if kind != class::MONO_BEHAVIOUR {
        return None;
    }
    let value = bundle.read(reference).ok()?;
    let script = value.get("m_Script").and_then(|p| bundle.resolve(reference.0, p))?;
    let name = bundle.read(script).ok()?.s("m_ClassName").to_owned();
    Some((name, value))
}

/// Transform.Find with a plain name: a direct child.
fn child(prefab: &Prefab, parent: usize, name: &str) -> Option<usize> {
    prefab.nodes.iter().position(|n| n.parent == Some(parent) && n.name == name)
}

/// Transform.Find with a path: one direct child per '/'-separated name.
fn find_path(prefab: &Prefab, from: usize, path: &str) -> Option<usize> {
    path.split('/').try_fold(from, |at, name| child(prefab, at, name))
}

fn descends(prefab: &Prefab, mut node: usize, ancestor: usize) -> bool {
    loop {
        if node == ancestor {
            return true;
        }
        match prefab.nodes[node].parent {
            Some(p) => node = p,
            None => return false,
        }
    }
}

/// The instance's root is switched on; the other nodes need themselves and their parents active.
fn active_in_hierarchy(prefab: &Prefab, mut node: usize) -> bool {
    while let Some(parent) = prefab.nodes[node].parent {
        if !prefab.nodes[node].active {
            return false;
        }
        node = parent;
    }
    true
}

fn transform_node(prefab: &Prefab, transform: ObjRef) -> Option<usize> {
    prefab.nodes.iter().position(|n| n.components.iter().any(|&(kind, r)| matches!(kind, class::TRANSFORM | class::RECT_TRANSFORM) && r == transform))
}

fn local(node: &crate::assets::PrefabNode) -> Mat4 {
    Mat4::from_scale_rotation_translation(Vec3::from(node.scale), Quat::from_array(node.rotation), Vec3::from(node.position))
}

/// The nodes' matrices with `root` as the root's transform.
fn matrices(prefab: &Prefab, root: Mat4) -> Vec<Mat4> {
    let mut world: Vec<Mat4> = Vec::with_capacity(prefab.nodes.len());
    for (i, node) in prefab.nodes.iter().enumerate() {
        let m = if i == 0 { root } else { local(node) };
        world.push(node.parent.map_or(m, |p| world[p] * m));
    }
    world
}
