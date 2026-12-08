//! Chroma's light events: ChromaLightSwitchEventEffect replaces LightSwitchEventEffect

use std::collections::HashMap;

use bsr_format::beatmap::{Beatmap, MapVersion};
use bsr_format::BpmTimeline;
use serde_json::Value;

use super::env::{f32v, Env};
use super::scheme::{color_of, mul, Color, ColorScheme, CLEAR};
use super::v2::color_type;
use crate::heck::{bpm_at, Easing};

/// LegacyLightHelper.RGB_INT_OFFSET.
pub(crate) const RGB_INT_OFFSET: i32 = 2_000_000_000;

/// ChromaEventData.GradientObjectData with its duration in seconds.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Gradient {
    pub start_time: f32,
    pub duration: f32,
    pub start: Color,
    pub end: Color,
    pub easing: Easing,
}

/// A basic event of the switch's type with its ChromaEventData.
#[derive(Clone, Debug)]
pub(crate) struct ChromaEv {
    pub t: f32,
    pub value: i32,
    pub float_value: f32,
    pub ord: u32,
    pub color: Option<Color>,
    pub gradient: Option<Gradient>,
    pub ids: Option<Vec<i32>>,
    pub prop_ids: Option<Vec<i32>>,
    pub easing: Option<Easing>,
    pub hsv: bool,
}

/// LegacyLightHelper.ColorFromInt.
pub(crate) fn legacy_color(value: i32) -> Color {
    let rgb = value - RGB_INT_OFFSET;
    [
        ((rgb >> 16) & 0xff) as f32 / 255.0,
        ((rgb >> 8) & 0xff) as f32 / 255.0,
        (rgb & 0xff) as f32 / 255.0,
        1.0,
    ]
}

fn id_list(v: &Value) -> Option<Vec<i32>> {
    match v {
        Value::Array(a) => Some(
            a.iter()
                .filter_map(|x| x.as_f64().map(|f| f.round_ties_even() as i32))
                .collect(),
        ),
        Value::Number(n) => n.as_f64().map(|f| vec![f.round_ties_even() as i32]),
        _ => None,
    }
}

/// ChromaEventData's laser and ring fields (the rotation / ring chromafiers)
#[derive(Clone, Debug)]
pub(crate) struct EventData {
    pub lock: bool,
    pub speed: Option<f32>,
    pub direction: Option<i32>,
    pub name_filter: Option<String>,
    pub rotation: Option<f32>,
    pub step: Option<f32>,
    pub prop: Option<f32>,
    pub counter_spin: bool,
    pub reset: bool,
    pub step_mult: f32,
    pub prop_mult: f32,
    pub speed_mult: f32,
}

impl Default for EventData {
    fn default() -> EventData {
        EventData {
            lock: false,
            speed: None,
            direction: None,
            name_filter: None,
            rotation: None,
            step: None,
            prop: None,
            counter_spin: false,
            reset: false,
            step_mult: 1.0,
            prop_mult: 1.0,
            speed_mult: 1.0,
        }
    }
}

fn event_data(custom_data: &Value, v2: bool) -> Option<EventData> {
    if !custom_data.is_object() {
        return None;
    }
    let k = |a: &str, b: &str| -> &Value { &custom_data[if v2 { a } else { b }] };
    let f = |v: &Value| v.as_f64().map(|x| x as f32);
    let speed = f(k("_speed", "speed")).or_else(|| {
        if v2 {
            f(&custom_data["_preciseSpeed"])
        } else {
            None
        }
    });
    let mult = |key: &str| {
        if v2 {
            f(&custom_data[key]).unwrap_or(1.0)
        } else {
            1.0
        }
    };
    Some(EventData {
        lock: k("_lockPosition", "lockRotation")
            .as_bool()
            .unwrap_or(false),
        speed,
        // CustomData.Get<int?>: Convert.ToInt32 (round half to even)
        direction: k("_direction", "direction")
            .as_f64()
            .map(|x| x.round_ties_even() as i32),
        name_filter: k("_nameFilter", "nameFilter")
            .as_str()
            .map(str::to_lowercase),
        rotation: f(k("_rotation", "rotation")),
        step: f(k("_step", "step")),
        prop: f(k("_prop", "prop")),
        counter_spin: v2 && custom_data["_counterSpin"].as_bool() == Some(true),
        reset: v2 && custom_data["_reset"].as_bool() == Some(true),
        step_mult: mult("_stepMult"),
        prop_mult: mult("_propMult"),
        speed_mult: mult("_speedMult"),
    })
}

