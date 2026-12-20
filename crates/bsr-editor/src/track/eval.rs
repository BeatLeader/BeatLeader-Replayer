//! Evaluation through bsr-game's GLS runtime.

use super::boxes::{ordered, ColorGroup, LightGroup, RotationGroup, TranslationGroup};
use super::elements::index_filter;
use super::Prop;
use crate::doc::Difficulty;
use crate::model::*;
use bsr_format::beatmap::{self as fmt, Beatmap};
use bsr_format::json::CustomData;
use bsr_format::MapVersion;
use bsr_game::lights::scheme::ColorScheme;
use bsr_game::lights::v3::track::GroupTrack;
use serde::Serialize;

fn color_box(light_box: &ColorBox) -> fmt::LightColorEventBox {
    fmt::LightColorEventBox {
        filter: index_filter(&light_box.f),
        beat_distribution_param: light_box.w as f32,
        beat_distribution_type: light_box.d,
        brightness_distribution_param: light_box.r as f32,
        brightness_distribution_type: light_box.t,
        brightness_distribution_affects_first: light_box.b > 0,
        brightness_distribution_ease: light_box.i,
        events: light_box
            .e
            .iter()
            .map(|event| fmt::LightColorEvent {
                beat: event.b as f32,
                use_previous: event.i == 2,
                ease: event.ease(),
                color: event.c,
                brightness: event.s as f32,
                strobe_frequency: event.f,
                strobe_brightness: event.sb as f32,
                strobe_fade: event.sf > 0,
            })
            .collect(),
    }
}

fn rotation_box(light_box: &RotationBox) -> fmt::LightRotationEventBox {
    fmt::LightRotationEventBox {
        filter: index_filter(&light_box.f),
        beat_distribution_param: light_box.w as f32,
        beat_distribution_type: light_box.d,
        rotation_distribution_param: light_box.s as f32,
        rotation_distribution_type: light_box.t,
        rotation_distribution_affects_first: light_box.b > 0,
        rotation_distribution_ease: light_box.i,
        axis: light_box.a,
        flip: light_box.r > 0,
        events: light_box
            .l
            .iter()
            .map(|event| fmt::LightRotationEvent {
                beat: event.b as f32,
                use_previous: event.p > 0,
                ease: event.e,
                loops: event.l,
                rotation: event.r as f32,
                direction: event.o,
            })
            .collect(),
    }
}

fn translation_box(light_box: &TranslationBox) -> fmt::LightTranslationEventBox {
    fmt::LightTranslationEventBox {
        filter: index_filter(&light_box.f),
        beat_distribution_param: light_box.w as f32,
        beat_distribution_type: light_box.d,
        gap_distribution_param: light_box.s as f32,
        gap_distribution_type: light_box.t,
        gap_distribution_affects_first: light_box.b > 0,
        gap_distribution_ease: light_box.i,
        axis: light_box.a,
        flip: light_box.r > 0,
        events: light_box
            .l
            .iter()
            .map(|event| fmt::LightTranslationEvent {
                beat: event.b as f32,
                use_previous: event.p > 0,
                ease: event.e,
                translation: event.t as f32,
            })
            .collect(),
    }
}

fn fx_box(light_box: &FxBox, kind: i32) -> fmt::FxEventBox {
    fmt::FxEventBox {
        filter: index_filter(&light_box.f),
        beat_distribution_param: light_box.w as f32,
        beat_distribution_type: light_box.d,
        fx_distribution_param: light_box.s as f32,
        fx_distribution_type: light_box.t,
        fx_distribution_affects_first: light_box.b > 0,
        fx_distribution_ease: light_box.i,
        events: light_box
            .l
            .iter()
            .map(|event| fmt::FxEvent {
                beat: event.b as f32,
                use_previous: event.p > 0,
                value: if kind == fmt::FX_INT {
                    event.v.round() as f32
                } else {
                    event.v as f32
                },
                ease: if kind == fmt::FX_INT { 0 } else { event.i },
            })
            .collect(),
    }
}

