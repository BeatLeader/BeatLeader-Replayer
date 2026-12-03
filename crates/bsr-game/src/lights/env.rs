//! The environment as the light show's setup sees it: the pack's node tree (Unity space), the exporter's per-node
//! component tags (glTF extras) and lighting.json.

use std::collections::HashMap;

use bsr_pack::Pack;
use glam::{Quat, Vec3};
use serde_json::Value;

use super::{NodeRef, RingInstance, Trs};

pub(crate) static NULL: Value = Value::Null;

pub(crate) struct EnvNode {
    pub parent: Option<u32>,
    pub children: Vec<u32>,
    pub rest: Trs,
    pub name: String,
    /// activeSelf false at the scene start: serialized so, or deactivated by a quality activator.
    pub inactive: bool,
    /// Deactivated at the scene start by a quality activator ([`activator_off`]).
    pub activator_off: bool,
    /// Under an exporter prefab-source root (the TrackLaneRing templates): an asset, not a scene object.
    pub template: bool,
}

pub(crate) struct Env<'p> {
    pub nodes: Vec<EnvNode>,
    pub extras: Vec<&'p Value>,
    pub lighting: &'p Value,
    /// The materials.json entry of each node's first primitive.
    pub node_material: Vec<Option<&'p Value>>,
    /// Clones spawned at setup (NodeRef instance k + 1).
    pub instances: Vec<RingInstance>,
    by_path: HashMap<String, u32>,
}

fn f32_of(v: &Value, i: usize, def: f32) -> f32 {
    v.get(i).and_then(Value::as_f64).map_or(def, |x| x as f32)
}

/// A view of the environment pack parts the light show reads, so one parsed pack serves both the renderer and the
/// light show.
#[derive(Clone, Copy)]
pub struct EnvTables<'p> {
    pub nodes: &'p [bsr_pack::Node],
    /// The node extras by node index once a renderer took them out of `nodes` (None: read `nodes[i].extras`).
    pub extras: Option<&'p [Value]>,
    pub meshes: &'p [bsr_pack::Mesh],
    pub materials: &'p [bsr_pack::Material],
    pub lighting: &'p Value,
    pub light_id_table: Option<&'p Value>,
}

impl<'p> EnvTables<'p> {
    pub fn of(pack: &'p Pack<'_>) -> EnvTables<'p> {
        EnvTables {
            nodes: &pack.nodes,
            extras: None,
            meshes: &pack.meshes,
            materials: &pack.materials,
            lighting: pack.env_data.get("lighting").unwrap_or(&NULL),
            light_id_table: pack.env_data.get("lightIdTable"),
        }
    }

    pub fn extras(&self, node: usize) -> &'p Value {
        match self.extras {
            Some(e) => e.get(node).unwrap_or(&NULL),
            None => &self.nodes[node].extras,
        }
    }
}

