use serde::Deserialize;

use super::*;

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct V2Note {
    #[serde(rename = "_time", deserialize_with = "f32_")]
    time: f32,
    #[serde(rename = "_lineIndex", deserialize_with = "i32_")]
    line_index: i32,
    #[serde(rename = "_lineLayer", deserialize_with = "i32_")]
    line_layer: i32,
    #[serde(rename = "_type", deserialize_with = "i32_")]
    kind: i32,
    #[serde(rename = "_cutDirection", deserialize_with = "i32_")]
    cut_direction: i32,
    #[serde(rename = "_customData", deserialize_with = "raw_opt")]
    custom_data: Option<RawJson>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct V2Slider {
    #[serde(rename = "_colorType", deserialize_with = "i32_")]
    color: i32,
    #[serde(rename = "_time", deserialize_with = "f32_")]
    time: f32,
    #[serde(rename = "_headLineIndex", deserialize_with = "i32_")]
    head_line_index: i32,
    #[serde(rename = "_noteLineLayer", deserialize_with = "i32_")]
    head_line_layer: i32,
    #[serde(
        rename = "_headControlPointLengthMultiplier",
        deserialize_with = "f32_"
    )]
    head_multiplier: f32,
    #[serde(rename = "_noteCutDirection", deserialize_with = "i32_")]
    head_cut_direction: i32,
    #[serde(rename = "_tailTime", deserialize_with = "f32_")]
    tail_time: f32,
    #[serde(rename = "_tailLineIndex", deserialize_with = "i32_")]
    tail_line_index: i32,
    #[serde(rename = "_tailLineLayer", deserialize_with = "i32_")]
    tail_line_layer: i32,
    #[serde(
        rename = "_tailControlPointLengthMultiplier",
        deserialize_with = "f32_"
    )]
    tail_multiplier: f32,
    #[serde(rename = "_tailCutDirection", deserialize_with = "i32_")]
    tail_cut_direction: i32,
    #[serde(rename = "_sliderMidAnchorMode", deserialize_with = "i32_")]
    mid_anchor_mode: i32,
    #[serde(rename = "_customData", deserialize_with = "raw_opt")]
    custom_data: Option<RawJson>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct V2Obstacle {
    #[serde(rename = "_time", deserialize_with = "f32_")]
    time: f32,
    #[serde(rename = "_lineIndex", deserialize_with = "i32_")]
    line_index: i32,
    #[serde(rename = "_type", deserialize_with = "i32_")]
    kind: i32,
    #[serde(rename = "_duration", deserialize_with = "f32_")]
    duration: f32,
    #[serde(rename = "_width", deserialize_with = "i32_")]
    width: i32,
    #[serde(rename = "_customData", deserialize_with = "raw_opt")]
    custom_data: Option<RawJson>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct V2Event {
    #[serde(rename = "_time", deserialize_with = "f32_")]
    time: f32,
    #[serde(rename = "_type", deserialize_with = "i32_")]
    kind: i32,
    #[serde(rename = "_value", deserialize_with = "i32_")]
    value: i32,
    #[serde(rename = "_floatValue", deserialize_with = "f32_")]
    float_value: f32,
    #[serde(rename = "_customData", deserialize_with = "raw_opt")]
    custom_data: Option<RawJson>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct V2KeywordFilters {
    #[serde(rename = "_keywords", deserialize_with = "seq")]
    keywords: Vec<V2Keyword>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct V2Keyword {
    #[serde(rename = "_keyword", deserialize_with = "string_")]
    keyword: String,
    #[serde(rename = "_specialEvents", deserialize_with = "i32_seq")]
    special_events: Vec<i32>,
}

/// System.Version compare against 2.5.0 (missing components are -1, so "2.5" < "2.5.0"); unparsable counts as old.
pub(super) fn v2_before_2_5_0(version: &str) -> bool {
    if version.is_empty() {
        return true;
    }
    let parts: Vec<Option<i32>> = version.trim().split('.').map(|p| p.parse().ok()).collect();
    if parts.iter().any(|p| p.is_none()) || parts.len() < 2 {
        return true;
    }
    let get = |i: usize| parts.get(i).copied().flatten().unwrap_or(-1);
    (get(0), get(1), get(2), get(3)) < (2, 5, 0, -1)
}

/// NoodleExtensions `_fake: true`.
fn v2_fake(custom_data: &Option<RawJson>) -> bool {
    #[derive(Deserialize)]
    struct Fake {
        #[serde(rename = "_fake", default)]
        fake: Option<serde_json::Value>,
    }
    match custom_data {
        Some(raw) if raw.get().contains("\"_fake\"") => serde_json::from_str::<Fake>(raw.get())
            .ok()
            .and_then(|f| f.fake)
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        _ => false,
    }
}

pub(super) fn normalize_v2(file: DifficultyFile, map: &mut Beatmap) {
    // CustomJSONData's ConvertBeatmapSaveDataPreV2_5_0: float values become 1, except BPM changes, whose value moves
    // into the float value
    let pre_2_5 = v2_before_2_5_0(&map.version_string);

    let mut notes = file.v2_notes;
    stable_sort_by_beat(&mut notes, |n| n.time);
    for n in notes {
        // 2 (ghost note) and unknown types are not converted
        let (kind, color) = match n.kind {
            0 => (NoteKind::Note, ColorType::A),
            1 => (NoteKind::Note, ColorType::B),
            3 => (NoteKind::Bomb, ColorType::None),
            _ => continue,
        };
        let fake = v2_fake(&n.custom_data);
        map.notes.push(Note {
            beat: n.time,
            line_index: n.line_index,
            line_layer: n.line_layer,
            kind,
            color,
            // NoteData.CreateBombNoteData ignores the saved direction
            cut_direction: if kind == NoteKind::Bomb {
                9
            } else {
                n.cut_direction
            },
            angle_offset: 0,
            rotation: None,
            fake,
            custom_data: n.custom_data,
        });
    }

    let mut obstacles = file.v2_obstacles;
    stable_sort_by_beat(&mut obstacles, |o| o.time);
    for o in obstacles {
        // ObstacleConverter: any type but top (1) is full height
        let top = o.kind == 1;
        let fake = v2_fake(&o.custom_data);
        map.obstacles.push(Obstacle {
            beat: o.time,
            duration: o.duration,
            line_index: o.line_index,
            line_layer: if top { 2 } else { 0 },
            width: o.width,
            height: if top { 3 } else { 5 },
            v2_type: Some(o.kind),
            rotation: None,
            fake,
            custom_data: o.custom_data,
        });
    }

    let mut sliders = file.v2_sliders;
    stable_sort_by_beat(&mut sliders, |s| s.time);
    for s in sliders {
        let fake = v2_fake(&s.custom_data);
        map.arcs.push(Arc {
            color: ColorType::from_raw(s.color),
            beat: s.time,
            line_index: s.head_line_index,
            line_layer: s.head_line_layer,
            control_point_length_multiplier: s.head_multiplier,
            cut_direction: s.head_cut_direction,
            tail_beat: s.tail_time,
            tail_line_index: s.tail_line_index,
            tail_line_layer: s.tail_line_layer,
            tail_control_point_length_multiplier: s.tail_multiplier,
            tail_cut_direction: s.tail_cut_direction,
            mid_anchor_mode: s.mid_anchor_mode,
            rotation: None,
            tail_rotation: None,
            fake,
            custom_data: s.custom_data,
            tail_custom_data: None,
        });
    }

    let mut events = file.v2_events;
    stable_sort_by_beat(&mut events, |e| e.time);
    for e in events {
        let float_value = if pre_2_5 {
            if e.kind == 100 {
                if e.value != 0 {
                    e.value as f32
                } else {
                    e.float_value
                }
            } else {
                1.0
            }
        } else {
            e.float_value
        };
        match e.kind {
            5 => map.color_boost_events.push(ColorBoostEvent {
                beat: e.time,
                boost: e.value == 1,
                custom_data: e.custom_data,
            }),
            // BPM changes are never basic events; a zero BPM is skipped
            100 => {
                if float_value != 0.0 && !float_value.is_nan() {
                    map.bpm_events.push(BpmEvent {
                        beat: e.time,
                        bpm: float_value,
                    });
                }
            }
            kind => {
                // rotation steps stay basic events too
                if kind == 14 || kind == 15 {
                    map.rotation_events.push(RotationEvent {
                        beat: e.time,
                        rotation: convert::v2_spawn_rotation(e.value) as f32,
                    });
                }
                map.basic_events.push(BasicEvent {
                    beat: e.time,
                    event_type: kind,
                    value: e.value,
                    float_value,
                    custom_data: e.custom_data,
                });
            }
        }
    }

    if let Some(k) = file.v2_keywords {
        map.special_event_keywords = k
            .keywords
            .into_iter()
            .map(|k| EventTypesForKeyword {
                keyword: k.keyword,
                event_types: k.special_events,
            })
            .collect();
    }

    let (mut rest, custom_events, fakes) = file.v2_custom_data.into_parts(true);
    // Noodle's fake arrays are v3 only
    rest.entries.extend(fakes);
    map.custom_events = custom_events;
    map.custom_data = rest;
}
