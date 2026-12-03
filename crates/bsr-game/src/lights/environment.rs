//! Chroma environment enhancement: EnvironmentEnhancementManager.DelayedStart over the environment pack.
//!
//! Each `environment` entry looks its id up among the GameObjectInfo FullIDs (`Scene.[rootIndex]Name.[sibling]Child`;
//! the snapshot refreshes only after a duplication) or creates a geometry object, then per object: duplicate, active,
//! TransformData (v2 positions × 0.6), LightWithIdCustomizer and a track. v2 maps run LegacyEnvironmentRemoval first
//! (when it ran, `_environment` is skipped). The plan is computed at setup; [`EnvTracks`] writes the track-driven
//! transforms per frame.
//!
//! While a Cinema video plays, the mod's GameObjects are in the environment scene at DelayedStart ([`THEATER_INSTANCE`]),
//! so a lookup may duplicate, toggle, move or track its screen.

use std::collections::HashMap;

use glam::{Quat, Vec3};
use serde_json::Value;

use super::cinema::TheaterScreen;
use super::env::{parent_ref, Env};
use super::{NodeRef, RingInstance, Trs, GEOMETRY_INSTANCE};
use crate::heck::transform::{transform_controller_local_with, NOTE_LINES_DISTANCE};
use crate::heck::{Heck, PValue, Prop, StartTransform, TrackFrame};
use crate::umath::euler_deg;

/// The scene of the ring clones spawned as roots.
const GAME_CORE: &str = "GameCore";

/// `NodeRef::instance` of Cinema's GameObjects in Chroma's list (`node` = index into [`Plan::theater`]).
pub const THEATER_INSTANCE: u32 = u32::MAX - 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TheaterPart {
    /// "PlaybackManager", at the origin.
    Root,
    /// "CinemaScreen" or a Chroma copy of it.
    Screen,
    Body,
    Light,
}

impl TheaterPart {
    fn name(self) -> &'static str {
        match self {
            TheaterPart::Root => "PlaybackManager",
            TheaterPart::Screen => "CinemaScreen",
            TheaterPart::Body => "Body",
            TheaterPart::Light => "TheaterDirectionalLight",
        }
    }
}

/// One CinemaScreen GameObject after DelayedStart: the mod's (copy 0) or a Chroma duplicate.
#[derive(Clone, Debug, PartialEq)]
pub struct CinemaCopy {
    /// World = local (the root sits at the origin). Copy 0's is the mod's placement: Theater's PrepareClonedScreens
    /// places the screen again before song time 0, undoing a DelayedStart TransformData.
    pub transform: Trs,
    /// A duplicate's own (DuplicateInitializer destroys the copied TransformController).
    pub tracks: Vec<String>,
    /// activeSelf.
    pub active: bool,
}

#[derive(Clone, Debug)]
pub struct EnvObject {
    pub id: String,
    pub node: NodeRef,
}

/// GetAllGameObjects, in the order measured against Chroma's own list: the ring clones newest first (a children-spawned
/// clone's subtree reversed, a GameCore clone root alone), then the scene's objects by GameObject PathID (`goId`; a
/// node without one stays behind its parent), then the GameCore clones' descendants in pre-order.
pub(crate) fn object_ids(env: &Env, scene: &str) -> Vec<EnvObject> {
    let n = env.nodes.len();
    let mut ids: Vec<Option<String>> = vec![None; n];
    let mut root_index = 0;
    let mut scene_list: Vec<(i64, usize, EnvObject)> = Vec::new();
    fn visit(env: &Env, i: u32, id: String, key: i64, out: &mut Vec<(i64, usize, EnvObject)>, ids: &mut Vec<Option<String>>) {
        let k = env.ex(i)["goId"].as_i64().unwrap_or(key);
        let seq = out.len();
        out.push((k, seq, EnvObject { id: id.clone(), node: NodeRef::scene(i) }));
        ids[i as usize] = Some(id.clone());
        for (s, &c) in env.nodes[i as usize].children.iter().enumerate() {
            visit(env, c, format!("{id}.[{s}]{}", env.nodes[c as usize].name), k, out, ids);
        }
    }
    for i in 0..n as u32 {
        let node = &env.nodes[i as usize];
        if node.parent.is_some() || node.template {
            continue;
        }
        let id = format!("{scene}.[{root_index}]{}", node.name);
        root_index += 1;
        visit(env, i, id, 0, &mut scene_list, &mut ids);
    }
    scene_list.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    // ring clones in spawn order (managers, then rings)
    let mut created: Vec<EnvObject> = Vec::new();
    let mut core_roots: Vec<(String, u32)> = Vec::new();
    let mut core_index = 1;
    let mut child_count: HashMap<u32, usize> = HashMap::new();
    for (k, inst) in env.instances.iter().enumerate() {
        let instance = k as u32 + 1;
        let name = format!("{}(Clone)", env.nodes[inst.template as usize].name);
        match inst.parent {
            Some(p) => {
                let sib = child_count.entry(p).or_insert(env.nodes[p as usize].children.len());
                let id = format!("{}.[{}]{name}", ids[p as usize].clone().unwrap_or_default(), *sib);
                *sib += 1;
                let mut sub = vec![EnvObject { id: id.clone(), node: NodeRef { instance, node: inst.template } }];
                subtree_ids(env, instance, inst.template, &id, &mut sub);
                created.extend(sub);
            }
            None => {
                let id = format!("{GAME_CORE}.[{core_index}]{name}");
                core_index += 1;
                created.push(EnvObject { id: id.clone(), node: NodeRef { instance, node: inst.template } });
                core_roots.push((id, instance));
            }
        }
    }
    let mut out: Vec<EnvObject> = created.into_iter().rev().collect();
    out.extend(scene_list.into_iter().map(|x| x.2));
    for (id, instance) in core_roots.iter().rev() {
        let inst = &env.instances[*instance as usize - 1];
        subtree_ids(env, *instance, inst.template, id, &mut out);
    }
    out
}

/// GetChildRecursive below `node` of `instance`: pre-order `parent.[sibling]Name`.
fn subtree_ids(env: &Env, instance: u32, node: u32, prefix: &str, out: &mut Vec<EnvObject>) {
    for (s, &c) in env.nodes[node as usize].children.iter().enumerate() {
        let id = format!("{prefix}.[{s}]{}", env.nodes[c as usize].name);
        out.push(EnvObject { id: id.clone(), node: NodeRef { instance, node: c } });
        subtree_ids(env, instance, c, &id, out);
    }
}

#[cfg(test)]
pub(crate) fn lookup(objs: &[EnvObject], searchable: usize, id: &str, method: &str) -> Option<Vec<usize>> {
    Lookups::default().get(objs, searchable, id, method).map(<[usize]>::to_vec)
}

/// LookupID.Get over the first `searchable` ids (the snapshot), cached per (id, method): the id list only grows, so a
/// repeated lookup scans just the ids added since. Regex is LookupID.dll's Boost.Regex Perl syntax as an unanchored
/// search: patterns the regex crate rejects (look-around, backreferences) run on fancy-regex. None = an unknown method,
/// a pattern neither accepts, or fancy-regex's backtrack limit (Boost throws on its complexity limit): the entry throws.
#[derive(Default)]
struct Lookups {
    cache: HashMap<(String, String), Option<Lookup>>,
}

struct Lookup {
    matcher: Matcher,
    /// The ids scanned so far and the matches among them, ascending.
    scanned: usize,
    found: Vec<usize>,
}

enum Matcher {
    Regex(regex::Regex),
    Fancy(fancy_regex::Regex),
    Exact,
    Contains,
    StartsWith,
    EndsWith,
}

impl Lookups {
    fn get(&mut self, objs: &[EnvObject], searchable: usize, id: &str, method: &str) -> Option<&[usize]> {
        let entry = self.cache.entry((id.to_owned(), method.to_owned())).or_insert_with(|| {
            let matcher = match method {
                "Regex" => match regex::Regex::new(id) {
                    Ok(re) => Matcher::Regex(re),
                    Err(_) => Matcher::Fancy(fancy_regex::Regex::new(id).ok()?),
                },
                "Exact" => Matcher::Exact,
                "Contains" => Matcher::Contains,
                "StartsWith" => Matcher::StartsWith,
                "EndsWith" => Matcher::EndsWith,
                _ => return None,
            };
            Some(Lookup { matcher, scanned: 0, found: Vec::new() })
        });
        let n = searchable.min(objs.len());
        let failed = {
            let l = entry.as_mut()?;
            let mut failed = false;
            for (i, o) in objs.iter().enumerate().take(n).skip(l.scanned) {
                let s = o.id.as_str();
                let hit = match &l.matcher {
                    Matcher::Regex(re) => re.is_match(s),
                    Matcher::Fancy(re) => match re.is_match(s) {
                        Ok(hit) => hit,
                        Err(_) => {
                            failed = true;
                            break;
                        }
                    },
                    Matcher::Exact => s == id,
                    Matcher::Contains => s.contains(id),
                    Matcher::StartsWith => s.starts_with(id),
                    Matcher::EndsWith => s.ends_with(id),
                };
                if hit {
                    l.found.push(i);
                }
            }
            l.scanned = l.scanned.max(n);
            failed
        };
        if failed {
            // the backtrack limit fails the lookup, now and for every later entry with this pattern
            *entry = None;
            return None;
        }
        let l = entry.as_ref()?;
        // a snapshot shorter than one scanned before
        let k = l.found.partition_point(|&i| i < n);
        Some(&l.found[..k])
    }
}

/// A GeometryFactory object: the engine builds the primitive with its material.
#[derive(Clone, Debug)]
pub struct Geometry {
    pub shape: String,
    /// An object, or the name of a beatmap `materials` entry.
    pub material: Value,
    /// Index into [`super::LightRig::geometry_materials`].
    pub material_index: usize,
    pub collision: bool,
    /// Its TransformData (absolute, v2 positions already × 0.6).
    pub transform: Trs,
    pub tracks: Vec<String>,
    pub active: bool,
    /// A light preset's `components.ILightWithId` {type, lightID} (v2: `_lightID` only).
    pub light_type: Option<i32>,
    pub light_id: Option<i32>,
    /// `components.TubeBloomPrePassLight` {colorAlphaMultiplier, bloomFogIntensityMultiplier}.
    pub tube_alpha_mul: Option<f32>,
    pub tube_fog_mul: Option<f32>,
}

/// Chroma ShaderType in declaration order.
pub const SHADER_TYPES: [&str; 11] =
    ["Standard", "OpaqueLight", "TransparentLight", "BaseWater", "BillieWater", "BTSPillar", "InterscopeConcrete", "InterscopeCar", "Obstacle", "WaterfallMirror", "Glowing"];

