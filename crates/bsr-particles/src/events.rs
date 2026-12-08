//! The beatmap-event particle effects (psysGate, psysEvent, psysEmit), seek-pure.

use crate::scene::{NodeView, ParticleScene};
use bsr_format::{BpmTimeline, LoadedMap};
use serde_json::Value;
use std::collections::HashMap;

/// ChromaUtils RGB_INT_OFFSET.
const RGB_INT_OFFSET: i32 = 2_000_000_000;

/// `all` with Chroma's legacy packed-RGB values, `plain` without them.
#[derive(Clone, Debug, Default)]
pub struct BasicEvents {
    pub all: HashMap<i32, Vec<(f64, i32)>>,
    pub plain: HashMap<i32, Vec<(f64, i32)>>,
}

impl BasicEvents {
    pub fn from_map(map: &LoadedMap) -> BasicEvents {
        let timeline = BpmTimeline::new(&map.beatmap, map.info.beats_per_minute);
        let mut idx: Vec<(f32, usize)> = map
            .beatmap
            .basic_events
            .iter()
            .enumerate()
            .map(|(i, e)| (timeline.beat_to_time(e.beat), i))
            .collect();
        // BeatmapData keeps events time-sorted with equal times in insertion (file) order
        idx.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out = BasicEvents::default();
        for (t, i) in idx {
            let e = &map.beatmap.basic_events[i];
            out.all
                .entry(e.event_type)
                .or_default()
                .push((t as f64, e.value));
            if e.value < RGB_INT_OFFSET {
                out.plain
                    .entry(e.event_type)
                    .or_default()
                    .push((t as f64, e.value));
            }
        }
        out
    }
}

struct EventEffect {
    node: u32,
    event_type: i32,
    light_on_start: bool,
    colors: [[f32; 4]; 4],
    last: Option<[f32; 4]>,
}

pub struct ParticleEffects {
    events: Vec<EventEffect>,
    plain: HashMap<i32, Vec<(f64, i32)>>,
}

/// The scheme slot of the source asset (environmentColorAssets), else its color, x multiplier.
fn color_ref(
    reference: &Value,
    lighting: &Value,
    slot: &dyn Fn(&str) -> Option<[f32; 4]>,
) -> Option<[f32; 4]> {
    if !reference.is_object() {
        return None;
    }
    let color4 = |v: &Value, d: f32| -> Option<[f32; 4]> {
        let a = v.as_array()?;
        Some([0, 1, 2, 3].map(|i| {
            a.get(i)
                .and_then(Value::as_f64)
                .map_or(if i == 3 { 1.0 } else { d }, |x| x as f32)
        }))
    };
    let base = match reference["source"]
        .as_str()
        .and_then(|s| lighting["environmentColorAssets"][s].as_str())
    {
        Some(name) => slot(name),
        None => color4(&reference["sourceColor"], 0.0),
    }?;
    let scale = color4(&reference["multiplier"], 1.0).unwrap_or([1.0; 4]);
    Some([
        base[0] * scale[0],
        base[1] * scale[1],
        base[2] * scale[2],
        base[3] * scale[3],
    ])
}

impl ParticleEffects {
    pub fn new(
        scene: &mut ParticleScene,
        nodes: &[NodeView],
        basic_events: &BasicEvents,
        lighting: &Value,
        slot: &dyn Fn(&str) -> Option<[f32; 4]>,
    ) -> ParticleEffects {
        let mut events = Vec::new();
        for (i, view) in nodes.iter().enumerate() {
            let node = i as u32;
            if scene.systems_of(node).is_empty() {
                continue;
            }
            // ParticleSystemContinuousEventEffect: value 1 Play(), anything else Stop
            if let Some(tag) = view.extras["psysGate"].as_array().and_then(|a| a.first()) {
                let kind = tag["eventType"].as_i64().unwrap_or(-1) as i32;
                let list = basic_events.plain.get(&kind).map_or(Vec::new(), |l| {
                    l.iter().map(|&(t, v)| (t, v == 1)).collect()
                });
                scene.set_emission_gate(node, list);
            }
            // gameplay never despawns: the first maxSpawned events spawn (legacy RGB events too)
            if let Some(tags) = view.extras["psysEmit"].as_array() {
                for (index, tag) in tags.iter().enumerate() {
                    let kind = tag["eventType"].as_i64().unwrap_or(-1) as i32;
                    let max = tag["maxSpawned"].as_u64().unwrap_or(1) as usize;
                    let times: Vec<f64> = basic_events
                        .all
                        .get(&kind)
                        .map_or(Vec::new(), |l| l.iter().take(max).map(|e| e.0).collect());
                    scene.set_emit_events(node, index, &times);
                }
            }
            if let Some(tag) = view.extras["psysEvent"].as_array().and_then(|a| a.first()) {
                let c = [
                    "lightColor0",
                    "lightColor1",
                    "highlightColor0",
                    "highlightColor1",
                ]
                .map(|k| color_ref(&tag[k], lighting, slot));
                if let [Some(c0), Some(c1), Some(h0), Some(h1)] = c {
                    events.push(EventEffect {
                        node,
                        event_type: tag["eventType"].as_i64().unwrap_or(-1) as i32,
                        light_on_start: tag["lightOnStart"].as_bool().unwrap_or(false),
                        colors: [c0, c1, h0, h1],
                        last: None,
                    });
                }
            }
        }
        ParticleEffects {
            events,
            plain: basic_events.plain.clone(),
        }
    }

    /// ParticleSystemEventEffect: the per-frame lerp(hv, 0, dt·2) decay is exp(−2t).
    pub fn frame(&mut self, scene: &mut ParticleScene, now: f64) {
        for effect in &mut self.events {
            let [c0, c1, h0, h1] = effect.colors;
            let type_events = self.plain.get(&effect.event_type);
            let passed = type_events.map_or(0, |a| a.partition_point(|x| x.0 <= now));
            let c = if passed == 0 {
                [
                    c0[0],
                    c0[1],
                    c0[2],
                    if effect.light_on_start { c0[3] } else { 0.0 },
                ]
            } else {
                let (t, v) = type_events.unwrap()[passed - 1];
                match v {
                    0 => [c0[0], c0[1], c0[2], 0.0],
                    1 => c0,
                    5 => c1,
                    _ => {
                        let highlight = if v == 2 || v == 3 || v == -1 { h0 } else { h1 };
                        let after = match v {
                            2 => c0,
                            6 => c1,
                            _ => [highlight[0], highlight[1], highlight[2], 0.0],
                        };
                        let mut highlight_weight = (-2.0 * (now - t).max(0.0)).exp() as f32;
                        if highlight_weight < 0.0001 {
                            highlight_weight = 0.0;
                        }
                        [0, 1, 2, 3]
                            .map(|i| after[i] + (highlight[i] - after[i]) * highlight_weight)
                    }
                }
            };
            if effect.last != Some(c) {
                effect.last = Some(c);
                scene.set_start_color(effect.node, c);
            }
        }
    }
}
