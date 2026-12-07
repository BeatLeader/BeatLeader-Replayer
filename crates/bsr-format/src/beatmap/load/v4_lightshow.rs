use serde::Deserialize;

use super::*;

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct V4BasicEventData {
    #[serde(deserialize_with = "i32_")]
    t: i32,
    #[serde(deserialize_with = "i32_")]
    i: i32,
    #[serde(deserialize_with = "f32_")]
    f: f32,
    #[serde(rename = "customData", deserialize_with = "raw_opt")]
    custom_data: Option<RawJson>,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(default)]
pub(super) struct V4ColorBoostData {
    #[serde(deserialize_with = "i32_")]
    b: i32,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct V4EventBoxGroup {
    #[serde(deserialize_with = "i32_")]
    t: i32,
    #[serde(deserialize_with = "i32_")]
    g: i32,
    #[serde(deserialize_with = "f32_")]
    b: f32,
    #[serde(deserialize_with = "seq")]
    e: Vec<V4EventBox>,
    #[serde(rename = "customData", deserialize_with = "raw_opt")]
    custom_data: Option<RawJson>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct V4EventBox {
    #[serde(deserialize_with = "i32_")]
    f: i32,
    #[serde(deserialize_with = "i32_")]
    e: i32,
    #[serde(deserialize_with = "seq")]
    l: Vec<BeatIndex>,
}

/// Every v4 box table's item (`a` and `f` for rotation / translation only).
#[derive(Deserialize, Default, Clone, Copy)]
#[serde(default)]
pub(super) struct V4BoxData {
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
    e: i32,
    #[serde(deserialize_with = "i32_")]
    a: i32,
    #[serde(deserialize_with = "i32_")]
    f: i32,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(default)]
pub(super) struct V4LightColorEventData {
    #[serde(deserialize_with = "i32_")]
    p: i32,
    #[serde(deserialize_with = "i32_")]
    e: i32,
    #[serde(deserialize_with = "i32_")]
    c: i32,
    #[serde(deserialize_with = "f32_")]
    b: f32,
    #[serde(deserialize_with = "i32_")]
    f: i32,
    #[serde(deserialize_with = "f32_")]
    sb: f32,
    #[serde(deserialize_with = "i32_")]
    sf: i32,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(default)]
pub(super) struct V4LightRotationEventData {
    #[serde(deserialize_with = "i32_")]
    p: i32,
    #[serde(deserialize_with = "i32_")]
    e: i32,
    #[serde(deserialize_with = "i32_")]
    l: i32,
    #[serde(deserialize_with = "f32_")]
    r: f32,
    #[serde(deserialize_with = "i32_")]
    d: i32,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(default)]
pub(super) struct V4LightTranslationEventData {
    #[serde(deserialize_with = "i32_")]
    p: i32,
    #[serde(deserialize_with = "i32_")]
    e: i32,
    #[serde(deserialize_with = "f32_")]
    t: f32,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(default)]
pub(super) struct V4FloatFxEventData {
    #[serde(deserialize_with = "i32_")]
    p: i32,
    #[serde(deserialize_with = "i32_")]
    e: i32,
    #[serde(deserialize_with = "f32_")]
    v: f32,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct LightshowFile {
    #[serde(rename = "basicEvents", deserialize_with = "seq")]
    basic_events: Vec<BeatIndexCustom>,
    #[serde(rename = "basicEventsData", deserialize_with = "seq")]
    basic_events_data: Vec<V4BasicEventData>,
    #[serde(rename = "colorBoostEvents", deserialize_with = "seq")]
    color_boost_events: Vec<BeatIndex>,
    #[serde(rename = "colorBoostEventsData", deserialize_with = "seq")]
    color_boost_events_data: Vec<V4ColorBoostData>,
    #[serde(rename = "eventBoxGroups", deserialize_with = "seq")]
    event_box_groups: Vec<V4EventBoxGroup>,
    #[serde(rename = "indexFilters", deserialize_with = "seq")]
    index_filters: Vec<IndexFilterItem>,
    #[serde(rename = "lightColorEventBoxes", deserialize_with = "seq")]
    light_color_event_boxes: Vec<V4BoxData>,
    #[serde(rename = "lightColorEvents", deserialize_with = "seq")]
    light_color_events: Vec<V4LightColorEventData>,
    #[serde(rename = "lightRotationEventBoxes", deserialize_with = "seq")]
    light_rotation_event_boxes: Vec<V4BoxData>,
    #[serde(rename = "lightRotationEvents", deserialize_with = "seq")]
    light_rotation_events: Vec<V4LightRotationEventData>,
    #[serde(rename = "lightTranslationEventBoxes", deserialize_with = "seq")]
    light_translation_event_boxes: Vec<V4BoxData>,
    #[serde(rename = "lightTranslationEvents", deserialize_with = "seq")]
    light_translation_events: Vec<V4LightTranslationEventData>,
    #[serde(rename = "fxEventBoxes", deserialize_with = "seq")]
    fx_event_boxes: Vec<V4BoxData>,
    #[serde(rename = "floatFxEvents", deserialize_with = "seq")]
    float_fx_events: Vec<V4FloatFxEventData>,
    #[serde(rename = "basicEventTypesWithKeywords")]
    keywords: Option<KeywordsV3>,
    #[serde(
        rename = "useNormalEventsAsCompatibleEvents",
        deserialize_with = "bool_"
    )]
    use_normal_events_as_compatible_events: bool,
    #[serde(rename = "customData", deserialize_with = "raw_opt")]
    custom_data: Option<RawJson>,
}

pub(super) fn normalize_v4_lightshow(ls: LightshowFile, map: &mut Beatmap) {
    // customData can sit on either entry: merged, index entry last
    for bi in ls.basic_events {
        let d = usize::try_from(bi.i)
            .ok()
            .and_then(|i| ls.basic_events_data.get(i));
        let (event_type, value, float_value, data_cd) = d.map_or((0, 0, 0.0, None), |d| {
            (d.t, d.i, d.f, d.custom_data.as_deref())
        });
        let custom_data = merge_custom_data(data_cd, bi.custom_data);
        map.basic_events.push(BasicEvent {
            beat: bi.b,
            event_type,
            value,
            float_value,
            custom_data,
        });
    }
    map.color_boost_events = v4_events(
        &ls.color_boost_events,
        &ls.color_boost_events_data,
        |beat, d| ColorBoostEvent {
            beat,
            boost: d.b == 1,
            custom_data: None,
        },
    );

    let filter = |i: i32| at(&ls.index_filters, i).v4();
    for g in ls.event_box_groups {
        match g.t {
            1 => {
                let boxes =
                    g.e.iter()
                        .map(|eb| {
                            let event_box = at(&ls.light_color_event_boxes, eb.e);
                            LightColorEventBox {
                                filter: filter(eb.f),
                                beat_distribution_param: event_box.w,
                                beat_distribution_type: event_box.d,
                                brightness_distribution_param: event_box.s,
                                brightness_distribution_type: event_box.t,
                                brightness_distribution_affects_first: event_box.b == 1,
                                brightness_distribution_ease: event_box.e,
                                events: v4_events(&eb.l, &ls.light_color_events, |beat, e| {
                                    LightColorEvent {
                                        beat,
                                        use_previous: e.p == 1,
                                        ease: e.e,
                                        color: e.c,
                                        brightness: e.b,
                                        strobe_frequency: e.f,
                                        strobe_brightness: e.sb,
                                        strobe_fade: e.sf == 1,
                                    }
                                }),
                            }
                        })
                        .collect();
                map.light_color_event_box_groups.push(EventBoxGroup {
                    beat: g.b,
                    group_id: g.g,
                    boxes,
                    custom_data: g.custom_data,
                });
            }
            2 => {
                let boxes =
                    g.e.iter()
                        .map(|eb| {
                            let event_box = at(&ls.light_rotation_event_boxes, eb.e);
                            LightRotationEventBox {
                                filter: filter(eb.f),
                                beat_distribution_param: event_box.w,
                                beat_distribution_type: event_box.d,
                                rotation_distribution_param: event_box.s,
                                rotation_distribution_type: event_box.t,
                                rotation_distribution_affects_first: event_box.b == 1,
                                rotation_distribution_ease: event_box.e,
                                axis: event_box.a,
                                flip: event_box.f == 1,
                                events: v4_events(&eb.l, &ls.light_rotation_events, |beat, e| {
                                    LightRotationEvent {
                                        beat,
                                        use_previous: e.p == 1,
                                        ease: e.e,
                                        loops: e.l,
                                        rotation: e.r,
                                        direction: e.d,
                                    }
                                }),
                            }
                        })
                        .collect();
                map.light_rotation_event_box_groups.push(EventBoxGroup {
                    beat: g.b,
                    group_id: g.g,
                    boxes,
                    custom_data: g.custom_data,
                });
            }
            3 => {
                let boxes = g
                    .e
                    .iter()
                    .map(|eb| {
                        let event_box = at(&ls.light_translation_event_boxes, eb.e);
                        LightTranslationEventBox {
                            filter: filter(eb.f),
                            beat_distribution_param: event_box.w,
                            beat_distribution_type: event_box.d,
                            gap_distribution_param: event_box.s,
                            gap_distribution_type: event_box.t,
                            gap_distribution_affects_first: event_box.b == 1,
                            gap_distribution_ease: event_box.e,
                            axis: event_box.a,
                            flip: event_box.f == 1,
                            events: v4_events(&eb.l, &ls.light_translation_events, |beat, e| {
                                LightTranslationEvent {
                                    beat,
                                    use_previous: e.p == 1,
                                    ease: e.e,
                                    translation: e.t,
                                }
                            }),
                        }
                    })
                    .collect();
                map.light_translation_event_box_groups.push(EventBoxGroup {
                    beat: g.b,
                    group_id: g.g,
                    boxes,
                    custom_data: g.custom_data,
                });
            }
            4 => {
                let boxes =
                    g.e.iter()
                        .map(|eb| {
                            let event_box = at(&ls.fx_event_boxes, eb.e);
                            FxEventBox {
                                filter: filter(eb.f),
                                beat_distribution_param: event_box.w,
                                beat_distribution_type: event_box.d,
                                fx_distribution_param: event_box.s,
                                fx_distribution_type: event_box.t,
                                fx_distribution_affects_first: event_box.b == 1,
                                fx_distribution_ease: event_box.e,
                                events: v4_events(&eb.l, &ls.float_fx_events, |beat, e| FxEvent {
                                    beat,
                                    use_previous: e.p == 1,
                                    value: e.v,
                                    ease: e.e,
                                }),
                            }
                        })
                        .collect();
                map.fx_event_box_groups.push(FxEventBoxGroup {
                    beat: g.b,
                    group_id: g.g,
                    kind: FX_FLOAT,
                    boxes,
                    custom_data: g.custom_data,
                });
            }
            _ => {}
        }
    }
    if let Some(k) = ls.keywords {
        map.special_event_keywords =
            k.d.into_iter()
                .map(|k| EventTypesForKeyword {
                    keyword: k.k,
                    event_types: k.e,
                })
                .collect();
    }
    map.use_normal_events_as_compatible_events = ls.use_normal_events_as_compatible_events;
    map.lightshow_custom_data = CustomData::from_raw(ls.custom_data.as_deref());
}
