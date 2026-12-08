//! Cinema's environment modifications (github.com/BeatSaberTheater/BeatSaberTheater, GPL-3.0).
mod defaults;
use defaults::{defaults, translate};

use std::collections::HashMap;

use glam::{EulerRot, Mat4, Vec3};
use serde_json::Value;

use super::builder::Builder;
use super::env::Env;
use super::runtime::{Op, ToggleOp};
use super::{NodeRef, ToggleKind, Trs};

/// A video config's EnvironmentModification.
#[derive(Clone, Debug, PartialEq)]
pub struct EnvMod {
    pub name: String,
    pub parent: Option<String>,
    pub clone_from: Option<String>,
    pub active: Option<bool>,
    pub position: Option<Vec3>,
    pub rotation: Option<Vec3>,
    pub scale: Option<Vec3>,
}

/// What the mod changes in the environment for a playing video.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CinemaEnv {
    pub defaults: bool,
    pub mods: Vec<EnvMod>,
    pub screen: Option<TheaterScreen>,
}

/// ScreenManager.SetPlacement's world position and Unity euler rotation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TheaterScreen {
    pub position: Vec3,
    pub rotation: Vec3,
}

fn vec3(v: &Value) -> Option<Vec3> {
    let f = |k: &str| v.get(k).and_then(Value::as_f64).map(|x| x as f32);
    Some(Vec3::new(f("x")?, f("y")?, f("z")?))
}

impl CinemaEnv {
    /// From the page's JSON: {defaults, environment: [EnvironmentModification...], screen
    pub fn parse(json: &str) -> Result<CinemaEnv, String> {
        let v: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
        let mods = v["environment"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| {
                Some(EnvMod {
                    name: e["name"].as_str()?.to_owned(),
                    parent: e["parentName"].as_str().map(str::to_owned),
                    clone_from: e["cloneFrom"].as_str().map(str::to_owned),
                    active: e["active"].as_bool(),
                    position: vec3(&e["position"]),
                    rotation: vec3(&e["rotation"]),
                    scale: vec3(&e["scale"]),
                })
            })
            .collect();
        let arr = |a: &Value| -> Option<Vec3> {
            let f = |i: usize| a.get(i).and_then(Value::as_f64).map(|x| x as f32);
            Some(Vec3::new(f(0)?, f(1)?, f(2)?))
        };
        let s = &v["screen"];
        let screen = arr(&s["position"]).map(|position| TheaterScreen {
            position,
            rotation: arr(&s["rotation"]).unwrap_or(Vec3::ZERO),
        });
        Ok(CinemaEnv {
            defaults: v["defaults"].as_bool().unwrap_or(true),
            mods,
            screen,
        })
    }
}

#[derive(Clone, Debug, Default)]
pub struct Applied {
    pub moved: usize,
    pub toggled: usize,
    pub touched: Vec<String>,
    pub skipped: Vec<String>,
}

/// A GameObject of the mod's EnvironmentObjects list.
struct Obj {
    r: NodeRef,
    name: String,
    parent: Option<NodeRef>,
}

struct Edit<'a, 'b, 'p> {
    env: &'a Env<'p>,
    b: &'a mut Builder<'b, 'p>,
    objs: Vec<Obj>,
    index: HashMap<NodeRef, usize>,
    rest: HashMap<NodeRef, Trs>,
    order: Vec<NodeRef>,
    active: HashMap<NodeRef, bool>,
    active_order: Vec<NodeRef>,
    applied: Applied,
}

impl<'a, 'b, 'p> Edit<'a, 'b, 'p> {
    fn name_of(&self, r: NodeRef) -> &str {
        self.index
            .get(&r)
            .map_or("", |&i| self.objs[i].name.as_str())
    }

    fn parent_name(&self, o: &Obj) -> Option<&str> {
        o.parent.map(|p| self.name_of(p))
    }

    fn local(&self, r: NodeRef) -> Trs {
        if let Some(t) = self.rest.get(&r) {
            return *t;
        }
        match self.b.driven_of.get(&r) {
            Some(&i) => self.b.rig.transform_rest[i],
            None => self.b.rest_of(r),
        }
    }

    fn world(&self, r: NodeRef) -> Trs {
        let mut chain = vec![r];
        let mut n = super::env::parent_ref(self.env, r);
        while let Some(x) = n {
            chain.push(x);
            n = super::env::parent_ref(self.env, x);
        }
        let mut w = Trs::IDENTITY;
        for x in chain.iter().rev() {
            w = w.then(&self.local(*x));
        }
        w
    }

    fn parent_world(&self, r: NodeRef) -> Option<Trs> {
        super::env::parent_ref(self.env, r).map(|p| self.world(p))
    }

    /// activeInHierarchy at the mod's time: Chroma's fixed toggles and the ones set here
    fn active_in_hierarchy(&self, r: NodeRef) -> bool {
        let mut n = Some(r);
        while let Some(x) = n {
            let own = match self.active.get(&x) {
                Some(&a) => a,
                None => match self.b.toggle_of.get(&(x, false)) {
                    Some(&k) => !matches!(self.b.toggle_ops[k], ToggleOp::Fixed { on: false }),
                    None => !self.env.nodes[x.node as usize].inactive,
                },
            };
            if !own {
                return false;
            }
            n = super::env::parent_ref(self.env, x);
        }
        true
    }