/// Chroma GeometryType in declaration order.
pub const GEOMETRY_TYPES: [&str; 7] = ["Sphere", "Capsule", "Cylinder", "Cube", "Plane", "Quad", "Triangle"];

/// CustomData.GetStringToEnum: Enum.Parse (case-sensitive) of the trimmed string, a member name or a declared member's
/// number; None where Enum.Parse throws.
pub fn parse_enum(names: &[&str], v: &Value) -> Option<usize> {
    let s = v.as_str()?.trim();
    if let Some(i) = names.iter().position(|n| *n == s) {
        return Some(i);
    }
    let n: i64 = s.parse().ok()?;
    (0..names.len() as i64).contains(&n).then_some(n as usize)
}

/// ShaderType.IsLightType: GeometryFactory gives these a TubeBloomPrePassLight and a TubeBloomPrePassLightWithId.
pub fn is_light_shader(shader: &str) -> bool {
    matches!(shader, "OpaqueLight" | "TransparentLight" | "BillieWater")
}

/// A Chroma material (MaterialsManager.CreateMaterialInfo): a copy of the preset's shared material with `color` and
/// `shaderKeywords` on top.
#[derive(Clone, Debug, PartialEq)]
pub struct GeometryMaterial {
    /// The ShaderType preset name.
    pub shader: String,
    /// Material.color (C# gamma rgba); None keeps the preset material's.
    pub color: Option<[f32; 4]>,
    /// None keeps the preset's.
    pub keywords: Option<Vec<String>>,
    /// MaterialColorAnimator's tracks.
    pub tracks: Vec<String>,
    /// ≥1.40.8: Standard / BTSPillar with an explicit empty keyword list instantiate the shared Glowing material
    /// instead, the color's alpha forced to 0 (also in MaterialColorAnimator's writes).
    pub glowing: bool,
    /// The `materials` dict key; None for an inline geometry material.
    pub name: Option<String>,
}

impl GeometryMaterial {
    /// CreateMaterialInfo; Err where it throws (an unknown preset, Obstacle: no environment material, keywords that are
    /// not strings).
    pub fn parse(d: &Value, v2: bool, name: Option<String>) -> Result<GeometryMaterial, String> {
        if !d.is_object() {
            return Err(format!("material {name:?} is not an object"));
        }
        let k = |a: &'static str, b: &'static str| &d[if v2 { a } else { b }];
        let shader = parse_enum(&SHADER_TYPES, k("_shader", "shader")).ok_or_else(|| format!("material {name:?}: shader {}", k("_shader", "shader")))?;
        let shader = SHADER_TYPES[shader];
        if shader == "Obstacle" {
            return Err(format!("material {name:?}: Obstacle has no environment material"));
        }
        let kw = k("_shaderKeywords", "shaderKeywords");
        let keywords = match kw {
            Value::Null => None,
            Value::Array(a) => Some(a.iter().map(|x| x.as_str().map(str::to_owned).ok_or_else(|| format!("material {name:?}: keyword {x}"))).collect::<Result<Vec<_>, _>>()?),
            _ => return Err(format!("material {name:?}: shaderKeywords {kw}")),
        };
        let mut color = crate::heck::color_of(k("_color", "color")).map(|c| c.to_array());
        let glowing = matches!(shader, "Standard" | "BTSPillar") && keywords.as_ref().is_some_and(|k| k.is_empty());
        if glowing {
            color = color.map(|c| [c[0], c[1], c[2], 0.0]);
        }
        Ok(GeometryMaterial { shader: shader.to_owned(), color, keywords, tracks: crate::heck::track_names(k("_track", "track")), glowing, name })
    }
}

/// Per-frame track-driven transforms of environment objects (Heck TransformController).
#[derive(Clone, Debug, Default)]
pub struct EnvTracks {
    pub v2: bool,
    /// (rig transform index, track names, the start pose after DelayedStart's TransformData, the parent's world matrix
    /// at setup (None: a scene root)).
    pub entries: Vec<(usize, Vec<String>, Trs, Option<glam::Mat4>)>,
    /// Per entry with a track-driven ancestor: its ancestors from the root down, each an entry's index or its rest
    /// local; empty otherwise.
    pub chains: Vec<Vec<(Option<usize>, Trs)>>,
    /// Per entry: whether the light show writes its (translation, rotation, scale) every frame; a component its tracks
    /// leave keeps that value. A ring clone's root counts as none: its pose is TrackLaneRingOffset's.
    pub drive: Vec<[bool; 3]>,
    pub(crate) rings: Vec<Option<RingLink>>,
    /// (geometry index, track names, start pose).
    pub geometry: Vec<(usize, Vec<String>, Trs)>,
    /// Cinema's screens on tracks: (copy index, track names, start pose), world poses like the geometry objects'.
    pub cinema: Vec<(usize, Vec<String>, Trs)>,
    /// The track ids and parent inverses, resolved on the first [`EnvTracks::write`].
    resolved: std::cell::OnceCell<Resolved>,
    /// ParentObject adoption state reused while it holds: per track group, then per entry / geometry / screen.
    adopt_cache: std::cell::RefCell<(Vec<Option<GroupAdopt>>, Vec<Option<Adopt>>)>,
}

/// A TrackLaneRingsManager a duplicate copied with the rings it spawned under itself. Chroma's DuplicateInitializer adds
/// each copied ring to the copy (so its Start spawns none) and gives it a ChromaRingsRotationEffect of its own (the
/// startup wave, then the same events). CopyRing keeps a ring's rotation offset, `_positionOffset` and `_posZ`; its other
/// fields start at 0.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RingCopy {
    /// The ring manager copied (the scene's, or an earlier copy's).
    pub source: u32,
    /// 1-based NodeRef instances in ring order.
    pub instances: Vec<u32>,
    /// The copy's GameObject name (Chroma's nameFilter / "Big" checks).
    pub name: String,
}

/// A track-driven ring clone root and the TrackLaneRingOffset offsets DelayedStart left. The TransformController's
/// writes become the ring's new offsets; LateUpdateRing then writes offset + the ring's own z and Z rotation every frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RingLink {
    pub system: usize,
    pub ring: usize,
    pub offset: super::rings::RingOffset,
}

#[derive(Clone, Debug, Default)]
struct Resolved {
    entries: Vec<(Vec<u32>, Option<crate::heck::transform::ParentInverse>)>,
    geometry: Vec<Vec<u32>>,
    /// Per geometry object: one of its tracks animates a transform property (otherwise it keeps its start pose unless a
    /// ParentObject adopts it).
    geometry_posed: Vec<bool>,
    cinema: Vec<Vec<u32>>,
    cinema_posed: Vec<bool>,
    /// Per entry, geometry object, then screen: its track group when one of its tracks has an AssignTrackParent;
    /// u32::MAX otherwise.
    group: Vec<u32>,
    groups: Vec<TrackGroup>,
}

/// Objects with the same track ids: the same ParentObject owns them and their TransformControllers write on the same
/// frames.
#[derive(Clone, Debug, Default)]
struct TrackGroup {
    ids: Vec<u32>,
    /// The sorted AssignTrackParent times.
    assign_times: Vec<f32>,
    /// Any track animates a property (the controller can write after the hand-over).
    animated: bool,
    /// The tracks' property events by start: (start, the latest window end (start + duration × (repeat + 1)) so far).
    event_times: Vec<(f32, f32)>,
}

/// One LightWithIdCustomizer on an environment object, for every ILightWithId of its subtree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LightCustom {
    pub target: NodeRef,
    /// SetType: the lights take GetColorizer(type)'s LightsID.
    pub light_type: Option<i32>,
    /// SetRequestedId: the key LightIDTableManager.RegisterIndex starts from.
    pub light_id: Option<i32>,
}

/// What DelayedStart did, for the light show's setup.
#[derive(Default)]
pub(crate) struct Plan {
    /// Local rest pose overrides (TransformData.Apply).
    pub rest: HashMap<NodeRef, Trs>,
    /// Ring clone roots a TransformData moved: (position set, rotation set); their offsets are the `rest` pose with
    /// _posZ / _rotZ zeroed.
    pub ring_sets: HashMap<NodeRef, (bool, bool)>,
    /// SetActive and LegacyEnvironmentRemoval results.
    pub active: HashMap<NodeRef, bool>,
    /// Clone subtrees appended to env.instances.
    pub duplicates: usize,
    /// The ring managers the duplicates copied, in creation order: copy k is ring manager `ring_managers + k`.
    pub ring_copies: Vec<RingCopy>,
    /// In entry order (geometry objects keep theirs in [`Geometry`]).
    pub light_custom: Vec<LightCustom>,
    pub tracks: Vec<(NodeRef, Vec<String>)>,
    pub geometry: Vec<Geometry>,
    /// MaterialsManager's: the beatmap's `materials` dict, then the inline geometry materials in entry order.
    pub materials: Vec<GeometryMaterial>,
    /// TubeBloomLightCustomizer on found objects: (object, colorAlphaMultiplier, bloomFogIntensityMultiplier).
    pub tube_components: Vec<(NodeRef, Option<f32>, Option<f32>)>,
    /// BloomFogCustomizer's attenuation, offset, startY, height.
    pub fog: [Option<f32>; 4],
    /// Entries that threw, skipped like the mod.
    pub errors: Vec<String>,
    pub v2: bool,
    pub objects: Vec<EnvObject>,
    /// Cinema's screen and its Chroma copies, the mod's first.
    pub cinema: Vec<CinemaCopy>,
    /// The mod's GameObjects: (part, its screen copy's index).
    pub theater: Vec<(TheaterPart, usize)>,
    pub theater_root_active: bool,
    /// A lookup found one of the mod's screens: the engine then draws [`Plan::cinema`].
    pub cinema_touched: bool,
}

fn vec3(v: &Value) -> Option<Vec3> {
    let a = v.as_array()?;
    if a.len() < 3 {
        return None;
    }
    let f = |i: usize| a[i].as_f64().unwrap_or(0.0) as f32;
    Some(Vec3::new(f(0), f(1), f(2)))
}

/// v2 positions × kNoteLinesDistance; rotations in Euler degrees.
struct TransformData {
    scale: Option<Vec3>,
    position: Option<Vec3>,
    rotation: Option<Quat>,
    local_position: Option<Vec3>,
    local_rotation: Option<Quat>,
}

