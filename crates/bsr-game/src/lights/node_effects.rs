use super::builder::Builder;
use super::env::{boolv, f32v, i32v, vec3_of};
use super::groups::{axis_index, V3Groups};
use super::rig::{FxKind, FxTarget, NodeRef, TexSwitch, ToggleKind};
use super::runtime::{Clocked, FxCalc, FxRt, Op, SinRecipe, SpinRecipe, ToggleOp};
use super::setup::SetupInputs;
use super::v2::BasicEv;
use super::{curve_of, effects, lasers, motion, rings, rng};
use glam::Vec3;
use serde_json::Value;
use std::collections::HashMap;

pub(super) struct NodeEffects {
    pub(super) lists: Vec<Vec<BasicEv>>,
    pub(super) smooth: Vec<effects::SmoothStep>,
    pub(super) smooth_lists: Vec<usize>,
    pub(super) moves: Vec<effects::Movement>,
    pub(super) fx_rt: Vec<FxRt>,
    pub(super) vec4_states: Vec<[f32; 4]>,
    pub(super) tex_ops: Vec<(usize, i32, Vec<i32>)>,
    pub(super) tp3d: Option<crate::lights::motion_presets::TextureProcessor3D>,
    pub(super) tp_preset: Option<motion::Driver>,
    pub(super) tp_params: Vec<motion::Driver>,
}

