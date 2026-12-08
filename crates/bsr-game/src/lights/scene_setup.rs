use super::builder::Builder;
use super::env::{boolv, f32v, i32v, Env};
use super::registration::environment_components;
use super::rig::{NodeRef, RingInstance, RingManagerInfo, ToggleKind, Trs, GEOMETRY_INSTANCE};
use super::runtime::{ChevronSetup, Op, SpawnSetup, ToggleOp};
use super::setup::SetupInputs;
use super::{chroma, curve_of, env, environment, rings, spawn_rotation};
use glam::{Quat, Vec3};
use serde_json::Value;
use std::collections::HashMap;

pub(super) type RingSpawn<'p> = (i32, Vec<u32>, Vec3, Vec<Trs>, &'p Value, String, bool);

/// TrackLaneRingsManager.Start of the active managers (with Chroma also the inactive ones)
pub(super) fn spawn_rings<'p>(
    env: &mut Env<'p>,
    lighting: &'p Value,
    chroma_on: bool,
) -> (Vec<RingManagerInfo>, Vec<RingSpawn<'p>>) {
    let mut templates: HashMap<i64, u32> = HashMap::new();
    for i in 0..env.nodes.len() as u32 {
        match &env.ex(i)["ringTemplate"] {
            Value::Array(a) => a.iter().filter_map(Value::as_i64).for_each(|id| {
                templates.entry(id).or_insert(i);
            }),
            v => {
                if let Some(id) = v.as_i64() {
                    templates.entry(id).or_insert(i);
                }
            }
        }
    }
    let mut ring_managers = Vec::new();
    let mut ring_systems_args = Vec::new();
    for n in env.scene_preorder() {
        let ex = env.ex(n);
        let Some(id) = ex["ringManager"].as_i64() else {
            continue;
        };
        let Some(&template) = templates.get(&id) else {
            continue;
        };
        let spawn = &ex["ringSpawn"];
        let count = i32v(&spawn["ringCount"], 0).max(0);
        let step = f32v(&spawn["ringPositionStep"], 0.0);
        let as_child = boolv(&spawn["spawnAsChildren"], false);
        // Unity never starts an inactive manager, but Chroma's RingAwakeInstantiator does
        let frozen = !env.serialized_active(n);
        if frozen && !(chroma_on && !as_child) {
            continue;
        }
        let manager = ring_managers.len() as u32;
        let world = env.world_rest(n);
        let fwd = world.rotation * Vec3::Z;
        let troot = env.nodes[template as usize].rest;
        let mut instances = Vec::new();
        let mut rest = Vec::new();
        for i in 0..count {
            env.instances.push(RingInstance {
                manager,
                index: i as u32,
                template,
                parent: if as_child { Some(n) } else { None },
                parent_instance: 0,
            });
            instances.push(env.instances.len() as u32);
            let pos = if as_child {
                Vec3::new(0.0, 0.0, (i as f64 * step as f64) as f32)
            } else {
                fwd * (i as f32 * step) + world.translation
            };
            rest.push(Trs {
                translation: pos,
                rotation: troot.rotation,
                scale: troot.scale,
            });
        }
        let def = lighting["rings"]
            .as_array()
            .and_then(|a| a.iter().find(|d| d["id"].as_i64() == Some(id)))
            .unwrap_or(&env::NULL);
        ring_managers.push(RingManagerInfo {
            node: n,
            id: id as i32,
            instances: instances.clone(),
        });
        ring_systems_args.push((
            id as i32,
            instances,
            if as_child {
                Vec3::ZERO
            } else {
                world.translation
            },
            rest,
            if frozen { &env::NULL } else { def },
            env.nodes[n as usize].name.clone(),
            frozen,
        ));
    }
    (ring_managers, ring_systems_args)
}

pub(super) struct Enhancement {
    pub(super) env_tracks: environment::EnvTracks,
    pub(super) env_components: environment::EnvComponents,
    pub(super) geometry: Vec<environment::Geometry>,
    pub(super) cinema_screens: Vec<(Trs, bool)>,
    pub(super) chroma_frozen: Vec<bool>,
    pub(super) entry_frozen: Vec<bool>,
}

