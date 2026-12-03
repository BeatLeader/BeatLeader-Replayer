//! AnimatorController / Avatar / AnimationClip -> pack tables, from the runtime forms (a built bundle has no editor
//! curves).
//!
//! - Clip (`m_MuscleClip.m_Clip`): the streamed part (frames of `time, key count, (curve index, 4 cubic coefficients)
//!   ...`, each key's cubic running to the curve's next key), the dense part (every dense curve at `m_SampleRate` from
//!   `m_BeginTime`, linear between frames), then the constant part, in this curve order; `genericBindings` names the
//!   curves in the same order (a Transform position / scale / Euler binding takes 3, a rotation 4, the rest 1).
//! - Bindings: `path` = the CRC-32 of the target's path under the Animator. Material properties (customType 22):
//!   `attribute` = the low 28 bits of the name's CRC-32, the top four bits 0-3 a vector's x..w, 4-7 a color's r..a, 8 a
//!   float. customType 21 with isPPtrCurve: the material slot `attribute`, the values index `pptrCurveMapping`.

use std::collections::HashMap;

use crate::pack::{AnimTarget, AvatarT, AxesT, ClipT, CondT, ControllerT, CurveT, HumanNodeT, LayerT, NodeT, ParamT, StateT, TransitionT};
use crate::scene::Builder;
use crate::value::Value;
use crate::{class, AssetBundle, ObjRef};

/// A ParticleSystem binding's property ("EmissionModule.rateOverTime.scalar" ...) from its attribute, the CRC-32 of
/// the name, among the module fields Unity's animation window offers.
fn particle_property(attr: u32) -> Option<&'static str> {
    use std::sync::OnceLock;
    static TABLE: OnceLock<HashMap<u32, &'static str>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        const MODULES: &[&str] = &[
            "InitialModule", "EmissionModule", "ShapeModule", "VelocityModule", "ClampVelocityModule", "ForceModule", "ColorModule", "SizeModule", "RotationModule", "NoiseModule",
            "UVModule", "LightsModule", "TrailModule", "ColorBySpeedModule", "SizeBySpeedModule", "RotationBySpeedModule", "ExternalForcesModule", "InheritVelocityModule",
        ];
        const PROPS: &[&str] = &[
            "enabled", "rateOverTime", "rateOverDistance", "startLifetime", "startSpeed", "startSize", "startSizeY", "startSizeZ", "startRotation", "gravityModifier",
            "radius", "angle", "length", "arc", "x", "y", "z", "strength", "frequency", "speed", "scrollSpeed", "damping", "magnitude", "lifetime", "ratio", "multiplier",
            "sizeAmount", "simulationSpeed",
        ];
        const SUFFIXES: &[&str] = &["", ".scalar", ".minScalar", ".value"];
        let mut t = HashMap::new();
        // the system's own field
        t.insert(crate::crc32(b"simulationSpeed"), "simulationSpeed");
        for m in MODULES {
            for p in PROPS {
                for s in SUFFIXES {
                    let name: &'static str = Box::leak(format!("{m}.{p}{s}").into_boxed_str());
                    t.insert(crate::crc32(name.as_bytes()), name);
                }
            }
        }
        t
    });
    table.get(&attr).copied()
}

/// A Camera binding's property ([`crate::pack::CAMERA_PROPERTIES`]) from its attribute, the CRC-32 of the name.
fn camera_property(attr: u32) -> Option<&'static str> {
    crate::pack::CAMERA_PROPERTIES.iter().copied().find(|n| crate::crc32(n.as_bytes()) == attr)
}

/// Every node of `root`'s subtree with the CRC-32 of its path under `root` ("" = `root`).
pub fn subtree_paths(nodes: &[NodeT], root: usize) -> Vec<(u32, usize)> {
    let mut paths: Vec<Option<String>> = vec![None; nodes.len()];
    paths[root] = Some(String::new());
    let mut out = vec![(crate::crc32(b""), root)];
    // (parents come before children)
    for i in root + 1..nodes.len() {
        let Some(p) = nodes[i].parent else { continue };
        if let Some(pp) = paths[p].clone() {
            let path = if pp.is_empty() { nodes[i].name.clone() } else { format!("{pp}/{}", nodes[i].name) };
            out.push((crate::crc32(path.as_bytes()), i));
            paths[i] = Some(path);
        }
    }
    out
}

