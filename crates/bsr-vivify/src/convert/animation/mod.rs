mod avatar;
mod clip;

use std::collections::HashMap;

use crate::convert::builder::Builder;
use crate::pack::{
    AnimatorCondition, AnimatorController, AnimatorLayer, AnimatorParameter, AnimatorState,
    AnimatorTransition, Node,
};
use crate::{class, ObjRef, Value};
use clip::{data, floats_of};

pub fn subtree_paths(nodes: &[Node], root: usize) -> Vec<(u32, usize)> {
    let mut paths: Vec<Option<String>> = vec![None; nodes.len()];
    paths[root] = Some(String::new());
    let mut out = vec![(crate::crc32(b""), root)];
    for i in root + 1..nodes.len() {
        let Some(p) = nodes[i].parent else { continue };
        if let Some(pp) = paths[p].clone() {
            let path = if pp.is_empty() {
                nodes[i].name.clone()
            } else {
                format!("{pp}/{}", nodes[i].name)
            };
            out.push((crate::crc32(path.as_bytes()), i));
            paths[i] = Some(path);
        }
    }
    out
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
            return Err(format!(
                "class {} (override controllers are not read)",
                class::name(self.win.class_of(r))
            ));
        }
        let c = self.win.read(r).map_err(|e| e.to_string())?;
        let name = c.string("m_Name").to_string();
        let tos: HashMap<i64, String> = match c.get("m_TOS") {
            Some(Value::Map(m)) => m
                .iter()
                .map(|(k, v)| (k.as_i64(), v.as_str().unwrap_or("").to_string()))
                .collect(),
            _ => HashMap::new(),
        };
        let clip_refs: Vec<Option<ObjRef>> = c
            .array("m_AnimationClips")
            .iter()
            .map(|p| self.win.resolve(r.0, p))
            .collect();
        let k = c.get("m_Controller").ok_or("no m_Controller")?;
        // m_Values: (name hash, type, index into the type's array of m_DefaultValues)
        let defaults = k.get("m_DefaultValues").map(data);
        let default_of = |kind: i64, index: usize| -> f32 {
            let Some(d) = defaults else { return 0.0 };
            match kind {
                1 => floats_of(d.get("m_FloatValues"))
                    .get(index)
                    .copied()
                    .unwrap_or(0.0),
                3 => d
                    .array("m_IntValues")
                    .get(index)
                    .map_or(0.0, |v| v.as_f64() as f32),
                _ => d.array("m_BoolValues").get(index).map_or(0.0, |v| {
                    if v.as_f64() != 0.0 {
                        1.0
                    } else {
                        0.0
                    }
                }),
            }
        };
        let params: Vec<AnimatorParameter> = k
            .get("m_Values")
            .map_or(&[][..], |v| data(v).array("m_ValueArray"))
            .iter()
            .map(|p| {
                let hash = p.int("m_ID") as u32;
                let kind = p.int("m_Type");
                AnimatorParameter {
                    hash,
                    name: tos.get(&(hash as i64)).cloned().unwrap_or_default(),
                    kind: kind as u8,
                    default: default_of(kind, p.int("m_Index").max(0) as usize),
                }
            })
            .collect();
        let machines = k.array("m_StateMachineArray");
        let mut layers = Vec::new();
        for (li, l) in k.array("m_LayerArray").iter().enumerate() {
            let l = data(l);
            let Some(sm) = machines
                .get(l.int("m_StateMachineIndex") as usize)
                .map(data)
            else {
                continue;
            };
            let mut states = Vec::new();
            let default_state = sm.int("m_DefaultState").max(0) as usize;
            let selectors = sm.array("m_SelectorStateConstantArray");
            let any_state: Vec<AnimatorTransition> = sm
                .array("m_AnyStateTransitionConstantArray")
                .iter()
                .filter_map(|t| self.transition(&name, t, selectors, default_state))
                .collect();
            for st in sm.array("m_StateConstantArray") {
                let st = data(st);
                let transitions: Vec<AnimatorTransition> = st
                    .array("m_TransitionConstantArray")
                    .iter()
                    .filter_map(|t| self.transition(&name, t, selectors, default_state))
                    .collect();
                for (key, what) in [
                    ("m_MirrorParamID", "mirror"),
                    ("m_CycleOffsetParamID", "cycle offset"),
                    ("m_TimeParamID", "motion time"),
                ] {
                    if st.int(key) != 0 {
                        self.out.log.push(format!(
                            "controller {name}: a state's {what} parameter is not applied"
                        ));
                    }
                }
                let leaves: Vec<i64> = st
                    .array("m_BlendTreeConstantArray")
                    .iter()
                    .flat_map(|bt| data(bt).array("m_NodeArray"))
                    .map(|n| data(n).int("m_ClipID"))
                    .filter(|&id| (0..u32::MAX as i64).contains(&id))
                    .collect();
                if leaves.len() > 1 {
                    self.out.log.push(format!(
                        "controller {name}: a blend tree of {} clips plays its first only",
                        leaves.len()
                    ));
                }
                let clip = leaves
                    .first()
                    .and_then(|&id| clip_refs.get(id as usize).copied().flatten())
                    .and_then(|cr| self.clip(cr));
                let speed_param = Some(st.int("m_SpeedParamID") as u32).filter(|&h| h != 0);
                states.push(AnimatorState {
                    name: tos.get(&st.int("m_NameID")).cloned().unwrap_or_default(),
                    clip,
                    speed: st.float("m_Speed"),
                    cycle_offset: st.float("m_CycleOffset"),
                    looped: st.int("m_Loop") != 0,
                    transitions,
                    speed_param,
                });
            }
            if (li > 0 && l.float("m_DefaultWeight") > 0.0)
                || l.int("(int&)m_LayerBlendingMode") != 0
            {
                self.out.log.push(format!("controller {name} layer {li}: weight {} blending {} (layers override in order)", l.float("m_DefaultWeight"), l.int("(int&)m_LayerBlendingMode")));
            }
            // Unity ignores the base layer's m_DefaultWeight
            let weight = if li == 0 {
                1.0
            } else {
                l.float("m_DefaultWeight")
            };
            layers.push(AnimatorLayer {
                default_state,
                states,
                weight,
                any_state,
            });
        }
        self.out.controllers.push(AnimatorController {
            name,
            layers,
            params,
        });
        Ok(self.out.controllers.len() - 1)
    }

    /// Selector states have ids from 30000: an exit selector leads to the entry selector, whose
    /// unconditional transition names the state entered (a conditional one is not modelled: the
    /// default state).
    fn transition(
        &mut self,
        controller: &str,
        t: &Value,
        selectors: &[Value],
        default_state: usize,
    ) -> Option<AnimatorTransition> {
        let t = data(t);
        let mut dest = t.int("m_DestinationState");
        let mut hops = 0;
        while dest >= 30000 && hops < 8 {
            hops += 1;
            let Some(sel) = selectors.get((dest - 30000) as usize).map(data) else {
                break;
            };
            let list = sel.array("m_TransitionConstantArray");
            let pick = list
                .iter()
                .map(data)
                .find(|x| x.array("m_ConditionConstantArray").is_empty());
            if list
                .iter()
                .any(|x| !data(x).array("m_ConditionConstantArray").is_empty())
            {
                self.out.log.push(format!("controller {controller}: a conditional entry / exit transition is not modelled"));
            }
            dest = pick.map_or(default_state as i64, |x| x.int("m_Destination"));
        }
        if !(0..30000).contains(&dest) {
            self.out.log.push(format!(
                "controller {controller}: a transition to {dest} is not followed"
            ));
            return None;
        }
        let conditions = t
            .array("m_ConditionConstantArray")
            .iter()
            .map(data)
            .map(|c| AnimatorCondition {
                mode: c.int("m_ConditionMode") as u8,
                param: c.int("m_EventID") as u32,
                threshold: c.float("m_EventThreshold"),
            })
            .collect();
        let tr = AnimatorTransition {
            dest: dest as usize,
            duration: t.float("m_TransitionDuration"),
            offset: t.float("m_TransitionOffset"),
            exit_time: t.float("m_ExitTime"),
            has_exit_time: t.get("m_HasExitTime").is_some_and(|v| v.as_f64() != 0.0),
            fixed_duration: t
                .get("m_HasFixedDuration")
                .is_some_and(|v| v.as_f64() != 0.0),
            interruption: t.int("m_InterruptionSource") as u8,
            can_self: t
                .get("m_CanTransitionToSelf")
                .is_none_or(|v| v.as_f64() != 0.0),
            conditions,
        };
        if tr.interruption != 0 {
            self.out.log.push(format!("controller {controller}: transition interruption source {} not modelled (none interrupts)", tr.interruption));
        }
        Some(tr)
    }
}