/// Per basic event (by callback order `ord`), its laser / ring ChromaEventData fields.
pub(crate) type EventDataMap = HashMap<u32, EventData>;

/// The events of every type with their Chroma data, per type in callback order
pub(crate) struct ChromaEvents {
    v2: bool,
    idx: Vec<(f32, usize)>,
    /// LegacyLightHelper (v2): per type, the packed-RGB events' colors.
    legacy: HashMap<i32, Vec<(f32, Color)>>,
    out: HashMap<i32, Vec<ChromaEv>>,
    data: EventDataMap,
    next: usize,
}

impl ChromaEvents {
    pub fn new(map: &Beatmap, timeline: &BpmTimeline) -> ChromaEvents {
        let v2 = map.version == MapVersion::V2;
        let mut idx: Vec<(f32, usize)> = map
            .basic_events
            .iter()
            .enumerate()
            .map(|(i, e)| (timeline.beat_to_time(e.beat), i))
            .collect();
        idx.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut legacy: HashMap<i32, Vec<(f32, Color)>> = Default::default();
        if v2 {
            for &(t, i) in &idx {
                let e = &map.basic_events[i];
                if e.value >= RGB_INT_OFFSET {
                    legacy
                        .entry(e.event_type)
                        .or_default()
                        .push((t, legacy_color(e.value)));
                }
            }
        }
        ChromaEvents {
            v2,
            idx,
            legacy,
            out: Default::default(),
            data: EventDataMap::default(),
            next: 0,
        }
    }

    pub fn step(
        &mut self,
        map: &Beatmap,
        timeline: &BpmTimeline,
        more: &mut dyn FnMut() -> bool,
    ) -> bool {
        let v2 = self.v2;
        while self.next < self.idx.len() {
            let ord = self.next;
            let (t, i) = self.idx[ord];
            self.next += 1;
            let e = &map.basic_events[i];
            let cd: Value = e
                .custom_data
                .as_deref()
                .and_then(|r| serde_json::from_str(r.get()).ok())
                .unwrap_or(Value::Null);
            let k = |s: &str| -> String {
                if v2 {
                    format!("_{s}")
                } else {
                    s.to_owned()
                }
            };
            let mut color = color_of(&cd[k("color").as_str()]).filter(|_| {
                cd[k("color").as_str()]
                    .as_array()
                    .is_some_and(|a| a.len() >= 3)
            });
            if color.is_none() {
                if let Some(list) = self.legacy.get(&e.event_type) {
                    let n = list.partition_point(|x| x.0 <= t);
                    color = n.checked_sub(1).map(|j| list[j].1);
                }
            }
            let gradient = if v2 && cd["_lightGradient"].is_object() {
                let g = &cd["_lightGradient"];
                let beats = f32v(&g["_duration"], 0.0);
                Some(Gradient {
                    start_time: t,
                    // ChromaGradientController.AddGradient: 60 · duration / currentBpm
                    duration: (60.0 * beats as f64 / bpm_at(timeline, e.beat) as f64) as f32,
                    start: color_of(&g["_startColor"]).unwrap_or([1.0; 4]),
                    end: color_of(&g["_endColor"]).unwrap_or([1.0; 4]),
                    easing: g["_easing"]
                        .as_str()
                        .and_then(Easing::parse)
                        .unwrap_or(Easing::Linear),
                })
            } else {
                None
            };
            if let Some(d) = event_data(&cd, v2) {
                self.data.insert(ord as u32, d);
            }
            self.out.entry(e.event_type).or_default().push(ChromaEv {
                t,
                value: e.value,
                float_value: e.float_value,
                ord: ord as u32,
                color,
                gradient,
                ids: id_list(&cd[k("lightID").as_str()]),
                prop_ids: if v2 { id_list(&cd["_propID"]) } else { None },
                easing: cd[k("easing").as_str()].as_str().and_then(Easing::parse),
                hsv: cd[k("lerpType").as_str()].as_str() == Some("HSV"),
            });
            if self.next % 64 == 0 && !more() {
                break;
            }
        }
        self.next >= self.idx.len()
    }