    fn set_local(&mut self, r: NodeRef, t: Trs) {
        if !self.rest.contains_key(&r) {
            self.order.push(r);
        }
        self.rest.insert(r, t);
    }

    fn set_position(&mut self, r: NodeRef, p: Vec3) {
        let mut l = self.local(r);
        l.translation = match self.parent_world(r) {
            Some(w) => Mat4::from_scale_rotation_translation(w.scale, w.rotation, w.translation)
                .inverse()
                .transform_point3(p),
            None => p,
        };
        self.set_local(r, l);
    }

    fn position(&self, r: NodeRef) -> Vec3 {
        self.world(r).translation
    }

    /// transform.eulerAngles = e (Unity: Z, then X, then Y)
    fn set_euler(&mut self, r: NodeRef, e: Vec3) {
        let q = crate::unity_math::euler_deg(e.x, e.y, e.z);
        let mut l = self.local(r);
        l.rotation = match self.parent_world(r) {
            Some(w) => w.rotation.inverse() * q,
            None => q,
        };
        self.set_local(r, l);
    }

    fn euler(&self, r: NodeRef) -> Vec3 {
        let (y, x, z) = self.world(r).rotation.to_euler(EulerRot::YXZ);
        Vec3::new(x.to_degrees(), y.to_degrees(), z.to_degrees())
    }

    fn set_scale(&mut self, r: NodeRef, s: Vec3) {
        let mut l = self.local(r);
        l.scale = s;
        self.set_local(r, l);
    }

    fn set_local_position(&mut self, r: NodeRef, p: Vec3) {
        let mut l = self.local(r);
        l.translation = p;
        self.set_local(r, l);
    }

    fn set_active(&mut self, r: NodeRef, on: bool) {
        if !self.active.contains_key(&r) {
            self.active_order.push(r);
        }
        self.active.insert(r, on);
    }

    fn find(&self, active_only: bool, f: impl Fn(&str, Option<&str>) -> bool) -> Vec<NodeRef> {
        self.objs
            .iter()
            .filter(|o| {
                f(&o.name, self.parent_name(o)) && (!active_only || self.active_in_hierarchy(o.r))
            })
            .map(|o| o.r)
            .collect()
    }

    /// EnvironmentObjects.LastOrDefault(name == n && activeInHierarchy)
    fn last(&self, n: &str) -> Option<NodeRef> {
        self.find(true, |name, _| name == n).last().copied()
    }

    fn children(&self, r: NodeRef) -> Vec<NodeRef> {
        self.objs
            .iter()
            .filter(|o| o.parent == Some(r))
            .map(|o| o.r)
            .collect()
    }

    fn spread_x(&mut self, r: NodeRef, value: f32) {
        let p = self.position(r);
        let x = if p.x < 0.0 { -value } else { value };
        self.set_position(r, Vec3::new(x, p.y, p.z));
    }
}

/// The mod's EnvironmentObjects: the scene's objects in pre-order, then each clone's subtree
fn objects(env: &Env) -> Vec<Obj> {
    let mut out = Vec::new();
    for n in env.scene_preorder() {
        out.push(Obj {
            r: NodeRef::scene(n),
            name: env.nodes[n as usize].name.clone(),
            parent: env.nodes[n as usize].parent.map(NodeRef::scene),
        });
    }
    for (k, inst) in env.instances.iter().enumerate() {
        let instance = k as u32 + 1;
        for n in env.subtree(inst.template) {
            let r = NodeRef { instance, node: n };
            let name = if n == inst.template {
                format!("{}(Clone)", env.nodes[n as usize].name)
            } else {
                env.nodes[n as usize].name.clone()
            };
            out.push(Obj {
                r,
                name,
                parent: super::env::parent_ref(env, r),
            });
        }
    }
    out
}