impl<'p> Env<'p> {
    pub fn with_quality(pack: &EnvTables<'p>, quality: &super::GraphicsQuality) -> Env<'p> {
        let lighting = pack.lighting;
        let mut nodes: Vec<EnvNode> = pack
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let serialized_off = pack.extras(i)["inactive"].as_bool() == Some(true);
                let quality_off = activator_off(pack.extras(i), quality);
                EnvNode {
                    parent: n.parent,
                    children: n.children.clone(),
                    rest: Trs {
                        translation: Vec3::from_array(n.translation),
                        rotation: Quat::from_array(n.rotation).normalize(),
                        scale: Vec3::from_array(n.scale),
                    },
                    name: n.name.clone(),
                    inactive: serialized_off || quality_off,
                    activator_off: !serialized_off && quality_off,
                    template: false,
                }
            })
            .collect();
        // prefab-source roots and everything below them
        let mut stack: Vec<u32> = (0..nodes.len() as u32).filter(|&i| pack.extras(i as usize)["prefabRoot"].as_bool() == Some(true)).collect();
        while let Some(i) = stack.pop() {
            nodes[i as usize].template = true;
            stack.extend(nodes[i as usize].children.iter().copied());
        }
        let extras: Vec<&Value> = (0..pack.nodes.len()).map(|i| pack.extras(i)).collect();
        let node_material = pack
            .nodes
            .iter()
            .map(|n| {
                let mesh = pack.meshes.get(n.mesh? as usize)?;
                let m = mesh.primitives.first()?.material?;
                pack.materials.get(m as usize)?.entry.as_ref()
            })
            .collect();
        let mut env = Env { nodes, extras, lighting, node_material, instances: Vec::new(), by_path: HashMap::new() };
        for i in 0..env.nodes.len() as u32 {
            if env.nodes[i as usize].parent.is_none() || !env.nodes[i as usize].template {
                let p = env.path(i);
                env.by_path.entry(p).or_insert(i);
            }
        }
        env
    }

    pub fn ex(&self, node: u32) -> &'p Value {
        self.extras[node as usize]
    }

    /// Node names from the scene root, '/'-joined (lighting.json's node paths).
    pub fn path(&self, node: u32) -> String {
        let mut parts = Vec::new();
        let mut n = Some(node);
        while let Some(i) = n {
            parts.push(self.nodes[i as usize].name.as_str());
            n = self.nodes[i as usize].parent;
        }
        parts.reverse();
        parts.join("/")
    }

    pub fn find_path(&self, path: &str) -> Option<u32> {
        self.by_path.get(path).copied()
    }

    /// The node's subtree in pre-order (self first).
    pub fn subtree(&self, node: u32) -> Vec<u32> {
        let mut out = Vec::new();
        let mut stack = vec![node];
        while let Some(i) = stack.pop() {
            out.push(i);
            for &c in self.nodes[i as usize].children.iter().rev() {
                stack.push(c);
            }
        }
        out
    }

    /// Scene roots in pack order, each walked in pre-order (RingAwakeInstantiator's manager walk); prefab sources
    /// skipped.
    pub fn scene_preorder(&self) -> Vec<u32> {
        let mut out = Vec::new();
        for i in 0..self.nodes.len() as u32 {
            if self.nodes[i as usize].parent.is_none() && !self.nodes[i as usize].template {
                out.extend(self.subtree(i));
            }
        }
        out
    }

    /// activeInHierarchy from the serialized state alone.
    pub fn serialized_active(&self, node: u32) -> bool {
        let mut n = Some(node);
        while let Some(i) = n {
            if self.nodes[i as usize].inactive {
                return false;
            }
            n = self.nodes[i as usize].parent;
        }
        true
    }

    /// Whether a quality activator deactivated the node or an ancestor.
    pub fn activator_off_at(&self, node: u32) -> bool {
        let mut n = Some(node);
        while let Some(i) = n {
            if self.nodes[i as usize].activator_off {
                return true;
            }
            n = self.nodes[i as usize].parent;
        }
        false
    }

    /// The node's world transform at rest (shear dropped).
    pub fn world_rest(&self, node: u32) -> Trs {
        let mut chain = Vec::new();
        let mut n = Some(node);
        while let Some(i) = n {
            chain.push(i);
            n = self.nodes[i as usize].parent;
        }
        let mut w = Trs::IDENTITY;
        for &i in chain.iter().rev() {
            w = w.then(&self.nodes[i as usize].rest);
        }
        w
    }

    /// Transform.rotation at the scene start (a clone's root at its Instantiate pose).
    pub fn start_world_rotation(&self, r: NodeRef) -> Quat {
        if r.instance == 0 {
            return self.world_rest(r.node).rotation;
        }
        let inst = &self.instances[r.instance as usize - 1];
        // Instantiate(prefab, null) keeps the prefab root's rotation as its world rotation; Instantiate(prefab, manager)
        // makes it local to the manager
        let mut root = self.nodes[inst.template as usize].rest.rotation;
        if let Some(p) = inst.parent {
            root = self.start_world_rotation(NodeRef { instance: inst.parent_instance, node: p }) * root;
        }
        let mut chain = Vec::new();
        let mut n = r.node;
        while n != inst.template {
            chain.push(n);
            match self.nodes[n as usize].parent {
                Some(p) => n = p,
                None => break,
            }
        }
        let mut q = root;
        for &i in chain.iter().rev() {
            q *= self.nodes[i as usize].rest.rotation;
        }
        q
    }

    /// The rest position of `node` relative to its ancestor `top`.
    pub fn position_below(&self, node: u32, top: u32) -> Vec3 {
        let mut chain = Vec::new();
        let mut n = Some(node);
        while let Some(i) = n {
            if i == top {
                break;
            }
            chain.push(i);
            n = self.nodes[i as usize].parent;
        }
        let mut w = Trs::IDENTITY;
        for &i in chain.iter().rev() {
            w = w.then(&self.nodes[i as usize].rest);
        }
        w.translation
    }

    /// The clone a NodeRef belongs to; None for scene nodes.
    pub fn instance_of(&self, r: NodeRef) -> Option<&RingInstance> {
        r.instance.checked_sub(1).map(|k| &self.instances[k as usize])
    }

    /// A lighting.json color reference: the source SimpleColorSO's runtime color (its scheme slot when
    /// environmentColorAssets names it, else its serialized sourceColor) times the MultipliedColorSO multiplier.
    pub fn color_ref(&self, entry: &Value, scheme: &super::scheme::ColorScheme) -> Option<super::scheme::Color> {
        if entry.is_null() {
            return None;
        }
        let assets = &self.lighting["environmentColorAssets"];
        let base = match entry["source"].as_str().and_then(|s| assets[s].as_str()) {
            Some(slot) => scheme.slot(slot)?,
            None => super::scheme::color_of(&entry["sourceColor"])?,
        };
        let m = super::scheme::color_of(&entry["multiplier"]).unwrap_or([1.0; 4]);
        Some(super::scheme::mul(base, m))
    }
}

