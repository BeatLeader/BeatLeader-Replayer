use serde::Deserialize;

use super::*;

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct V4ArcIndex {
    #[serde(deserialize_with = "f32_")]
    hb: f32,
    #[serde(deserialize_with = "f32_")]
    tb: f32,
    #[serde(deserialize_with = "i32_opt")]
    hr: Option<i32>,
    #[serde(deserialize_with = "i32_opt")]
    tr: Option<i32>,
    #[serde(deserialize_with = "i32_")]
    hi: i32,
    #[serde(deserialize_with = "i32_")]
    ti: i32,
    #[serde(deserialize_with = "i32_")]
    ai: i32,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct V4ChainIndex {
    #[serde(deserialize_with = "f32_")]
    hb: f32,
    #[serde(deserialize_with = "f32_")]
    tb: f32,
    #[serde(deserialize_with = "i32_opt")]
    hr: Option<i32>,
    #[serde(deserialize_with = "i32_opt")]
    tr: Option<i32>,
    #[serde(deserialize_with = "i32_")]
    i: i32,
    #[serde(deserialize_with = "i32_")]
    ci: i32,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub(super) struct V4ArcData {
    #[serde(deserialize_with = "f32_")]
    m: f32,
    #[serde(deserialize_with = "f32_")]
    tm: f32,
    #[serde(deserialize_with = "i32_")]
    a: i32,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub(super) struct V4ChainData {
    #[serde(deserialize_with = "i32_")]
    tx: i32,
    #[serde(deserialize_with = "i32_")]
    ty: i32,
    #[serde(deserialize_with = "i32_")]
    c: i32,
    #[serde(deserialize_with = "f32_")]
    s: f32,
    #[serde(rename = "customData", deserialize_with = "raw_opt")]
    custom_data: Option<RawJson>,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(default)]
pub(super) struct V4SpawnRotationData {
    #[serde(deserialize_with = "f32_")]
    r: f32,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(default)]
pub(super) struct V4NjsEventData {
    #[serde(deserialize_with = "i32_")]
    p: i32,
    #[serde(deserialize_with = "i32_")]
    e: i32,
    #[serde(deserialize_with = "f32_")]
    d: f32,
}

pub(super) fn normalize_v4(mut file: DifficultyFile, map: &mut Beatmap) {
    for n in &file.color_notes {
        let object_data = at(&file.color_notes_data, n.i);
        map.notes.push(Note {
            beat: n.b,
            line_index: object_data.x,
            line_layer: object_data.y,
            kind: NoteKind::Note,
            color: ColorType::from_raw(object_data.c),
            cut_direction: object_data.d,
            angle_offset: object_data.a,
            rotation: n.r,
            fake: false,
            custom_data: object_data.custom_data,
        });
    }
    for n in &file.bomb_notes {
        let object_data = at(&file.bomb_notes_data, n.i);
        map.notes.push(Note {
            beat: n.b,
            line_index: object_data.x,
            line_layer: object_data.y,
            kind: NoteKind::Bomb,
            color: ColorType::None,
            cut_direction: 9,
            angle_offset: 0,
            rotation: n.r,
            fake: false,
            custom_data: object_data.custom_data,
        });
    }
    for o in &file.obstacles {
        let object_data = at(&file.obstacles_data, o.i);
        map.obstacles.push(Obstacle {
            beat: o.b,
            duration: object_data.d,
            line_index: object_data.x,
            line_layer: object_data.y,
            width: object_data.w,
            height: object_data.h,
            v2_type: None,
            rotation: o.r,
            fake: false,
            custom_data: object_data.custom_data,
        });
    }
    for a in &file.arcs {
        let head = at(&file.color_notes_data, a.hi);
        let tail = at(&file.color_notes_data, a.ti);
        let data = at(&file.arcs_data, a.ai);
        map.arcs.push(Arc {
            color: ColorType::from_raw(head.c),
            beat: a.hb,
            line_index: head.x,
            line_layer: head.y,
            control_point_length_multiplier: data.m,
            cut_direction: head.d,
            tail_beat: a.tb,
            tail_line_index: tail.x,
            tail_line_layer: tail.y,
            tail_control_point_length_multiplier: data.tm,
            tail_cut_direction: tail.d,
            mid_anchor_mode: data.a,
            rotation: a.hr,
            tail_rotation: a.tr,
            fake: false,
            custom_data: head.custom_data,
            tail_custom_data: tail.custom_data,
        });
    }
    for c in &file.chains {
        let head = at(&file.color_notes_data, c.i);
        let data = at(&file.chains_data, c.ci);
        map.chains.push(Chain {
            color: ColorType::from_raw(head.c),
            beat: c.hb,
            line_index: head.x,
            line_layer: head.y,
            cut_direction: head.d,
            tail_beat: c.tb,
            tail_line_index: data.tx,
            tail_line_layer: data.ty,
            slice_count: data.c,
            squish_amount: data.s,
            rotation: c.hr,
            tail_rotation: c.tr,
            fake: false,
            custom_data: head.custom_data,
            tail_custom_data: data.custom_data,
        });
    }
    // v4.0 rotation lanes (v4.1 objects carry `r`)
    map.rotation_events = file
        .spawn_rotations
        .iter()
        .map(|s| RotationEvent {
            beat: s.b,
            rotation: at(&file.spawn_rotations_data, s.i).r,
        })
        .collect();
    map.njs_events = file
        .njs_events
        .iter()
        .map(|e| {
            let object_data = at(&file.njs_event_data, e.i);
            NjsEvent {
                beat: e.b,
                use_previous: object_data.p == 1,
                ease: object_data.e,
                delta: object_data.d,
            }
        })
        .collect();
    // no mod reads v4 customData: Noodle's fake arrays stay raw
    let (mut rest, custom_events, fakes) = std::mem::take(&mut file.custom_data).into_parts(false);
    rest.entries.extend(fakes);
    map.custom_events = custom_events;
    map.custom_data = rest;
}