impl TransformData {
    fn of(e: &Value, v2: bool) -> TransformData {
        let k = |a: &str, b: &str| &e[if v2 { a } else { b }];
        let m = |v: Option<Vec3>| if v2 { v.map(|p| p * NOTE_LINES_DISTANCE) } else { v };
        let q = |v: Option<Vec3>| v.map(|r| euler_deg(r.x, r.y, r.z));
        TransformData {
            scale: vec3(k("_scale", "scale")),
            position: m(vec3(k("_position", "position"))),
            rotation: q(vec3(k("_rotation", "rotation"))),
            local_position: m(vec3(k("_localPosition", "localPosition"))),
            local_rotation: q(vec3(k("_localRotation", "localRotation"))),
        }
    }

    fn is_empty(&self) -> bool {
        self.scale.is_none() && self.position.is_none() && self.rotation.is_none() && self.local_position.is_none() && self.local_rotation.is_none()
    }

    /// Applies to `local` under the parent's world transform (world values become local).
    fn apply(&self, local: &mut Trs, parent: Option<Trs>) {
        if let Some(s) = self.scale {
            local.scale = s;
        }
        if let Some(p) = self.local_position {
            local.translation = p;
        } else if let Some(p) = self.position {
            local.translation = match parent {
                Some(w) => w.rotation.inverse() * (p - w.translation) / w.scale,
                None => p,
            };
        }
        if let Some(r) = self.local_rotation {
            local.rotation = r;
        } else if let Some(r) = self.rotation {
            local.rotation = match parent {
                Some(w) => w.rotation.inverse() * r,
                None => r,
            };
        }
    }
}

/// The world pose through the rest overrides so far.
fn world_of(env: &Env, rest: &HashMap<NodeRef, Trs>, r: NodeRef) -> Trs {
    let local = rest.get(&r).copied().unwrap_or(env.nodes[r.node as usize].rest);
    match parent_ref(env, r) {
        Some(p) => world_of(env, rest, p).then(&local),
        None => local,
    }
}

/// Whether a node or a descendant carries a BloomFogEnvironment.
pub(crate) fn has_fog_component(env: &Env, node: u32) -> bool {
    env.subtree(node).iter().any(|&n| env.ex(n)["bloomFogEnvironment"].as_bool() == Some(true))
}

/// DelayedStart in steps, one entry at a time. Duplicates are appended to `env.instances`.
pub(crate) struct PlanBuilder {
    out: Plan,
    objs: Vec<EnvObject>,
    entries: Vec<Value>,
    next: usize,
    v2: bool,
    scene: String,
    searchable: usize,
    lookups: Lookups,
    scene_roots: u32,
    core_roots: u32,
    dict: HashMap<String, usize>,
    /// Cinema's root id and the screen's placement.
    theater: Option<(String, Trs)>,
    /// The scene's ring managers: a copied manager's index follows them.
    ring_managers: usize,
}

impl PlanBuilder {
    /// The part before the entries: the GradientBackground, LegacyEnvironmentRemoval (v2), the materials dict.
    /// `removal`: the difficulty's info customData `_environmentRemoval`.
    #[allow(clippy::too_many_arguments)]
    pub fn new(env: &mut Env, entries: Option<Value>, materials: Option<Value>, removal: Option<Value>, v2: bool, scene: &str, theater: Option<TheaterScreen>, ring_managers: usize) -> PlanBuilder {
        let mut out = Plan { v2, ..Plan::default() };
        let mut objs = object_ids(env, scene);
        // the environment scene's roots (Cinema's root is the next one)
        let roots = env.nodes.iter().filter(|n| n.parent.is_none() && !n.template).count() as u32;
        let theater = theater.map(|t| add_theater(&mut out, &mut objs, scene, roots, t));
        let done = |out: Plan, objs: Vec<EnvObject>, theater: Option<(String, Trs)>| PlanBuilder {
            out,
            objs,
            entries: Vec::new(),
            next: 0,
            v2,
            scene: scene.to_owned(),
            searchable: 0,
            lookups: Lookups::default(),
            scene_roots: 0,
            core_roots: 0,
            dict: HashMap::new(),
            theater,
            ring_managers,
        };
        // GameObject.Find("/Environment/GradientBackground").SetActive(false)
        if let Some(i) = env.find_path("Environment/GradientBackground") {
            out.active.insert(NodeRef::scene(i), false);
        }
        if v2 {
            if let Some(list) = removal.as_ref().and_then(Value::as_array) {
                // LegacyEnvironmentRemoval.Init: name Contains; "TrackLaneRing" spares names with "Big"
                let names: Vec<&str> = list.iter().filter_map(Value::as_str).collect();
                for o in &objs {
                    if o.node.instance == THEATER_INSTANCE {
                        // (the screen's light and body are not drawn)
                        let (part, k) = out.theater[o.node.node as usize];
                        if names.iter().any(|s| part.name().contains(s)) {
                            match part {
                                TheaterPart::Screen => out.cinema[k].active = false,
                                TheaterPart::Root => out.theater_root_active = false,
                                _ => {}
                            }
                            out.cinema_touched = true;
                        }
                        continue;
                    }
                    let name = &env.nodes[o.node.node as usize].name;
                    let name = if o.node.instance != 0 && o.node.node == env.instances[o.node.instance as usize - 1].template { format!("{name}(Clone)") } else { name.clone() };
                    // GameCore ring clones are not environment-scene objects: only the ring names reach them
                    let core = o.node.instance != 0 && env.instances[o.node.instance as usize - 1].parent.is_none();
                    for s in &names {
                        if core && *s != "TrackLaneRing" && *s != "BigTrackLaneRing" {
                            continue;
                        }
                        if name.contains(s) && !(*s == "TrackLaneRing" && name.contains("Big")) {
                            out.active.insert(o.node, false);
                        }
                    }
                }
                // having run, it skips `_environment`
                if !names.is_empty() {
                    return done(out, objs, theater);
                }
            }
        }
        let Some(Value::Array(entries)) = entries else { return done(out, objs, theater) };
        let searchable = objs.len();
        let lookups = Lookups::default();
        // Root indices of the objects DelayedStart adds as roots: copies of an environment root, and geometry objects in
        // GameCore. GameCore's count is a stand-in: the game's scene also holds the gameplay pools there.
        let scene_roots = roots + theater.is_some() as u32;
        let core_roots = 1 + env.instances.iter().filter(|i| i.parent.is_none()).count() as u32;
        // MaterialsManager's constructor: every `materials` dict entry (a throwing one is skipped)
        let mut dict: HashMap<String, usize> = HashMap::new();
        if let Some(m) = materials.as_ref().and_then(Value::as_object) {
            for (name, d) in m {
                match GeometryMaterial::parse(d, v2, Some(name.clone())) {
                    Ok(gm) => {
                        dict.insert(name.clone(), out.materials.len());
                        out.materials.push(gm);
                    }
                    Err(e) => out.errors.push(e),
                }
            }
        }
        PlanBuilder { out, objs, entries, next: 0, v2, scene: scene.to_owned(), searchable, lookups, scene_roots, core_roots, dict, theater, ring_managers }
    }

    /// Applies entries while `more()` says so (at least one); true once done.
    pub fn step(&mut self, env: &mut Env, more: &mut dyn FnMut() -> bool) -> bool {
        while self.next < self.entries.len() {
            let e = std::mem::take(&mut self.entries[self.next]);
            self.next += 1;
            self.entry(env, &e);
            self.entries[self.next - 1] = e;
            if !more() {
                break;
            }
        }
        self.next >= self.entries.len()
    }

    pub fn finish(self) -> Plan {
        let mut out = self.out;
        out.objects = self.objs;
        // Theater's PrepareClonedScreens (before song time 0): the mod's screen at its placement again
        if let (Some((_, placement)), Some(c)) = (&self.theater, out.cinema.first_mut()) {
            c.transform = *placement;
        }
        out
    }

