use serde::Deserialize;

use super::*;

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct V3Slider {
    #[serde(deserialize_with = "i32_")]
    c: i32,
    #[serde(deserialize_with = "f32_")]
    b: f32,
    #[serde(deserialize_with = "i32_")]
    x: i32,
    #[serde(deserialize_with = "i32_")]
    y: i32,
    #[serde(deserialize_with = "i32_")]
    d: i32,
    #[serde(deserialize_with = "f32_")]
    mu: f32,
    #[serde(deserialize_with = "f32_")]
    tb: f32,
    #[serde(deserialize_with = "i32_")]
    tx: i32,
    #[serde(deserialize_with = "i32_")]
    ty: i32,
    #[serde(deserialize_with = "i32_")]
    tc: i32,
    #[serde(deserialize_with = "f32_")]
    tmu: f32,
    #[serde(deserialize_with = "i32_")]
    m: i32,
    #[serde(rename = "customData", deserialize_with = "raw_opt")]
    custom_data: Option<RawJson>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct V3BurstSlider {
    #[serde(deserialize_with = "i32_")]
    c: i32,
    #[serde(deserialize_with = "f32_")]
    b: f32,
    #[serde(deserialize_with = "i32_")]
    x: i32,
    #[serde(deserialize_with = "i32_")]
    y: i32,
    #[serde(deserialize_with = "i32_")]
    d: i32,
    #[serde(deserialize_with = "f32_")]
    tb: f32,
    #[serde(deserialize_with = "i32_")]
    tx: i32,
    #[serde(deserialize_with = "i32_")]
    ty: i32,
    #[serde(deserialize_with = "i32_")]
    sc: i32,
    #[serde(deserialize_with = "f32_")]
    s: f32,
    #[serde(rename = "customData", deserialize_with = "raw_opt")]
    custom_data: Option<RawJson>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct V3BpmEvent {
    #[serde(deserialize_with = "f32_")]
    b: f32,
    #[serde(deserialize_with = "f32_")]
    m: f32,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct V3RotationEvent {
    #[serde(deserialize_with = "f32_")]
    b: f32,
    #[serde(deserialize_with = "f32_")]
    r: f32,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct V3BasicEvent {
    #[serde(deserialize_with = "f32_")]
    b: f32,
    #[serde(deserialize_with = "i32_")]
    et: i32,
    #[serde(deserialize_with = "i32_")]
    i: i32,
    #[serde(deserialize_with = "f32_")]
    f: f32,
    #[serde(rename = "customData", deserialize_with = "raw_opt")]
    custom_data: Option<RawJson>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct V3ColorBoostEvent {
    #[serde(deserialize_with = "f32_")]
    b: f32,
    #[serde(deserialize_with = "bool_")]
    o: bool,
    #[serde(rename = "customData", deserialize_with = "raw_opt")]
    custom_data: Option<RawJson>,
}

#[derive(Deserialize, Default)]
#[serde(default, bound(deserialize = "B: Deserialize<'de> + Default"))]
pub(super) struct V3Group<B> {
    #[serde(deserialize_with = "f32_")]
    b: f32,
    #[serde(deserialize_with = "i32_")]
    g: i32,
    #[serde(deserialize_with = "seq")]
    e: Vec<B>,
    #[serde(rename = "customData", deserialize_with = "raw_opt")]
    custom_data: Option<RawJson>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct V3ColorBox {
    f: IndexFilterItem,
    #[serde(deserialize_with = "f32_")]
    w: f32,
    #[serde(deserialize_with = "i32_")]
    d: i32,
    #[serde(deserialize_with = "f32_")]
    r: f32,
    #[serde(deserialize_with = "i32_")]
    t: i32,
    #[serde(deserialize_with = "i32_")]
    b: i32,
    #[serde(deserialize_with = "i32_")]
    i: i32,
    #[serde(deserialize_with = "seq")]
    e: Vec<V3ColorEvent>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct V3ColorEvent {
    #[serde(deserialize_with = "f32_")]
    b: f32,
    #[serde(deserialize_with = "i32_")]
    i: i32,
    #[serde(deserialize_with = "i32_")]
    c: i32,
    #[serde(deserialize_with = "f32_")]
    s: f32,
    #[serde(deserialize_with = "i32_")]
    f: i32,
    #[serde(deserialize_with = "f32_")]
    sb: f32,
    #[serde(deserialize_with = "i32_")]
    sf: i32,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct V3RotationBox {
    f: IndexFilterItem,
    #[serde(deserialize_with = "f32_")]
    w: f32,
    #[serde(deserialize_with = "i32_")]
    d: i32,
    #[serde(deserialize_with = "f32_")]
    s: f32,
    #[serde(deserialize_with = "i32_")]
    t: i32,
    #[serde(deserialize_with = "i32_")]
    b: i32,
    #[serde(deserialize_with = "i32_")]
    a: i32,
    #[serde(deserialize_with = "i32_")]
    r: i32,
    #[serde(deserialize_with = "i32_")]
    i: i32,
    #[serde(deserialize_with = "seq")]
    l: Vec<V3RotationEventItem>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct V3RotationEventItem {
    #[serde(deserialize_with = "f32_")]
    b: f32,
    #[serde(deserialize_with = "i32_")]
    p: i32,
    #[serde(deserialize_with = "i32_")]
    e: i32,
    #[serde(deserialize_with = "i32_")]
    l: i32,
    #[serde(deserialize_with = "f32_")]
    r: f32,
    #[serde(deserialize_with = "i32_")]
    o: i32,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct V3TranslationBox {
    f: IndexFilterItem,
    #[serde(deserialize_with = "f32_")]
    w: f32,
    #[serde(deserialize_with = "i32_")]
    d: i32,
    #[serde(deserialize_with = "f32_")]
    s: f32,
    #[serde(deserialize_with = "i32_")]
    t: i32,
    #[serde(deserialize_with = "i32_")]
    b: i32,
    #[serde(deserialize_with = "i32_")]
    a: i32,
    #[serde(deserialize_with = "i32_")]
    r: i32,
    #[serde(deserialize_with = "i32_")]
    i: i32,
    #[serde(deserialize_with = "seq")]
    l: Vec<V3TranslationEventItem>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct V3TranslationEventItem {
    #[serde(deserialize_with = "f32_")]
    b: f32,
    #[serde(deserialize_with = "i32_")]
    p: i32,
    #[serde(deserialize_with = "i32_")]
    e: i32,
    #[serde(deserialize_with = "f32_")]
    t: f32,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct V3FxGroup {
    #[serde(deserialize_with = "f32_")]
    b: f32,
    #[serde(deserialize_with = "i32_")]
    g: i32,
    #[serde(deserialize_with = "i32_")]
    t: i32,
    #[serde(deserialize_with = "seq")]
    e: Vec<V3FxBox>,
    #[serde(rename = "customData", deserialize_with = "raw_opt")]
    custom_data: Option<RawJson>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct V3FxBox {
    f: IndexFilterItem,
    #[serde(deserialize_with = "f32_")]
    w: f32,
    #[serde(deserialize_with = "i32_")]
    d: i32,
    #[serde(deserialize_with = "f32_")]
    s: f32,
    #[serde(deserialize_with = "i32_")]
    t: i32,
    #[serde(deserialize_with = "i32_")]
    b: i32,
    #[serde(deserialize_with = "i32_")]
    i: i32,
    #[serde(deserialize_with = "i32_seq")]
    l: Vec<i32>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct V3FxCollection {
    #[serde(rename = "_il", deserialize_with = "seq")]
    int_events: Vec<V3FxEventItem>,
    #[serde(rename = "_fl", deserialize_with = "seq")]
    float_events: Vec<V3FxEventItem>,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(default)]
pub(super) struct V3FxEventItem {
    #[serde(deserialize_with = "f32_")]
    b: f32,
    #[serde(deserialize_with = "i32_")]
    p: i32,
    #[serde(deserialize_with = "f32_")]
    v: f32,
    #[serde(deserialize_with = "i32_")]
    i: i32,
}

fn color_note_v3(note: ColorNoteItem, fake: bool) -> Note {
    Note {
        beat: note.b,
        line_index: note.x,
        line_layer: note.y,
        kind: NoteKind::Note,
        color: ColorType::from_raw(note.c),
        cut_direction: note.d,
        angle_offset: note.a,
        rotation: None,
        fake,
        custom_data: note.custom_data,
    }
}

fn bomb_v3(bomb: BombNoteItem, fake: bool) -> Note {
    Note {
        beat: bomb.b,
        line_index: bomb.x,
        line_layer: bomb.y,
        kind: NoteKind::Bomb,
        color: ColorType::None,
        // NoteData.CreateBombNoteData: NoteCutDirection.None
        cut_direction: 9,
        angle_offset: 0,
        rotation: None,
        fake,
        custom_data: bomb.custom_data,
    }
}

fn obstacle_v3(obstacle: ObstacleItem, fake: bool) -> Obstacle {
    Obstacle {
        beat: obstacle.b,
        duration: obstacle.d,
        line_index: obstacle.x,
        line_layer: obstacle.y,
        width: obstacle.w,
        height: obstacle.h,
        v2_type: None,
        rotation: None,
        fake,
        custom_data: obstacle.custom_data,
    }
}

fn chain_v3(slider: V3BurstSlider, fake: bool) -> Chain {
    Chain {
        color: ColorType::from_raw(slider.c),
        beat: slider.b,
        line_index: slider.x,
        line_layer: slider.y,
        cut_direction: slider.d,
        tail_beat: slider.tb,
        tail_line_index: slider.tx,
        tail_line_layer: slider.ty,
        slice_count: slider.sc,
        squish_amount: slider.s,
        rotation: None,
        tail_rotation: None,
        fake,
        custom_data: slider.custom_data,
        tail_custom_data: None,
    }
}

fn v3_color_box(color_box: V3ColorBox) -> LightColorEventBox {
    LightColorEventBox {
        filter: color_box.f.v3(),
        beat_distribution_param: color_box.w,
        beat_distribution_type: color_box.d,
        brightness_distribution_param: color_box.r,
        brightness_distribution_type: color_box.t,
        brightness_distribution_affects_first: color_box.b > 0,
        brightness_distribution_ease: color_box.i,
        events: color_box
            .e
            .into_iter()
            .map(|e| LightColorEvent {
                beat: e.b,
                // transition: 2 extend, 1 interpolate (linear), anything else instant
                use_previous: e.i == 2,
                ease: if e.i == 1 { 0 } else { -1 },
                color: e.c,
                brightness: e.s,
                strobe_frequency: e.f,
                strobe_brightness: e.sb,
                strobe_fade: e.sf > 0,
            })
            .collect(),
    }
}

pub(super) fn normalize_v3(mut file: DifficultyFile, map: &mut Beatmap) {
    let (rest, custom_events, fakes) = std::mem::take(&mut file.custom_data).into_parts(false);
    map.custom_events = custom_events;
    map.custom_data = rest;
    // NoodleExtensions appends the fake arrays to the lists before CustomJSONData sorts them
    let fakes_of =
        |name: &'static str| fakes.iter().filter(move |(k, _)| k == name).map(|(_, v)| v);
    let fake_color_notes: Vec<ColorNoteItem> = parse_list(fakes_of("fakeColorNotes"));
    let fake_bombs: Vec<BombNoteItem> = parse_list(fakes_of("fakeBombNotes"));
    let fake_obstacles: Vec<ObstacleItem> = parse_list(fakes_of("fakeObstacles"));
    let fake_chains: Vec<V3BurstSlider> = parse_list(fakes_of("fakeBurstSliders"));

    let mut notes: Vec<Note> = file
        .color_notes
        .into_iter()
        .map(|n| color_note_v3(n, false))
        .collect();
    notes.extend(fake_color_notes.into_iter().map(|n| color_note_v3(n, true)));
    stable_sort_by_beat(&mut notes, |n| n.beat);
    let mut bombs: Vec<Note> = file
        .bomb_notes
        .into_iter()
        .map(|n| bomb_v3(n, false))
        .collect();
    bombs.extend(fake_bombs.into_iter().map(|n| bomb_v3(n, true)));
    stable_sort_by_beat(&mut bombs, |n| n.beat);
    notes.append(&mut bombs);
    map.notes = notes;

    let mut obstacles: Vec<Obstacle> = file
        .obstacles
        .into_iter()
        .map(|o| obstacle_v3(o, false))
        .collect();
    obstacles.extend(fake_obstacles.into_iter().map(|o| obstacle_v3(o, true)));
    stable_sort_by_beat(&mut obstacles, |o| o.beat);
    map.obstacles = obstacles;

    map.arcs = file
        .sliders
        .into_iter()
        .map(|s| Arc {
            color: ColorType::from_raw(s.c),
            beat: s.b,
            line_index: s.x,
            line_layer: s.y,
            control_point_length_multiplier: s.mu,
            cut_direction: s.d,
            tail_beat: s.tb,
            tail_line_index: s.tx,
            tail_line_layer: s.ty,
            tail_control_point_length_multiplier: s.tmu,
            tail_cut_direction: s.tc,
            mid_anchor_mode: s.m,
            rotation: None,
            tail_rotation: None,
            fake: false,
            custom_data: s.custom_data,
            tail_custom_data: None,
        })
        .collect();
    stable_sort_by_beat(&mut map.arcs, |a| a.beat);

    let mut chains: Vec<Chain> = file
        .burst_sliders
        .into_iter()
        .map(|s| chain_v3(s, false))
        .collect();
    chains.extend(fake_chains.into_iter().map(|s| chain_v3(s, true)));
    stable_sort_by_beat(&mut chains, |c| c.beat);
    map.chains = chains;

    map.bpm_events = file
        .bpm_events
        .iter()
        .map(|e| BpmEvent {
            beat: e.b,
            bpm: e.m,
        })
        .collect();
    stable_sort_by_beat(&mut map.bpm_events, |e| e.beat);
    map.rotation_events = file
        .rotation_events
        .iter()
        .map(|e| RotationEvent {
            beat: e.b,
            rotation: e.r,
        })
        .collect();
    stable_sort_by_beat(&mut map.rotation_events, |e| e.beat);

    map.basic_events = file
        .basic_beatmap_events
        .into_iter()
        .map(|e| BasicEvent {
            beat: e.b,
            event_type: e.et,
            value: e.i,
            float_value: e.f,
            custom_data: e.custom_data,
        })
        .collect();
    stable_sort_by_beat(&mut map.basic_events, |e| e.beat);
    map.color_boost_events = file
        .color_boost_beatmap_events
        .into_iter()
        .map(|e| ColorBoostEvent {
            beat: e.b,
            boost: e.o,
            custom_data: e.custom_data,
        })
        .collect();
    stable_sort_by_beat(&mut map.color_boost_events, |e| e.beat);

    map.light_color_event_box_groups = file
        .light_color_event_box_groups
        .into_iter()
        .map(|g| EventBoxGroup {
            beat: g.b,
            group_id: g.g,
            boxes: g.e.into_iter().map(v3_color_box).collect(),
            custom_data: g.custom_data,
        })
        .collect();
    stable_sort_by_beat(&mut map.light_color_event_box_groups, |g| g.beat);

    map.light_rotation_event_box_groups = file
        .light_rotation_event_box_groups
        .into_iter()
        .map(|g| EventBoxGroup {
            beat: g.b,
            group_id: g.g,
            boxes: g
                .e
                .into_iter()
                .map(|b| LightRotationEventBox {
                    filter: b.f.v3(),
                    beat_distribution_param: b.w,
                    beat_distribution_type: b.d,
                    rotation_distribution_param: b.s,
                    rotation_distribution_type: b.t,
                    rotation_distribution_affects_first: b.b > 0,
                    rotation_distribution_ease: b.i,
                    axis: b.a,
                    flip: b.r > 0,
                    events: b
                        .l
                        .into_iter()
                        .map(|e| LightRotationEvent {
                            beat: e.b,
                            use_previous: e.p > 0,
                            ease: e.e,
                            loops: e.l,
                            rotation: e.r,
                            direction: e.o,
                        })
                        .collect(),
                })
                .collect(),
            custom_data: g.custom_data,
        })
        .collect();
    stable_sort_by_beat(&mut map.light_rotation_event_box_groups, |g| g.beat);

    map.light_translation_event_box_groups = file
        .light_translation_event_box_groups
        .into_iter()
        .map(|g| EventBoxGroup {
            beat: g.b,
            group_id: g.g,
            boxes: g
                .e
                .into_iter()
                .map(|b| LightTranslationEventBox {
                    filter: b.f.v3(),
                    beat_distribution_param: b.w,
                    beat_distribution_type: b.d,
                    gap_distribution_param: b.s,
                    gap_distribution_type: b.t,
                    gap_distribution_affects_first: b.b > 0,
                    gap_distribution_ease: b.i,
                    axis: b.a,
                    flip: b.r > 0,
                    events: b
                        .l
                        .into_iter()
                        .map(|e| LightTranslationEvent {
                            beat: e.b,
                            use_previous: e.p > 0,
                            ease: e.e,
                            translation: e.t,
                        })
                        .collect(),
                })
                .collect(),
            custom_data: g.custom_data,
        })
        .collect();
    stable_sort_by_beat(&mut map.light_translation_event_box_groups, |g| g.beat);

    // box `l` indexes the collection's float or int list by the group's type
    let fx = file.fx_events_collection.unwrap_or_default();
    map.fx_event_box_groups = file
        .vfx_event_box_groups
        .into_iter()
        .map(|g| {
            let list = if g.t == FX_INT {
                &fx.int_events
            } else {
                &fx.float_events
            };
            FxEventBoxGroup {
                beat: g.b,
                group_id: g.g,
                kind: g.t,
                boxes: g
                    .e
                    .into_iter()
                    .map(|b| FxEventBox {
                        filter: b.f.v3(),
                        beat_distribution_param: b.w,
                        beat_distribution_type: b.d,
                        fx_distribution_param: b.s,
                        fx_distribution_type: b.t,
                        fx_distribution_affects_first: b.b > 0,
                        fx_distribution_ease: b.i,
                        events: b
                            .l
                            .iter()
                            .map(|&i| {
                                let e = usize::try_from(i)
                                    .ok()
                                    .and_then(|i| list.get(i))
                                    .copied()
                                    .unwrap_or_default();
                                FxEvent {
                                    beat: e.b,
                                    use_previous: e.p > 0,
                                    value: e.v,
                                    ease: if g.t == FX_INT { 0 } else { e.i },
                                }
                            })
                            .collect(),
                    })
                    .collect(),
                custom_data: g.custom_data,
            }
        })
        .collect();
    stable_sort_by_beat(&mut map.fx_event_box_groups, |g| g.beat);

    if let Some(k) = file.keywords {
        map.special_event_keywords =
            k.d.into_iter()
                .map(|k| EventTypesForKeyword {
                    keyword: k.k,
                    event_types: k.e,
                })
                .collect();
    }
    map.use_normal_events_as_compatible_events = file.use_normal_events_as_compatible_events;
}
