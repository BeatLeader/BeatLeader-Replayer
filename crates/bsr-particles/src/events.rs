//! The beatmap-event particle effects: ParticleSystemContinuousEventEffect (`psysGate`), ParticleSystemEventEffect
//! (`psysEvent`: recolored like a light switch) and ParticleSystemEmitEventEffect (`psysEmit`). Seek-pure: the gates and
//! the spawn lists are set once from the whole event list, the event colors are a function of the song time.

use crate::scene::{NodeView, ParticleScene};
use bsr_format::{BpmTimeline, LoadedMap};
use serde_json::Value;
use std::collections::HashMap;

/// Chroma's legacy packed-RGB values (ChromaUtils RGB_INT_OFFSET).
const RGB_INT_OFFSET: i32 = 2_000_000_000;

/// The map's basic events by type, time-sorted (song seconds, value): `all` with the legacy packed-RGB values, `plain`
/// without them.
#[derive(Clone, Debug, Default)]
pub struct BasicEvents {
    pub all: HashMap<i32, Vec<(f64, i32)>>,
    pub plain: HashMap<i32, Vec<(f64, i32)>>,
}

impl BasicEvents {
    pub fn from_map(map: &LoadedMap) -> BasicEvents {
        let timeline = BpmTimeline::new(&map.beatmap, map.info.beats_per_minute);
        let mut idx: Vec<(f32, usize)> = map.beatmap.basic_events.iter().enumerate().map(|(i, e)| (timeline.beat_to_time(e.beat), i)).collect();
        // BeatmapData keeps events time-sorted with equal times in insertion (file) order
        idx.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out = BasicEvents::default();
        for (t, i) in idx {
            let e = &map.beatmap.basic_events[i];
            out.all.entry(e.event_type).or_default().push((t as f64, e.value));
            if e.value < RGB_INT_OFFSET {
                out.plain.entry(e.event_type).or_default().push((t as f64, e.value));
            }
        }
        out
    }
}

/// A ParticleSystemEventEffect.
struct EventEffect {
    node: u32,
    event_type: i32,
    light_on_start: bool,
    /// _lightColor0, _lightColor1, _highlightColor0, _highlightColor1 (C# gamma)
    colors: [[f32; 4]; 4],
    last: Option<[f32; 4]>,
}

/// The event-driven particle effects of one map in one environment.
pub struct ParticleEffects {
    events: Vec<EventEffect>,
    plain: HashMap<i32, Vec<(f64, i32)>>,
}

/// A lighting.json color reference: the scheme slot the source asset receives (environmentColorAssets), else its
/// serialized color, times the multiplier.
fn color_ref(e: &Value, lighting: &Value, slot: &dyn Fn(&str) -> Option<[f32; 4]>) -> Option<[f32; 4]> {
    if !e.is_object() {
        return None;
    }
    let c4 = |v: &Value, d: f32| -> Option<[f32; 4]> {
        let a = v.as_array()?;
        Some([0, 1, 2, 3].map(|i| a.get(i).and_then(Value::as_f64).map_or(if i == 3 { 1.0 } else { d }, |x| x as f32)))
    };
    let base = match e["source"].as_str().and_then(|s| lighting["environmentColorAssets"][s].as_str()) {
        Some(name) => slot(name),
        None => c4(&e["sourceColor"], 0.0),
    }?;
    let m = c4(&e["multiplier"], 1.0).unwrap_or([1.0; 4]);
    Some([base[0] * m[0], base[1] * m[1], base[2] * m[2], base[3] * m[3]])
}

impl ParticleEffects {
    /// Sets the gates and the spawn lists on `scene` and keeps the event-color effects. `slot(name)`: the color scheme's
    /// "color0", "color1", "color0Boost", "color1Boost".
    pub fn new(scene: &mut ParticleScene, nodes: &[NodeView], ev: &BasicEvents, lighting: &Value, slot: &dyn Fn(&str) -> Option<[f32; 4]>) -> ParticleEffects {
        let mut events = Vec::new();
        for (i, n) in nodes.iter().enumerate() {
            let node = i as u32;
            if scene.systems_of(node).is_empty() {
                continue;
            }
            // ParticleSystemContinuousEventEffect: value 1 Play(), anything else Stop(StopEmitting)
            if let Some(tag) = n.extras["psysGate"].as_array().and_then(|a| a.first()) {
                let ty = tag["eventType"].as_i64().unwrap_or(-1) as i32;
                let list = ev.plain.get(&ty).map_or(Vec::new(), |l| l.iter().map(|&(t, v)| (t, v == 1)).collect());
                scene.set_emission_gate(node, list);
            }
            // ParticleSystemEmitEventEffect: gameplay never despawns, so exactly the first maxSpawned events of the type
            // spawn (any value: legacy RGB events count too)
            if let Some(tags) = n.extras["psysEmit"].as_array() {
                for (index, tag) in tags.iter().enumerate() {
                    let ty = tag["eventType"].as_i64().unwrap_or(-1) as i32;
                    let max = tag["maxSpawned"].as_u64().unwrap_or(1) as usize;
                    let times: Vec<f64> = ev.all.get(&ty).map_or(Vec::new(), |l| l.iter().take(max).map(|e| e.0).collect());
                    scene.set_emit_events(node, index, &times);
                }
            }
            if let Some(tag) = n.extras["psysEvent"].as_array().and_then(|a| a.first()) {
                let c = ["lightColor0", "lightColor1", "highlightColor0", "highlightColor1"].map(|k| color_ref(&tag[k], lighting, slot));
                if let [Some(c0), Some(c1), Some(h0), Some(h1)] = c {
                    events.push(EventEffect { node, event_type: tag["eventType"].as_i64().unwrap_or(-1) as i32, light_on_start: tag["lightOnStart"].as_bool().unwrap_or(false), colors: [c0, c1, h0, h1], last: None });
                }
            }
        }
        ParticleEffects { events, plain: ev.plain.clone() }
    }

    /// ParticleSystemEventEffect at `now`: 0 off (alpha 0); 1|5 steady lightColor0|1; 2|6 highlight decaying to the light
    /// color; 3|7|-1 highlight decaying to off. The per-frame decay lerp(hv, 0, dt·2) is exp(−2t) in closed form.
    /// (Chroma's ParticleColorizer is not ported.)
    pub fn frame(&mut self, scene: &mut ParticleScene, now: f64) {
        for e in &mut self.events {
            let [c0, c1, h0, h1] = e.colors;
            let arr = self.plain.get(&e.event_type);
            let idx = arr.map_or(0, |a| a.partition_point(|x| x.0 <= now));
            let c = if idx == 0 {
                [c0[0], c0[1], c0[2], if e.light_on_start { c0[3] } else { 0.0 }]
            } else {
                let (t, v) = arr.unwrap()[idx - 1];
                match v {
                    0 => [c0[0], c0[1], c0[2], 0.0],
                    1 => c0,
                    5 => c1,
                    _ => {
                        let hc = if v == 2 || v == 3 || v == -1 { h0 } else { h1 };
                        let after = match v {
                            2 => c0,
                            6 => c1,
                            _ => [hc[0], hc[1], hc[2], 0.0],
                        };
                        let mut hv = (-2.0 * (now - t).max(0.0)).exp() as f32;
                        if hv < 0.0001 {
                            hv = 0.0;
                        }
                        [0, 1, 2, 3].map(|i| after[i] + (hc[i] - after[i]) * hv)
                    }
                }
            };
            if e.last != Some(c) {
                e.last = Some(c);
                scene.set_start_color(e.node, c);
            }
        }
    }
}