    fn entry(&mut self, env: &mut Env, e: &Value) {
        let PlanBuilder { out, objs, searchable, lookups, scene_roots, core_roots, dict, v2, scene, theater, ring_managers, .. } = self;
        let ring_managers = *ring_managers;
        let v2 = *v2;
        let scene = scene.as_str();
        let k = |a: &'static str, b: &'static str| if v2 { a } else { b };
        let td = TransformData::of(e, v2);
        let active = e[k("_active", "active")].as_bool();
        let dupe = e[k("_duplicate", "duplicate")].as_f64().map(|x| x.round_ties_even() as i64);
        let tracks = crate::heck::track_names(&e[k("_track", "track")]);
        let comps = if v2 { Value::Null } else { e["components"].clone() };
        if !comps.is_null() && !comps.is_object() {
            out.errors.push(format!("components is not an object: {e}"));
            return;
        }
        let int = |v: &Value| v.as_f64().map(|x| x.round_ties_even() as i32);
        let flt = |v: &Value| v.as_f64().map(|x| x as f32);
        // v2's `_lightID` customizes the found objects even without a duplicate (the mod only logs a warning)
        let light_type = int(&comps["ILightWithId"]["type"]);
        let light_id = if v2 { int(&e["_lightID"]) } else { int(&comps["ILightWithId"]["lightID"]) };
        let tube = &comps["TubeBloomPrePassLight"];
        let (tube_alpha_mul, tube_fog_mul) = (flt(&tube["colorAlphaMultiplier"]), flt(&tube["bloomFogIntensityMultiplier"]));
        let geometry = &e[k("_geometry", "geometry")];
        if geometry.is_object() {
            // GeometryFactory.Create: type and material are required; a material name must be in the dict
            let gk = |a: &'static str, b: &'static str| &geometry[if v2 { a } else { b }];
            let Some(shape) = parse_enum(&GEOMETRY_TYPES, gk("_type", "type")) else {
                out.errors.push(format!("geometry type {}", gk("_type", "type")));
                return;
            };
            let mat = gk("_material", "material");
            let material_index = match mat {
                Value::String(n) => match dict.get(n) {
                    Some(&i) => i,
                    None => {
                        out.errors.push(format!("no material named {n:?}"));
                        return;
                    }
                },
                Value::Object(_) => match GeometryMaterial::parse(mat, v2, None) {
                    Ok(gm) => {
                        out.materials.push(gm);
                        out.materials.len() - 1
                    }
                    Err(err) => {
                        out.errors.push(err);
                        return;
                    }
                },
                _ => {
                    out.errors.push(format!("geometry material {mat}"));
                    return;
                }
            };
            // the primitive at the origin, uncustomized, on no track
            let base = Geometry {
                shape: GEOMETRY_TYPES[shape].to_owned(),
                material: mat.clone(),
                material_index,
                collision: gk("_collision", "collision").as_bool().unwrap_or(false),
                transform: Trs::IDENTITY,
                tracks: Vec::new(),
                active: true,
                light_type: None,
                light_id: None,
                tube_alpha_mul: None,
                tube_fog_mul: None,
            };
            // the new object (`{type}{shaderType}`, a GameCore root) joins the list at once; the lookup snapshot
            // refreshes only after a duplication
            let name = format!("{}{}", GEOMETRY_TYPES[shape], out.materials[material_index].shader);
            // Chroma rejects geometry with an id (the v3 keys, for both versions) after the object exists: it stays
            if !e["id"].is_null() || !e["lookupMethod"].is_null() {
                add_geometry(out, objs, core_roots, base, &name);
                out.errors.push("geometry with an id".into());
                return;
            }
            let mut g = base.clone();
            if let Some(a) = active {
                g.active = a;
            }
            // a GameCore root: world values are local
            td.apply(&mut g.transform, None);
            if is_light_shader(&out.materials[material_index].shader) {
                g.light_type = light_type;
                g.light_id = light_id;
                g.tube_alpha_mul = tube_alpha_mul;
                g.tube_fog_mul = tube_fog_mul;
            }
            g.tracks = tracks;
            match dupe {
                // `duplicate` on a geometry entry: the created object stays as it is (its light never registers), the
                // entry applies to its `{name}(Clone)` copies
                Some(n) => {
                    add_geometry(out, objs, core_roots, base, &name);
                    for _ in 0..n.max(0) {
                        add_geometry(out, objs, core_roots, g.clone(), &format!("{name}(Clone)"));
                    }
                    *searchable = objs.len();
                }
                None => add_geometry(out, objs, core_roots, g, &name),
            }
            return;
        }
        let (Some(id), Some(method)) = (e[k("_id", "id")].as_str(), e[k("_lookupMethod", "lookupMethod")].as_str()) else {
            out.errors.push(format!("no id / lookupMethod: {e}"));
            return;
        };
        let found = match lookups.get(objs, *searchable, id, method) {
            Some(f) if !f.is_empty() => f.to_vec(),
            Some(_) => {
                out.errors.push(format!("{method} {id:?} found nothing"));
                return;
            }
            None => {
                out.errors.push(format!("{method} {id:?}: bad lookup"));
                return;
            }
        };
        let mut targets: Vec<NodeRef> = Vec::new();
        if let Some(count) = dupe {
            if found.len() > 100 {
                out.errors.push(format!("{method} {id:?}: duplicating {} objects", found.len()));
                return;
            }
            for &f in &found {
                let o = objs[f].node;
                // the source's own name (a copy of "Name(Clone)" is "Name(Clone)(Clone)")
                let name = objs[f].id.rsplit(']').next().unwrap_or("").to_owned();
                if o.instance == THEATER_INSTANCE {
                    // only copies of the mod's screen are modelled
                    let (part, k) = out.theater[o.node as usize];
                    let Some((root, _)) = theater.as_ref() else { continue };
                    if part != TheaterPart::Screen {
                        continue;
                    }
                    for _ in 0..count.max(0) {
                        targets.push(add_theater_copy(out, objs, root, k, &name));
                    }
                    continue;
                }
                if o.instance == GEOMETRY_INSTANCE {
                    // a copy of the current state; DuplicateInitializer destroys the copy's TransformController and its
                    // light's requested key
                    for _ in 0..count.max(0) {
                        let mut g = out.geometry[o.node as usize].clone();
                        g.tracks.clear();
                        g.light_id = None;
                        targets.push(NodeRef { instance: GEOMETRY_INSTANCE, node: out.geometry.len() as u32 });
                        add_geometry(out, objs, core_roots, g, &format!("{name}(Clone)"));
                    }
                    continue;
                }
                let (parent, parent_instance) = if o.instance == 0 {
                    (env.nodes[o.node as usize].parent, 0)
                } else {
                    let inst = &env.instances[o.instance as usize - 1];
                    // duplicating a ring clone or an object inside a copy is not modelled
                    if inst.manager != u32::MAX || o.node != inst.template {
                        continue;
                    }
                    (inst.parent, inst.parent_instance)
                };
                for _ in 0..count.max(0) {
                    env.instances.push(RingInstance { manager: u32::MAX, index: u32::MAX, template: o.node, parent, parent_instance });
                    out.duplicates += 1;
                    let instance = env.instances.len() as u32;
                    let r = NodeRef { instance, node: o.node };
                    // SetParent(parent, true): the original's pose, as its parent's last child
                    if let Some(t) = out.rest.get(&o).copied() {
                        out.rest.insert(r, t);
                    }
                    // the rings its managers spawned under themselves come along
                    let ring_children = copy_rings(env, out, o, instance, &name, ring_managers);
                    let prefix = match parent {
                        Some(p) => {
                            let pr = NodeRef { instance: parent_instance, node: p };
                            let sib = env.nodes[p as usize].children.len() + env.instances.iter().filter(|i| i.parent == Some(p) && i.parent_instance == parent_instance).count() - 1;
                            let pid = objs.iter().find(|x| x.node == pr).map_or(String::new(), |x| x.id.clone());
                            format!("{pid}.[{sib}]{name}(Clone)")
                        }
                        // a copy of an environment root: the scene's next root
                        None => {
                            *scene_roots += 1;
                            format!("{scene}.[{}]{name}(Clone)", *scene_roots - 1)
                        }
                    };
                    objs.push(EnvObject { id: prefix.clone(), node: r });
                    let mut sub = Vec::new();
                    copy_ids(env, instance, o.node, &prefix, &ring_children, &mut sub);
                    objs.extend(sub);
                    targets.push(r);
                }
            }
            *searchable = objs.len();
        } else {
            targets = found.iter().map(|&f| objs[f].node).collect();
        }
        for r in targets {
            if r.instance == THEATER_INSTANCE {
                // a screen's activeSelf, TransformData (world = local) and tracks; the root's activeSelf
                out.cinema_touched = true;
                match out.theater[r.node as usize] {
                    (TheaterPart::Screen, k) => {
                        let c = &mut out.cinema[k];
                        if let Some(a) = active {
                            c.active = a;
                        }
                        td.apply(&mut c.transform, None);
                        if !tracks.is_empty() {
                            c.tracks = tracks.clone();
                        }
                    }
                    (TheaterPart::Root, _) => {
                        if let Some(a) = active {
                            out.theater_root_active = a;
                        }
                    }
                    _ => {}
                }
                continue;
            }
            if r.instance == GEOMETRY_INSTANCE {
                let g = &mut out.geometry[r.node as usize];
                if let Some(a) = active {
                    g.active = a;
                }
                td.apply(&mut g.transform, None);
                // its light registers at its own Start; a non-light primitive has no light components
                if is_light_shader(&out.materials[g.material_index].shader) {
                    g.light_type = light_type.or(g.light_type);
                    g.light_id = light_id.or(g.light_id);
                    g.tube_alpha_mul = tube_alpha_mul.or(g.tube_alpha_mul);
                    g.tube_fog_mul = tube_fog_mul.or(g.tube_fog_mul);
                }
                // TransformControllerFactory.Create(overwrite: true)
                if !tracks.is_empty() {
                    g.tracks = tracks.clone();
                }
                continue;
            }
            if let Some(a) = active {
                out.active.insert(r, a);
            }
            if !td.is_empty() {
                let parent = parent_ref(env, r).map(|p| world_of(env, &out.rest, p));
                let mut local = out.rest.get(&r).copied().unwrap_or(env.nodes[r.node as usize].rest);
                td.apply(&mut local, parent);
                out.rest.insert(r, local);
                // TrackLaneRingOffset.SetTransform on a ring clone's root (on an ancestor of rings: not modelled)
                let ring_root = r.instance != 0 && {
                    let inst = &env.instances[r.instance as usize - 1];
                    inst.manager != u32::MAX && inst.template == r.node
                };
                if ring_root {
                    let e = out.ring_sets.entry(r).or_insert((false, false));
                    e.0 |= td.position.is_some() || td.local_position.is_some();
                    e.1 |= td.rotation.is_some() || td.local_rotation.is_some();
                }
            }
            if light_type.is_some() || light_id.is_some() {
                out.light_custom.push(LightCustom { target: r, light_type, light_id });
            }
            // TubeBloomLightCustomizer: every TubeBloomPrePassLight of the subtree, inactive ones included
            if tube.is_object() && (tube_alpha_mul.is_some() || tube_fog_mul.is_some()) {
                out.tube_components.push((r, tube_alpha_mul, tube_fog_mul));
            }
            // BloomFogCustomizer, when the subtree has a BloomFogEnvironment
            let fog = &comps["BloomFogEnvironment"];
            if fog.is_object() && has_fog_component(env, r.node) {
                for (i, key) in ["attenuation", "offset", "startY", "height"].iter().enumerate() {
                    if let Some(v) = flt(&fog[*key]) {
                        out.fog[i] = Some(v);
                    }
                }
            }
            if !tracks.is_empty() {
                out.tracks.push((r, tracks.clone()));
            }
        }
    }
}

/// The rings a duplicate of `src` copies ([`RingCopy`]): every ring clone parented into `src`'s subtree, as rings of the
/// copy `dup`. Each keeps its ring's pose, activeSelf and TrackLaneRingOffset state, but no tracks. Returns the copied
/// rings per parent node, in child order.
fn copy_rings(env: &mut Env, out: &mut Plan, src: NodeRef, dup: u32, name: &str, ring_managers: usize) -> HashMap<u32, Vec<u32>> {
    let sub: std::collections::HashSet<u32> = env.subtree(src.node).into_iter().collect();
    let found: Vec<usize> = (0..env.instances.len())
        .filter(|&k| {
            let i = &env.instances[k];
            i.manager != u32::MAX && i.parent_instance == src.instance && i.parent.is_some_and(|p| sub.contains(&p))
        })
        .collect();
    let mut by_parent: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut copy_of: HashMap<u32, u32> = HashMap::new();
    for k in found {
        let ring = env.instances[k].clone();
        let Some(parent) = ring.parent else { continue };
        let manager = *copy_of.entry(ring.manager).or_insert_with(|| {
            // the copy's GameObject: the duplicated object itself ("Name(Clone)") or a node inside it (its own name)
            let copy_name = if parent == src.node { format!("{name}(Clone)") } else { env.nodes[parent as usize].name.clone() };
            out.ring_copies.push(RingCopy { source: ring.manager, instances: Vec::new(), name: copy_name });
            (ring_managers + out.ring_copies.len() - 1) as u32
        });
        env.instances.push(RingInstance { manager, index: ring.index, template: ring.template, parent: Some(parent), parent_instance: dup });
        let copy = env.instances.len() as u32;
        out.ring_copies[manager as usize - ring_managers].instances.push(copy);
        for n in env.subtree(ring.template) {
            let (a, b) = (NodeRef { instance: k as u32 + 1, node: n }, NodeRef { instance: copy, node: n });
            if let Some(t) = out.rest.get(&a).copied() {
                out.rest.insert(b, t);
            }
            if let Some(&on) = out.active.get(&a) {
                out.active.insert(b, on);
            }
            if let Some(&s) = out.ring_sets.get(&a) {
                out.ring_sets.insert(b, s);
            }
        }
        by_parent.entry(parent).or_default().push(copy);
    }
    by_parent
}

