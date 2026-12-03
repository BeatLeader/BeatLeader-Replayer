//! Cinema / BeatSaberTheater's environment modifications (EnvironmentManipulator.ModifyGameScene), applied at the end of
//! the light show's setup since the mod runs two frames after Chroma's DelayedStart: ApplyGlobalFixes (the mod's screen
//! light replaces the last DirectionalLight under CoreLighting; it needs the video's pixels and is not drawn here), the
//! environment's DefaultSceneModifications, then the video config's `environment` entries.
//! Ported from github.com/BeatSaberTheater/BeatSaberTheater (GPL-3.0) Environment/EnvironmentManipulator.cs: the
//! object names and numbers of the defaults are the mod's (attributed). Not ported: cloneFrom (listed in
//! [`Applied::skipped`]), GlassDesert's screen soft-parent, Pyro's two scaffolding copies.
//!
//! A moved object no effect drives becomes a driven transform at its new rest pose; `active` is a fixed GameObject
//! toggle (overwriting Chroma's: the mod runs later; an event-driven one is left to the events).

use std::collections::HashMap;

use glam::{EulerRot, Mat4, Vec3};
use serde_json::Value;

use super::env::Env;
use super::{Builder, NodeRef, Op, ToggleKind, ToggleOp, Trs};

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
    /// The global fixes and the environment's defaults (not disableDefaultModifications).
    pub defaults: bool,
    pub mods: Vec<EnvMod>,
    /// The mod's screen placement: the mod moves its GameObject into the environment scene before DelayedStart, so
    /// Chroma's lookups can find, duplicate and track it.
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
    /// From the page's JSON: {defaults: bool, environment: [EnvironmentModification...], screen: {position: [x, y, z],
    /// rotation: [x, y, z]} | absent}. An entry without a name is skipped (JsonRequired fails the mod's parse).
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
        let screen = arr(&s["position"]).map(|position| TheaterScreen { position, rotation: arr(&s["rotation"]).unwrap_or(Vec3::ZERO) });
        Ok(CinemaEnv { defaults: v["defaults"].as_bool().unwrap_or(true), mods, screen })
    }
}

/// What [`apply`] did (diagnostics).
#[derive(Clone, Debug, Default)]
pub struct Applied {
    pub moved: usize,
    pub toggled: usize,
    /// "name: what" per change, moves first, then toggles.
    pub touched: Vec<String>,
    /// Entries that found nothing or are not ported.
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
    /// Local poses set so far (over the rig's).
    rest: HashMap<NodeRef, Trs>,
    order: Vec<NodeRef>,
    active: HashMap<NodeRef, bool>,
    active_order: Vec<NodeRef>,
    applied: Applied,
}

