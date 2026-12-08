use super::apply::RuntimeMix;
use super::env::{boolv, f32v, i32v, light_id_of, Env};
use super::registration::{
    chroma_propagation_key, consumer_entries, EntryMap, RegEntry, Registration,
};
use super::rig::{DirLight, LightRig, NodeRef, Slot, GEOMETRY_INSTANCE};
use super::runtime::{BakeRt, ChromaRecipe, Clocked, DirRt, TintRt};
use super::scheme::{color_of, Color, ColorScheme};
use super::setup::SetupInputs;
use super::v2::Switch;
use super::{chroma, v2, valid_id};
use serde_json::Value;
use std::collections::HashMap;

/// LightSwitchEventEffect per switch (Chroma: ChromaLightSwitchEventEffect)
pub(super) fn light_switches(
    inputs: &SetupInputs,
    rig: &LightRig,
    scheme: &ColorScheme,
    back_scheme: &ColorScheme,
    registration: Option<&Registration>,
    chroma_lists: Option<HashMap<i32, Vec<chroma::ChromaEv>>>,
    clocked: &mut Clocked,
) -> (Vec<Switch>, Vec<(usize, Color)>) {
    let SetupInputs {
        env,
        events,
        enhancement: enh,
        ..
    } = *inputs;
    let lighting = env.lighting;
    let mut switches = Vec::new();
    for sw in lighting["switches"].as_array().into_iter().flatten() {
        let ty = i32v(&sw["eventType"], -1);
        let sw_scheme = if ty == 0 { back_scheme } else { scheme };
        if let Some(lists) = &chroma_lists {
            let Some(palette) = chroma::Palette::new(env, sw, sw_scheme) else {
                continue;
            };
            let id = i32v(&sw["lightsId"], -1);
            let reg = registration.expect("Chroma registration");
            let units: Vec<(Option<i64>, Option<i64>)> = if valid_id(id) {
                rig.id_slots[id as usize]
                    .iter()
                    .map(|slot| match slot {
                        Slot::Unit(u) => {
                            let unit = &rig.units[*u as usize];
                            let key = match &enh {
                                Some(p) if unit.target.instance == GEOMETRY_INSTANCE => p.geometry
                                    [unit.target.node as usize]
                                    .transform
                                    .translation
                                    .z
                                    .round_ties_even()
                                    as i64,
                                _ => chroma_propagation_key(env, unit.target),
                            };
                            // registered after the switch's Start: no PathID order
                            (
                                if reg.late[*u as usize] {
                                    None
                                } else {
                                    unit.reg
                                },
                                Some(key),
                            )
                        }
                        // a LightWithIds entry has no transform, so no propagation key
                        Slot::Entry(e) => (
                            if reg.entry_late[*e as usize] {
                                None
                            } else {
                                Some(rig.entries[*e as usize].reg)
                            },
                            None,
                        ),
                        Slot::Empty => (None, None),
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let table = valid_id(id)
                .then(|| reg.tables[id as usize].clone())
                .flatten();
            clocked.chroma.push(ChromaRecipe {
                sw: sw.clone(),
                palette,
                list: lists.get(&ty).cloned().unwrap_or_default(),
                units,
                table,
            });
            continue;
        }
        let Some(palette) = Switch::palette(env, sw, sw_scheme) else {
            continue;
        };
        switches.push(Switch::new(sw, palette, events.all(ty).clone()));
    }
    let driven_ids: Vec<i32> = switches
        .iter()
        .map(|s| s.lights_id)
        .chain(
            clocked
                .chroma
                .iter()
                .map(|r| r.sw["lightsId"].as_i64().unwrap_or(-1) as i32),
        )
        .collect();
    // OneTimeLightColorEffect: only ids no switch drives (the switch's updates would override it)
    let startup: Vec<(usize, Color)> = lighting["startupLights"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let id = i32v(&s["lightsId"], -1);
            if !valid_id(id) || driven_ids.contains(&id) {
                return None;
            }
            Some((id as usize, v2::startup_color(env, s, scheme)?))
        })
        .collect();
    (switches, startup)
}

/// DirectionalLight + DirectionalLightWithIds.
pub(super) fn directional_lights(
    rig: &mut LightRig,
    env: &Env,
    walk: &[NodeRef],
    reg_list: &[RegEntry],
    entry_map: &EntryMap,
) -> Vec<DirRt> {
    let lighting = env.lighting;
    let scene_nodes = || walk.iter().filter(|r| r.instance == 0).map(|r| r.node);
    let dir_nodes: HashMap<i64, u32> = scene_nodes()
        .filter_map(|n| Some((env.ex(n)["dirLight"].as_i64()?, n)))
        .collect();
    let mut dir_rt = Vec::new();
    for (i, d) in lighting["directionalLights"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let index = d["index"].as_i64().unwrap_or(i as i64);
        let Some(&node) = dir_nodes.get(&index) else {
            continue;
        };
        // a disabled component never adds itself to DirectionalLight.lights
        if !boolv(&d["enabled"], true) {
            continue;
        }
        let c = color_of(&d["color"]).unwrap_or([0.0, 0.0, 0.0, 1.0]);
        let drv = &d["driven"];
        let driven = drv["lightIds"]
            .as_array()
            .filter(|a| !a.is_empty())
            .map(|list| {
                let ids: Vec<(i32, f32)> = list
                    .iter()
                    .filter_map(|e| Some((light_id_of(&e["lightId"])?, f32v(&e["intensity"], 1.0))))
                    .collect();
                // the DirectionalLightWithIds on the light's GameObject
                let id_list: Vec<i32> = ids.iter().map(|x| x.0).collect();
                let reg = env.ex(node)["lightRegs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_i64)
                    .find(|r| reg_list.iter().any(|e| e.reg == *r && e.ids == id_list));
                let regs = consumer_entries(entry_map, 0, reg, ids.len());
                let ids = ids
                    .iter()
                    .zip(regs)
                    .map(|(&(id, w), e)| (id, w, e))
                    .collect();
                (
                    RuntimeMix::parse(drv),
                    ids,
                    boolv(&drv["setIntensityOnly"], false),
                    color_of(&drv["defaultColor"]).unwrap_or([0.0, 0.0, 0.0, 1.0]),
                )
            });
        rig.dir_lights.push(DirLight {
            index: index as i32,
            target: NodeRef::scene(node),
            radius: f32v(&d["radius"], 50.0),
        });
        dir_rt.push(DirRt {
            color: c,
            intensity: f32v(&d["intensity"], 0.0),
            driven,
        });
    }
    dir_rt
}

/// LightmapLightWithIds / LightmapLightsWithIds.
pub(super) fn bake_lights(lighting: &Value, entry_map: &EntryMap) -> Vec<BakeRt> {
    let mut bakes = Vec::new();
    for tag in lighting["bakeLights"].as_array().into_iter().flatten() {
        let entries = tag["entries"].as_array().cloned().unwrap_or_default();
        if boolv(&tag["selfNormalized"], false) {
            let e: Vec<(i32, usize, f32, f32)> = entries
                .iter()
                .filter_map(|e| {
                    Some((
                        light_id_of(&e["lightId"])?,
                        i32v(&e["bakeId"], 0).clamp(0, 7) as usize,
                        f32v(&e["intensity"], 0.0),
                        f32v(&e["weight"], 0.0),
                    ))
                })
                .collect();
            let regs = consumer_entries(entry_map, 0, tag["reg"].as_i64(), e.len());
            bakes.push(BakeRt::Normalized {
                max_total: f32v(&tag["maxTotalIntensity"], 1.0),
                entries: e,
                regs,
            });
        } else {
            let bake_id = i32v(&tag["bakeId"], 0);
            if !(1..=6).contains(&bake_id) || entries.is_empty() {
                continue;
            }
            let e: Vec<(i32, f32, f32)> = entries
                .iter()
                .filter_map(|e| {
                    Some((
                        light_id_of(&e["lightId"])?,
                        f32v(&e["intensity"], 0.0),
                        f32v(&e["probeMult"], 1.0),
                    ))
                })
                .collect();
            let regs = consumer_entries(entry_map, 0, tag["reg"].as_i64(), e.len());
            bakes.push(BakeRt::Single {
                bake_id: bake_id as usize,
                mix_type: i32v(&tag["mixType"], 0),
                intensity: f32v(&tag["intensity"], 1.0),
                probe_intensity: f32v(&tag["probeIntensity"], 1.0),
                entries: e,
                regs,
            });
        }
    }
    bakes
}

pub(super) fn tint_drivers(env: &Env, entry_map: &EntryMap) -> Vec<TintRt> {
    let lighting = env.lighting;
    let mut tints = Vec::new();
    for d in lighting["background"]["tintDrivers"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let ids: Vec<(i32, f32)> = d["lightIds"].as_array().map_or(Vec::new(), |a| {
            a.iter()
                .filter_map(|e| Some((light_id_of(&e["lightId"])?, f32v(&e["intensity"], 1.0))))
                .collect()
        });
        if ids.is_empty() {
            continue;
        }
        tints.push(TintRt {
            node: d["node"].as_str().and_then(|p| env.find_path(p)),
            enabled: boolv(&d["enabled"], true),
            reg: d["reg"].as_i64(),
            entries: consumer_entries(entry_map, 0, d["reg"].as_i64(), ids.len()),
            ids,
            mix: RuntimeMix {
                mix_type: i32v(&d["mixType"], 0),
                ..RuntimeMix::parse(d)
            },
            direct: boolv(&d["direct"], false),
            use_grayscale: boolv(&d["useGrayscale"], false),
            grayscale_factor: f32v(&d["grayscaleFactor"], 0.0),
        });
    }
    tints
}
