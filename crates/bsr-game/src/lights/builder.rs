use super::apply::Params;
use super::env;
use super::env::{boolv, f32v, i32v, light_id_of, Env};
use super::registration::authored_color;
use super::rig::{LightRig, LightUnit, NodeRef, Toggle, ToggleKind, Trs, UnitKind};
use super::runtime::{Driven, Op, ToggleOp, UnitRt};
use super::scheme::color_of;
use serde_json::Value;
use std::collections::HashMap;

pub(super) struct Builder<'a, 'p> {
    pub(super) env: &'a Env<'p>,
    pub(super) rig: LightRig,
    pub(super) driven: Vec<Driven>,
    pub(super) driven_of: HashMap<NodeRef, usize>,
    pub(super) toggle_of: HashMap<(NodeRef, bool), usize>,
    pub(super) toggle_ops: Vec<ToggleOp>,
    /// Chroma environment enhancement's TransformData poses.
    pub(super) rest_override: HashMap<NodeRef, Trs>,
}

impl<'a, 'p> Builder<'a, 'p> {
    pub(super) fn rest_of(&self, r: NodeRef) -> Trs {
        self.rest_override
            .get(&r)
            .copied()
            .unwrap_or(self.env.nodes[r.node as usize].rest)
    }

    pub(super) fn driven(&mut self, r: NodeRef, rest: Trs) -> usize {
        if let Some(&i) = self.driven_of.get(&r) {
            return i;
        }
        let i = self.rig.transforms.len();
        self.rig.transforms.push(r);
        self.rig.transform_rest.push(rest);
        self.driven.push(Driven { ops: Vec::new() });
        self.driven_of.insert(r, i);
        i
    }

    pub(super) fn op(&mut self, r: NodeRef, op: Op) {
        let rest = self.rest_of(r);
        let i = self.driven(r, rest);
        self.driven[i].ops.push(op);
    }

    pub(super) fn toggle(&mut self, r: NodeRef, kind: ToggleKind, op: ToggleOp) -> usize {
        let key = (r, kind == ToggleKind::Renderer);
        let i = self.rig.toggles.len();
        self.rig.toggles.push(Toggle { target: r, kind });
        self.toggle_ops.push(op);
        self.toggle_of.insert(key, i);
        i
    }
}

pub(super) fn unit_params(env: &Env, node: u32, component: &Value) -> Option<(UnitKind, Params)> {
    let class = component["class"].as_str().unwrap_or("");
    let prop = component["colorProperty"].as_str().unwrap_or("_Color");
    Some(match class {
        "TubeBloomPrePassLightWithId" => {
            let own = color_of(&component["color"]).map_or(1.0, |c| c[3]);
            (
                UnitKind::Tube,
                Params::Tube {
                    set_color_only: boolv(&component["setColorOnly"], false),
                    own_alpha: own,
                },
            )
        }
        "InstancedMaterialLightWithId" => {
            (UnitKind::InstancedMaterial, Params::instanced(component))
        }
        "SpriteLightWithId" | "SpriteArrayLightWithId" => {
            let a = authored_color(env, node, "_Color")[3];
            (UnitKind::Sprite, Params::sprite(component, a))
        }
        "RectangleFakeGlowLightWithId" => (
            UnitKind::FakeGlow,
            Params::FakeGlow {
                alpha_mul: f32v(&component["alphaMul"], 1.0),
                min_alpha: component["minAlpha"].as_f64().map(|x| x as f32),
            },
        ),
        "ParticleSystemLightWithId" | "ParticleSystemLightWithIds" => (
            UnitKind::Particles,
            Params::Particles {
                set_color_only: boolv(&component["setColorOnly"], false),
                start_alpha: 1.0,
                min_alpha: f32v(&component["minAlpha"], 0.0),
                intensity: f32v(&component["intensity"], 1.0),
            },
        ),
        "NoteCutFloorLightStreakTileEffectSpawnerLightWithId" => return None,
        // MaterialLightWithId and any other renderer light
        _ => (
            UnitKind::Material,
            Params::material(component, authored_color(env, node, prop)),
        ),
    })
}