fn format_groups<G: LightGroup, B>(
    diff: &Difficulty,
    group_id: i32,
    convert: impl Fn(&G::Box) -> B,
) -> Vec<fmt::EventBoxGroup<B>> {
    ordered::<G>(diff, group_id)
        .into_iter()
        .map(|(_, group)| fmt::EventBoxGroup {
            beat: group.beat() as f32,
            group_id,
            boxes: group.boxes().iter().map(&convert).collect(),
            custom_data: None,
        })
        .collect()
}

/// Light group `group_id`'s light events with the tempo and boost events, as the v3 file the editor saves reads back.
fn lights_map(diff: &Difficulty, group_id: i32) -> Beatmap {
    Beatmap {
        version: MapVersion::V3,
        version_string: "3.3.0".into(),
        notes: Vec::new(),
        obstacles: Vec::new(),
        arcs: Vec::new(),
        chains: Vec::new(),
        basic_events: Vec::new(),
        color_boost_events: diff
            .boosts
            .iter()
            .map(|event| fmt::ColorBoostEvent {
                beat: event.b as f32,
                boost: event.o,
                custom_data: None,
            })
            .collect(),
        rotation_events: Vec::new(),
        bpm_events: diff
            .bpms
            .iter()
            .map(|event| fmt::BpmEvent {
                beat: event.b as f32,
                bpm: event.m as f32,
            })
            .collect(),
        audio_data: None,
        njs_events: Vec::new(),
        light_color_event_box_groups: format_groups::<ColorGroup, _>(diff, group_id, color_box),
        light_rotation_event_box_groups: format_groups::<RotationGroup, _>(
            diff,
            group_id,
            rotation_box,
        ),
        light_translation_event_box_groups: format_groups::<TranslationGroup, _>(
            diff,
            group_id,
            translation_box,
        ),
        fx_event_box_groups: ordered::<FxGroup>(diff, group_id)
            .into_iter()
            .map(|(_, group)| fmt::FxEventBoxGroup {
                beat: group.b as f32,
                group_id,
                kind: group.t,
                boxes: group
                    .e
                    .iter()
                    .map(|light_box| fx_box(light_box, group.t))
                    .collect(),
                custom_data: None,
            })
            .collect(),
        special_event_keywords: Vec::new(),
        use_normal_events_as_compatible_events: false,
        custom_events: Vec::new(),
        custom_data: CustomData::default(),
        lightshow_custom_data: CustomData::default(),
    }
}

pub fn group_track(diff: &Difficulty, info_bpm: f64, group_id: i32, count: i32) -> GroupTrack {
    GroupTrack::new(
        &lights_map(diff, group_id),
        info_bpm as f32,
        group_id,
        count,
    )
}