pub(super) fn node_effects(
    inputs: &SetupInputs,
    b: &mut Builder,
    clocked: &mut Clocked,
    walk: &[NodeRef],
    rings: &[rings::RingSystem],
    groups: &V3Groups,
) -> NodeEffects {
    let SetupInputs {
        env,
        beatmap,
        timeline,
        options,
        events,
        ..
    } = *inputs;
    let mut lists: Vec<Vec<BasicEv>> = Vec::new();
    let mut list_of: HashMap<i32, usize> = HashMap::new();
    let mut list_idx = |ty: i32, lists: &mut Vec<Vec<BasicEv>>| -> usize {
        *list_of.entry(ty).or_insert_with(|| {
            lists.push(events.plain(ty).clone());
            lists.len() - 1
        })
    };
    let mut smooth: Vec<effects::SmoothStep> = Vec::new();
    let mut smooth_lists: Vec<usize> = Vec::new();
    let mut smooth_by_id: HashMap<i64, usize> = HashMap::new();
    let mut moves: Vec<effects::Movement> = Vec::new();
    let mut moves_by_id: HashMap<i64, usize> = HashMap::new();
    let mut fx_rt: Vec<FxRt> = Vec::new();
    let mut vec4_states: Vec<[f32; 4]> = Vec::new();
    let mut vec4_of: HashMap<(NodeRef, String), usize> = HashMap::new();
    let mut tex_ops: Vec<(usize, i32, Vec<i32>)> = Vec::new();
    // Motion Presets: the TextureProcessor3D and its preset / parameter drivers
    let mut tp3d: Option<crate::lights::motion_presets::TextureProcessor3D> = None;
    let mut tp_preset: Option<motion::Driver> = None;
    let mut tp_params: Vec<motion::Driver> = Vec::new();
    // a LightPairRotationEventEffect listens to both sides' event types (they share rotId)
    let mut pair_types: HashMap<i32, Vec<i32>> = HashMap::new();
    for &r in walk {
        for t in lasers::tags_of(env, r.node) {
            if t.pair.is_some() {
                let v = pair_types.entry(t.rot_id).or_default();
                if !v.contains(&t.event_type) {
                    v.push(t.event_type);
                }
            }
        }
    }
    // the end of the ring z histories pair lasers in ring clones read (_useZPositionForAngleOffset)
    let song_end = beatmap
        .basic_events
        .last()
        .map_or(0.0, |e| timeline.beat_to_time(e.beat))
        + 10.0;
    for &r in walk {
        let ex = env.ex(r.node);
        if r.instance == 0 && tp3d.is_none() && ex["tp3d"].is_object() {
            tp3d = crate::lights::motion_presets::TextureProcessor3D::from_tag(&ex["tp3d"]);
        }
        for tag in lasers::tags_of(env, r.node) {
            let start = env.start_world_rotation(r);
            let recipe = if tag.pair.is_some() {
                let types = pair_types.get(&tag.rot_id).cloned().unwrap_or_default();
                let mut needed = types.clone();
                if let Some(sw) = tag
                    .pair
                    .as_ref()
                    .map(|p| p.switch_event)
                    .filter(|&s| s >= 0)
                {
                    needed.push(sw);
                }
                let lists = needed
                    .iter()
                    .map(|&ty| (ty, events.all(ty).clone()))
                    .collect();
                let in_ring = env.instance_of(r).cloned();
                let use_z = tag.pair.as_ref().is_some_and(|p| p.use_z_offset);
                let z = match (in_ring, use_z) {
                    (Some(inst), true) if inst.parent.is_none() && inst.manager != u32::MAX => {
                        let sys = inst.manager as usize;
                        clocked
                            .ring_hist
                            .entry(sys)
                            .or_insert_with(|| rings[sys].pos_history(song_end));
                        let parent = env.nodes[r.node as usize].parent.unwrap_or(r.node);
                        Some((
                            sys,
                            inst.index as usize,
                            env.position_below(parent, inst.template).z,
                        ))
                    }
                    _ => None,
                };
                SpinRecipe::Pair {
                    tag,
                    types,
                    lists,
                    z,
                }
            } else {
                let events = events.all(tag.event_type).clone();
                SpinRecipe::Single { tag, events }
            };
            clocked.spins.push(recipe);
            b.op(
                r,
                Op::Laser {
                    spin: clocked.spins.len() - 1,
                    start,
                },
            );
        }
        if r.instance != 0 {
            continue;
        }
        let rest = env.nodes[r.node as usize].rest;
        if let Some(k) = ex["classicTwisterRing"].as_u64() {
            b.op(
                r,
                Op::Twister {
                    factor: 3.0 * 1.05f32.powi(k as i32),
                },
            );
        }
        // SmoothStepPosition(Group)EventEffect
        for tag in ex["smoothStep"].as_array().into_iter().flatten() {
            let eid = tag["effectId"].as_i64().unwrap_or(-1);
            let e = *smooth_by_id.entry(eid).or_insert_with(|| {
                smooth.push(effects::SmoothStep::parse(tag));
                let ty = smooth.last().unwrap().event_type;
                smooth_lists.push(list_idx(ty, &mut lists));
                smooth.len() - 1
            });
            let index = f32v(&tag["index"], 0.0);
            b.op(
                r,
                Op::SmoothStep {
                    effect: e,
                    index,
                    rest: rest.translation,
                },
            );
        }
        // MovementBeatmapEventEffect
        for tag in ex["moveEvent"].as_array().into_iter().flatten() {
            let mid = tag["moveId"].as_i64().unwrap_or(-1);
            let ty = i32v(&tag["eventType"], -1);
            let e = *moves_by_id.entry(mid).or_insert_with(|| {
                moves.push(effects::Movement::new(tag, events.plain(ty)));
                moves.len() - 1
            });
            b.op(
                r,
                Op::Movement {
                    effect: e,
                    rest: rest.translation,
                },
            );
        }
        // LightPairSinMoveEventEffect
        if let Some(tag) = ex["sinMove"].as_array().and_then(|a| a.first()) {
            let ty = i32v(&tag["eventType"], -1);
            let sw = i32v(&tag["switchEvent"], -1);
            clocked.sins.push(SinRecipe {
                tag: tag.clone(),
                move_events: events.plain(ty).clone(),
                switch_events: if sw >= 0 {
                    events.plain(sw).clone()
                } else {
                    Vec::new()
                },
                rest: rest.translation,
            });
            b.op(
                r,
                Op::SinMove {
                    effect: clocked.sins.len() - 1,
                },
            );
        }
        // TransformSpectrogram
        if ex["spec"].is_object() {
            let tag = &ex["spec"];
            let dir = match i32v(&tag["axis"], 1) {
                0 => Vec3::X,
                2 => Vec3::Z,
                _ => Vec3::Y,
            };
            let base = rest.translation * (Vec3::ONE - dir);
            let band = i32v(&tag["band"], 0).clamp(0, 63) as usize;
            b.op(
                r,
                Op::Spectrum {
                    band,
                    dir,
                    base,
                    min: f32v(&tag["min"], 0.0),
                    max: f32v(&tag["max"], 0.0),
                },
            );
        }
        // FloatingTransformEffect.Start draws each axis' phase, amplitude and frequency
        if ex["floating"].is_object() {
            let tag = &ex["floating"];
            let range = |v: &Value| [f32v(&v[0], 0.0), f32v(&v[1], 0.0)];
            let mut draws = match options.fixed_random {
                Some(p) => rng::Draws::Fixed(p as f64),
                None => rng::Draws::Stream(rng::Mulberry32::new(
                    0x5bd1_e995u32.wrapping_mul(i32v(&tag["floatId"], 0) as u32 + 1),
                )),
            };
            let mut get =
                |lo: f32, hi: f32| (lo as f64 + draws.sample() * (hi as f64 - lo as f64)) as f32;
            let phase = [0; 3].map(|_| get(0.0, std::f32::consts::TAU));
            let (a, f) = (&tag["amp"], &tag["freq"]);
            let (ax, ay, az) = (range(&a[0]), range(&a[1]), range(&a[2]));
            let z_max = if boolv(&tag["ampZMaxFromX"], false) {
                ax[1]
            } else {
                az[1]
            };
            let amp = [get(ax[0], ax[1]), get(ay[0], ay[1]), get(az[0], z_max)];
            let freq = [0, 1, 2].map(|k| {
                let r = range(&f[k]);
                get(r[0], r[1])
            });
            let mult = vec3_of(&tag["posMult"]).unwrap_or(Vec3::ONE);
            b.op(
                r,
                Op::Float {
                    phase,
                    amp,
                    freq,
                    mult,
                    rest: rest.translation,
                },
            );
        }
        // v3 LightRotationGroupEffect
        if let Some(tags) = ex["rot"].as_array() {
            for (k, tag) in tags.iter().enumerate() {
                let axis = axis_index(&tag["axis"]);
                let key = (i32v(&tag["groupId"], 0), axis, i32v(&tag["elementId"], 0));
                if !groups.defs.iter().any(|d| d.group_id == key.0) {
                    continue;
                }
                let axis_v = [Vec3::X, Vec3::Y, Vec3::Z][axis as usize];
                b.op(
                    r,
                    Op::V3Rot {
                        timeline: groups.rot_index.get(&key).copied(),
                        axis: axis_v,
                        mirror: boolv(&tag["mirror"], false),
                        cursor: 0,
                        first: k == 0,
                    },
                );
            }
        }
        // v3 LightTranslationGroupEffect
        if let Some(tags) = ex["trans"].as_array() {
            let mut axes = Vec::new();
            for tag in tags {
                let axis = axis_index(&tag["axis"]);
                let gid = i32v(&tag["groupId"], 0);
                let Some(&(tl, dl)) = groups.limits.get(&(gid, axis)) else {
                    continue;
                };
                let key = (gid, axis, i32v(&tag["elementId"], 0));
                axes.push((
                    axis as usize,
                    groups.trans_index.get(&key).copied(),
                    tl,
                    dl,
                    boolv(&tag["mirror"], false),
                    0usize,
                ));
            }
            if !axes.is_empty() {
                b.op(r, Op::V3Trans { axes });
            }
        }
        // FloatFx targets
        for tag in ex["fx"].as_array().into_iter().flatten() {
            let ty = tag["type"].as_str().unwrap_or("");
            let gid = i32v(&tag["groupId"], 0);
            let eid = i32v(&tag["elementId"], 0);
            let timeline = groups.fx_index.get(&(gid, eid)).copied();
            let fxi = fx_rt.len();
            let (kind, calc) = match ty {
                "alpha" => (FxKind::Alpha, FxCalc::Raw),
                "displace" => {
                    let rg = &tag["ranges"];
                    let c = &tag["curves"];
                    (
                        FxKind::Displace,
                        FxCalc::Displace {
                            ranges: [f32v(&rg[0], 0.0), f32v(&rg[1], 0.0), f32v(&rg[2], 0.0)],
                            curves: [curve_of(&c["x"]), curve_of(&c["y"]), curve_of(&c["z"])],
                        },
                    )
                }
                "matFloat" => (
                    FxKind::MatFloat,
                    FxCalc::Clamp {
                        mul: f32v(&tag["granularity"], 1.0),
                        min: f32v(&tag["min"], 0.0),
                        max: f32v(&tag["max"], 1.0),
                    },
                ),
                "matStep" => {
                    let f = f32v(&tag["stepFactor"], 1.0);
                    (
                        FxKind::MatStep,
                        FxCalc::Step {
                            factor: if f == 0.0 { 1.0 } else { f },
                            size: f32v(&tag["stepSize"], 1.0),
                        },
                    )
                }
                "matVec4" => {
                    let prop = tag["property"].as_str().unwrap_or("").to_owned();
                    let st = *vec4_of.entry((r, prop)).or_insert_with(|| {
                        let dflt = &tag["default"];
                        vec4_states.push([
                            f32v(&dflt[0], 0.0),
                            f32v(&dflt[1], 0.0),
                            f32v(&dflt[2], 0.0),
                            f32v(&dflt[3], 0.0),
                        ]);
                        vec4_states.len() - 1
                    });
                    (
                        FxKind::MatVec4,
                        FxCalc::Vec4 {
                            component: i32v(&tag["component"], 0).clamp(0, 3) as usize,
                            state: st,
                        },
                    )
                }
                "widthEnd" => (
                    FxKind::WidthEnd,
                    FxCalc::Clamp {
                        mul: f32v(&tag["multiplier"], 1.0),
                        min: f32v(&tag["min"], 0.0),
                        max: f32v(&tag["max"], 1.0),
                    },
                ),
                "specMul" => (FxKind::SpecMul, FxCalc::Raw),
                "move" => {
                    let dir = vec3_of(&tag["dir"]).unwrap_or(Vec3::ZERO);
                    b.op(
                        r,
                        Op::FxMove {
                            fx: fxi,
                            dir,
                            scale: f32v(&tag["scale"], 1.0),
                            rest: rest.translation,
                        },
                    );
                    (FxKind::Move, FxCalc::Raw)
                }
                "scale" => {
                    let (min, max) = (f32v(&tag["min"], 1.0), f32v(&tag["max"], 10.0));
                    let base = vec3_of(&tag["base"]).unwrap_or(rest.scale);
                    b.op(
                        r,
                        Op::FxScale {
                            fx: fxi,
                            min,
                            max,
                            base,
                        },
                    );
                    (FxKind::Scale, FxCalc::Bounds { min, max })
                }
                "goSwitch" => {
                    b.toggle(
                        r,
                        ToggleKind::GameObject,
                        ToggleOp::FxGo {
                            fx: fxi,
                            on0: boolv(&tag["on0"], false),
                        },
                    );
                    (FxKind::GoSwitch, FxCalc::Raw)
                }
                "goSwitchArray" => {
                    let th: Vec<f32> = tag["thresholds"]
                        .as_array()
                        .map_or(Vec::new(), |a| a.iter().map(|x| f32v(x, 0.0)).collect());
                    b.toggle(
                        r,
                        ToggleKind::GameObject,
                        ToggleOp::FxGoArray {
                            fx: fxi,
                            idx: i32v(&tag["idx"], 0).max(0) as usize,
                            thresholds: th,
                        },
                    );
                    (FxKind::GoSwitchArray, FxCalc::Raw)
                }
                "sdfRadius" => (
                    FxKind::SdfRadius,
                    FxCalc::Bounds {
                        min: f32v(&tag["min"], 1.0),
                        max: f32v(&tag["max"], 10.0),
                    },
                ),
                "tpPreset" | "tpParam" | "tpMatSwitch" => {
                    let (min, max) = (f32v(&tag["min"], 0.0), f32v(&tag["max"], 1.0));
                    if r.instance == 0 && ty != "tpMatSwitch" {
                        let parameter = (ty == "tpParam").then(|| {
                            (
                                i32v(&tag["channel"], 0).clamp(0, 3) as usize,
                                i32v(&tag["parameter"], 0),
                            )
                        });
                        let d = motion::Driver {
                            timeline,
                            min,
                            max,
                            parameter,
                        };
                        if ty == "tpPreset" {
                            tp_preset.get_or_insert(d);
                        } else {
                            tp_params.push(d);
                        }
                    }
                    (
                        FxKind::TextureProcessor(ty.to_owned()),
                        FxCalc::Remap { min, max },
                    )
                }
                other => (FxKind::Other(other.to_owned()), FxCalc::Raw),
            };
            b.rig.fx.push(FxTarget {
                target: r,
                kind,
                property: tag["property"].as_str().map(str::to_owned),
                group_id: gid,
                element_id: eid,
            });
            fx_rt.push(FxRt {
                timeline,
                cursor: 0,
                calc,
            });
        }
        // GameObjectIntSwitchEventEffect
        if let Some(tags) = ex["intSwitch"].as_array().filter(|a| !a.is_empty()) {
            let t0 = &tags[0];
            let list = list_idx(i32v(&t0["eventType"], -1), &mut lists);
            let values = tags.iter().map(|t| i32v(&t["value"], i32::MIN)).collect();
            b.toggle(
                r,
                ToggleKind::GameObject,
                ToggleOp::Int {
                    list,
                    default: i32v(&t0["defaultValue"], 0),
                    ignore_on_fail: boolv(&t0["ignoreOnFail"], false),
                    values,
                },
            );
        }
        // GameObjectSwitchEventEffect: SetActive on color boost, overriding the serialized state
        if ex["boostSwitch"].is_object() {
            b.toggle(
                r,
                ToggleKind::GameObject,
                ToggleOp::Boost {
                    activate_on_boost: boolv(&ex["boostSwitch"]["activateOnBoost"], false),
                },
            );
        }
        // MeshRendererSwitchEventEffect
        if let Some(tag) = ex["rendererSwitch"].as_array().and_then(|a| a.first()) {
            let list = list_idx(i32v(&tag["eventType"], -1), &mut lists);
            b.toggle(
                r,
                ToggleKind::Renderer,
                ToggleOp::Renderer {
                    list,
                    activate_on: boolv(&tag["activateOn"], true),
                    initial_on: boolv(&tag["initialOn"], true),
                },
            );
        }
        // TextureIntSwitchEventEffect
        for tag in ex["texSwitch"].as_array().into_iter().flatten() {
            let list = list_idx(i32v(&tag["eventType"], -1), &mut lists);
            let vals = tag["values"].as_array().cloned().unwrap_or_default();
            b.rig.tex_switches.push(TexSwitch {
                target: r,
                property: tag["property"].as_str().unwrap_or("_MainTex").to_owned(),
                textures: vals
                    .iter()
                    .map(|v| v["tex"].as_str().unwrap_or("").to_owned())
                    .collect(),
            });
            tex_ops.push((
                list,
                i32v(&tag["defaultIndex"], 0),
                vals.iter().map(|v| i32v(&v["value"], i32::MIN)).collect(),
            ));
        }
    }
    NodeEffects {
        lists,
        smooth,
        smooth_lists,
        moves,
        fx_rt,
        vec4_states,
        tex_ops,
        tp3d,
        tp_preset,
        tp_params,
    }
}