pub(super) fn light_units(b: &mut Builder, walk: &[NodeRef]) -> Vec<UnitRt> {
    let env = b.env;
    let mut units: Vec<UnitRt> = Vec::new();
    for &r in walk {
        let ex = env.ex(r.node);
        let id = light_id_of(&ex["lightId"]);
        let class = ex["class"].as_str().unwrap_or("");
        let mut push = |b: &mut Builder, unit: LightUnit, rt: UnitRt| {
            b.rig.units.push(unit);
            units.push(rt);
        };
        let mk = |id: i32, ids: Vec<i32>, kind: UnitKind, m: &Value| LightUnit {
            light_id: id,
            light_ids: ids,
            target: r,
            kind,
            class: m["class"].as_str().unwrap_or("").to_owned(),
            property: m["colorProperty"]
                .as_str()
                .or(m["property"].as_str())
                .map(str::to_owned),
            alpha_property: m["alphaProperty"].as_str().map(str::to_owned),
            array_index: 0,
            reg: m["reg"].as_i64(),
        };
        if let Some(id) = id {
            if class == "TubeBloomPrePassLightWithId" {
                // Lights sharing one tube (`tubeRef`) are one beam under every id
                let mut by_tube: Vec<(Option<i64>, Vec<&Value>)> = Vec::new();
                let more = ex["lights2"].as_array().into_iter().flatten().filter(|m| {
                    m["class"].as_str() == Some("TubeBloomPrePassLightWithId")
                        && light_id_of(&m["lightId"]).is_some()
                });
                for m in std::iter::once(ex).chain(more) {
                    let key = m["tubeRef"].as_i64();
                    match by_tube.iter_mut().find(|g| g.0 == key) {
                        Some(g) => g.1.push(m),
                        None => by_tube.push((key, vec![m])),
                    }
                }
                for (_, group) in by_tube {
                    let ids: Vec<i32> = group
                        .iter()
                        .filter_map(|m| light_id_of(&m["lightId"]))
                        .collect();
                    let (kind, params) = unit_params(env, r.node, group[0]).unwrap();
                    push(
                        &mut *b,
                        mk(ids[0], ids.clone(), kind, group[0]),
                        UnitRt {
                            params,
                            ids,
                            entries: Vec::new(),
                        },
                    );
                }
            } else if let Some((kind, params)) = unit_params(env, r.node, ex) {
                push(
                    &mut *b,
                    mk(id, vec![id], kind, ex),
                    UnitRt {
                        params,
                        ids: vec![id],
                        entries: Vec::new(),
                    },
                );
            }
        } else if class == "TubeBloomPrePassLight" && boolv(&ex["static"], false) {
            let c = color_of(&ex["color"]).unwrap_or([1.0; 4]);
            push(
                &mut *b,
                mk(-1, Vec::new(), UnitKind::StaticTube, ex),
                UnitRt {
                    params: Params::StaticTube { color: c },
                    ids: Vec::new(),
                    entries: Vec::new(),
                },
            );
        }
        for m in ex["lights2"].as_array().into_iter().flatten() {
            let Some(id2) = light_id_of(&m["lightId"]) else {
                continue;
            };
            if m["class"].as_str() == Some("TubeBloomPrePassLightWithId") {
                continue;
            }
            if let Some((kind, params)) = unit_params(env, r.node, m) {
                push(
                    &mut *b,
                    mk(id2, vec![id2], kind, m),
                    UnitRt {
                        params,
                        ids: vec![id2],
                        entries: Vec::new(),
                    },
                );
            }
        }
        if let Some(ca) = ex["colorArray"].as_object() {
            for e in ca
                .get("entries")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let Some(id2) = light_id_of(&e["lightId"]) else {
                    continue;
                };
                let mut u = mk(id2, vec![id2], UnitKind::ColorArray, &env::NULL);
                u.class = "ColorArrayLightWithIds".into();
                u.property = Some(
                    ca.get("property")
                        .and_then(Value::as_str)
                        .unwrap_or("_ColorsArray")
                        .to_owned(),
                );
                u.array_index = i32v(&e["index"], 0).max(0) as u32;
                u.reg = ca.get("reg").and_then(Value::as_i64);
                push(
                    &mut *b,
                    u,
                    UnitRt {
                        params: Params::ColorArray,
                        ids: vec![id2],
                        entries: Vec::new(),
                    },
                );
            }
        }
        for tag in ex["mixedLights"].as_array().into_iter().flatten() {
            let params = Params::mixed(tag);
            let ids: Vec<i32> = match &params {
                Params::Mixed(m) => m.entries.iter().map(|e| e.0).collect(),
                _ => unreachable!(),
            };
            if ids.is_empty() {
                continue;
            }
            let mut u = mk(ids[0], ids.clone(), UnitKind::Mixed, tag);
            u.property = Some(tag["property"].as_str().unwrap_or("_Color").to_owned());
            push(
                &mut *b,
                u,
                UnitRt {
                    params,
                    ids,
                    entries: Vec::new(),
                },
            );
        }
    }
    units
}

/// CopyPosition followers (the exporter links follower and source by a shared id).
pub(super) fn copy_followers(b: &mut Builder, walk: &[NodeRef]) -> Vec<(usize, u32, u32)> {
    let env = b.env;
    let scene_nodes = || walk.iter().filter(|r| r.instance == 0).map(|r| r.node);
    let sources: HashMap<i64, u32> = scene_nodes()
        .filter_map(|n| Some((env.ex(n)["cpSource"].as_i64()?, n)))
        .collect();
    let mut copies = Vec::new();
    for n in scene_nodes() {
        let Some(id) = env.ex(n)["copyPosition"].as_i64() else {
            continue;
        };
        let Some(&src) = sources.get(&id) else {
            continue;
        };
        let k = b.driven(NodeRef::scene(n), env.nodes[n as usize].rest);
        copies.push((k, n, src));
    }
    copies
}
