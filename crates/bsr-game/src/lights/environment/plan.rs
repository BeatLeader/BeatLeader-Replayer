use super::super::cinema::TheaterScreen;
use super::super::env::{parent_ref, Env};
use super::super::{NodeRef, RingInstance, Trs, GEOMETRY_INSTANCE};
use super::components::has_fog_component;
use super::duplicates::{add_theater, add_theater_copy, copy_ids, copy_rings};
use super::geometry::{
    add_geometry, is_light_shader, parse_enum, Geometry, GeometryMaterial, GEOMETRY_TYPES,
};
use super::lookup::{object_ids, Lookups};
use super::{CinemaCopy, EnvObject, TheaterPart, THEATER_INSTANCE};
use crate::heck::transform::NOTE_LINES_DISTANCE;
use crate::unity_math::euler_deg;
use glam::{Quat, Vec3};
use serde_json::Value;
use std::collections::HashMap;

/// A TrackLaneRingsManager a duplicate copied with its child rings
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RingCopy {
    pub source: u32,
    /// 1-based NodeRef instances in ring order.
    pub instances: Vec<u32>,
    /// The copy's GameObject name (Chroma's nameFilter / "Big" checks).
    pub name: String,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Resolved {
    pub(super) entries: Vec<(Vec<u32>, Option<crate::heck::transform::ParentInverse>)>,
    pub(super) geometry: Vec<Vec<u32>>,
    /// Per geometry object: one of its tracks animates a transform property
    pub(super) geometry_posed: Vec<bool>,
    pub(super) cinema: Vec<Vec<u32>>,
    pub(super) cinema_posed: Vec<bool>,
    /// Per entry, geometry object, then screen
    pub(super) group: Vec<u32>,
    pub(super) groups: Vec<TrackGroup>,
}

/// Objects with the same track ids
#[derive(Clone, Debug, Default)]
pub(super) struct TrackGroup {
    pub(super) ids: Vec<u32>,
    /// The sorted AssignTrackParent times.
    pub(super) assign_times: Vec<f32>,
    pub(super) animated: bool,
    pub(super) event_times: Vec<(f32, f32)>,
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
    /// Ring clone roots a TransformData moved: (position set, rotation set)
    pub ring_sets: HashMap<NodeRef, (bool, bool)>,
    /// SetActive and LegacyEnvironmentRemoval results.
    pub active: HashMap<NodeRef, bool>,
    pub duplicates: usize,
    pub ring_copies: Vec<RingCopy>,
    pub light_custom: Vec<LightCustom>,
    pub tracks: Vec<(NodeRef, Vec<String>)>,
    pub geometry: Vec<Geometry>,
    /// MaterialsManager's: the beatmap's `materials` dict
    pub materials: Vec<GeometryMaterial>,
    /// TubeBloomLightCustomizer on found objects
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
    /// Per entry: what it acted on (a duplicate's copies, the geometry it made), for the map editor.
    pub entry_targets: Vec<Vec<NodeRef>>,
}

fn geometry_refs(nodes: std::ops::Range<u32>) -> Vec<NodeRef> {
    nodes
        .map(|node| NodeRef {
            instance: GEOMETRY_INSTANCE,
            node,
        })
        .collect()
}

pub(super) fn vec3(v: &Value) -> Option<Vec3> {
    let a = v.as_array()?;
    if a.len() < 3 {
        return None;
    }
    let f = |i: usize| a[i].as_f64().unwrap_or(0.0) as f32;
    Some(Vec3::new(f(0), f(1), f(2)))
}

pub(super) struct TransformData {
    pub(super) scale: Option<Vec3>,
    pub(super) position: Option<Vec3>,
    pub(super) rotation: Option<Quat>,
    pub(super) local_position: Option<Vec3>,
    pub(super) local_rotation: Option<Quat>,
}

impl TransformData {
    pub(super) fn of(e: &Value, v2: bool) -> TransformData {
        let k = |a: &str, b: &str| &e[if v2 { a } else { b }];
        let m = |v: Option<Vec3>| {
            if v2 {
                v.map(|p| p * NOTE_LINES_DISTANCE)
            } else {
                v
            }
        };
        let q = |v: Option<Vec3>| v.map(|r| euler_deg(r.x, r.y, r.z));
        TransformData {
            scale: vec3(k("_scale", "scale")),
            position: m(vec3(k("_position", "position"))),
            rotation: q(vec3(k("_rotation", "rotation"))),
            local_position: m(vec3(k("_localPosition", "localPosition"))),
            local_rotation: q(vec3(k("_localRotation", "localRotation"))),
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.scale.is_none()
            && self.position.is_none()
            && self.rotation.is_none()
            && self.local_position.is_none()
            && self.local_rotation.is_none()
    }

    pub(super) fn apply(&self, local: &mut Trs, parent: Option<Trs>) {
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

pub(super) fn world_of(env: &Env, rest: &HashMap<NodeRef, Trs>, r: NodeRef) -> Trs {
    let local = rest
        .get(&r)
        .copied()
        .unwrap_or(env.nodes[r.node as usize].rest);
    match parent_ref(env, r) {
        Some(p) => world_of(env, rest, p).then(&local),
        None => local,
    }
}

/// DelayedStart in steps, one entry at a time.
pub(crate) struct PlanBuilder {
    pub(super) out: Plan,
    pub(super) objs: Vec<EnvObject>,
    pub(super) entries: Vec<Value>,
    pub(super) next: usize,
    pub(super) v2: bool,
    pub(super) scene: String,
    pub(super) searchable: usize,
    pub(super) lookups: Lookups,
    pub(super) scene_roots: u32,
    pub(super) core_roots: u32,
    pub(super) dict: HashMap<String, usize>,
    /// Cinema's root id and the screen's placement.
    pub(super) theater: Option<(String, Trs)>,
    pub(super) ring_managers: usize,
}

impl PlanBuilder {
    /// The part before the entries: the GradientBackground, LegacyEnvironmentRemoval (v2)
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        env: &mut Env,
        entries: Option<Value>,
        materials: Option<Value>,
        removal: Option<Value>,
        v2: bool,
        scene: &str,
        theater: Option<TheaterScreen>,
        ring_managers: usize,
    ) -> PlanBuilder {
        let mut out = Plan {
            v2,
            ..Plan::default()
        };
        let mut objs = object_ids(env, scene);
        // the environment scene's roots (Cinema's root is the next one)
        let roots = env
            .nodes
            .iter()
            .filter(|n| n.parent.is_none() && !n.template)
            .count() as u32;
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
                // LegacyEnvironmentRemoval.Init: name Contains
                let names: Vec<&str> = list.iter().filter_map(Value::as_str).collect();
                for o in &objs {
                    if o.node.instance == THEATER_INSTANCE {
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
                    let name = if o.node.instance != 0
                        && o.node.node == env.instances[o.node.instance as usize - 1].template
                    {
                        format!("{name}(Clone)")
                    } else {
                        name.clone()
                    };
                    // GameCore ring clones are not environment-scene objects
                    let core = o.node.instance != 0
                        && env.instances[o.node.instance as usize - 1].parent.is_none();
                    for s in &names {
                        if core && *s != "TrackLaneRing" && *s != "BigTrackLaneRing" {
                            continue;
                        }
                        if name.contains(s) && !(*s == "TrackLaneRing" && name.contains("Big")) {
                            out.active.insert(o.node, false);
                        }
                    }
                }
                if !names.is_empty() {
                    return done(out, objs, theater);
                }
            }
        }
        let Some(Value::Array(entries)) = entries else {
            return done(out, objs, theater);
        };
        let searchable = objs.len();
        let lookups = Lookups::default();
        // Root indices of the objects DelayedStart adds as roots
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
        PlanBuilder {
            out,
            objs,
            entries,
            next: 0,
            v2,
            scene: scene.to_owned(),
            searchable,
            lookups,
            scene_roots,
            core_roots,
            dict,
            theater,
            ring_managers,
        }
    }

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
        // Theater's PrepareClonedScreens (before song time 0)
        if let (Some((_, placement)), Some(c)) = (&self.theater, out.cinema.first_mut()) {
            c.transform = *placement;
        }
        out
    }

    pub(super) fn entry(&mut self, env: &mut Env, e: &Value) {
        let PlanBuilder {
            out,
            objs,
            searchable,
            lookups,
            scene_roots,
            core_roots,
            dict,
            v2,
            scene,
            theater,
            ring_managers,
            ..
        } = self;
        let ring_managers = *ring_managers;
        let v2 = *v2;
        let scene = scene.as_str();
        out.entry_targets.push(Vec::new());
        let k = |a: &'static str, b: &'static str| if v2 { a } else { b };
        let td = TransformData::of(e, v2);
        let active = e[k("_active", "active")].as_bool();
        let dupe = e[k("_duplicate", "duplicate")]
            .as_f64()
            .map(|x| x.round_ties_even() as i64);
        let tracks = crate::heck::track_names(&e[k("_track", "track")]);
        let comps = if v2 {
            Value::Null
        } else {
            e["components"].clone()
        };
        if !comps.is_null() && !comps.is_object() {
            out.errors.push(format!("components is not an object: {e}"));
            return;
        }
        let int = |v: &Value| v.as_f64().map(|x| x.round_ties_even() as i32);
        let flt = |v: &Value| v.as_f64().map(|x| x as f32);
        // v2's `_lightID` customizes the found objects even without a duplicate
        let light_type = int(&comps["ILightWithId"]["type"]);
        let light_id = if v2 {
            int(&e["_lightID"])
        } else {
            int(&comps["ILightWithId"]["lightID"])
        };
        let tube = &comps["TubeBloomPrePassLight"];
        let (tube_alpha_mul, tube_fog_mul) = (
            flt(&tube["colorAlphaMultiplier"]),
            flt(&tube["bloomFogIntensityMultiplier"]),
        );
        let geometry = &e[k("_geometry", "geometry")];
        if geometry.is_object() {
            // GeometryFactory.Create: type and material are required
            let gk = |a: &'static str, b: &'static str| &geometry[if v2 { a } else { b }];
            let Some(shape) = parse_enum(&GEOMETRY_TYPES, gk("_type", "type")) else {
                out.errors
                    .push(format!("geometry type {}", gk("_type", "type")));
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
            // the new object (`{type}{shaderType}`, a GameCore root) joins the list at once
            let name = format!(
                "{}{}",
                GEOMETRY_TYPES[shape], out.materials[material_index].shader
            );
            let first = out.geometry.len() as u32;
            // Chroma rejects geometry with an id
            if !e["id"].is_null() || !e["lookupMethod"].is_null() {
                add_geometry(out, objs, core_roots, base, &name);
                out.errors.push("geometry with an id".into());
                *out.entry_targets.last_mut().unwrap() = geometry_refs(first..first + 1);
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
            // a duplicate's base stays where it was made: the entry moves its copies
            let made = match dupe {
                Some(n) => {
                    add_geometry(out, objs, core_roots, base, &name);
                    for _ in 0..n.max(0) {
                        add_geometry(out, objs, core_roots, g.clone(), &format!("{name}(Clone)"));
                    }
                    *searchable = objs.len();
                    first + 1..out.geometry.len() as u32
                }
                None => {
                    add_geometry(out, objs, core_roots, g, &name);
                    first..first + 1
                }
            };
            *out.entry_targets.last_mut().unwrap() = geometry_refs(made);
            return;
        }
        let (Some(id), Some(method)) = (
            e[k("_id", "id")].as_str(),
            e[k("_lookupMethod", "lookupMethod")].as_str(),
        ) else {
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
                out.errors.push(format!(
                    "{method} {id:?}: duplicating {} objects",
                    found.len()
                ));
                return;
            }
            for &f in &found {
                let o = objs[f].node;
                let name = objs[f].id.rsplit(']').next().unwrap_or("").to_owned();
                if o.instance == THEATER_INSTANCE {
                    // only copies of the mod's screen are modelled
                    let (part, k) = out.theater[o.node as usize];
                    let Some((root, _)) = theater.as_ref() else {
                        continue;
                    };
                    if part != TheaterPart::Screen {
                        continue;
                    }
                    for _ in 0..count.max(0) {
                        targets.push(add_theater_copy(out, objs, root, k, &name));
                    }
                    continue;
                }
                if o.instance == GEOMETRY_INSTANCE {
                    for _ in 0..count.max(0) {
                        let mut g = out.geometry[o.node as usize].clone();
                        g.tracks.clear();
                        g.light_id = None;
                        targets.push(NodeRef {
                            instance: GEOMETRY_INSTANCE,
                            node: out.geometry.len() as u32,
                        });
                        add_geometry(out, objs, core_roots, g, &format!("{name}(Clone)"));
                    }
                    continue;
                }
                let (parent, parent_instance) = if o.instance == 0 {
                    (env.nodes[o.node as usize].parent, 0)
                } else {
                    let inst = &env.instances[o.instance as usize - 1];
                    if o.node != inst.template {
                        (env.nodes[o.node as usize].parent, o.instance)
                    } else if inst.manager != u32::MAX {
                        continue;
                    } else {
                        (inst.parent, inst.parent_instance)
                    }
                };
                for _ in 0..count.max(0) {
                    env.instances.push(RingInstance {
                        manager: u32::MAX,
                        index: u32::MAX,
                        template: o.node,
                        parent,
                        parent_instance,
                    });
                    out.duplicates += 1;
                    let instance = env.instances.len() as u32;
                    let r = NodeRef {
                        instance,
                        node: o.node,
                    };
                    // SetParent(parent, true): the original's pose, as its parent's last child
                    if let Some(t) = out.rest.get(&o).copied() {
                        out.rest.insert(r, t);
                    }
                    let ring_children = copy_rings(env, out, o, instance, &name, ring_managers);
                    let prefix = match parent {
                        Some(p) => {
                            let pr = NodeRef {
                                instance: parent_instance,
                                node: p,
                            };
                            let sib = env.nodes[p as usize].children.len()
                                + env
                                    .instances
                                    .iter()
                                    .filter(|i| {
                                        i.parent == Some(p) && i.parent_instance == parent_instance
                                    })
                                    .count()
                                - 1;
                            let pid = objs
                                .iter()
                                .find(|x| x.node == pr)
                                .map_or(String::new(), |x| x.id.clone());
                            format!("{pid}.[{sib}]{name}(Clone)")
                        }
                        None => {
                            *scene_roots += 1;
                            format!("{scene}.[{}]{name}(Clone)", *scene_roots - 1)
                        }
                    };
                    objs.push(EnvObject {
                        id: prefix.clone(),
                        node: r,
                    });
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
        out.entry_targets.last_mut().unwrap().clone_from(&targets);
        for r in targets {
            if r.instance == THEATER_INSTANCE {
                // a screen's activeSelf, TransformData (world = local) and tracks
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
                let mut local = out
                    .rest
                    .get(&r)
                    .copied()
                    .unwrap_or(env.nodes[r.node as usize].rest);
                td.apply(&mut local, parent);
                out.rest.insert(r, local);
                // TrackLaneRingOffset.SetTransform on a ring clone's root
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
                out.light_custom.push(LightCustom {
                    target: r,
                    light_type,
                    light_id,
                });
            }
            // TubeBloomLightCustomizer: every TubeBloomPrePassLight of the subtree
            if tube.is_object() && (tube_alpha_mul.is_some() || tube_fog_mul.is_some()) {
                out.tube_components.push((r, tube_alpha_mul, tube_fog_mul));
            }
            // BloomFogCustomizer, when the subtree has a BloomFogEnvironment
            let fog = &comps["BloomFogEnvironment"];
            if fog.is_object() && has_fog_component(env, r.node) {
                for (i, key) in ["attenuation", "offset", "startY", "height"]
                    .iter()
                    .enumerate()
                {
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