/// CRC-32 of "m_IsActive"
const IS_ACTIVE: u32 = 2_086_281_974;
/// CRC-32 of "m_Enabled"
const M_ENABLED: u32 = 3_305_885_265;
/// The renderers whose m_Enabled the engine applies.
const RENDERER_CLASSES: [i64; 3] = [class::MESH_RENDERER as i64, class::SKINNED_MESH_RENDERER as i64, class::PARTICLE_SYSTEM_RENDERER as i64];

/// A binding's curve count.
fn dims(b: &Value) -> usize {
    if b.i("typeID") == class::TRANSFORM as i64 {
        match b.i("attribute") {
            1 | 3 | 4 => 3,
            2 => 4,
            _ => 1,
        }
    } else {
        1
    }
}

fn floats_of(v: Option<&Value>) -> Vec<f32> {
    match v {
        Some(Value::Floats(f)) => f.clone(),
        Some(Value::Array(a)) => a.iter().map(|x| x.as_f64() as f32).collect(),
        _ => Vec::new(),
    }
}

/// An element of a runtime array, which wraps some in `data`.
fn data(v: &Value) -> &Value {
    v.get("data").unwrap_or(v)
}

/// Every material's saved property names by the low 28 bits of their CRC-32.
fn property_names(win: &AssetBundle) -> HashMap<u32, String> {
    let mut map = HashMap::new();
    for (fi, o) in win.objects().filter(|(_, o)| o.class_id == class::MATERIAL) {
        if let Ok(m) = crate::assets::MaterialData::load(win, (fi, o.path_id)) {
            for n in m.floats.iter().map(|(n, _)| n).chain(m.colors.iter().map(|(n, _)| n)).chain(m.textures.iter().map(|(n, _)| n)) {
                map.insert(crate::crc32(n.as_bytes()) & 0x0fff_ffff, n.clone());
            }
        }
    }
    map
}