    pub fn finish(self) -> (HashMap<i32, Vec<ChromaEv>>, EventDataMap) {
        (self.out, self.data)
    }
}

/// The switch's colors: `orig` = LightColorizer._originalColors, `mult` / `hmult`
#[derive(Clone, Copy, Debug)]
pub(crate) struct Palette {
    orig: [Color; 4],
    mult: [Color; 4],
    hmult: [Color; 4],
    light: [Color; 4],
    w: Color,
    w_boost: Color,
}

impl Palette {
    pub fn new(env: &Env, switch_tag: &Value, scheme: &ColorScheme) -> Option<Palette> {
        let c = &switch_tag["colors"];
        let assets = &env.lighting["environmentColorAssets"];
        let src = |k: &str| -> Option<Color> {
            let e = &c[k];
            match e["source"].as_str().and_then(|s| assets[s].as_str()) {
                Some(slot) => scheme.slot(slot),
                None => color_of(&e["sourceColor"]),
            }
        };
        let m = |k: &str| color_of(&c[k]["multiplier"]).unwrap_or([1.0; 4]);
        let names = [
            "lightColor0",
            "lightColor1",
            "lightColor0Boost",
            "lightColor1Boost",
        ];
        let hnames = [
            "highlightColor0",
            "highlightColor1",
            "highlightColor0Boost",
            "highlightColor1Boost",
        ];
        let mut orig = [CLEAR; 4];
        let mut mult = [CLEAR; 4];
        let mut hmult = [CLEAR; 4];
        let mut light = [CLEAR; 4];
        for i in 0..4 {
            orig[i] = src(names[i])?;
            mult[i] = m(names[i]);
            hmult[i] = m(hnames[i]);
            light[i] = mul(orig[i], mult[i]);
        }
        Some(Palette {
            orig,
            mult,
            hmult,
            light,
            w: scheme.color_w,
            w_boost: if scheme.supports_boost {
                scheme.color_w_boost
            } else {
                scheme.color_w
            },
        })
    }

    /// ChromaLightSwitchEventEffect.GetNormalColor: ColorW, else the colorizer color
    fn normal(&self, v: i32, c: Option<Color>, boost: bool) -> Color {
        self.scaled(v, c, boost, &self.mult)
    }

    /// GetHighlightColor: the same with the _highlightColor multiplier.
    fn highlight(&self, v: i32, c: Option<Color>, boost: bool) -> Color {
        self.scaled(v, c, boost, &self.hmult)
    }

    fn scaled(&self, v: i32, c: Option<Color>, boost: bool, mult: &[Color; 4]) -> Color {
        let t = color_type(v);
        if t == 2 {
            return if boost { self.w_boost } else { self.w };
        }
        let i = t + if boost { 2 } else { 0 };
        mul(c.unwrap_or(self.orig[i]), mult[i])
    }

    /// The base game's GetNormalColor: the fade-to-next target without a Chroma color of its own.
    fn base_normal(&self, v: i32, boost: bool) -> Color {
        let t = color_type(v);
        if t == 2 {
            return if boost { self.w_boost } else { self.w };
        }
        self.light[t + if boost { 2 } else { 0 }]
    }
}

mod switch;
#[cfg(test)]
mod tests;
pub(crate) use switch::{ChromaSwitch, Sample};
