//! Custom sabers, notes and walls through Vivify's prefab, material and DXBC/GLES-to-WGSL converter, read the way their
//! mods read them: SaberFactory's .saber bundles, CustomModels' .whacker / .cyoob / .box zips and the legacy Qosmetics
//! bundles it converts (.qsaber / .qbloq / .qwall). Only serialized visual assets and passive descriptor, config, trail
//! and text fields are read; MonoBehaviours and UnityEvents never execute.

mod note;
mod saber;
mod wall;

use crate::{
    assets::Prefab,
    class,
    pack::{NodeT, PackTables},
    scene::{finish_tables, Builder},
    AssetBundle, ObjRef, Value,
};
use glam::{Mat4, Quat, Vec3};
use serde_json::Value as Json;

const MAX_FILE: usize = 64 << 20;
const MAX_BUNDLE: usize = 256 << 20;
/// BuildTarget.Android: the platform of CustomModels' Quest bundles.
const ANDROID: i32 = 13;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Saber,
    Note,
    Wall,
}

impl Kind {
    pub fn parse(name: &str) -> Option<Kind> {
        match name {
            "saber" => Some(Kind::Saber),
            "note" => Some(Kind::Note),
            "wall" => Some(Kind::Wall),
            _ => None,
        }
    }

    fn noun(self) -> &'static str {
        match self {
            Kind::Saber => "saber",
            Kind::Note => "note",
            Kind::Wall => "wall",
        }
    }
}

pub fn convert(kind: Kind, bytes: &[u8], now: &dyn Fn() -> f64) -> Result<Vec<u8>, String> {
    if bytes.len() > MAX_FILE {
        return Err(format!("the {} file exceeds 64 MiB", kind.noun()));
    }
    match kind {
        Kind::Saber => saber::convert(bytes, now),
        Kind::Note => note::convert(bytes, now),
        Kind::Wall => wall::convert(bytes, now),
    }
}

/// The mod whose rules a file follows.
#[derive(Clone, Copy, PartialEq)]
enum Loader {
    SaberFactory,
    CustomModels,
}

/// A CustomModels file: the descriptor's name and author, the config (package.json's, a legacy bundle's "config" text
/// asset, Null without one) and the Android bundle.
struct Model {
    name: String,
    author: String,
    config: Json,
    legacy: bool,
    bundle_bytes: Vec<u8>,
    bundle: AssetBundle,
}

impl Model {
    fn flag(&self, key: &str) -> bool {
        self.config[key].as_bool().unwrap_or(false)
    }
}

fn is_zip(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04")
}

/// A CustomModels zip (package.json and the Android bundle it names) or a legacy Qosmetics Android bundle.
fn open(bytes: &[u8], kind: Kind) -> Result<Model, String> {
    if is_zip(bytes) {
        return package(bytes, kind);
    }
    let bundle = parse(bytes, kind)?;
    if !is_android(&bundle) {
        return Err(format!("not a CustomModels {0} zip or a legacy Qosmetics {0} bundle", kind.noun()));
    }
    legacy(bundle, bytes, kind)
}

fn package(bytes: &[u8], kind: Kind) -> Result<Model, String> {
    let what = kind.noun();
    let entry = |name: &str| match bsr_format::zip::read_zip_entry(bytes, name, MAX_BUNDLE) {
        Ok(Some(e)) if !e.crc_ok => Err(format!("{what} zip: {name} fails its checksum")),
        other => other.map_err(|e| format!("{what} zip: {e}")),
    };
    let package = entry("package.json")?.ok_or_else(|| format!("the {what} zip has no package.json"))?;
    let manifest: Json = serde_json::from_slice(&package.data).map_err(|e| format!("package.json: {e}"))?;
    let file = manifest["androidFileName"].as_str().ok_or("package.json has no androidFileName")?;
    let config = manifest.get("config").filter(|c| c.is_object()).cloned().ok_or_else(|| format!("package.json has no {what} config"))?;
    let bundle_bytes = entry(file)?.ok_or_else(|| format!("the {what} zip has no {file}"))?.data;
    let bundle = parse(&bundle_bytes, kind)?;
    let text = |key: &str| manifest["descriptor"][key].as_str().unwrap_or_default().to_owned();
    let legacy = config["isLegacy"].as_bool().unwrap_or(false);
    Ok(Model { name: text("objectName"), author: text("author"), config, legacy, bundle_bytes, bundle })
}