impl Builder<'_> {
    pub fn controller(&mut self, r: ObjRef) -> Option<usize> {
        if let Some(i) = self.controller_index.get(&r) {
            return *i;
        }
        let result = self.read_controller(r);
        if let Err(e) = &result {
            self.out.log.push(format!("animator controller {r:?}: {e}"));
        }
        let idx = result.ok();
        self.controller_index.insert(r, idx);
        idx
    }

    fn read_controller(&mut self, r: ObjRef) -> Result<usize, String> {
        if self.win.class_of(r) != class::ANIMATOR_CONTROLLER {
            return Err(format!("class {} (override controllers are not read)", class::name(self.win.class_of(r))));
        }
        let c = self.win.read(r).map_err(|e| e.to_string())?;
        let name = c.s("m_Name").to_string();
        let tos: HashMap<i64, String> = match c.get("m_TOS") {
            Some(Value::Map(m)) => m.iter().map(|(k, v)| (k.as_i64(), v.as_str().unwrap_or("").to_string())).collect(),
            _ => HashMap::new(),
        };
        let clip_refs: Vec<Option<ObjRef>> = c.arr("m_AnimationClips").iter().map(|p| self.win.resolve(r.0, p)).collect();
        let k = c.get("m_Controller").ok_or("no m_Controller")?;
        // m_Values: (name hash, type, index into the type's array of m_DefaultValues)
        let defaults = k.get("m_DefaultValues").map(data);
        let default_of = |kind: i64, index: usize| -> f32 {
            let Some(d) = defaults else { return 0.0 };
            match kind {
                1 => floats_of(d.get("m_FloatValues")).get(index).copied().unwrap_or(0.0),
                3 => d.arr("m_IntValues").get(index).map_or(0.0, |v| v.as_f64() as f32),
                _ => d.arr("m_BoolValues").get(index).map_or(0.0, |v| if v.as_f64() != 0.0 { 1.0 } else { 0.0 }),
            }
        };
        let params: Vec<ParamT> = k
            .get("m_Values")
            .map_or(&[][..], |v| data(v).arr("m_ValueArray"))
            .iter()
            .map(|p| {
                let hash = p.i("m_ID") as u32;
                let kind = p.i("m_Type");
                ParamT { hash, name: tos.get(&(hash as i64)).cloned().unwrap_or_default(), kind: kind as u8, default: default_of(kind, p.i("m_Index").max(0) as usize) }
            })
            .collect();
        let machines = k.arr("m_StateMachineArray");
        let mut layers = Vec::new();
        for (li, l) in k.arr("m_LayerArray").iter().enumerate() {
            let l = data(l);
            let Some(sm) = machines.get(l.i("m_StateMachineIndex") as usize).map(data) else { continue };
            let mut states = Vec::new();
            let default_state = sm.i("m_DefaultState").max(0) as usize;
            let selectors = sm.arr("m_SelectorStateConstantArray");
            let any_state: Vec<TransitionT> = sm.arr("m_AnyStateTransitionConstantArray").iter().filter_map(|t| self.transition(&name, t, selectors, default_state)).collect();
            for st in sm.arr("m_StateConstantArray") {
                let st = data(st);
                let transitions: Vec<TransitionT> = st.arr("m_TransitionConstantArray").iter().filter_map(|t| self.transition(&name, t, selectors, default_state)).collect();
                for (key, what) in [("m_MirrorParamID", "mirror"), ("m_CycleOffsetParamID", "cycle offset"), ("m_TimeParamID", "motion time")] {
                    if st.i(key) != 0 {
                        self.out.log.push(format!("controller {name}: a state's {what} parameter is not applied"));
                    }
                }
                let leaves: Vec<i64> = st
                    .arr("m_BlendTreeConstantArray")
                    .iter()
                    .flat_map(|bt| data(bt).arr("m_NodeArray"))
                    .map(|n| data(n).i("m_ClipID"))
                    .filter(|&id| (0..u32::MAX as i64).contains(&id))
                    .collect();
                if leaves.len() > 1 {
                    self.out.log.push(format!("controller {name}: a blend tree of {} clips plays its first only", leaves.len()));
                }
                let clip = leaves.first().and_then(|&id| clip_refs.get(id as usize).copied().flatten()).and_then(|cr| self.clip(cr));
                let speed_param = Some(st.i("m_SpeedParamID") as u32).filter(|&h| h != 0);
                states.push(StateT {
                    name: tos.get(&st.i("m_NameID")).cloned().unwrap_or_default(),
                    clip,
                    speed: st.f("m_Speed"),
                    cycle_offset: st.f("m_CycleOffset"),
                    looped: st.i("m_Loop") != 0,
                    transitions,
                    speed_param,
                });
            }
            if (li > 0 && l.f("m_DefaultWeight") > 0.0) || l.i("(int&)m_LayerBlendingMode") != 0 {
                self.out.log.push(format!("controller {name} layer {li}: weight {} blending {} (layers override in order)", l.f("m_DefaultWeight"), l.i("(int&)m_LayerBlendingMode")));
            }
            // Unity ignores the base layer's m_DefaultWeight
            let weight = if li == 0 { 1.0 } else { l.f("m_DefaultWeight") };
            layers.push(LayerT { default_state, states, weight, any_state });
        }
        self.out.controllers.push(ControllerT { name, layers, params });
        Ok(self.out.controllers.len() - 1)
    }

    /// One AnimatorStateTransition, its destination followed through the selector states (ids from 30000: an exit
    /// selector leads to the entry selector, whose unconditional transition names the state entered; a conditional
    /// one is not modelled: the default state).
    fn transition(&mut self, controller: &str, t: &Value, selectors: &[Value], default_state: usize) -> Option<TransitionT> {
        let t = data(t);
        let mut dest = t.i("m_DestinationState");
        let mut hops = 0;
        while dest >= 30000 && hops < 8 {
            hops += 1;
            let Some(sel) = selectors.get((dest - 30000) as usize).map(data) else { break };
            let list = sel.arr("m_TransitionConstantArray");
            let pick = list.iter().map(data).find(|x| x.arr("m_ConditionConstantArray").is_empty());
            if list.iter().any(|x| !data(x).arr("m_ConditionConstantArray").is_empty()) {
                self.out.log.push(format!("controller {controller}: a conditional entry / exit transition is not modelled"));
            }
            dest = pick.map_or(default_state as i64, |x| x.i("m_Destination"));
        }
        if dest < 0 || dest >= 30000 {
            self.out.log.push(format!("controller {controller}: a transition to {dest} is not followed"));
            return None;
        }
        let conditions = t
            .arr("m_ConditionConstantArray")
            .iter()
            .map(data)
            .map(|c| CondT { mode: c.i("m_ConditionMode") as u8, param: c.i("m_EventID") as u32, threshold: c.f("m_EventThreshold") })
            .collect();
        let tr = TransitionT {
            dest: dest as usize,
            duration: t.f("m_TransitionDuration"),
            offset: t.f("m_TransitionOffset"),
            exit_time: t.f("m_ExitTime"),
            has_exit_time: t.get("m_HasExitTime").is_some_and(|v| v.as_f64() != 0.0),
            fixed_duration: t.get("m_HasFixedDuration").is_some_and(|v| v.as_f64() != 0.0),
            interruption: t.i("m_InterruptionSource") as u8,
            can_self: t.get("m_CanTransitionToSelf").is_none_or(|v| v.as_f64() != 0.0),
            conditions,
        };
        if tr.interruption != 0 {
            self.out.log.push(format!("controller {controller}: transition interruption source {} not modelled (none interrupts)", tr.interruption));
        }
        Some(tr)
    }

    /// A humanoid Avatar (m_Avatar.m_Human); None for a generic one (no human bones).
    pub fn avatar(&mut self, r: ObjRef) -> Option<usize> {
        if let Some(i) = self.out.avatars.iter().position(|a| a.source == r.1) {
            return Some(i);
        }
        if self.win.class_of(r) != class::AVATAR {
            return None;
        }
        let v = self.win.read(r).ok()?;
        let h = v.path("m_Avatar.m_Human").map(data)?;
        let sk = h.get("m_Skeleton").map(data)?;
        let ids = sk.words("m_ID");
        let pose = h.get("m_SkeletonPose").map_or(&[][..], |p| data(p).arr("m_X"));
        let nodes: Vec<HumanNodeT> = sk
            .arr("m_Node")
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let x = pose.get(i);
                HumanNodeT {
                    path: ids.get(i).copied().unwrap_or(0),
                    parent: n.i("m_ParentId") as i32,
                    axes: n.i("m_AxesId") as i32,
                    t: x.and_then(|x| x.get("t")).map_or([0.0; 3], |t| t.vec3()),
                    q: x.and_then(|x| x.get("q")).map_or([0.0, 0.0, 0.0, 1.0], |q| q.vec4()),
                    s: x.and_then(|x| x.get("s")).map_or([1.0; 3], |s| s.vec3()),
                }
            })
            .collect();
        let body: Vec<i32> = h.arr("m_HumanBoneIndex").iter().map(|x| x.as_i64() as i32).collect();
        if nodes.is_empty() || body.first().is_none_or(|&b| b < 0) {
            return None;
        }
        let axes: Vec<AxesT> = sk
            .arr("m_AxesArray")
            .iter()
            .map(|a| AxesT {
                pre: a.get("m_PreQ").map_or([0.0, 0.0, 0.0, 1.0], |q| q.vec4()),
                post: a.get("m_PostQ").map_or([0.0, 0.0, 0.0, 1.0], |q| q.vec4()),
                sgn: a.get("m_Sgn").map_or([1.0; 3], |s| s.vec3()),
                min: a.path("m_Limit.m_Min").map_or([0.0; 3], |s| s.vec3()),
                max: a.path("m_Limit.m_Max").map_or([0.0; 3], |s| s.vec3()),
                length: a.f("m_Length"),
                kind: a.i("m_Type") as u32,
            })
            .collect();
        let hand = |key: &str| -> Vec<i32> { h.get(key).map(|x| data(x).arr("m_HandBoneIndex").iter().map(|i| i.as_i64() as i32).collect()).unwrap_or_default() };
        let hands = vec![hand("m_LeftHand"), hand("m_RightHand")];
        let rx = h.get("m_RootX");
        let a = AvatarT {
            name: v.s("m_Name").to_string(),
            source: r.1,
            nodes,
            axes,
            body,
            hands,
            root_t: rx.and_then(|x| x.get("t")).map_or([0.0; 3], |t| t.vec3()),
            root_q: rx.and_then(|x| x.get("q")).map_or([0.0, 0.0, 0.0, 1.0], |q| q.vec4()),
            scale: h.f("m_Scale"),
        };
        if h.get("m_HasTDoF").is_some_and(|x| x.as_f64() != 0.0) {
            self.out.log.push(format!("avatar {}: translation DoF not applied", a.name));
        }
        self.out.avatars.push(a);
        Some(self.out.avatars.len() - 1)
    }

    pub fn clip(&mut self, r: ObjRef) -> Option<usize> {
        if let Some(i) = self.clip_index.get(&r) {
            return *i;
        }
        let (t0, c0) = ((self.now)(), self.convert_ms);
        let result = self.read_clip(r);
        // (the program conversions of the materials a clip swaps in count as "convert")
        self.anim_ms += (self.now)() - t0 - (self.convert_ms - c0);
        let idx = match result {
            Ok(c) => {
                self.out.clips.push(c);
                Some(self.out.clips.len() - 1)
            }
            Err(e) => {
                self.out.log.push(format!("animation clip {r:?}: {e}"));
                None
            }
        };
        self.clip_index.insert(r, idx);
        idx
    }

    fn read_clip(&mut self, r: ObjRef) -> Result<ClipT, String> {
        let c = self.win.read(r).map_err(|e| e.to_string())?;
        let name = c.s("m_Name").to_string();
        if c.i("m_Legacy") != 0 {
            return Err(format!("{name}: a legacy clip (Animation component) is not played"));
        }
        let mc = c.get("m_MuscleClip").ok_or("no m_MuscleClip")?;
        let parts = mc.path("m_Clip.data").ok_or("no m_Clip")?;
        // per curve: keys (time, a, b, c, e)
        let mut curves: Vec<Vec<f32>> = Vec::new();
        if let Some(s) = parts.get("m_StreamedClip") {
            let words = s.words("data");
            let count = s.i("curveCount").max(0) as usize;
            curves.resize(count, Vec::new());
            let mut at = 0usize;
            while at + 2 <= words.len() {
                let time = f32::from_bits(words[at]);
                let n = words[at + 1] as usize;
                at += 2;
                for _ in 0..n {
                    if at + 5 > words.len() {
                        return Err(format!("{name}: streamed clip truncated"));
                    }
                    let index = words[at] as usize;
                    let k = [time, f32::from_bits(words[at + 1]), f32::from_bits(words[at + 2]), f32::from_bits(words[at + 3]), f32::from_bits(words[at + 4])];
                    at += 5;
                    if let Some(list) = curves.get_mut(index) {
                        list.extend_from_slice(&k);
                    }
                }
            }
        }
        if let Some(d) = parts.get("m_DenseClip") {
            let n_curves = d.i("m_CurveCount").max(0) as usize;
            let frames = d.i("m_FrameCount").max(0) as usize;
            let rate = d.f("m_SampleRate").max(1e-3);
            let begin = d.f("m_BeginTime");
            let samples = floats_of(d.get("m_SampleArray"));
            for j in 0..n_curves {
                let mut keys = Vec::with_capacity(frames * 5);
                for i in 0..frames {
                    let v = samples.get(i * n_curves + j).copied().unwrap_or(0.0);
                    let next = if i + 1 < frames { samples.get((i + 1) * n_curves + j).copied().unwrap_or(v) } else { v };
                    keys.extend_from_slice(&[begin + i as f32 / rate, 0.0, 0.0, (next - v) * rate, v]);
                }
                curves.push(keys);
            }
        }
        if let Some(k) = parts.get("m_ConstantClip") {
            for v in floats_of(k.get("data")) {
                curves.push(vec![f32::NEG_INFINITY, 0.0, 0.0, 0.0, v]);
            }
        }
        let bindings = c.path("m_ClipBindingConstant.genericBindings").map_or(&[][..], |b| b.as_array());
        let mut out = Vec::new();
        let mut ci = 0usize;
        for b in bindings {
            let dim = dims(b);
            let (ty, attr, custom) = (b.i("typeID"), b.i("attribute") as u32, b.i("customType"));
            let pptr = b.i("isPPtrCurve") != 0;
            for comp in 0..dim {
                let (target, comp) = match ty {
                    4 => (
                        match attr {
                            1 => AnimTarget::Position,
                            2 => AnimTarget::Rotation,
                            3 => AnimTarget::Scale,
                            4 => AnimTarget::Euler,
                            a => AnimTarget::Other(format!("Transform attribute {a}")),
                        },
                        comp as u8,
                    ),
                    1 if attr == IS_ACTIVE => (AnimTarget::Active, 0),
                    t if attr == M_ENABLED && !pptr && RENDERER_CLASSES.contains(&t) => (AnimTarget::RendererEnabled, 0),
                    // the Animator's human values (humanoid.rs)
                    95 if custom == 8 => (AnimTarget::Human(attr as u16), 0),
                    198 => match particle_property(attr) {
                        Some(n) => (AnimTarget::Particle(n.to_string()), 0),
                        None => (AnimTarget::Other(format!("ParticleSystem property {attr}")), 0),
                    },
                    20 => match camera_property(attr) {
                        Some(n) => (AnimTarget::Camera(n.to_string()), 0),
                        None => (AnimTarget::Other(format!("Camera property {attr}")), 0),
                    },
                    _ if custom == 21 && pptr => (AnimTarget::MaterialSlot, attr as u8),
                    _ if custom == 22 => {
                        let win = self.win;
                        match self.property_names.get_or_insert_with(|| property_names(win)).get(&(attr & 0x0fff_ffff)) {
                            Some(n) => match attr >> 28 {
                                k @ 0..=3 => (AnimTarget::Material(n.clone()), k as u8),
                                k @ 4..=7 => (AnimTarget::MaterialColor(n.clone()), (k - 4) as u8),
                                _ => (AnimTarget::Material(n.clone()), 0),
                            },
                            None => (AnimTarget::Other(format!("class {ty} material property {attr}")), 0),
                        }
                    }
                    _ => (AnimTarget::Other(format!("class {ty} customType {custom} attribute {attr}")), 0),
                };
                let keys = curves.get(ci).map_or(&[][..], Vec::as_slice);
                ci += 1;
                if matches!(target, AnimTarget::Other(_)) || keys.is_empty() {
                    continue;
                }
                out.push(CurveT { path: b.i("path") as u32, target, comp, keys: self.writer.floats(keys) });
            }
        }
        if ci != curves.len() {
            self.out.log.push(format!("clip {name}: {} curves, bindings name {ci}", curves.len()));
        }
        let pptr: Vec<Option<usize>> = c
            .path("m_ClipBindingConstant.pptrCurveMapping")
            .map_or(&[][..], |m| m.as_array())
            .iter()
            .map(|p| self.win.resolve(r.0, p).filter(|o| self.win.class_of(*o) == class::MATERIAL).and_then(|o| self.material(o)))
            .collect();
        Ok(ClipT { name, start: mc.f("m_StartTime"), stop: mc.f("m_StopTime"), looped: mc.i("m_LoopTime") != 0, curves: out, pptr })
    }
}

#[cfg(test)]
mod tests {
    /// A clip binds a camera's "orthographic size" as class 20, attribute 2389637943.
    #[test]
    fn camera_bindings_are_named() {
        assert_eq!(super::camera_property(2_389_637_943), Some("orthographic size"));
        assert_eq!(super::camera_property(crate::crc32(b"field of view")), Some("field of view"));
        assert_eq!(super::camera_property(1), None);
    }
}