/// The mod's modifications on the rig under construction.
pub(super) fn apply<'b, 'p>(
    env: &Env<'p>,
    cinema: &CinemaEnv,
    b: &mut Builder<'b, 'p>,
    rings: &mut [super::rings::RingSystem],
    scene: &str,
) -> Applied {
    let objs = objects(env);
    let index = objs.iter().enumerate().map(|(i, o)| (o.r, i)).collect();
    let mut e = Edit {
        env,
        b,
        objs,
        index,
        rest: HashMap::new(),
        order: Vec::new(),
        active: HashMap::new(),
        active_order: Vec::new(),
        applied: Applied::default(),
    };
    let mut movement: HashMap<NodeRef, Vec3> = HashMap::new();
    if cinema.defaults {
        global_fixes(&mut e);
        defaults(&mut e, scene, &mut movement);
    }
    config_mods(&mut e, cinema, scene);
    let names: HashMap<NodeRef, String> = e
        .order
        .iter()
        .chain(e.active_order.iter())
        .map(|r| (*r, e.name_of(*r).to_owned()))
        .collect();
    let Edit {
        b,
        rest,
        order,
        active,
        active_order,
        mut applied,
        ..
    } = e;
    for r in order {
        let local = rest[&r];
        applied.touched.push(format!(
            "{}: local {:?} scale {:?}",
            names[&r], local.translation, local.scale
        ));
        match b.driven_of.get(&r).copied() {
            Some(i) => {
                b.rig.transform_rest[i] = local;
                for op in b.driven[i].ops.iter_mut() {
                    match op {
                        Op::Ring { system, ring } => {
                            if let Some(s) =
                                rings.get_mut(*system).and_then(|s| s.rest.get_mut(*ring))
                            {
                                s.scale = local.scale;
                            }
                        }
                        Op::Movement { rest, .. } => {
                            *rest = movement.get(&r).copied().unwrap_or(local.translation)
                        }
                        _ => {}
                    }
                }
            }
            None => {
                b.rest_override.insert(r, local);
                b.driven(r, local);
            }
        }
        applied.moved += 1;
    }
    for r in active_order {
        let on = active[&r];
        applied.touched.push(format!("{}: active {on}", names[&r]));
        match b.toggle_of.get(&(r, false)).copied() {
            Some(k) if matches!(b.toggle_ops[k], ToggleOp::Fixed { .. }) => {
                b.toggle_ops[k] = ToggleOp::Fixed { on }
            }
            Some(_) => continue,
            None => {
                b.toggle(r, ToggleKind::GameObject, ToggleOp::Fixed { on });
            }
        }
        applied.toggled += 1;
    }
    applied
}

fn global_fixes(edit: &mut Edit) {
    let front = edit
        .find(true, |n, _| n == "FrontLights" || n == "FrontLight")
        .last()
        .copied();
    if let Some(r) = front {
        edit.set_active(r, false);
    }
    // LastOrDefault(name == "DirectionalLight" && parentName == "CoreLighting")
    if let Some(&r) = edit
        .find(false, |n, p| {
            n == "DirectionalLight" && p == Some("CoreLighting")
        })
        .last()
    {
        edit.set_active(r, false);
    }
}

/// The mod's `^<prefix> \((digit)\)$` match: the digit.
fn index_of(name: &str, prefix: &str) -> Option<u32> {
    let rest = name.strip_prefix(prefix)?;
    let rest = rest.strip_prefix(" (")?.strip_suffix(')')?;
    (rest.len() == 1).then(|| rest.parse().ok()).flatten()
}

/// VideoConfigSceneModifications' `environment` loop: GameObjects by exact name (and parent name).
fn config_mods(edit: &mut Edit, cinema: &CinemaEnv, scene: &str) {
    for m in &cinema.mods {
        if m.clone_from.is_some() {
            edit.applied
                .skipped
                .push(format!("cloneFrom {:?} -> {:?}", m.clone_from, m.name));
            continue;
        }
        let (name, parent) = translate(scene, &m.name, m.parent.as_deref());
        let found = edit.find(false, |n, p| {
            n == name && (parent.is_none() || p == parent.as_deref())
        });
        if found.is_empty() {
            edit.applied
                .skipped
                .push(format!("not found: {name} (parent {parent:?})"));
            continue;
        }
        for r in found {
            if scene == "PyroEnvironment"
                && edit.name_of(r).starts_with("LightGroup")
                && m.position.is_some_and(|p| (p.y - 1.99).abs() < 0.1)
            {
                continue;
            }
            if let Some(a) = m.active {
                edit.set_active(r, a);
            }
            if let Some(p) = m.position {
                edit.set_position(r, p);
            }
            if let Some(rot) = m.rotation {
                edit.set_euler(r, rot);
            }
            if let Some(s) = m.scale {
                edit.set_scale(r, s);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_indices() {
        let c = CinemaEnv::parse(r#"{"defaults":false,"environment":[{"name":"Spectrograms","active":false},{"name":"RotatingLasersPair","position":{"x":0,"y":0,"z":12},"scale":{"x":1,"y":3,"z":1}},{"active":true}]}"#).unwrap();
        assert!(!c.defaults);
        assert_eq!(c.mods.len(), 2);
        assert_eq!(c.mods[1].position, Some(Vec3::new(0.0, 0.0, 12.0)));
        assert_eq!(
            index_of("DoubleColorLaser (7)", "DoubleColorLaser"),
            Some(7)
        );
        assert_eq!(index_of("DoubleColorLaser (12)", "DoubleColorLaser"), None);
        assert_eq!(index_of("SmallPillarPair (3)", "PillarPair"), None);
        assert_eq!(
            translate("BigMirrorEnvironment", "GlowLineL2", Some("Buildings")),
            (
                "NeonTubeDirectionalFL".to_owned(),
                Some("Environment".to_owned())
            )
        );
        let q = crate::unity_math::euler_deg(-15.0, 30.0, 180.0);
        let (y, x, z) = q.to_euler(EulerRot::YXZ);
        let back = crate::unity_math::euler_deg(x.to_degrees(), y.to_degrees(), z.to_degrees());
        assert!(q.dot(back).abs() > 0.99999);
    }
}