/// A legacy Qosmetics bundle as CustomModels converts it: its "descriptor" text asset, and its "config" one turned into
/// the zip's config (an unreadable config is the legacy defaults).
fn legacy(bundle: AssetBundle, bytes: &[u8], kind: Kind) -> Result<Model, String> {
    let (name, author) = match text_asset(&bundle, "descriptor") {
        Some(text) => {
            let d: Json = serde_json::from_str(&text).map_err(|e| format!("legacy descriptor: {e}"))?;
            (d["objectName"].as_str().unwrap_or_default().to_owned(), d["authorName"].as_str().unwrap_or_default().to_owned())
        }
        None => Default::default(),
    };
    let raw = text_asset(&bundle, "config").and_then(|text| serde_json::from_str::<Json>(&text).ok()).filter(Json::is_object).unwrap_or_default();
    let b = |key: &str, default: bool| raw.get(key).and_then(Json::as_bool).unwrap_or(default);
    let config = match kind {
        Kind::Saber => serde_json::json!({ "hasTrail": b("hasCustomTrails", false), "keepFakeGlow": b("enableFakeGlow", false) }),
        Kind::Note => serde_json::json!({ "hasDebris": b("hasDebris", false), "hasBomb": b("hasBomb", false), "showArrows": !b("disableBaseGameArrows", true) }),
        Kind::Wall => serde_json::json!({
            "replaceCoreMaterial": b("replaceCoreMaterial", false),
            "replaceFrameMaterial": b("replaceFrameMaterial", false),
            "replaceCoreMesh": b("replaceCoreMesh", false),
            "replaceFrameMesh": b("replaceFrameMesh", false),
            "disableFrame": b("disableFrame", false),
            "disableFakeGlow": b("disableFakeGlow", false),
        }),
    };
    Ok(Model { name, author, config, legacy: true, bundle_bytes: bytes.to_vec(), bundle })
}

fn parse(bytes: &[u8], kind: Kind) -> Result<AssetBundle, String> {
    let what = kind.noun();
    let decoded = crate::bundle::Bundle::parse_nodes_limited(bytes, &crate::keep_drawable, MAX_BUNDLE).map_err(|e| format!("{what} bundle: {e}"))?;
    AssetBundle::from_bundle(decoded, &crate::keep_drawable).map_err(|e| format!("{what} assets: {e}"))
}

fn is_android(bundle: &AssetBundle) -> bool {
    bundle.files.first().is_some_and(|(_, f)| f.target_platform == ANDROID)
}

/// Converts the casters, writes the tables with `info` set and returns the pack. An error when materials exist but none
/// of their shaders translated.
fn finish(mut builder: Builder, file: &[u8], what: &str, info: impl FnOnce(&mut PackTables)) -> Result<Vec<u8>, String> {
    builder.resolve_casters();
    finish_tables(&mut builder.out);
    if !builder.out.materials.is_empty() && builder.out.stats.materials_drawn == 0 {
        return Err(format!("no {what} shaders could be translated: {}", builder.out.log.join("; ")));
    }
    info(&mut builder.out);
    builder.out.windows_crc = Some(crate::crc32(file));
    let Builder { out, writer, .. } = builder;
    Ok(writer.finish(&out))
}

fn scripts(bundle: &AssetBundle) -> usize {
    bundle.objects().filter(|(_, o)| o.class_id == class::MONO_BEHAVIOUR).count()
}

/// Video players, force fields and colliders do nothing for a custom model.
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

/// Whether the mod sets the model's color on a material: it needs _Color; SaberFactory then reads _CustomColors when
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

/// ColorVisuals' bindings on a CustomModels material: `_Color`, and `_OtherColor` when the material has that color.
fn color_bindings(t: &PackTables, m: usize, out: &mut Vec<(usize, String)>) {
    out.push((m, "_Color".into()));
    if prop(t, m, "_OtherColor").is_some_and(|(kind, _)| kind == 0) {
        out.push((m, "_OtherColor".into()));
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

fn root_prefab(bundle: &AssetBundle, object: &str) -> Result<Prefab, String> {
    let root = load_asset(bundle, object, class::GAME_OBJECT).ok_or_else(|| format!("the bundle has no {object} prefab"))?;
    Prefab::load(bundle, root).map_err(|e| e.to_string())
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

fn descends(prefab: &Prefab, node: usize, ancestor: usize) -> bool {
    descends_by(|i| prefab.nodes[i].parent, node, ancestor)
}

fn descends_by(parent: impl Fn(usize) -> Option<usize>, mut node: usize, ancestor: usize) -> bool {
    loop {
        if node == ancestor {
            return true;
        }
        match parent(node) {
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