/// Colors for slots 0 / 1 / white, then their boost colors: 18 floats (rgb).
pub fn scheme(palette: &[f32]) -> ColorScheme {
    let color = |slot: usize| -> [f32; 4] {
        let channel = |k: usize| palette.get(slot * 3 + k).copied().unwrap_or(1.0);
        [channel(0), channel(1), channel(2), 1.0]
    };
    ColorScheme {
        color0: color(0),
        color1: color(1),
        color_w: color(2),
        color0_boost: color(3),
        color1_boost: color(4),
        color_w_boost: color(5),
        supports_boost: true,
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ElementValues {
    /// RGB with alpha = brightness, boost and strobe included.
    pub color: [f32; 4],
    /// Off before its first color key.
    pub on: bool,
    pub slot: i32,
    pub brightness: f32,
    pub to_slot: i32,
    pub mix: f32,
    pub strobe: i32,
    pub rotation: [f32; 3],
    pub translation: [f32; 3],
    pub fx: f32,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackValues {
    pub beat: f64,
    /// The properties with keys on this group.
    pub keyed: Vec<Prop>,
    pub elements: Vec<ElementValues>,
}

fn keyed_props(track: &GroupTrack) -> Vec<Prop> {
    Prop::ALL
        .into_iter()
        .filter(|prop| match prop {
            Prop::Color => track.has_color(),
            Prop::Fx => track.has_fx(),
            Prop::RotationX | Prop::RotationY | Prop::RotationZ => {
                track.has_rotation(prop.axis() as usize)
            }
            _ => track.has_translation(prop.axis() as usize),
        })
        .collect()
}

/// Every light's values at `beat`, as the game computes them.
pub fn values(track: &GroupTrack, beat: f64, scheme: &ColorScheme) -> TrackValues {
    let time = track.time(beat as f32);
    let elements = (0..track.count)
        .map(|element| {
            let state = track.color_state(element, time);
            ElementValues {
                color: track.color(element, time, scheme, &mut 0),
                on: state.is_some(),
                slot: state.map_or(0, |state| state.slot),
                brightness: state.map_or(0.0, |state| state.brightness),
                to_slot: state.map_or(0, |state| state.to_slot),
                mix: state.map_or(0.0, |state| state.mix),
                strobe: state.map_or(0, |state| state.strobe),
                rotation: [0, 1, 2].map(|axis| track.rotation(axis, element, time, &mut 0)),
                translation: [0, 1, 2].map(|axis| track.translation(axis, element, time, &mut 0)),
                fx: track.fx(element, time, &mut 0),
            }
        })
        .collect();
    TrackValues {
        beat,
        keyed: keyed_props(track),
        elements,
    }
}

pub struct Samples {
    /// Per sample, per light: RGBA bytes (the color times its brightness, alpha = brightness).
    pub colors: Vec<u8>,
    /// Per sample: min and max over the lights of rotation x, y, z, translation x, y, z and fx (14 floats).
    pub ranges: Vec<f32>,
}

/// `n` samples at the middles of `n` equal steps from `from` to `to` (beats).
pub fn samples(track: &GroupTrack, from: f64, to: f64, n: usize, scheme: &ColorScheme) -> Samples {
    let count = track.count.max(0) as usize;
    let mut colors = Vec::with_capacity(n * count * 4);
    let mut ranges = Vec::with_capacity(n * 14);
    let mut cursors = vec![[0usize; 8]; count];
    let keyed = keyed_props(track);
    for sample in 0..n {
        let beat = from + (to - from) * (sample as f64 + 0.5) / n.max(1) as f64;
        let time = track.time(beat as f32);
        let mut range = [f32::INFINITY, f32::NEG_INFINITY].repeat(7);
        for (element, cursor) in cursors.iter_mut().enumerate() {
            let element = element as i32;
            let color = track.color(element, time, scheme, &mut cursor[0]);
            let alpha = color[3].clamp(0.0, 1.0);
            let byte = |x: f32| ((x * color[3].max(0.0)).clamp(0.0, 1.0) * 255.0).round() as u8;
            colors.extend_from_slice(&[
                byte(color[0]),
                byte(color[1]),
                byte(color[2]),
                (alpha * 255.0) as u8,
            ]);
            for (k, prop) in Prop::ALL[1..].iter().enumerate() {
                if !keyed.contains(prop) {
                    continue;
                }
                let axis = prop.axis() as usize;
                let value = match prop {
                    Prop::RotationX | Prop::RotationY | Prop::RotationZ => {
                        track.rotation(axis, element, time, &mut cursor[k + 1])
                    }
                    Prop::Fx => track.fx(element, time, &mut cursor[k + 1]),
                    _ => track.translation(axis, element, time, &mut cursor[k + 1]),
                };
                range[k * 2] = range[k * 2].min(value);
                range[k * 2 + 1] = range[k * 2 + 1].max(value);
            }
        }
        for k in 0..7 {
            if !range[k * 2].is_finite() {
                range[k * 2] = 0.0;
                range[k * 2 + 1] = 0.0;
            }
        }
        ranges.extend_from_slice(&range);
    }
    Samples { colors, ranges }
}
