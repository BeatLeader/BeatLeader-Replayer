use super::env::{boolv, f32v, i32v, light_id_of};
use super::rig::{light_layer_ids, FireColorEvent, LightRig, NodeRef};
use super::scheme::color_of;
use super::setup::SetupInputs;
use super::{fire, v3, valid_id};
use serde_json::Value;
use std::collections::HashMap;

pub(super) fn indexed<K: std::hash::Hash + Eq, V>(
    map: HashMap<K, V>,
) -> (Vec<V>, HashMap<K, usize>) {
    let mut values = Vec::with_capacity(map.len());
    let mut index = HashMap::with_capacity(map.len());
    for (k, v) in map {
        index.insert(k, values.len());
        values.push(v);
    }
    (values, index)
}

pub(super) struct V3Groups {
    pub(super) defs: Vec<v3::GroupDef>,
    pub(super) fire_events: Vec<(i32, Vec<FireColorEvent>)>,
    pub(super) fires: Vec<fire::FireRt>,
    pub(super) colors: Vec<v3::ColorTimeline>,
    pub(super) rot_timelines: Vec<Vec<v3::RotEv>>,
    pub(super) rot_index: HashMap<(i32, i32, i32), usize>,
    pub(super) trans_timelines: Vec<Vec<v3::TransEv>>,
    pub(super) trans_index: HashMap<(i32, i32, i32), usize>,
    pub(super) fx_timelines: Vec<Vec<v3::FxEv>>,
    pub(super) fx_index: HashMap<(i32, i32), usize>,
    pub(super) limits: HashMap<(i32, i32), ([f32; 2], [f32; 2])>,
}

pub(super) fn axis_index(axis: &Value) -> i32 {
    match axis.as_str() {
        Some("y") => 1,
        Some("z") => 2,
        _ => 0,
    }
}

pub(super) fn v3_groups(inputs: &SetupInputs, walk: &[NodeRef], rig: &mut LightRig) -> V3Groups {
    let SetupInputs {
        env,
        beatmap,
        timeline,
        ..
    } = *inputs;
    let lighting = env.lighting;
    let defs: Vec<v3::GroupDef> = lighting["groups"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|g| v3::GroupDef {
            group_id: i32v(&g["groupId"], 0),
            start_light_id: i32v(&g["startLightId"], 0),
            count: i32v(&g["count"], 0),
            white: color_of(&g["whiteColorOrAlpha"]),
            ignore_effect_manager: boolv(&g["ignoreEffectManager"], false),
        })
        .collect();
    rig.light_layer_ids = light_layer_ids(
        &defs,
        lighting["switches"]
            .as_array()
            .map_or(&[][..], |a| a.as_slice()),
    );
    // FireEffect groups have no LightColorGroup: their element events reach only the fire
    let mut fire_ids: Vec<i32> = Vec::new();
    let mut fire_tags: Vec<(i32, Value)> = Vec::new();
    for &r in walk {
        let fe = &env.ex(r.node)["fireEffect"];
        if fe.is_object() {
            let g = i32v(&fe["groupId"], -1);
            let stream = match defs.iter().find(|d| d.group_id == g) {
                Some(d) => Some(d.start_light_id + i32v(&fe["elementId"], 0)),
                None => light_id_of(&fe["lightId"]),
            };
            if let Some(s) = stream {
                fire_ids.push(s);
                fire_tags.push((s, fe.clone()));
            }
        }
    }
    let all_colors = v3::expand_color(beatmap, timeline, &defs);
    let fire_events: Vec<(i32, Vec<FireColorEvent>)> = all_colors
        .iter()
        .filter(|c| fire_ids.contains(&c.light_id))
        .map(|c| {
            let evs = c
                .events
                .iter()
                .map(|e| FireColorEvent {
                    time: e.t,
                    color: e.slot as u32,
                    brightness: e.brightness,
                    ease: e.ease,
                    strobe_frequency: e.strobe_freq,
                    strobe_brightness: e.strobe_bri,
                    strobe_fade: e.strobe_fade,
                })
                .collect();
            (c.light_id, evs)
        })
        .collect();
    let fires: Vec<fire::FireRt> = fire_tags
        .iter()
        .filter_map(|(s, tag)| {
            let evs = fire_events
                .iter()
                .find(|e| e.0 == *s)
                .map_or(Vec::new(), |e| {
                    e.1.iter().map(|x| (x.time, x.brightness)).collect()
                });
            fire::FireRt::new(tag, evs)
        })
        .collect();
    let colors: Vec<v3::ColorTimeline> = all_colors
        .into_iter()
        .filter(|c| valid_id(c.light_id) && !fire_ids.contains(&c.light_id))
        .filter(|c| {
            c.white.is_some()
                || defs.iter().any(|d| {
                    !d.ignore_effect_manager
                        && (d.start_light_id..d.start_light_id + d.count).contains(&c.light_id)
                })
        })
        .collect();
    let (rot_timelines, rot_index) = indexed(v3::expand_rotation(beatmap, timeline, &defs));
    let (trans_timelines, trans_index) = indexed(v3::expand_translation(beatmap, timeline, &defs));
    let (fx_timelines, fx_index) = indexed(v3::expand_fx(beatmap, timeline, &defs));
    let mut limits: HashMap<(i32, i32), ([f32; 2], [f32; 2])> = HashMap::new();
    for g in lighting["translationGroups"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let pair = |v: &Value| [f32v(&v[0], 0.0), f32v(&v[1], 0.0)];
        limits.insert(
            (i32v(&g["groupId"], 0), axis_index(&g["axis"])),
            (
                pair(&g["translationLimits"]),
                pair(&g["distributionLimits"]),
            ),
        );
    }
    V3Groups {
        defs,
        fire_events,
        fires,
        colors,
        rot_timelines,
        rot_index,
        trans_timelines,
        trans_index,
        fx_timelines,
        fx_index,
        limits,
    }
}