/// TrackLaneRingsManager per spawned ring set: its ring system and the ops that place its rings.
pub(super) fn ring_systems(
    b: &mut Builder,
    inputs: &SetupInputs,
    mut ring_systems_args: Vec<RingSpawn>,
    chroma_event_data: Option<&chroma::EventDataMap>,
) -> (Vec<rings::RingSystem>, Vec<Vec<Trs>>) {
    let SetupInputs {
        env,
        options,
        events,
        enhancement: enh,
        ..
    } = *inputs;
    let fixed_steps = options.fixed_steps.clone().map(std::sync::Arc::new);
    let mut rings = Vec::new();
    let mut ring_out = Vec::new();
    // ring managers Chroma duplicated with their rings: a system each, set up as its source's
    for c in enh.map_or(&[][..], |p| &p.ring_copies[..]) {
        let (id, _, offset, rest, def, _, frozen) = ring_systems_args[c.source as usize].clone();
        let node = b.rig.ring_managers[c.source as usize].node;
        b.rig.ring_managers.push(RingManagerInfo {
            node,
            id,
            instances: c.instances.clone(),
        });
        ring_systems_args.push((
            id,
            c.instances.clone(),
            offset,
            rest,
            def,
            c.name.clone(),
            frozen,
        ));
    }
    for (si, (id, instances, offset, mut rest, def, manager_name, frozen)) in
        ring_systems_args.into_iter().enumerate()
    {
        let rot = rings::RotParams::parse(&def["rotation"]);
        let step = rings::StepParams::parse(&def["positionStep"]);
        let ev = |p: Option<i32>| {
            p.filter(|&t| t >= 0)
                .map_or(Vec::new(), |t| events.all(t).iter().map(|e| e.t).collect())
        };
        let rot_events = ev(rot.as_ref().map(|r| r.event_type));
        let step_events = ev(step.as_ref().map(|s| s.event_type));
        let ring_offsets = enh.map(|p| {
            instances
                .iter()
                .enumerate()
                .map(|(ri, &inst)| {
                    let r = NodeRef {
                        instance: inst,
                        node: env.instances[inst as usize - 1].template,
                    };
                    let (pos, rot) = p.ring_sets.get(&r).copied().unwrap_or((false, false));
                    let local = p.rest.get(&r).copied();
                    if let Some(l) = local {
                        rest[ri].scale = l.scale;
                    }
                    rings::RingOffset {
                        position: if pos {
                            local.map_or(offset, |l| l.translation)
                        } else {
                            offset
                        },
                        rotation: if rot {
                            local.map_or(Quat::IDENTITY, |l| l.rotation)
                        } else {
                            Quat::IDENTITY
                        },
                        zero_pos: pos,
                        zero_rot: rot,
                    }
                })
                .collect::<Vec<_>>()
        });
        for (ri, &inst) in instances.iter().enumerate() {
            let template = env.instances[inst as usize - 1].template;
            let r = NodeRef {
                instance: inst,
                node: template,
            };
            let i = b.driven(r, rest[ri]);
            b.driven[i].ops.push(Op::Ring {
                system: si,
                ring: ri,
            });
        }
        ring_out.push(vec![Trs::IDENTITY; instances.len()]);
        let mut sys = rings::RingSystem::new(
            id,
            offset,
            rest,
            rot.clone(),
            step.clone(),
            rot_events,
            step_events,
            options.time_scale,
            options.fixed_random,
            fixed_steps.clone(),
            ring_offsets,
        );
        sys.frozen = frozen;
        if let Some(data) = chroma_event_data {
            let ev = |p: Option<i32>| {
                p.filter(|&t| t >= 0).map_or(Vec::new(), |t| {
                    events
                        .all(t)
                        .iter()
                        .map(|e| data.get(&e.ord).cloned().unwrap_or_default())
                        .collect()
                })
            };
            sys.set_chroma(
                manager_name,
                ev(rot.as_ref().map(|r| r.event_type)),
                ev(step.as_ref().map(|s| s.event_type)),
            );
        }
        rings.push(sys);
    }
    (rings, ring_out)
}