/// Whether a quality activator deactivates the node at the scene start: GraphicSettingsConditionalActivator
/// (SetActive(_activateOnFalse ? !flag : flag)) or ConditionalActivation (a BoolSO, optionally inverted). The burn-mark
/// activators (no lights) are left as serialized. The lights below such an object never register.
pub(crate) fn activator_off(ex: &Value, quality: &super::GraphicsQuality) -> bool {
    let gfx = &ex["gfxActivator"];
    if gfx.is_object() {
        let flag = match gfx["type"].as_str() {
            Some("smoke") => Some(quality.smoke),
            Some("screenDisplacement") => Some(quality.screen_displacement),
            Some("depthTexture") => Some(quality.smoke | quality.screen_displacement),
            _ => None,
        };
        if let Some(flag) = flag {
            let on = if boolv(&gfx["activateOnFalse"], false) { !flag } else { flag };
            if !on {
                return true;
            }
        }
    }
    let cond = &ex["condActivator"];
    if cond.is_object() {
        let flag = if cond["source"].as_str() == Some("MainEffectContainer.PostProcessEnabled") { quality.post_process } else { boolv(&cond["value"], false) };
        let on = if boolv(&cond["activateOnFalse"], false) { !flag } else { flag };
        if !on {
            return true;
        }
    }
    false
}

/// The parent of a scene or clone node (a clone root's: its spawn parent).
pub(crate) fn parent_ref(env: &Env, r: NodeRef) -> Option<NodeRef> {
    if r.instance != 0 {
        let inst = &env.instances[r.instance as usize - 1];
        if r.node == inst.template {
            return inst.parent.map(|p| NodeRef { instance: inst.parent_instance, node: p });
        }
    }
    env.nodes[r.node as usize].parent.map(|p| NodeRef { instance: r.instance, node: p })
}

/// The parent's world matrix of `r` from the rest poses (with `rest` overrides), None for a root.
pub(crate) fn parent_world(env: &Env, rest: &HashMap<NodeRef, Trs>, r: NodeRef) -> Option<glam::Mat4> {
    let mut chain = Vec::new();
    let mut n = parent_ref(env, r);
    while let Some(x) = n {
        chain.push(x);
        n = parent_ref(env, x);
    }
    if chain.is_empty() {
        return None;
    }
    let mut w = Trs::IDENTITY;
    for x in chain.iter().rev() {
        w = w.then(&rest.get(x).copied().unwrap_or(env.nodes[x.node as usize].rest));
    }
    Some(glam::Mat4::from_scale_rotation_translation(w.scale, w.rotation, w.translation))
}

pub(crate) fn vec3_of(v: &Value) -> Option<Vec3> {
    let a = v.as_array()?;
    if a.len() < 3 {
        return None;
    }
    Some(Vec3::new(f32_of(v, 0, 0.0), f32_of(v, 1, 0.0), f32_of(v, 2, 0.0)))
}

pub(crate) fn f32v(v: &Value, def: f32) -> f32 {
    v.as_f64().map_or(def, |x| x as f32)
}

pub(crate) fn i32v(v: &Value, def: i32) -> i32 {
    v.as_i64().map_or(def, |x| x as i32)
}

pub(crate) fn boolv(v: &Value, def: bool) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map_or(def, |x| x != 0.0),
        _ => def,
    }
}

/// None when absent, null or negative.
pub(crate) fn light_id_of(v: &Value) -> Option<i32> {
    v.as_i64().map(|x| x as i32).filter(|&x| x >= 0)
}