impl<'a, 'b, 'p> Edit<'a, 'b, 'p> {
    fn name_of(&self, r: NodeRef) -> &str {
        self.index.get(&r).map_or("", |&i| self.objs[i].name.as_str())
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

    /// activeInHierarchy at the mod's time: Chroma's fixed toggles and the ones set here, else the serialized state.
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

    /// transform.position = p
    fn set_position(&mut self, r: NodeRef, p: Vec3) {
        let mut l = self.local(r);
        l.translation = match self.parent_world(r) {
            Some(w) => Mat4::from_scale_rotation_translation(w.scale, w.rotation, w.translation).inverse().transform_point3(p),
            None => p,
        };
        self.set_local(r, l);
    }

    fn position(&self, r: NodeRef) -> Vec3 {
        self.world(r).translation
    }

    /// transform.eulerAngles = e (Unity: Z, then X, then Y)
    fn set_euler(&mut self, r: NodeRef, e: Vec3) {
        let q = crate::umath::euler_deg(e.x, e.y, e.z);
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

    /// Every object passing `f` (name, parent name), and active in the hierarchy when `active_only`.
    fn find(&self, active_only: bool, f: impl Fn(&str, Option<&str>) -> bool) -> Vec<NodeRef> {
        self.objs.iter().filter(|o| f(&o.name, self.parent_name(o)) && (!active_only || self.active_in_hierarchy(o.r))).map(|o| o.r).collect()
    }

    /// EnvironmentObjects.LastOrDefault(name == n && activeInHierarchy)
    fn last(&self, n: &str) -> Option<NodeRef> {
        self.find(true, |name, _| name == n).last().copied()
    }

    fn children(&self, r: NodeRef) -> Vec<NodeRef> {
        self.objs.iter().filter(|o| o.parent == Some(r)).map(|o| o.r).collect()
    }

    /// x = ±value by the sign of the current x, y / z kept.
    fn spread_x(&mut self, r: NodeRef, value: f32) {
        let p = self.position(r);
        let x = if p.x < 0.0 { -value } else { value };
        self.set_position(r, Vec3::new(x, p.y, p.z));
    }
}

/// The mod's EnvironmentObjects: the scene's objects in pre-order, then each clone's subtree (its root `Name(Clone)`).
fn objects(env: &Env) -> Vec<Obj> {
    let mut out = Vec::new();
    for n in env.scene_preorder() {
        out.push(Obj { r: NodeRef::scene(n), name: env.nodes[n as usize].name.clone(), parent: env.nodes[n as usize].parent.map(NodeRef::scene) });
    }
    for (k, inst) in env.instances.iter().enumerate() {
        let instance = k as u32 + 1;
        for n in env.subtree(inst.template) {
            let r = NodeRef { instance, node: n };
            let name = if n == inst.template { format!("{}(Clone)", env.nodes[n as usize].name) } else { env.nodes[n as usize].name.clone() };
            out.push(Obj { r, name, parent: super::env::parent_ref(env, r) });
        }
    }
    out
}

/// The mod's modifications on the rig under construction. A ring clone's new scale goes to its ring system's rest.
pub(super) fn apply<'b, 'p>(env: &Env<'p>, cinema: &CinemaEnv, b: &mut Builder<'b, 'p>, rings: &mut [super::rings::RingSystem], scene: &str) -> Applied {
    let objs = objects(env);
    let index = objs.iter().enumerate().map(|(i, o)| (o.r, i)).collect();
    let mut e = Edit { env, b, objs, index, rest: HashMap::new(), order: Vec::new(), active: HashMap::new(), active_order: Vec::new(), applied: Applied::default() };
    let mut movement: HashMap<NodeRef, Vec3> = HashMap::new();
    if cinema.defaults {
        global_fixes(&mut e);
        defaults(&mut e, scene, &mut movement);
    }
    config_mods(&mut e, cinema, scene);
    let names: HashMap<NodeRef, String> = e.order.iter().chain(e.active_order.iter()).map(|r| (*r, e.name_of(*r).to_owned())).collect();
    let Edit { b, rest, order, active, active_order, mut applied, .. } = e;
    for r in order {
        let local = rest[&r];
        applied.touched.push(format!("{}: local {:?} scale {:?}", names[&r], local.translation, local.scale));
        match b.driven_of.get(&r).copied() {
            Some(i) => {
                b.rig.transform_rest[i] = local;
                for op in b.driven[i].ops.iter_mut() {
                    match op {
                        Op::Ring { system, ring } => {
                            if let Some(s) = rings.get_mut(*system).and_then(|s| s.rest.get_mut(*ring)) {
                                s.scale = local.scale;
                            }
                        }
                        Op::Movement { rest, .. } => *rest = movement.get(&r).copied().unwrap_or(local.translation),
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
            Some(k) if matches!(b.toggle_ops[k], ToggleOp::Fixed { .. }) => b.toggle_ops[k] = ToggleOp::Fixed { on },
            Some(_) => continue,
            None => {
                b.toggle(r, ToggleKind::GameObject, ToggleOp::Fixed { on });
            }
        }
        applied.toggled += 1;
    }
    applied
}

/// ApplyGlobalFixes (its HideCinemaScreen / HideTheaterScreen objects never exist in a game environment).
fn global_fixes(e: &mut Edit) {
    let front = e.find(true, |n, _| n == "FrontLights" || n == "FrontLight").last().copied();
    if let Some(r) = front {
        e.set_active(r, false);
    }
    // LastOrDefault(name == "DirectionalLight" && parentName == "CoreLighting"): no activeInHierarchy filter
    if let Some(&r) = e.find(false, |n, p| n == "DirectionalLight" && p == Some("CoreLighting")).last() {
        e.set_active(r, false);
    }
}

/// The mod's `^<prefix> \((digit)\)$` match: the digit.
fn index_of(name: &str, prefix: &str) -> Option<u32> {
    let rest = name.strip_prefix(prefix)?;
    let rest = rest.strip_prefix(" (")?.strip_suffix(')')?;
    (rest.len() == 1).then(|| rest.parse().ok()).flatten()
}

/// DefaultSceneModifications' per-environment cases.
fn defaults(e: &mut Edit, scene: &str, movement: &mut HashMap<NodeRef, Vec3>) {
    let v = Vec3::new;
    match scene {
        "NiceEnvironment" | "BigMirrorEnvironment" => {
            for r in e.find(true, |n, _| n.contains("DoubleColorLaser")) {
                let name = e.name_of(r).to_owned();
                let name = if name == "DoubleColorLaser" { "DoubleColorLaser (0)".to_owned() } else { name };
                let Some(i) = index_of(&name, "DoubleColorLaser") else { continue };
                let sign = if i % 2 == 0 { -1.0 } else { 1.0 };
                let p = e.position(r);
                e.set_position(r, v(p.x + 18.0 * sign, p.y, p.z - 28.5));
            }
            for pair in e.find(true, |n, _| n.contains("RotatingLasersPair")) {
                for c in e.children(pair) {
                    e.spread_x(c, 20.0);
                }
            }
        }
        "BTSEnvironment" => {
            if let Some(r) = e.last("MagicDoorSprite") {
                e.set_active(r, false);
            }
            for pair in e.find(true, |n, _| n.contains("PillarPair")) {
                let pair_name = e.name_of(pair).to_owned();
                let indexed = if pair_name == "PillarPair" || pair_name == "SmallPillarPair" { format!("{pair_name} (0)") } else { pair_name.clone() };
                // Regex "PillarPair \(([0-9])\)$" (unanchored start)
                let Some(i) = indexed.rfind("PillarPair").and_then(|k| index_of(&indexed[k..], "PillarPair")) else { continue };
                let kids = e.find(true, |n, p| n.contains("Pillar") && p == Some(pair_name.as_str()));
                for c in kids {
                    let p = e.position(c);
                    let sign = if e.name_of(c) == "PillarL" { -1.0 } else { 1.0 };
                    let x = (16.0 + i as f32 * 2.3) * sign;
                    e.set_position(c, v(x, p.y, p.z));
                    if indexed.contains("SmallPillarPair") {
                        // PillarsMovementEffect._startLocalPositions: (newX, 0, 0)
                        movement.insert(c, v(x, 0.0, 0.0));
                    }
                }
                let p = e.position(pair);
                e.set_position(pair, v(p.x, p.y - 2.0, p.z));
            }
        }
        "OriginsEnvironment" => {
            for r in e.find(true, |n, _| n == "Spectrogram") {
                e.spread_x(r, 12.0);
            }
        }
        "KDAEnvironment" => {
            if let Some(&r) = e.find(true, |n, p| n == "Construction" && p != Some("PlayersPlace")).last() {
                e.set_scale(r, v(1.0, 2.0, 1.0));
            }
            for r in e.find(true, |n, _| n.contains("Tentacle")) {
                let p = e.position(r);
                let rot = e.euler(r);
                let sign = if p.x < 0.0 { -1.0 } else { 1.0 };
                e.set_position(r, v(15.0 * sign, p.y, p.z));
                e.set_euler(r, v(rot.x, -135.0 * sign, rot.z));
            }
            for r in e.find(true, |n, _| n.contains("Laser") && !n.contains("RotatingLasersPair")) {
                e.spread_x(r, 10.0);
            }
            for r in e.find(true, |n, _| n.contains("GlowTopLine")) {
                let p = e.position(r);
                e.set_position(r, v(p.x, 20.0, p.z));
            }
            for pair in e.find(true, |n, _| n.contains("RotatingLasersPair")) {
                for c in e.children(pair) {
                    e.spread_x(c, 18.0);
                }
            }
        }
        "RocketEnvironment" => {
            for r in e.find(true, |n, _| n.contains("RocketCar")) {
                e.spread_x(r, 16.0);
            }
            if let Some(r) = e.last("RocketArena") {
                e.set_scale(r, v(2.38, 2.0, 1.0));
            }
            if let Some(r) = e.last("RocketArenaLight") {
                e.set_position(r, v(0.0, 5.8, 42.4));
                e.set_scale(r, v(2.38, 1.0, 1.0));
                e.set_euler(r, v(90.0, 180.0, 0.0));
            }
            if let Some(r) = e.last("RocketGateLight") {
                e.set_position(r, v(0.0, -3.0, 64.0));
                e.set_scale(r, v(2.6, 1.0, 4.5));
            }
        }
        "DragonsEnvironment" => {
            for r in e.find(true, |n, _| n == "Spectrogram") {
                e.spread_x(r, 16.0);
            }
            for pair in e.find(true, |n, _| n.contains("RotatingLasersPair")) {
                for c in e.children(pair) {
                    e.spread_x(c, 20.0);
                }
            }
            for r in e.find(true, |n, _| n.contains("TopConstruction")) {
                let p = e.position(r);
                e.set_position(r, v(p.x, 27.0, p.z));
            }
            if let Some(r) = e.last("HallConstruction") {
                let p = e.position(r);
                e.set_position(r, v(p.x, 22.0, p.z));
            }
            for r in e.find(true, |n, _| n.contains("PanelsTrackLaneRing")) {
                e.set_active(r, false);
            }
        }
        "Dragons2Environment" => {
            for name in ["Left", "Right"] {
                if let Some(&r) = e.find(false, |n, p| n == name && p == Some("CoreLighting")).last() {
                    e.set_active(r, false);
                }
            }
            for r in e.find(true, |n, _| n == "Spectrogram") {
                let p = e.position(r);
                let (x, yaw) = if p.x < 0.0 { (-18.0, 170.0) } else { (18.0, 10.0) };
                e.set_position(r, v(x, p.y, p.z));
                e.set_euler(r, v(0.0, yaw, 0.0));
            }
            if let Some(r) = e.last("HallConstruction") {
                let p = e.position(r);
                e.set_position(r, v(p.x, 17.2, p.z));
                e.set_scale(r, v(1.0, 0.7, 1.0));
            }
            for r in e.find(true, |n, _| n.contains("PanelsTrackLaneRing")) {
                e.set_active(r, false);
            }
        }
        "LinkinParkEnvironment" => {
            if let Some(&r) = e.find(true, |n, p| n == "Logo" && p == Some("Environment")).last() {
                e.set_active(r, false);
            }
            let scale = v(4.0, 3.0, 3.0);
            let inv = v(1.0 / scale.x, 1.0 / scale.y, 1.0 / scale.z);
            if let Some(r) = e.last("Environment") {
                e.set_scale(r, scale);
            }
            for (name, pos) in [("TrackConstruction", Some(v(0.9, 0.0, 106.5))), ("TrackMirror", Some(v(0.3, 0.0, 6.55))), ("TrackShadow", Some(v(0.0, -0.3, 126.1))), ("PlayersPlace", None), ("PlayersPlaceShadow", None)] {
                if let Some(r) = e.last(name) {
                    if let Some(p) = pos {
                        e.set_position(r, p);
                    }
                    e.set_scale(r, inv);
                }
            }
        }
        "KaleidoscopeEnvironment" => {
            if let Some(&r) = e.find(true, |n, p| n == "Construction" && p != Some("PlayersPlace")).last() {
                e.set_active(r, false);
            }
            if let Some(r) = e.last("TrackMirror") {
                e.set_active(r, false);
            }
            for (name, dy) in [("Cone", 2.5), ("Cone (1)", -2.5)] {
                for r in e.find(true, |n, p| n == name && p == Some("ConeRing(Clone)")) {
                    let l = e.local(r).translation;
                    e.set_local_position(r, v(l.x, l.y + dy, l.z));
                }
            }
        }
        "InterscopeEnvironment" => {
            for name in ["Plane (1)", "Plane (4)"] {
                if let Some(r) = e.last(name) {
                    e.set_active(r, false);
                }
            }
            for r in e.find(true, |n, _| n.contains("NeonTop")) {
                e.set_active(r, false);
            }
        }
        "CrabRaveEnvironment" | "MonstercatEnvironment" => {
            for r in e.find(true, |n, _| n == "SmallTrackLaneRing(Clone)") {
                e.set_scale(r, v(3.0, 3.0, 1.0));
            }
            for (name, p) in [("GlowLineL", v(-10.0, -1.5, 9.5)), ("GlowLineR", v(10.0, -1.5, 9.5)), ("GlowLineL (1)", v(-12.0, 1.5, -20.0)), ("GlowLineR (1)", v(12.0, 1.5, -20.0))] {
                if let Some(r) = e.last(name) {
                    e.set_position(r, p);
                }
            }
            for r in e.find(true, |n, _| n.contains("MonstercatLogo")) {
                e.set_active(r, false);
            }
            for r in e.find(true, |n, _| n.contains("GlowTopLine")) {
                e.set_scale(r, v(2.0, 2.0, 2.0));
            }
            for (name, p) in [("GlowTopLine (5)", v(0.0, 12.0, 0.0)), ("GlowTopLine (6)", v(-3.0, 12.0, 0.0)), ("GlowTopLine (7)", v(3.0, 12.0, 0.0)), ("GlowTopLine (8)", v(-6.0, 12.0, 0.0)), ("GlowTopLine (9)", v(6.0, 12.0, 0.0)), ("GlowTopLine (10)", v(-9.0, 12.0, 1.0)), ("GlowTopLine (11)", v(9.0, 12.0, 1.0))] {
                if let Some(r) = e.last(name) {
                    e.set_position(r, p);
                }
            }
            for r in e.find(true, |n, _| n.contains("RotatingLasersPair")) {
                e.set_euler(r, v(-15.0, 0.0, 180.0));
            }
            if let Some(r) = e.last("FarBuildings") {
                e.set_scale(r, v(1.1, 1.0, 1.0));
                e.set_position(r, v(0.0, -5.0, -30.0));
            }
            if let Some(&r) = e.find(true, |n, p| n == "Construction" && p != Some("PlayersPlace")).last() {
                e.set_position(r, v(0.0, -1.0, 2.0));
                e.set_scale(r, v(1.5, 1.0, 1.0));
            }
            if let Some(r) = e.last("VConstruction") {
                e.set_position(r, v(0.0, 2.0, -1.0));
                e.set_scale(r, v(1.0, 1.0, 0.7));
            }
            if let Some(r) = e.last("TrackMirror") {
                e.set_position(r, v(0.0, -1.0, 9.75));
                e.set_scale(r, v(1.8, 1.0, 1.0));
            }
            // "Not a typo, Beat Games apparently just skipped Laser (6)"
            for (name, z, side) in [("Laser (4)", 9.9, 1.0), ("Laser (5)", 9.9, -1.0), ("Laser (7)", 9.7, 1.0), ("Laser (8)", 9.7, -1.0), ("Laser (9)", 9.5, 1.0), ("Laser (10)", 9.5, -1.0), ("Laser (11)", 9.3, 1.0), ("Laser (12)", 9.3, -1.0)] {
                if let Some(r) = e.last(name) {
                    e.set_position(r, v(12.4 * side, 10.0, z));
                    e.set_euler(r, v(0.0, 0.0, -30.0 * side));
                }
            }
        }
        "SkrillexEnvironment" => {
            for (name, y) in [("SkrillexLogo", 15.5), ("SkrillexLogo (1)", -15.5)] {
                if let Some(r) = e.last(name) {
                    e.set_position(r, v(-0.23, y, 60.0));
                }
            }
        }
        "PyroEnvironment" => {
            if let Some(r) = e.last("PyroLogo") {
                e.set_active(r, false);
            }
            for (name, x) in [("LightGroupLeft", -11.1), ("LightGroupRight", 11.1)] {
                if let Some(r) = e.last(name) {
                    e.set_position(r, v(x, 0.99, 59.0));
                    e.set_scale(r, Vec3::splat(0.7));
                }
            }
            if let Some(r) = e.last("Video") {
                e.set_active(r, false);
            }
            for r in e.find(true, |n, _| n.contains("ScreenSetup")) {
                e.set_active(r, false);
            }
            for (name, p) in [
                ("LightBoxesScaffoldingLeft", v(-37.65, -2.92, 50.54)),
                ("LightBoxesScaffoldingRight", v(37.65, -2.92, 50.54)),
                ("LightGroupCloserLeft", v(-35.13, -0.02, 66.74)),
                ("LightGroupCloserRight", v(35.13, -0.02, 66.74)),
                ("Stairs", v(0.0, -1.0, 51.31)),
                ("CrowdFlipbookGroup", v(-4.83, -0.40, -1.80)),
            ] {
                if let Some(r) = e.last(name) {
                    e.set_position(r, p);
                }
            }
            e.applied.skipped.push("Pyro: ScafoldTriangularLeft / Right copies (cloning not ported)".into());
        }
        "LizzoEnvironment" => {
            for (name, p) in [("Rainbow", v(0.0, 2.1, 65.51)), ("BehindRainbowSpotlights", v(0.0, 2.1, 62.24))] {
                if let Some(r) = e.last(name) {
                    e.set_position(r, p);
                    e.set_scale(r, Vec3::splat(2.0));
                }
            }
        }
        "WeaveEnvironment" => {
            for (name, x) in [("LightGroup14", -3.85), ("LightGroup15", 3.85)] {
                if let Some(r) = e.last(name) {
                    e.set_position(r, v(x, 1.50, 20.90));
                }
            }
        }
        "EDMEnvironment" => {
            if let Some(r) = e.last("Spectrograms") {
                e.set_position(r, v(0.0, -2.0, 1.2));
            }
        }
        "GlassDesertEnvironment" => e.applied.skipped.push("GlassDesert: the screen's soft parent to the HUD (360 follow) not ported".into()),
        _ => {}
    }
}

/// TranslateNameForBackwardsCompatibility.
fn translate(scene: &str, name: &str, parent: Option<&str>) -> (String, Option<String>) {
    let name = match (scene, name) {
        ("BigMirrorEnvironment", "GlowLineL") => "NeonTubeDirectionalL",
        ("BigMirrorEnvironment", "GlowLineL2") => "NeonTubeDirectionalFL",
        ("BigMirrorEnvironment", "GlowLineR") => "NeonTubeDirectionalR",
        ("BigMirrorEnvironment", "GlowLineR2") => "NeonTubeDirectionalFR",
        ("NiceEnvironment", "TrackLaneRing(Clone)") => "SmallTrackLaneRing(Clone)",
        _ => name,
    };
    let parent = match (scene, parent) {
        ("BigMirrorEnvironment", Some("Buildings")) => Some("Environment"),
        _ => parent,
    };
    (name.to_owned(), parent.map(str::to_owned))
}

/// VideoConfigSceneModifications' `environment` loop: GameObjects by exact name (and parent name).
fn config_mods(e: &mut Edit, cinema: &CinemaEnv, scene: &str) {
    for m in &cinema.mods {
        if m.clone_from.is_some() {
            e.applied.skipped.push(format!("cloneFrom {:?} -> {:?}", m.clone_from, m.name));
            continue;
        }
        let (name, parent) = translate(scene, &m.name, m.parent.as_deref());
        let found = e.find(false, |n, p| n == name && (parent.is_none() || p == parent.as_deref()));
        if found.is_empty() {
            e.applied.skipped.push(format!("not found: {name} (parent {parent:?})"));
            continue;
        }
        for r in found {
            // "Fixes configs that were made before Pyro changes"
            if scene == "PyroEnvironment" && e.name_of(r).starts_with("LightGroup") && m.position.is_some_and(|p| (p.y - 1.99).abs() < 0.1) {
                continue;
            }
            if let Some(a) = m.active {
                e.set_active(r, a);
            }
            if let Some(p) = m.position {
                e.set_position(r, p);
            }
            if let Some(rot) = m.rotation {
                e.set_euler(r, rot);
            }
            if let Some(s) = m.scale {
                e.set_scale(r, s);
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
        assert_eq!(index_of("DoubleColorLaser (7)", "DoubleColorLaser"), Some(7));
        assert_eq!(index_of("DoubleColorLaser (12)", "DoubleColorLaser"), None);
        assert_eq!(index_of("SmallPillarPair (3)", "PillarPair"), None);
        assert_eq!(translate("BigMirrorEnvironment", "GlowLineL2", Some("Buildings")), ("NeonTubeDirectionalFL".to_owned(), Some("Environment".to_owned())));
        let q = crate::umath::euler_deg(-15.0, 30.0, 180.0);
        let (y, x, z) = q.to_euler(EulerRot::YXZ);
        let back = crate::umath::euler_deg(x.to_degrees(), y.to_degrees(), z.to_degrees());
        assert!(q.dot(back).abs() > 0.99999);
    }
}