/// Chroma's environment enhancement: active toggles, track-driven and moved objects, frozen lights.
pub(super) fn enhancement_state(
    b: &mut Builder,
    enh: Option<&environment::Plan>,
    rings: &[rings::RingSystem],
    copies: &[(usize, u32, u32)],
) -> Enhancement {
    let env = b.env;
    let mut env_tracks = environment::EnvTracks::default();
    let mut env_components = environment::EnvComponents::default();
    let mut geometry = Vec::new();
    let mut cinema_screens = Vec::new();
    let mut chroma_frozen = vec![false; b.rig.units.len()];
    let mut entry_frozen = vec![false; b.rig.entries.len()];
    if let Some(p) = enh {
        env_tracks.v2 = p.v2;
        // sorted: the rig's order must not depend on HashMap iteration
        let mut active: Vec<(NodeRef, bool)> = p.active.iter().map(|(&r, &on)| (r, on)).collect();
        active.sort_by_key(|x| x.0);
        for (r, on) in active {
            if !b.toggle_of.contains_key(&(r, false)) {
                b.toggle(r, ToggleKind::GameObject, ToggleOp::Fixed { on });
            }
        }
        let mut moved: Vec<NodeRef> = p.rest.keys().copied().collect();
        moved.sort();
        for r in moved {
            let rest = b.rest_of(r);
            b.driven(r, rest);
        }
        for (r, names) in &p.tracks {
            let rest = b.rest_of(*r);
            let i = b.driven(*r, rest);
            let parent = env::parent_world(env, &b.rest_override, *r);
            env_tracks.entries.push((i, names.clone(), rest, parent));
            env_tracks.rings.push(
                env.instance_of(*r)
                    .filter(|inst| inst.manager != u32::MAX && inst.template == r.node)
                    .and_then(|inst| {
                        let offset = rings
                            .get(inst.manager as usize)?
                            .chroma_offset(inst.index as usize)?;
                        Some(environment::RingLink {
                            system: inst.manager as usize,
                            ring: inst.index as usize,
                            offset,
                        })
                    }),
            );
            let ops = &b.driven[i].ops;
            env_tracks
                .drive
                .push(if ops.iter().any(|op| matches!(op, Op::Ring { .. })) {
                    [false; 3]
                } else {
                    // CopyPosition and the rotation effects write over the track
                    [
                        copies.iter().any(|c| c.0 == i),
                        ops.iter().any(|op| {
                            matches!(op, Op::Laser { .. } | Op::V3Rot { .. } | Op::Hud { .. })
                        }),
                        false,
                    ]
                });
        }
        // each entry's ancestors from the root down when one of them is track-driven
        let entry_of: HashMap<NodeRef, usize> = p
            .tracks
            .iter()
            .enumerate()
            .map(|(k, (r, _))| (*r, k))
            .collect();
        for (r, _) in &p.tracks {
            let mut chain = Vec::new();
            let mut n = env::parent_ref(env, *r);
            while let Some(x) = n {
                chain.push((entry_of.get(&x).copied(), b.rest_of(x)));
                n = env::parent_ref(env, x);
            }
            chain.reverse();
            if !chain.iter().any(|c| c.0.is_some()) {
                chain.clear();
            }
            env_tracks.chains.push(chain);
        }
        for (k, g) in p.geometry.iter().enumerate() {
            if !g.tracks.is_empty() {
                env_tracks.geometry.push((k, g.tracks.clone(), g.transform));
            }
        }
        geometry = p.geometry.clone();
        // Cinema's screens come from the show only when a lookup found one
        if p.cinema_touched {
            for (k, c) in p.cinema.iter().enumerate() {
                if !c.tracks.is_empty() {
                    env_tracks.cinema.push((k, c.tracks.clone(), c.transform));
                }
            }
            cinema_screens = p
                .cinema
                .iter()
                .map(|c| (c.transform, c.active && p.theater_root_active))
                .collect();
        }
        let inactive = |r: NodeRef| {
            if r.instance == GEOMETRY_INSTANCE {
                return false;
            }
            let mut n = Some(r);
            while let Some(x) = n {
                if p.active.get(&x) == Some(&false) {
                    return true;
                }
                n = env::parent_ref(env, x);
            }
            false
        };
        chroma_frozen = b.rig.units.iter().map(|u| inactive(u.target)).collect();
        entry_frozen = b
            .rig
            .entries
            .iter()
            .map(|e| {
                e.node.is_some_and(|n| {
                    inactive(NodeRef {
                        instance: e.instance,
                        node: n,
                    })
                })
            })
            .collect();
        b.rig.geometry = p.geometry.clone();
        b.rig.geometry_materials = p.materials.clone();
        env_components = environment_components(env, &b.rig, p);
    }
    Enhancement {
        env_tracks,
        env_components,
        geometry,
        cinema_screens,
        chroma_frozen,
        entry_frozen,
    }
}

pub(super) fn spawn_rotation_setup(env: &Env) -> SpawnSetup {
    let lighting = env.lighting;
    let mut spawn_setup = SpawnSetup::default();
    let sr = &lighting["spawnRotation"];
    for n in env.scene_preorder() {
        if let Some(tag) = env.ex(n)["hudRotation"].as_object() {
            let parent = env.nodes[n as usize]
                .parent
                .map_or(Quat::IDENTITY, |p| env.world_rest(p).rotation);
            spawn_setup.huds.push((
                n,
                tag.get("smooth").and_then(Value::as_f64).unwrap_or(8.0) as f32,
                parent,
            ));
        }
    }
    if sr["env"].is_object() {
        spawn_setup.env = Some((
            f32v(&sr["env"]["aheadTime"], 0.05),
            f32v(&sr["env"]["smooth"], 2.0),
        ));
    }
    let ch = &sr["chevrons"];
    if let (Some(template), true) = (
        (0..env.nodes.len() as u32).find(|&i| env.ex(i)["chevron"].is_object()),
        ch.is_object(),
    ) {
        spawn_setup.chevron = Some(ChevronSetup {
            template,
            id: i32v(&env.ex(template)["chevron"]["id"], 5),
            rest: env.nodes[template as usize].rest,
            tubes: env
                .subtree(template)
                .into_iter()
                .filter(|&n| env.ex(n)["class"].as_str() == Some("TubeBloomPrePassLight"))
                .map(|n| (n, env.ex(n)["reg"].as_i64()))
                .collect(),
            params: spawn_rotation::ChevronParams {
                fade_in: f32v(&ch["fadeInTime"], 0.3),
                fade_out: f32v(&ch["fadeOutTime"], 0.3),
                jump_start_offset: f32v(&ch["jumpStartOffsetTime"], 0.3),
                cut_offset: f32v(&ch["cutOffsetTime"], -0.3),
                fade_in_curve: curve_of(&ch["fadeInCurve"]),
                fade_out_curve: curve_of(&ch["fadeOutCurve"]),
            },
        });
    }
    spawn_setup
}