/// [`subtree_ids`] of a duplicate: each node's copied rings follow its own children (they spawned after the scene
/// loaded), each `{ring}(Clone)` with its subtree.
fn copy_ids(env: &Env, instance: u32, node: u32, prefix: &str, rings: &HashMap<u32, Vec<u32>>, out: &mut Vec<EnvObject>) {
    let children = &env.nodes[node as usize].children;
    for (s, &c) in children.iter().enumerate() {
        let id = format!("{prefix}.[{s}]{}", env.nodes[c as usize].name);
        out.push(EnvObject { id: id.clone(), node: NodeRef { instance, node: c } });
        copy_ids(env, instance, c, &id, rings, out);
    }
    for (j, &ring) in rings.get(&node).into_iter().flatten().enumerate() {
        let t = env.instances[ring as usize - 1].template;
        let id = format!("{prefix}.[{}]{}(Clone)", children.len() + j, env.nodes[t as usize].name);
        out.push(EnvObject { id: id.clone(), node: NodeRef { instance: ring, node: t } });
        subtree_ids(env, ring, t, &id, out);
    }
}

/// A geometry object joins Chroma's GameObject list as the GameCore root `name`.
fn add_geometry(out: &mut Plan, objs: &mut Vec<EnvObject>, core_roots: &mut u32, g: Geometry, name: &str) {
    objs.push(EnvObject { id: format!("{GAME_CORE}.[{}]{name}", *core_roots), node: NodeRef { instance: GEOMETRY_INSTANCE, node: out.geometry.len() as u32 } });
    *core_roots += 1;
    out.geometry.push(g);
}

/// Cinema's GameObjects as GetAllGameObjects lists them: the scene root "PlaybackManager" with "CinemaScreen" (at the
/// placement), its "Body" and "TheaterDirectionalLight". Runtime objects older than the ring clones, so listed after
/// them, newest first (not checked against a game list). Returns the root's id and the placement.
fn add_theater(out: &mut Plan, objs: &mut Vec<EnvObject>, scene: &str, root_index: u32, t: TheaterScreen) -> (String, Trs) {
    let root = format!("{scene}.[{root_index}]PlaybackManager");
    let screen = format!("{root}.[0]CinemaScreen");
    let placement = Trs { translation: t.position, rotation: euler_deg(t.rotation.x, t.rotation.y, t.rotation.z), scale: Vec3::ONE };
    out.cinema.push(CinemaCopy { transform: placement, tracks: Vec::new(), active: true });
    out.theater_root_active = true;
    let mut add = Vec::new();
    for (part, id) in [(TheaterPart::Light, format!("{screen}.[1]TheaterDirectionalLight")), (TheaterPart::Body, format!("{screen}.[0]Body")), (TheaterPart::Screen, screen.clone()), (TheaterPart::Root, root.clone())] {
        add.push(EnvObject { id, node: NodeRef { instance: THEATER_INSTANCE, node: out.theater.len() as u32 } });
        out.theater.push((part, 0));
    }
    let at = objs.iter().position(|o| o.node.instance == 0).unwrap_or(objs.len());
    objs.splice(at..at, add);
    (root, placement)
}

/// Chroma's duplicate of screen copy `src`: the root's next child with the source's pose and activeSelf but no tracks,
/// its Body and light listed after it. Returns its screen.
fn add_theater_copy(out: &mut Plan, objs: &mut Vec<EnvObject>, root: &str, src: usize, name: &str) -> NodeRef {
    let k = out.cinema.len();
    let copy = CinemaCopy { tracks: Vec::new(), ..out.cinema[src].clone() };
    out.cinema.push(copy);
    let id = format!("{root}.[{k}]{name}(Clone)");
    let screen = NodeRef { instance: THEATER_INSTANCE, node: out.theater.len() as u32 };
    for (part, id) in [(TheaterPart::Screen, id.clone()), (TheaterPart::Body, format!("{id}.[0]Body")), (TheaterPart::Light, format!("{id}.[1]TheaterDirectionalLight"))] {
        objs.push(EnvObject { id, node: NodeRef { instance: THEATER_INSTANCE, node: out.theater.len() as u32 } });
        out.theater.push((part, k));
    }
    screen
}

/// The BloomFogSO parameters Chroma changes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EnvFog {
    /// attenuation, offset, heightFogStartY, heightFogHeight; None = the environment's value.
    pub params: [Option<f32>; 4],
    /// FogAnimatorV2 took over (BloomFogSO._transition = 1): its CreateInstance'd params object keeps the defaults in
    /// its other fields (autoExposureLimit 1000, legacyAutoExposure false).
    pub transition: bool,
}

/// Chroma's per-frame component state the renderer applies (MaterialColorAnimator, the fog customizers and animators,
/// the tube customizers and AnimateComponent), evaluated at the Heck track frame.
#[derive(Clone, Debug, Default)]
pub struct EnvComponents {
    pub v2: bool,
    /// Per geometry material: its tracks and the ≥1.40.8 empty-keywords quirk (alpha 0).
    pub materials: Vec<(Vec<String>, bool)>,
    pub fog_static: [Option<f32>; 4],
    /// Tracks of objects with a BloomFogEnvironment below them.
    pub fog_tracks: Vec<String>,
    /// (tube unit, colorAlphaMultiplier, bloomFogIntensityMultiplier).
    pub tube_static: Vec<(u32, Option<f32>, Option<f32>)>,
    /// Per track, the tube units of its objects' subtrees.
    pub tube_tracks: Vec<(String, Vec<u32>)>,
}

impl EnvComponents {
    pub fn is_empty(&self) -> bool {
        self.materials.iter().all(|m| m.0.is_empty()) && self.fog_static.iter().all(Option::is_none) && self.fog_tracks.is_empty() && self.tube_static.is_empty() && self.tube_tracks.is_empty()
    }

    /// The static part alone: the materials keep their colors.
    pub fn write_static(&self, materials: &mut Vec<Option<[f32; 4]>>, fog: &mut EnvFog, tubes: &mut Vec<(u32, Option<f32>, Option<f32>)>) {
        materials.clear();
        materials.resize(self.materials.len(), None);
        *fog = EnvFog { params: self.fog_static, transition: false };
        tubes.clear();
        tubes.extend(self.tube_static.iter().copied());
        tubes.sort_by_key(|x| x.0);
    }

    /// The material colors (None: the material keeps its color), fog and tube multipliers (sorted by unit) at `tf`.
    pub fn write(&self, heck: &Heck, tf: &TrackFrame, materials: &mut Vec<Option<[f32; 4]>>, fog: &mut EnvFog, tubes: &mut Vec<(u32, Option<f32>, Option<f32>)>) {
        let id = |n: &str| heck.track_ids.get(n).copied();
        let t = tf.time;
        // MaterialColorAnimator.Tick: GetColorOffset(null, tracks, 0), the tracks' `color` times their path color at 0
        // (several tracks: the products)
        materials.clear();
        for (names, glowing) in &self.materials {
            let ids: Vec<u32> = names.iter().filter_map(|n| id(n)).collect();
            if ids.is_empty() {
                materials.push(None);
                continue;
            }
            let mul = |a: Option<glam::Vec4>, b: Option<glam::Vec4>| match (a, b) {
                (Some(a), Some(b)) => Some(a * b),
                (a, None) => a,
                (None, b) => b,
            };
            let v4 = |v: Option<PValue>| match v {
                Some(PValue::V4(c)) => Some(c),
                _ => None,
            };
            let mut prop = None;
            let mut path = None;
            for &tr in &ids {
                prop = mul(prop, v4(heck.value(tf, tr, Prop::Color)));
                path = mul(path, v4(heck.path(tf, tr, crate::heck::PathProp::Color, 0.0)));
            }
            materials.push(mul(prop, path).map(|c| {
                let a = if *glowing { 0.0 } else { c.w };
                [c.x, c.y, c.z, a]
            }));
        }
        *fog = EnvFog { params: self.fog_static, transition: false };
        if self.v2 {
            // FogAnimatorV2.Tick: once an AssignFogTrack fired, every value the assigned track has overwrites its params
            // object (seeded from the environment's); values written under an earlier assignment persist
            let n = heck.fog.partition_point(|a| a.0 <= t);
            if n > 0 {
                fog.transition = true;
                let props = [Prop::FogAttenuation, Prop::FogOffset, Prop::FogStartY, Prop::FogHeight];
                for (i, p) in props.iter().enumerate() {
                    for k in (0..n).rev() {
                        let track = heck.fog[k].1;
                        let v = if k + 1 == n { heck.value(tf, track, *p) } else { heck.value_at(track, *p, heck.fog[k + 1].0, &tf.providers) };
                        if let Some(v) = v {
                            fog.params[i] = Some(v.f());
                            break;
                        }
                    }
                }
            }
        } else if !self.fog_tracks.is_empty() {
            // AnimateComponent BloomFogEnvironment.*: the latest coroutine write across the tracks holds
            let props = [Prop::CompFogAttenuation, Prop::CompFogOffset, Prop::CompFogStartY, Prop::CompFogHeight];
            for (i, p) in props.iter().enumerate() {
                let mut best: Option<(f32, f32, f32)> = None;
                for n in &self.fog_tracks {
                    if let Some(w) = id(n).and_then(|tr| heck.component_write(tr, *p, t, &tf.providers)) {
                        if best.is_none_or(|b| (w.1, w.2) >= (b.1, b.2)) {
                            best = Some(w);
                        }
                    }
                }
                if let Some(b) = best {
                    fog.params[i] = Some(b.0);
                }
            }
        }
        // the tubes' multipliers: the static customization, then the latest AnimateComponent write per tube
        tubes.clear();
        tubes.extend(self.tube_static.iter().copied());
        if !self.tube_tracks.is_empty() {
            for (pi, p) in [Prop::CompTubeColorAlphaMul, Prop::CompTubeBloomFogMul].iter().enumerate() {
                let mut writes: Vec<((f32, f32), f32, &Vec<u32>)> = Vec::new();
                for (n, units) in &self.tube_tracks {
                    if let Some(w) = id(n).and_then(|tr| heck.component_write(tr, *p, t, &tf.providers)) {
                        writes.push(((w.1, w.2), w.0, units));
                    }
                }
                writes.sort_by(|a, b| a.0 .0.total_cmp(&b.0 .0).then(a.0 .1.total_cmp(&b.0 .1)));
                for (_, v, units) in writes {
                    for &u in units {
                        match tubes.iter_mut().find(|x| x.0 == u) {
                            Some(x) => {
                                if pi == 0 {
                                    x.1 = Some(v)
                                } else {
                                    x.2 = Some(v)
                                }
                            }
                            None => tubes.push(if pi == 0 { (u, Some(v), None) } else { (u, None, Some(v)) }),
                        }
                    }
                }
            }
        }
        tubes.sort_by_key(|x| x.0);
    }
}

impl EnvTracks {
    /// The track-driven local transforms at `tf` (TransformController.UpdatePos: per component the tracks combined,
    /// local ?? world; a component no track has a value for keeps the frame's own value). `ring_raw`: per ring system,
    /// each ring's interpolated (rotZ, posZ) this frame.
    pub fn write(&self, heck: &Heck, tf: &TrackFrame, transforms: &mut [Trs], geometry: &mut [Trs], cinema: &mut [(Trs, bool)], ring_raw: &[Vec<(f32, f32)>]) {
        // a name no event uses has no track id
        let resolved = self.resolved.get_or_init(|| {
            let ids = |names: &[String]| names.iter().filter_map(|n| heck.track_ids.get(n).copied()).collect::<Vec<u32>>();
            let entries: Vec<(Vec<u32>, Option<crate::heck::transform::ParentInverse>)> =
                self.entries.iter().map(|(_, names, _, parent)| (ids(names), parent.map(crate::heck::transform::ParentInverse::of))).collect();
            let geometry: Vec<Vec<u32>> = self.geometry.iter().map(|(_, names, _)| ids(names)).collect();
            let cinema: Vec<Vec<u32>> = self.cinema.iter().map(|(_, names, _)| ids(names)).collect();
            let mut groups: Vec<TrackGroup> = Vec::new();
            let mut index: HashMap<Vec<u32>, u32> = HashMap::new();
            let group = entries
                .iter()
                .map(|e| &e.0)
                .chain(geometry.iter())
                .chain(cinema.iter())
                .map(|ids| {
                    if !ids.iter().any(|t| heck.parents.contains_key(t)) {
                        return u32::MAX;
                    }
                    *index.entry(ids.clone()).or_insert_with(|| {
                        let mut assign_times: Vec<f32> = ids.iter().filter_map(|t| heck.parents.get(t)).flatten().map(|a| a.t).collect();
                        assign_times.sort_by(f32::total_cmp);
                        let animated = ids.iter().any(|&t| heck.tracks[t as usize].slot_of.iter().any(|&s| s != u32::MAX));
                        let mut ev: Vec<(f32, f32)> = ids
                            .iter()
                            .flat_map(|&t| heck.tracks[t as usize].slot_of.iter().filter(|&&s| s != u32::MAX).flat_map(|&s| heck.slots[s as usize].events.iter().map(|e| (e.t, e.t + e.dur.max(0.0) * (e.repeat + 1) as f32))))
                            .collect();
                        ev.sort_by(|a, b| a.0.total_cmp(&b.0));
                        let mut latest = f32::NEG_INFINITY;
                        for e in &mut ev {
                            latest = latest.max(e.1);
                            e.1 = latest;
                        }
                        groups.push(TrackGroup { ids: ids.clone(), assign_times, animated, event_times: ev });
                        groups.len() as u32 - 1
                    })
                })
                .collect();
            let posed = |ids: &Vec<u32>| {
                ids.iter().any(|&t| [Prop::Position, Prop::LocalPosition, Prop::Rotation, Prop::LocalRotation, Prop::Scale].iter().any(|&p| heck.tracks[t as usize].slot_of[p as usize] != u32::MAX))
            };
            let geometry_posed = geometry.iter().map(posed).collect();
            let cinema_posed = cinema.iter().map(posed).collect();
            Resolved { entries, geometry, geometry_posed, cinema, cinema_posed, group, groups }
        });
        let get = |ids: &[u32], p: Prop| -> Option<PValue> { controller_value(ids, p, self.v2, |t| heck.value(tf, t, p)) };
        let start_of = |t: &Trs| StartTransform { position: None, local_position: Some(t.translation), rotation: None, local_rotation: Some(t.rotation), scale: Some(t.scale) };
        // Noodle's ParentObject (AssignTrackParent) adopts the object: an assignment already fired on one of its tracks at
        // DelayedStart, else a later one when it fires. Its TransformController writes the tracks' values only on
        // OnEnable / OnTransformParentChanged and when a track UpdatedThisFrame: between writes the object rides with
        // the moving ParentObject. An object's pose under its parent is kept until its write time moves.
        let mut parents = ParentCache::default();
        let view = crate::noodle::FrameView { heck, frame: tf };
        let mut cache = self.adopt_cache.borrow_mut();
        let (group_cache, cache) = &mut *cache;
        group_cache.resize(resolved.groups.len(), None);
        cache.resize(self.entries.len() + self.geometry.len() + self.cinema.len(), None);
        let assign_of = |key: (u32, u32)| &heck.parents[&key.0][key.1 as usize];
        // the components the light show writes every frame and the tracks leave
        let keep = |slot: usize, ids: &[u32], now: &Trs| -> [bool; 3] {
            let d = self.drive.get(slot).copied().unwrap_or([false; 3]);
            let has = |l: Prop, w: Prop| get(ids, l).is_some() || get(ids, w).is_some();
            [d[0] && !has(Prop::LocalPosition, Prop::Position), d[1] && !has(Prop::LocalRotation, Prop::Rotation), d[2] && get(ids, Prop::Scale).is_none()].map(|x| x && now.is_finite())
        };
        let mut adopt = |slot: usize, start: &Trs, orig: Option<glam::Mat4>, now: &Trs, kept: [bool; 3]| -> Option<Trs> {
            let g = resolved.group[slot] as usize;
            let grp = resolved.groups.get(g)?;
            let ids = &grp.ids[..];
            // objects with the same tracks share the owning assignment and the controller's write times
            let gs = {
                // the owning assignment changes only when one of the tracks' assignments fires
                let fired = grp.assign_times.partition_point(|&x| x <= tf.time);
                let mut gs = match group_cache[g] {
                    Some(s) if s.fired == fired => s,
                    _ => {
                        let a = crate::noodle::object_parent(heck, ids, 0.0, tf.time);
                        let assign = a.and_then(|a| {
                            ids.iter().find_map(|&t| heck.parents.get(&t)?.iter().position(|x| std::ptr::eq(x, a)).map(|i| (t, i as u32)))
                        });
                        GroupAdopt { fired, assign, tw: f32::NAN, tw_at: f32::INFINITY, tw_until: f32::NEG_INFINITY }
                    }
                };
                if let Some(key) = gs.assign {
                    // the controller's last write: the hand-over, or a later update of its tracks
                    let attach = assign_of(key).t.max(0.0);
                    if !grp.animated {
                        gs.tw = attach.min(tf.time);
                    } else if gs.tw_at == tf.time || (gs.tw_at <= tf.time && tf.time < gs.tw_until) {
                        // evaluated this frame, or settled with no event since: the same last write
                    } else {
                        gs.tw = ids.iter().map(|&t| heck.last_update_time(t, tf.time)).fold(attach, f32::max).min(tf.time);
                        gs.tw_at = tf.time;
                        let ev = &grp.event_times;
                        // held until its next event, unless a window still runs (a held run inside it can end)
                        let k = ev.partition_point(|e| e.0 <= tf.time);
                        let running = k > 0 && tf.time < ev[k - 1].1;
                        gs.tw_until = if gs.tw < tf.time && !running { ev.get(k).map_or(f32::INFINITY, |e| e.0) } else { tf.time };
                    }
                }
                group_cache[g] = Some(gs);
                gs
            };
            let Some(key) = gs.assign else {
                cache[slot] = None;
                return None;
            };
            let a = assign_of(key);
            let pkey = (a.parent, a.ord);
            let pw = parents.now(pkey, || crate::noodle::parent_world(&view, a, false, 0));
            let attach = a.t.max(0.0);
            let tw = gs.tw;
            let mut st = match cache[slot] {
                Some(s) if s.assign == key => s,
                _ => Adopt { assign: key, tw: f32::NAN, local: glam::Mat4::IDENTITY, pw: glam::Mat4::from_cols_array(&[f32::NAN; 16]), out: Trs::IDENTITY },
            };
            let live = kept.iter().any(|&k| k);
            if st.tw == tw && tw < tf.time {
                if st.pw == pw && !live {
                    cache[slot] = Some(st);
                    return Some(st.out);
                }
            } else {
                st.tw = tw;
                st.local = {
                    let local0 = start_mat(start);
                    // every assignment takes the objects in its ParentObject.Init, at the ParentObject's creation pose
                    let (pa, pa_inv) = parents.attach(pkey, || creation_world(heck, a, &tf.providers));
                    let start_new = if a.world_position_stays {
                        pa_inv * orig.unwrap_or(glam::Mat4::IDENTITY) * local0
                    } else {
                        local0
                    };
                    let (s0, r0, p0) = start_new.to_scale_rotation_translation();
                    let start_t = StartTransform { position: None, local_position: Some(p0), rotation: None, local_rotation: Some(r0), scale: Some(s0) };
                    let (p, r, s) = if tw >= tf.time {
                        transform_controller_local_with(&start_t, &|p| get(ids, p), Some(parents.now_inverse(pkey)))
                    } else {
                        // the values and the parent at the write time (the hand-over's own write: the start pose)
                        let at = crate::noodle::AtTime { heck, t: tw, providers: &tf.providers };
                        let pwt = if tw <= attach { pa } else { crate::noodle::parent_world(&at, a, false, 0) };
                        let get_at = |p: Prop| -> Option<PValue> { controller_value(ids, p, self.v2, |t| heck.value_at(t, p, tw, &tf.providers)) };
                        transform_controller_local_with(&start_t, &get_at, Some(crate::heck::transform::ParentInverse::of(pwt)))
                    };
                    glam::Mat4::from_scale_rotation_translation(s, r, p)
                };
            }
            // a component the light show writes each frame is relative to the ParentObject now
            let under = if live {
                let (s, r, p) = st.local.to_scale_rotation_translation();
                glam::Mat4::from_scale_rotation_translation(if kept[2] { now.scale } else { s }, if kept[1] { now.rotation } else { r }, if kept[0] { now.translation } else { p })
            } else {
                st.local
            };
            let world = pw * under;
            let local = orig.map_or(world, |o| o.inverse() * world);
            let (s, r, p) = local.to_scale_rotation_translation();
            st.pw = pw;
            st.out = Trs { translation: p, rotation: r, scale: s };
            cache[slot] = Some(st);
            Some(st.out)
        };
        let n_entries = self.entries.len();
        // a world `position` / `rotation` under a track-driven ancestor converts through the parent's pose at the
        // controller's write and then rides the parent's later moves
        let parent_at = |chain: &[(Option<usize>, Trs)], tw: f32| -> glam::Mat4 {
            let mut w = glam::Mat4::IDENTITY;
            for (e, rest) in chain {
                w = w * match e {
                    Some(k) => {
                        let ids_k = &resolved.entries[*k].0;
                        let get_k = |p: Prop| controller_value(ids_k, p, self.v2, |t| heck.value_at(t, p, tw, &tf.providers));
                        let (p, r, s) = transform_controller_local_with(&start_of(&self.entries[*k].2), &get_k, Some(crate::heck::transform::ParentInverse::of(w)));
                        glam::Mat4::from_scale_rotation_translation(s, r, p)
                    }
                    None => start_mat(rest),
                };
            }
            w
        };
        for (slot, ((i, _, start, orig), (ids, parent))) in self.entries.iter().zip(&resolved.entries).enumerate() {
            if let Some(link) = self.rings.get(slot).copied().flatten() {
                let (rot_z, pos_z) = ring_raw.get(link.system).and_then(|v| v.get(link.ring)).copied().unwrap_or((0.0, 0.0));
                let has = |l: Prop, w: Prop| get(ids, l).is_some() || get(ids, w).is_some();
                let (p, r, s) = transform_controller_local_with(&start_of(start), &|p| get(ids, p), *parent);
                let offset = super::rings::RingOffset {
                    position: if has(Prop::LocalPosition, Prop::Position) { p } else { link.offset.position },
                    rotation: if has(Prop::LocalRotation, Prop::Rotation) { r } else { link.offset.rotation },
                    ..link.offset
                };
                let pose = offset.pose(rot_z, pos_z, s);
                // under an adopting ParentObject the pose is local to it
                let trs = adopt(slot, start, *orig, &pose, [true, true, false]).unwrap_or(pose);
                if let Some(t) = transforms.get_mut(*i) {
                    *t = trs;
                }
                continue;
            }
            let now = transforms.get(*i).copied().unwrap_or(*start);
            let kept = keep(slot, ids, &now);
            let trs = adopt(slot, start, *orig, &now, kept).unwrap_or_else(|| {
                let world_valued = |w: Prop, l: Prop| get(ids, w).is_some() && get(ids, l).is_none();
                let parent = match self.chains.get(slot).filter(|c| !c.is_empty()) {
                    Some(chain) if world_valued(Prop::Position, Prop::LocalPosition) || world_valued(Prop::Rotation, Prop::LocalRotation) => {
                        let tw = ids.iter().map(|&t| heck.last_update_time(t, tf.time)).fold(f32::NEG_INFINITY, f32::max).min(tf.time);
                        Some(crate::heck::transform::ParentInverse::of(parent_at(chain, tw)))
                    }
                    _ => *parent,
                };
                let base = Trs {
                    translation: if kept[0] { now.translation } else { start.translation },
                    rotation: if kept[1] { now.rotation } else { start.rotation },
                    scale: if kept[2] { now.scale } else { start.scale },
                };
                let (p, r, s) = transform_controller_local_with(&start_of(&base), &|p| get(ids, p), parent);
                Trs { translation: p, rotation: r, scale: s }
            });
            if let Some(t) = transforms.get_mut(*i) {
                *t = trs;
            }
        }
        for (k, ((i, _, start), ids)) in self.geometry.iter().zip(&resolved.geometry).enumerate() {
            if !resolved.geometry_posed[k] && resolved.group[n_entries + k] == u32::MAX {
                continue;
            }
            let trs = adopt(n_entries + k, start, None, start, [false; 3]).unwrap_or_else(|| {
                let (p, r, s) = transform_controller_local_with(&start_of(start), &|p| get(ids, p), None);
                Trs { translation: p, rotation: r, scale: s }
            });
            if let Some(t) = geometry.get_mut(*i) {
                *t = trs;
            }
        }
        // Cinema's screens: world poses like the geometry objects'
        let n_before = n_entries + self.geometry.len();
        for (k, ((i, _, start), ids)) in self.cinema.iter().zip(&resolved.cinema).enumerate() {
            if !resolved.cinema_posed[k] && resolved.group[n_before + k] == u32::MAX {
                continue;
            }
            let trs = adopt(n_before + k, start, None, start, [false; 3]).unwrap_or_else(|| {
                let (p, r, s) = transform_controller_local_with(&start_of(start), &|p| get(ids, p), None);
                Trs { translation: p, rotation: r, scale: s }
            });
            if let Some(t) = cinema.get_mut(*i) {
                t.0 = trs;
            }
        }
    }
}

/// TransformController.UpdatePos's value of a property over its tracks in track order: scales and rotations multiplied,
/// positions summed, tracks without a value skipped; v2 positions × kNoteLinesDistance.
pub(crate) fn controller_value(ids: &[u32], p: Prop, v2: bool, value: impl Fn(u32) -> Option<PValue>) -> Option<PValue> {
    let mut acc: Option<PValue> = None;
    for &t in ids {
        let Some(v) = value(t) else { continue };
        acc = Some(match (acc, v) {
            (None, v) => v,
            (Some(PValue::Q(a)), PValue::Q(b)) => PValue::Q(a * b),
            (Some(PValue::V3(a)), PValue::V3(b)) if matches!(p, Prop::Scale) => PValue::V3(a * b),
            (Some(PValue::V3(a)), PValue::V3(b)) => PValue::V3(a + b),
            (Some(a), _) => a,
        });
    }
    acc.map(|v| match v {
        PValue::V3(x) if v2 && matches!(p, Prop::Position | Prop::LocalPosition) => PValue::V3(x * NOTE_LINES_DISTANCE),
        v => v,
    })
}

fn start_mat(t: &Trs) -> glam::Mat4 {
    glam::Mat4::from_scale_rotation_translation(t.scale, t.rotation, t.translation)
}

/// The world matrix of a new ParentObject when its Init hands the objects over (before its TransformData): a GameObject
/// at the origin, first nested under the ParentObject already owning its parent track (fired earlier in callback order).
/// That outer's worldPositionStays false keeps the identity local (the outer's world then), true keeps it world.
pub(crate) fn creation_world(heck: &Heck, a: &crate::heck::ParentAssign, providers: &crate::heck::providers::ProviderFrame) -> glam::Mat4 {
    let outer = heck.parents.get(&a.parent).and_then(|list| list.iter().filter(|o| o.t < a.t || (o.t == a.t && o.ord < a.ord)).last());
    match outer {
        Some(o) if !o.world_position_stays => crate::noodle::parent_world(&crate::noodle::AtTime { heck, t: a.t, providers }, o, false, 0),
        _ => glam::Mat4::IDENTITY,
    }
}

/// A track group's adoption as last evaluated: the assignments fired then, the owning one ((child track, index in its
/// list); None: not adopted) and the TransformController's last write time.
#[derive(Clone, Copy, Debug)]
struct GroupAdopt {
    fired: usize,
    assign: Option<(u32, u32)>,
    tw: f32,
    /// When `tw` was evaluated and until when it holds.
    tw_at: f32,
    tw_until: f32,
}

/// An adopted object as last evaluated: the owning assignment, the write time of its pose under the parent, that pose,
/// the parent matrix and the output.
#[derive(Clone, Copy, Debug)]
struct Adopt {
    assign: (u32, u32),
    tw: f32,
    local: glam::Mat4,
    pw: glam::Mat4,
    out: Trs,
}

/// Per frame and assignment: each ParentObject's world matrix now (its inverse once asked for) and at its hand-over.
#[derive(Default)]
struct ParentCache {
    now: Vec<((u32, u32), glam::Mat4, Option<crate::heck::transform::ParentInverse>)>,
    attach: Vec<((u32, u32), glam::Mat4, glam::Mat4)>,
}

impl ParentCache {
    fn now(&mut self, key: (u32, u32), f: impl FnOnce() -> glam::Mat4) -> glam::Mat4 {
        if let Some(m) = self.now.iter().find(|x| x.0 == key) {
            return m.1;
        }
        let m = f();
        self.now.push((key, m, None));
        m
    }

    /// The inverse of the matrix [`ParentCache::now`] returned for `key`.
    fn now_inverse(&mut self, key: (u32, u32)) -> crate::heck::transform::ParentInverse {
        let e = self.now.iter_mut().find(|x| x.0 == key).expect("parent evaluated this frame");
        *e.2.get_or_insert_with(|| crate::heck::transform::ParentInverse::of(e.1))
    }

    fn attach(&mut self, key: (u32, u32), f: impl FnOnce() -> glam::Mat4) -> (glam::Mat4, glam::Mat4) {
        if let Some(m) = self.attach.iter().find(|x| x.0 == key) {
            return (m.1, m.2);
        }
        let m = f();
        let inv = m.inverse();
        self.attach.push((key, m, inv));
        (m, inv)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometry_materials() {
        use serde_json::json;
        // enum parsing: names (trimmed, case-sensitive) and declared numbers
        assert_eq!(parse_enum(&SHADER_TYPES, &json!(" BTSPillar ")), Some(5));
        assert_eq!(parse_enum(&SHADER_TYPES, &json!("2")), Some(2));
        assert_eq!(parse_enum(&SHADER_TYPES, &json!("standard")), None);
        assert_eq!(parse_enum(&GEOMETRY_TYPES, &json!("11")), None);
        // the >=1.40.8 quirk: Standard with an explicit empty keyword list -> Glowing, alpha 0
        let m = GeometryMaterial::parse(&json!({"shader": "Standard", "color": [1, 1, 1], "shaderKeywords": [], "track": "t"}), false, None).unwrap();
        assert!(m.glowing);
        assert_eq!(m.color, Some([1.0, 1.0, 1.0, 0.0]));
        assert_eq!(m.tracks, vec!["t".to_string()]);
        let m = GeometryMaterial::parse(&json!({"_shader": "OpaqueLight", "_color": [2.5, 1.2, 0.3]}), true, Some("x".into())).unwrap();
        assert!(!m.glowing && is_light_shader(&m.shader) && m.keywords.is_none());
        assert_eq!(m.color, Some([2.5, 1.2, 0.3, 1.0]));
        // Obstacle has no environment material; keywords must be strings
        assert!(GeometryMaterial::parse(&json!({"shader": "Obstacle"}), false, None).is_err());
        assert!(GeometryMaterial::parse(&json!({"shader": "Standard", "shaderKeywords": [1]}), false, None).is_err());
    }

    #[test]
    fn lookups() {
        let objs: Vec<EnvObject> = ["E.[0]Environment", "E.[0]Environment.[3]BackColumns.[1]BackColumn", "E.[0]Environment.[4]Laser (2)"]
            .iter()
            .map(|s| EnvObject { id: s.to_string(), node: NodeRef::scene(0) })
            .collect();
        assert_eq!(lookup(&objs, 3, "BackColumn", "Contains"), Some(vec![1]));
        assert_eq!(lookup(&objs, 3, r"\[\d+\]Laser \(\d\)$", "Regex"), Some(vec![2]));
        assert_eq!(lookup(&objs, 3, "E.[0]Environment", "Exact"), Some(vec![0]));
        assert_eq!(lookup(&objs, 3, "E.[0]Environment", "StartsWith").map(|v| v.len()), Some(3));
        assert_eq!(lookup(&objs, 3, "Laser (2)", "EndsWith"), Some(vec![2]));
        // the snapshot: ids past it are not searched
        assert_eq!(lookup(&objs, 1, "Laser", "Contains"), Some(vec![]));
        assert_eq!(lookup(&objs, 3, "x", "Fuzzy"), None);
    }

    #[test]
    fn lookups_across_entries() {
        // a plan's cache: the same pattern again after duplicates appended ids equals a fresh scan of the longer snapshot
        let mut objs: Vec<EnvObject> = ["E.[0]Environment.[4]Laser (2)", "E.[0]Environment.[5]Ring"]
            .iter()
            .map(|s| EnvObject { id: s.to_string(), node: NodeRef::scene(0) })
            .collect();
        let mut cache = Lookups::default();
        let re = r"Laser \(\d\)";
        assert_eq!(cache.get(&objs, 2, re, "Regex"), Some(&[0][..]));
        objs.push(EnvObject { id: "E.[0]Environment.[6]Laser (2)(Clone)".into(), node: NodeRef::scene(0) });
        objs.push(EnvObject { id: "E.[0]Environment.[6]Laser (2)(Clone).[0]Laser (3)".into(), node: NodeRef::scene(0) });
        // the snapshot taken before the second copy's subtree: its ids are not searched yet
        assert_eq!(cache.get(&objs, 3, re, "Regex"), lookup(&objs, 3, re, "Regex").as_deref());
        assert_eq!(cache.get(&objs, 4, re, "Regex"), Some(&[0, 2, 3][..]));
        assert_eq!(cache.get(&objs, 4, "Ring", "EndsWith"), Some(&[1][..]));
        assert_eq!(cache.get(&objs, 4, "(", "Regex"), None);
    }

    /// A Cinema + Chroma map's `^(.*CinemaScreen$|^.*DustPS$)` entries (the screen and three duplicates on their own
    /// tracks, the DustPS copies turned off by a later Contains entry) on a two-node environment, then the tracks' poses.
    #[test]
    fn theater_screen_copies() {
        use crate::heck::providers::ProviderInputs;
        let node = |name: &str, parent: Option<u32>, children: Vec<u32>| bsr_pack::Node { name: name.into(), parent, children, translation: [0.0; 3], rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], mesh: None, extras: Value::Null };
        let nodes = vec![node("Environment", None, vec![1]), node("DustPS", Some(0), vec![])];
        let lighting = Value::Null;
        let tables = super::super::env::EnvTables { nodes: &nodes, extras: None, meshes: &[], materials: &[], lighting: &lighting, light_id_table: None };
        let re = r"^(.*CinemaScreen$|^.*DustPS$)";
        let entries = serde_json::json!([
            {"id": re, "lookupMethod": "Regex", "track": "cine1_4", "duplicate": 1},
            {"id": re, "lookupMethod": "Regex", "track": "cine1_3", "duplicate": 1},
            {"id": re, "lookupMethod": "Regex", "track": "cine1_1"},
            {"id": re, "lookupMethod": "Regex", "track": "cine1_2", "duplicate": 1},
            {"id": "DustPS", "lookupMethod": "Contains", "active": false}
        ]);
        let screen = TheaterScreen { position: Vec3::new(0.0, 3.5, 23.5), rotation: Vec3::ZERO };
        let plan_of = |theater: Option<TheaterScreen>| {
            let mut env = super::super::env::Env::with_quality(&tables, &super::super::GraphicsQuality::default());
            let mut b = PlanBuilder::new(&mut env, Some(entries.clone()), None, None, false, "InterscopeEnvironment", theater, 0);
            while !b.step(&mut env, &mut || true) {}
            (b.finish(), env.instances.len())
        };
        let (p, dups) = plan_of(Some(screen));
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        assert!(p.cinema_touched && p.theater_root_active);
        // the screen and its three copies under the mod's root (the scene's second root), DustPS copied three times
        let tracks: Vec<&str> = p.cinema.iter().map(|c| c.tracks.first().map_or("", String::as_str)).collect();
        assert_eq!(tracks, ["cine1_1", "cine1_4", "cine1_3", "cine1_2"]);
        assert_eq!(dups, 3);
        let ids: Vec<&str> = p.objects.iter().filter(|o| o.node.instance == THEATER_INSTANCE).map(|o| o.id.as_str()).collect();
        let root = "InterscopeEnvironment.[1]PlaybackManager";
        assert!(ids.contains(&format!("{root}.[0]CinemaScreen").as_str()));
        for k in 1..=3 {
            assert!(ids.contains(&format!("{root}.[{k}]CinemaScreen(Clone)").as_str()), "{ids:?}");
            assert!(ids.contains(&format!("{root}.[{k}]CinemaScreen(Clone).[0]Body").as_str()), "{ids:?}");
        }
        // every copy at the placement (Instantiate keeps the world pose), active
        assert!(p.cinema.iter().all(|c| c.active && (c.transform.translation - screen.position).length() < 1e-6));
        // the DustPS copies and the scene's DustPS are off (Contains matches "DustPS(Clone)")
        assert_eq!(p.active.values().filter(|&&on| !on).count(), 4);
        // without a playing video: no Theater objects, the same plan otherwise
        let (q, _) = plan_of(None);
        assert!(q.cinema.is_empty() && !q.cinema_touched);
        // the light, body, screen and root, then a screen, body and light per copy
        assert_eq!(q.objects.len() + 4 + 3 * 3, p.objects.len());

        // the tracks (60 BPM: one beat = 1 s): the map's beat-0 poses, then scale 10 at 200 m
        let m = bsr_format::beatmap::Beatmap::parse(
            br#"{"version":"3.3.0","colorNotes":[],"customData":{"customEvents":[
              {"b":0,"t":"AnimateTrack","d":{"track":"cine1_1","duration":0,"scale":[[1,1,1,0]],"position":[[0,3.5,23.500021,0]],"rotation":[[-12.5,0,0,0]]}},
              {"b":0,"t":"AnimateTrack","d":{"track":"cine1_3","duration":0,"scale":[[1,1,1,0]],"position":[[23.500021,3.5,0,0]],"rotation":[[-12.5,90,0,0]]}},
              {"b":10,"t":"AnimateTrack","d":{"track":"cine1_3","duration":0,"scale":[[10,10,10,0]],"position":[[200,5,0,0]],"rotation":[[0,90,0,0]]}}
            ]}}"#,
            None,
            None,
        )
        .unwrap();
        let heck = Heck::new(&m, &bsr_format::BpmTimeline::new(&m, 60.0));
        let tracks = EnvTracks { cinema: p.cinema.iter().enumerate().map(|(k, c)| (k, c.tracks.clone(), c.transform)).collect(), ..EnvTracks::default() };
        let mut tf = TrackFrame::default();
        let replay = crate::replay::ReplayTrack::default();
        let mut poses = |t: f32| {
            heck.evaluate(t, &replay, &ProviderInputs::default(), &mut tf);
            let mut out: Vec<(Trs, bool)> = p.cinema.iter().map(|c| (c.transform, c.active)).collect();
            tracks.write(&heck, &tf, &mut [], &mut [], &mut out, &[]);
            out
        };
        let at1 = poses(1.0);
        // cine1_1 (the mod's screen) tilted back by its track; cine1_3 on the +x side; cine1_4 (no events) at the
        // placement
        assert!((at1[0].0.translation - Vec3::new(0.0, 3.5, 23.500021)).length() < 1e-5);
        assert!(at1[0].0.rotation.angle_between(euler_deg(-12.5, 0.0, 0.0)) < 1e-4);
        assert!((at1[2].0.translation - Vec3::new(23.500021, 3.5, 0.0)).length() < 1e-5);
        assert!(at1[2].0.rotation.angle_between(euler_deg(-12.5, 90.0, 0.0)) < 1e-4);
        assert!((at1[1].0.translation - screen.position).length() < 1e-6);
        let at11 = poses(11.0);
        assert!((at11[2].0.translation - Vec3::new(200.0, 5.0, 0.0)).length() < 1e-4 && (at11[2].0.scale - Vec3::splat(10.0)).length() < 1e-5);
    }

    #[test]
    fn perl_regex_lookups() {
        // a removal over everything under Environment except the listed children: a negative lookahead the regex crate
        // rejects
        let objs: Vec<EnvObject> = [
            "PanicEnvironment.[0]Environment",
            "PanicEnvironment.[0]Environment.[2]NarrowGameHUD",
            "PanicEnvironment.[0]Environment.[3]PlayersPlace",
            "PanicEnvironment.[0]Environment.[4]PlayersPlace.[0]Construction",
            "PanicEnvironment.[0]Environment.[5]TopLaser",
            "PanicEnvironment.[0]Environment.[17]Window",
        ]
        .iter()
        .map(|s| EnvObject { id: s.to_string(), node: NodeRef::scene(0) })
        .collect();
        let re = r"^PanicEnvironment\.\[0\]Environment\.(?!\[\d*\]NarrowGameHUD|\[\d*\]PlayersPlace|\[\d*\]Window).*$";
        assert!(regex::Regex::new(re).is_err());
        assert_eq!(lookup(&objs, objs.len(), re, "Regex"), Some(vec![4]));
        // a backreference and a positive lookbehind
        assert_eq!(lookup(&objs, objs.len(), r"\[(\d)\]Players.*\.\[\1\]", "Regex"), Some(vec![]));
        assert_eq!(lookup(&objs, objs.len(), r"(?<=\]Players)Place$", "Regex"), Some(vec![2]));
        // the cache: the fancy matcher scans only the ids added since
        let mut cache = Lookups::default();
        assert_eq!(cache.get(&objs, 3, re, "Regex"), Some(&[][..]));
        assert_eq!(cache.get(&objs, 6, re, "Regex"), Some(&[4][..]));
        // neither engine parses it
        assert_eq!(lookup(&objs, objs.len(), r"(?<!", "Regex"), None);
    }
}
