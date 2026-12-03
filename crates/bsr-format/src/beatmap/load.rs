//! Save-data structs (one serde pass over the file, v2/v3/v4 keys side by side) and their normalization.
//!
//! Names and defaults follow CustomJSONData's v2/v3 deserializers and the v4 save classes (JsonUtility: absent fields
//! are 0). v3 and v4 share `colorNotes`, `bombNotes` and `obstacles` with different items: those carry both versions'
//! fields.

use std::fmt;

use serde::Deserialize;

use super::*;
use crate::json::{self, bool_, f32_, i32_, i32_opt, i32_seq, raw_opt, seq, string_, string_opt, CustomData, RawJson};

#[derive(Debug)]
pub enum MapError {
    Json(String),
}

impl fmt::Display for MapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MapError::Json(e) => write!(f, "map JSON: {e}"),
        }
    }
}

impl std::error::Error for MapError {}

impl From<serde_json::Error> for MapError {
    fn from(e: serde_json::Error) -> Self {
        MapError::Json(e.to_string())
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct V2Note {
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
struct V2Slider {
    #[serde(rename = "_colorType", deserialize_with = "i32_")]
    color: i32,
    #[serde(rename = "_time", deserialize_with = "f32_")]
    time: f32,
    #[serde(rename = "_headLineIndex", deserialize_with = "i32_")]
    head_line_index: i32,
    #[serde(rename = "_noteLineLayer", deserialize_with = "i32_")]
    head_line_layer: i32,
    #[serde(rename = "_headControlPointLengthMultiplier", deserialize_with = "f32_")]
    head_multiplier: f32,
    #[serde(rename = "_noteCutDirection", deserialize_with = "i32_")]
    head_cut_direction: i32,
    #[serde(rename = "_tailTime", deserialize_with = "f32_")]
    tail_time: f32,
    #[serde(rename = "_tailLineIndex", deserialize_with = "i32_")]
    tail_line_index: i32,
    #[serde(rename = "_tailLineLayer", deserialize_with = "i32_")]
    tail_line_layer: i32,
    #[serde(rename = "_tailControlPointLengthMultiplier", deserialize_with = "f32_")]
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
struct V2Obstacle {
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
struct V2Event {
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
struct V2KeywordFilters {
    #[serde(rename = "_keywords", deserialize_with = "seq")]
    keywords: Vec<V2Keyword>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct V2Keyword {
    #[serde(rename = "_keyword", deserialize_with = "string_")]
    keyword: String,
    #[serde(rename = "_specialEvents", deserialize_with = "i32_seq")]
    special_events: Vec<i32>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct CustomEventItem {
    #[serde(rename = "_time", deserialize_with = "f32_")]
    v2_time: f32,
    #[serde(rename = "_type", deserialize_with = "string_")]
    v2_type: String,
    #[serde(rename = "_data", deserialize_with = "raw_opt")]
    v2_data: Option<RawJson>,
    #[serde(rename = "b", deserialize_with = "f32_")]
    beat: f32,
    #[serde(rename = "t", deserialize_with = "string_")]
    kind: String,
    #[serde(rename = "d", deserialize_with = "raw_opt")]
    data: Option<RawJson>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
struct ColorNoteItem {
    #[serde(deserialize_with = "f32_")]
    b: f32,
    #[serde(deserialize_with = "i32_")]
    x: i32,
    #[serde(deserialize_with = "i32_")]
    y: i32,
    #[serde(deserialize_with = "i32_")]
    c: i32,
    #[serde(deserialize_with = "i32_")]
    d: i32,
    #[serde(deserialize_with = "i32_")]
    a: i32,
    // v4 BeatmapBeatIndex: rotation lane, data index
    #[serde(deserialize_with = "i32_opt")]
    r: Option<i32>,
    #[serde(deserialize_with = "i32_")]
    i: i32,
    #[serde(rename = "customData", deserialize_with = "raw_opt")]
    custom_data: Option<RawJson>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
struct BombNoteItem {
    #[serde(deserialize_with = "f32_")]
    b: f32,
    #[serde(deserialize_with = "i32_")]
    x: i32,
    #[serde(deserialize_with = "i32_")]
    y: i32,
    #[serde(deserialize_with = "i32_opt")]
    r: Option<i32>,
    #[serde(deserialize_with = "i32_")]
    i: i32,
    #[serde(rename = "customData", deserialize_with = "raw_opt")]
    custom_data: Option<RawJson>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
struct ObstacleItem {
    #[serde(deserialize_with = "f32_")]
    b: f32,
    #[serde(deserialize_with = "i32_")]
    x: i32,
    #[serde(deserialize_with = "i32_")]
    y: i32,
    #[serde(deserialize_with = "f32_")]
    d: f32,
    #[serde(deserialize_with = "i32_")]
    w: i32,
    #[serde(deserialize_with = "i32_")]
    h: i32,
    #[serde(deserialize_with = "i32_opt")]
    r: Option<i32>,
    #[serde(deserialize_with = "i32_")]
    i: i32,
    #[serde(rename = "customData", deserialize_with = "raw_opt")]
    custom_data: Option<RawJson>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct V3Slider {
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
struct V3BurstSlider {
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
struct V3BpmEvent {
    #[serde(deserialize_with = "f32_")]
    b: f32,
    #[serde(deserialize_with = "f32_")]
    m: f32,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct V3RotationEvent {
    #[serde(deserialize_with = "f32_")]
    b: f32,
    #[serde(deserialize_with = "f32_")]
    r: f32,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct V3BasicEvent {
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
struct V3ColorBoostEvent {
    #[serde(deserialize_with = "f32_")]
    b: f32,
    #[serde(deserialize_with = "bool_")]
    o: bool,
    #[serde(rename = "customData", deserialize_with = "raw_opt")]
    custom_data: Option<RawJson>,
}

/// Shared by v3 and v4; `r` stays an int because the boolean reads differ (v3 `> 0`, v4 `== 1`).
#[derive(Deserialize, Default, Clone, Copy)]
#[serde(default)]
struct IndexFilterItem {
    #[serde(deserialize_with = "i32_")]
    f: i32,
    #[serde(deserialize_with = "i32_")]
    p: i32,
    #[serde(deserialize_with = "i32_")]
    t: i32,
    #[serde(deserialize_with = "i32_")]
    r: i32,
    #[serde(deserialize_with = "i32_")]
    c: i32,
    #[serde(deserialize_with = "f32_")]
    l: f32,
    #[serde(deserialize_with = "i32_")]
    d: i32,
    #[serde(deserialize_with = "i32_")]
    n: i32,
    #[serde(deserialize_with = "i32_")]
    s: i32,
}

impl IndexFilterItem {
    fn convert(self, reversed: bool) -> IndexFilter {
        IndexFilter {
            kind: self.f,
            param0: self.p,
            param1: self.t,
            reversed,
            chunks: self.c,
            random: self.n,
            seed: self.s,
            limit: self.l,
            limit_also_affects: self.d,
        }
    }

    fn v3(self) -> IndexFilter {
        self.convert(self.r > 0)
    }

    fn v4(self) -> IndexFilter {
        self.convert(self.r == 1)
    }
}

#[derive(Deserialize, Default)]
#[serde(default, bound(deserialize = "B: Deserialize<'de> + Default"))]
struct V3Group<B> {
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
struct V3ColorBox {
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
struct V3ColorEvent {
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
struct V3RotationBox {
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
struct V3RotationEventItem {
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
struct V3TranslationBox {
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
struct V3TranslationEventItem {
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
struct V3FxGroup {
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
struct V3FxBox {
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
struct V3FxCollection {
    #[serde(rename = "_il", deserialize_with = "seq")]
    int_events: Vec<V3FxEventItem>,
    #[serde(rename = "_fl", deserialize_with = "seq")]
    float_events: Vec<V3FxEventItem>,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(default)]
struct V3FxEventItem {
    #[serde(deserialize_with = "f32_")]
    b: f32,
    #[serde(deserialize_with = "i32_")]
    p: i32,
    #[serde(deserialize_with = "f32_")]
    v: f32,
    #[serde(deserialize_with = "i32_")]
    i: i32,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct KeywordsV3 {
    #[serde(deserialize_with = "seq")]
    d: Vec<KeywordV3>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct KeywordV3 {
    #[serde(deserialize_with = "string_")]
    k: String,
    #[serde(deserialize_with = "i32_seq")]
    e: Vec<i32>,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(default)]
struct BeatIndex {
    #[serde(deserialize_with = "f32_")]
    b: f32,
    #[serde(deserialize_with = "i32_")]
    i: i32,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct BeatIndexCustom {
    #[serde(deserialize_with = "f32_")]
    b: f32,
    #[serde(deserialize_with = "i32_")]
    i: i32,
    #[serde(rename = "customData", deserialize_with = "raw_opt")]
    custom_data: Option<RawJson>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct V4ArcIndex {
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
struct V4ChainIndex {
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
struct V4ArcData {
    #[serde(deserialize_with = "f32_")]
    m: f32,
    #[serde(deserialize_with = "f32_")]
    tm: f32,
    #[serde(deserialize_with = "i32_")]
    a: i32,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
struct V4ChainData {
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
struct V4SpawnRotationData {
    #[serde(deserialize_with = "f32_")]
    r: f32,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(default)]
struct V4NjsEventData {
    #[serde(deserialize_with = "i32_")]
    p: i32,
    #[serde(deserialize_with = "i32_")]
    e: i32,
    #[serde(deserialize_with = "f32_")]
    d: f32,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct V4BasicEventData {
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
struct V4ColorBoostData {
    #[serde(deserialize_with = "i32_")]
    b: i32,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct V4EventBoxGroup {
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
struct V4EventBox {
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
struct V4BoxData {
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
struct V4LightColorEventData {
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
struct V4LightRotationEventData {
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
struct V4LightTranslationEventData {
    #[serde(deserialize_with = "i32_")]
    p: i32,
    #[serde(deserialize_with = "i32_")]
    e: i32,
    #[serde(deserialize_with = "f32_")]
    t: f32,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(default)]
struct V4FloatFxEventData {
    #[serde(deserialize_with = "i32_")]
    p: i32,
    #[serde(deserialize_with = "i32_")]
    e: i32,
    #[serde(deserialize_with = "f32_")]
    v: f32,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct LightshowFile {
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
    #[serde(rename = "useNormalEventsAsCompatibleEvents", deserialize_with = "bool_")]
    use_normal_events_as_compatible_events: bool,
    #[serde(rename = "customData", deserialize_with = "raw_opt")]
    custom_data: Option<RawJson>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct AudioDataFile {
    #[serde(rename = "songFrequency", alias = "_songFrequency", deserialize_with = "i32_")]
    song_frequency: i32,
    #[serde(rename = "songSampleCount", alias = "_songSampleCount", deserialize_with = "i32_")]
    song_sample_count: i32,
    #[serde(rename = "bpmData", deserialize_with = "seq")]
    bpm_data: Vec<AudioBpmData>,
    // v2 BPMInfo.dat
    #[serde(rename = "_regions", deserialize_with = "seq")]
    v2_regions: Vec<AudioBpmRegionV2>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct AudioBpmData {
    #[serde(deserialize_with = "i32_")]
    si: i32,
    #[serde(deserialize_with = "i32_")]
    ei: i32,
    #[serde(deserialize_with = "f32_")]
    sb: f32,
    #[serde(deserialize_with = "f32_")]
    eb: f32,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct AudioBpmRegionV2 {
    #[serde(rename = "_startSampleIndex", deserialize_with = "i32_")]
    si: i32,
    #[serde(rename = "_endSampleIndex", deserialize_with = "i32_")]
    ei: i32,
    #[serde(rename = "_startBeat", deserialize_with = "f32_")]
    sb: f32,
    #[serde(rename = "_endBeat", deserialize_with = "f32_")]
    eb: f32,
}

/// Map-level customData, read in the main pass (Noodle maps keep most of their megabytes here). Custom events are
/// typed on the way, Noodle's fake arrays are typed by the v3 normalization only, the rest stays raw.
#[derive(Default)]
struct MapCustomData {
    rest: CustomData,
    custom_events: Vec<CustomEventItem>,
    /// Apart, so the other version's key goes back to the raw members.
    v2_custom_events: Vec<CustomEventItem>,
    fakes: Vec<(String, RawJson)>,
}

const FAKE_ARRAYS: [&str; 4] = ["fakeColorNotes", "fakeBombNotes", "fakeObstacles", "fakeBurstSliders"];

impl<'de> Deserialize<'de> for MapCustomData {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::{IgnoredAny, MapAccess, SeqAccess, Visitor};
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = MapCustomData;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a customData object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut out = MapCustomData::default();
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "customEvents" => out.custom_events.extend(map.next_value::<Option<Vec<CustomEventItem>>>()?.unwrap_or_default()),
                        "_customEvents" => out.v2_custom_events.extend(map.next_value::<Option<Vec<CustomEventItem>>>()?.unwrap_or_default()),
                        k if FAKE_ARRAYS.contains(&k) => {
                            let raw = map.next_value::<RawJson>()?;
                            out.fakes.push((key, raw));
                        }
                        _ => {
                            let raw = map.next_value::<RawJson>()?;
                            out.rest.entries.push((key, raw));
                        }
                    }
                }
                Ok(out)
            }
            // CustomJSONData's ReadToDictionary skips a customData that is not an object.
            fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
                Ok(MapCustomData::default())
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(MapCustomData::default())
            }
            fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(MapCustomData::default())
            }
            fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(MapCustomData::default())
            }
            fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(MapCustomData::default())
            }
            fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(MapCustomData::default())
            }
            fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(MapCustomData::default())
            }
        }
        d.deserialize_any(V)
    }
}

impl MapCustomData {
    /// (raw members, this version's custom events, fake arrays). The game ignores the other version's custom events
    /// key: it goes back into the raw members, re-encoded.
    fn into_parts(self, v2: bool) -> (CustomData, Vec<CustomEvent>, Vec<(String, RawJson)>) {
        let mut rest = self.rest;
        let (events, other) = if v2 { (self.v2_custom_events, self.custom_events) } else { (self.custom_events, self.v2_custom_events) };
        let mut custom_events: Vec<CustomEvent> = events
            .into_iter()
            .map(|e| {
                if v2 {
                    CustomEvent { beat: e.v2_time, kind: e.v2_type, data: e.v2_data }
                } else {
                    CustomEvent { beat: e.beat, kind: e.kind, data: e.data }
                }
            })
            .collect();
        stable_sort_by_beat(&mut custom_events, |e| e.beat);
        if !other.is_empty() {
            let raw_data = |d: Option<RawJson>| d.and_then(|d| serde_json::from_str(d.get()).ok()).unwrap_or(serde_json::Value::Null);
            let values: Vec<serde_json::Value> = other
                .into_iter()
                .map(|e| {
                    let mut m = serde_json::Map::new();
                    if v2 {
                        m.insert("b".into(), e.beat.into());
                        m.insert("t".into(), e.kind.into());
                        m.insert("d".into(), raw_data(e.data));
                    } else {
                        m.insert("_time".into(), e.v2_time.into());
                        m.insert("_type".into(), e.v2_type.into());
                        m.insert("_data".into(), raw_data(e.v2_data));
                    }
                    serde_json::Value::Object(m)
                })
                .collect();
            if let Ok(raw) = serde_json::value::to_raw_value(&values) {
                let key = if v2 { "customEvents" } else { "_customEvents" };
                rest.entries.push((key.to_owned(), raw));
            }
        }
        (rest, custom_events, self.fakes)
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct DifficultyFile {
    #[serde(deserialize_with = "string_opt")]
    version: Option<String>,
    #[serde(rename = "_version", deserialize_with = "string_opt")]
    v2_version: Option<String>,

    #[serde(rename = "_notes", deserialize_with = "seq")]
    v2_notes: Vec<V2Note>,
    #[serde(rename = "_sliders", deserialize_with = "seq")]
    v2_sliders: Vec<V2Slider>,
    #[serde(rename = "_obstacles", deserialize_with = "seq")]
    v2_obstacles: Vec<V2Obstacle>,
    #[serde(rename = "_events", deserialize_with = "seq")]
    v2_events: Vec<V2Event>,
    #[serde(rename = "_specialEventsKeywordFilters")]
    v2_keywords: Option<V2KeywordFilters>,
    #[serde(rename = "_customData")]
    v2_custom_data: MapCustomData,

    #[serde(rename = "colorNotes", deserialize_with = "seq")]
    color_notes: Vec<ColorNoteItem>,
    #[serde(rename = "bombNotes", deserialize_with = "seq")]
    bomb_notes: Vec<BombNoteItem>,
    #[serde(deserialize_with = "seq")]
    obstacles: Vec<ObstacleItem>,

    #[serde(rename = "bpmEvents", deserialize_with = "seq")]
    bpm_events: Vec<V3BpmEvent>,
    #[serde(rename = "rotationEvents", deserialize_with = "seq")]
    rotation_events: Vec<V3RotationEvent>,
    #[serde(deserialize_with = "seq")]
    sliders: Vec<V3Slider>,
    #[serde(rename = "burstSliders", deserialize_with = "seq")]
    burst_sliders: Vec<V3BurstSlider>,
    #[serde(rename = "basicBeatmapEvents", deserialize_with = "seq")]
    basic_beatmap_events: Vec<V3BasicEvent>,
    #[serde(rename = "colorBoostBeatmapEvents", deserialize_with = "seq")]
    color_boost_beatmap_events: Vec<V3ColorBoostEvent>,
    #[serde(rename = "lightColorEventBoxGroups", deserialize_with = "seq")]
    light_color_event_box_groups: Vec<V3Group<V3ColorBox>>,
    #[serde(rename = "lightRotationEventBoxGroups", deserialize_with = "seq")]
    light_rotation_event_box_groups: Vec<V3Group<V3RotationBox>>,
    #[serde(rename = "lightTranslationEventBoxGroups", deserialize_with = "seq")]
    light_translation_event_box_groups: Vec<V3Group<V3TranslationBox>>,
    #[serde(rename = "vfxEventBoxGroups", deserialize_with = "seq")]
    vfx_event_box_groups: Vec<V3FxGroup>,
    #[serde(rename = "_fxEventsCollection")]
    fx_events_collection: Option<V3FxCollection>,
    #[serde(rename = "basicEventTypesWithKeywords")]
    keywords: Option<KeywordsV3>,
    #[serde(rename = "useNormalEventsAsCompatibleEvents", deserialize_with = "bool_")]
    use_normal_events_as_compatible_events: bool,

    #[serde(rename = "colorNotesData", deserialize_with = "seq")]
    color_notes_data: Vec<ColorNoteItem>,
    #[serde(rename = "bombNotesData", deserialize_with = "seq")]
    bomb_notes_data: Vec<BombNoteItem>,
    #[serde(rename = "obstaclesData", deserialize_with = "seq")]
    obstacles_data: Vec<ObstacleItem>,
    #[serde(deserialize_with = "seq")]
    arcs: Vec<V4ArcIndex>,
    #[serde(rename = "arcsData", deserialize_with = "seq")]
    arcs_data: Vec<V4ArcData>,
    #[serde(deserialize_with = "seq")]
    chains: Vec<V4ChainIndex>,
    #[serde(rename = "chainsData", deserialize_with = "seq")]
    chains_data: Vec<V4ChainData>,
    #[serde(rename = "spawnRotations", deserialize_with = "seq")]
    spawn_rotations: Vec<BeatIndex>,
    #[serde(rename = "spawnRotationsData", deserialize_with = "seq")]
    spawn_rotations_data: Vec<V4SpawnRotationData>,
    #[serde(rename = "njsEvents", deserialize_with = "seq")]
    njs_events: Vec<BeatIndex>,
    #[serde(rename = "njsEventData", deserialize_with = "seq")]
    njs_event_data: Vec<V4NjsEventData>,

    #[serde(rename = "customData")]
    custom_data: MapCustomData,
}

/// BeatmapSaveDataHelpers.GetVersion; no version = v2.
fn map_version(file: &DifficultyFile) -> (MapVersion, String) {
    let s = file.version.clone().or_else(|| file.v2_version.clone()).unwrap_or_default();
    let major: i32 = s.trim().split('.').next().and_then(|m| m.parse().ok()).unwrap_or(2);
    let v = match major {
        m if m >= 4 => MapVersion::V4,
        3 => MapVersion::V3,
        _ => MapVersion::V2,
    };
    (v, s)
}

/// System.Version compare against 2.5.0 (missing components are -1, so "2.5" < "2.5.0"); unparsable counts as old.
fn v2_before_2_5_0(version: &str) -> bool {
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

fn stable_sort_by_beat<T>(v: &mut [T], beat: impl Fn(&T) -> f32) {
    if v.windows(2).any(|w| beat(&w[1]) < beat(&w[0])) {
        v.sort_by(|a, b| beat(a).partial_cmp(&beat(b)).unwrap_or(std::cmp::Ordering::Equal));
    }
}

/// NoodleExtensions `_fake: true`.
fn v2_fake(custom_data: &Option<RawJson>) -> bool {
    #[derive(Deserialize)]
    struct Fake {
        #[serde(rename = "_fake", default)]
        fake: Option<serde_json::Value>,
    }
    match custom_data {
        Some(raw) if raw.get().contains("\"_fake\"") => {
            serde_json::from_str::<Fake>(raw.get()).ok().and_then(|f| f.fake).and_then(|v| v.as_bool()).unwrap_or(false)
        }
        _ => false,
    }
}

/// Unparsable lists are skipped.
fn parse_list<'a, T: serde::de::DeserializeOwned>(raws: impl Iterator<Item = &'a RawJson>) -> Vec<T> {
    raws.flat_map(|raw| serde_json::from_str::<Vec<T>>(raw.get()).unwrap_or_default()).collect()
}

fn color_note_v3(n: ColorNoteItem, fake: bool) -> Note {
    Note {
        beat: n.b,
        line_index: n.x,
        line_layer: n.y,
        kind: NoteKind::Note,
        color: ColorType::from_raw(n.c),
        cut_direction: n.d,
        angle_offset: n.a,
        rotation: None,
        fake,
        custom_data: n.custom_data,
    }
}

fn bomb_v3(n: BombNoteItem, fake: bool) -> Note {
    Note {
        beat: n.b,
        line_index: n.x,
        line_layer: n.y,
        kind: NoteKind::Bomb,
        color: ColorType::None,
        // NoteData.CreateBombNoteData: NoteCutDirection.None
        cut_direction: 9,
        angle_offset: 0,
        rotation: None,
        fake,
        custom_data: n.custom_data,
    }
}

fn obstacle_v3(o: ObstacleItem, fake: bool) -> Obstacle {
    Obstacle {
        beat: o.b,
        duration: o.d,
        line_index: o.x,
        line_layer: o.y,
        width: o.w,
        height: o.h,
        v2_type: None,
        rotation: None,
        fake,
        custom_data: o.custom_data,
    }
}

fn chain_v3(s: V3BurstSlider, fake: bool) -> Chain {
    Chain {
        color: ColorType::from_raw(s.c),
        beat: s.b,
        line_index: s.x,
        line_layer: s.y,
        cut_direction: s.d,
        tail_beat: s.tb,
        tail_line_index: s.tx,
        tail_line_layer: s.ty,
        slice_count: s.sc,
        squish_amount: s.s,
        rotation: None,
        tail_rotation: None,
        fake,
        custom_data: s.custom_data,
        tail_custom_data: None,
    }
}

fn empty_beatmap(version: MapVersion, version_string: String) -> Beatmap {
    Beatmap {
        version,
        version_string,
        notes: Vec::new(),
        obstacles: Vec::new(),
        arcs: Vec::new(),
        chains: Vec::new(),
        basic_events: Vec::new(),
        color_boost_events: Vec::new(),
        rotation_events: Vec::new(),
        bpm_events: Vec::new(),
        audio_data: None,
        njs_events: Vec::new(),
        light_color_event_box_groups: Vec::new(),
        light_rotation_event_box_groups: Vec::new(),
        light_translation_event_box_groups: Vec::new(),
        fx_event_box_groups: Vec::new(),
        special_event_keywords: Vec::new(),
        use_normal_events_as_compatible_events: false,
        custom_events: Vec::new(),
        custom_data: CustomData::default(),
        lightshow_custom_data: CustomData::default(),
    }
}

pub(super) fn parse(beatmap: &[u8], lightshow: Option<&[u8]>, audio_data: Option<&[u8]>) -> Result<Beatmap, MapError> {
    let file: DifficultyFile = json::parse_json(beatmap)?;
    let (version, version_string) = map_version(&file);
    let mut map = empty_beatmap(version, version_string);
    match version {
        MapVersion::V2 => normalize_v2(file, &mut map),
        MapVersion::V3 => normalize_v3(file, &mut map),
        MapVersion::V4 => {
            normalize_v4(file, &mut map);
            if let Some(ls) = lightshow {
                let ls: LightshowFile = json::parse_json(ls)?;
                normalize_v4_lightshow(ls, &mut map);
            }
            if let Some(ad) = audio_data {
                let ad: AudioDataFile = json::parse_json(ad)?;
                let regions = if !ad.bpm_data.is_empty() {
                    ad.bpm_data.iter().map(|r| BpmRegionSamples { start_sample: r.si, end_sample: r.ei, start_beat: r.sb, end_beat: r.eb }).collect()
                } else {
                    ad.v2_regions.iter().map(|r| BpmRegionSamples { start_sample: r.si, end_sample: r.ei, start_beat: r.sb, end_beat: r.eb }).collect()
                };
                map.audio_data = Some(AudioData { song_frequency: ad.song_frequency, song_sample_count: ad.song_sample_count, regions });
            }
        }
    }
    Ok(map)
}

pub(super) fn load_lightshow(map: &mut Beatmap, lightshow: &[u8]) -> Result<(), MapError> {
    let ls: LightshowFile = json::parse_json(lightshow)?;
    normalize_v4_lightshow(ls, map);
    Ok(())
}

fn normalize_v2(file: DifficultyFile, map: &mut Beatmap) {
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
            cut_direction: if kind == NoteKind::Bomb { 9 } else { n.cut_direction },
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
                if e.value != 0 { e.value as f32 } else { e.float_value }
            } else {
                1.0
            }
        } else {
            e.float_value
        };
        match e.kind {
            5 => map.color_boost_events.push(ColorBoostEvent { beat: e.time, boost: e.value == 1, custom_data: e.custom_data }),
            // BPM changes are never basic events; a zero BPM is skipped
            100 => {
                if float_value != 0.0 && !float_value.is_nan() {
                    map.bpm_events.push(BpmEvent { beat: e.time, bpm: float_value });
                }
            }
            kind => {
                // rotation steps stay basic events too
                if kind == 14 || kind == 15 {
                    map.rotation_events.push(RotationEvent { beat: e.time, rotation: convert::v2_spawn_rotation(e.value) as f32 });
                }
                map.basic_events.push(BasicEvent { beat: e.time, event_type: kind, value: e.value, float_value, custom_data: e.custom_data });
            }
        }
    }

    if let Some(k) = file.v2_keywords {
        map.special_event_keywords = k.keywords.into_iter().map(|k| EventTypesForKeyword { keyword: k.keyword, event_types: k.special_events }).collect();
    }

    let (mut rest, custom_events, fakes) = file.v2_custom_data.into_parts(true);
    // Noodle's fake arrays are v3 only
    rest.entries.extend(fakes);
    map.custom_events = custom_events;
    map.custom_data = rest;
}

fn v3_color_box(b: V3ColorBox) -> LightColorEventBox {
    LightColorEventBox {
        filter: b.f.v3(),
        beat_distribution_param: b.w,
        beat_distribution_type: b.d,
        brightness_distribution_param: b.r,
        brightness_distribution_type: b.t,
        brightness_distribution_affects_first: b.b > 0,
        brightness_distribution_ease: b.i,
        events: b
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

fn normalize_v3(mut file: DifficultyFile, map: &mut Beatmap) {
    let (rest, custom_events, fakes) = std::mem::take(&mut file.custom_data).into_parts(false);
    map.custom_events = custom_events;
    map.custom_data = rest;
    // NoodleExtensions appends the fake arrays to the lists before CustomJSONData sorts them
    let fakes_of = |name: &'static str| fakes.iter().filter(move |(k, _)| k == name).map(|(_, v)| v);
    let fake_color_notes: Vec<ColorNoteItem> = parse_list(fakes_of("fakeColorNotes"));
    let fake_bombs: Vec<BombNoteItem> = parse_list(fakes_of("fakeBombNotes"));
    let fake_obstacles: Vec<ObstacleItem> = parse_list(fakes_of("fakeObstacles"));
    let fake_chains: Vec<V3BurstSlider> = parse_list(fakes_of("fakeBurstSliders"));

    let mut notes: Vec<Note> = file.color_notes.into_iter().map(|n| color_note_v3(n, false)).collect();
    notes.extend(fake_color_notes.into_iter().map(|n| color_note_v3(n, true)));
    stable_sort_by_beat(&mut notes, |n| n.beat);
    let mut bombs: Vec<Note> = file.bomb_notes.into_iter().map(|n| bomb_v3(n, false)).collect();
    bombs.extend(fake_bombs.into_iter().map(|n| bomb_v3(n, true)));
    stable_sort_by_beat(&mut bombs, |n| n.beat);
    notes.append(&mut bombs);
    map.notes = notes;

    let mut obstacles: Vec<Obstacle> = file.obstacles.into_iter().map(|o| obstacle_v3(o, false)).collect();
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

    let mut chains: Vec<Chain> = file.burst_sliders.into_iter().map(|s| chain_v3(s, false)).collect();
    chains.extend(fake_chains.into_iter().map(|s| chain_v3(s, true)));
    stable_sort_by_beat(&mut chains, |c| c.beat);
    map.chains = chains;

    map.bpm_events = file.bpm_events.iter().map(|e| BpmEvent { beat: e.b, bpm: e.m }).collect();
    stable_sort_by_beat(&mut map.bpm_events, |e| e.beat);
    map.rotation_events = file.rotation_events.iter().map(|e| RotationEvent { beat: e.b, rotation: e.r }).collect();
    stable_sort_by_beat(&mut map.rotation_events, |e| e.beat);

    map.basic_events = file
        .basic_beatmap_events
        .into_iter()
        .map(|e| BasicEvent { beat: e.b, event_type: e.et, value: e.i, float_value: e.f, custom_data: e.custom_data })
        .collect();
    stable_sort_by_beat(&mut map.basic_events, |e| e.beat);
    map.color_boost_events =
        file.color_boost_beatmap_events.into_iter().map(|e| ColorBoostEvent { beat: e.b, boost: e.o, custom_data: e.custom_data }).collect();
    stable_sort_by_beat(&mut map.color_boost_events, |e| e.beat);

    map.light_color_event_box_groups = file
        .light_color_event_box_groups
        .into_iter()
        .map(|g| EventBoxGroup { beat: g.b, group_id: g.g, boxes: g.e.into_iter().map(v3_color_box).collect(), custom_data: g.custom_data })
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
                        .map(|e| LightRotationEvent { beat: e.b, use_previous: e.p > 0, ease: e.e, loops: e.l, rotation: e.r, direction: e.o })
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
                    events: b.l.into_iter().map(|e| LightTranslationEvent { beat: e.b, use_previous: e.p > 0, ease: e.e, translation: e.t }).collect(),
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
            let list = if g.t == FX_INT { &fx.int_events } else { &fx.float_events };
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
                                let e = usize::try_from(i).ok().and_then(|i| list.get(i)).copied().unwrap_or_default();
                                FxEvent { beat: e.b, use_previous: e.p > 0, value: e.v, ease: if g.t == FX_INT { 0 } else { e.i } }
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
        map.special_event_keywords = k.d.into_iter().map(|k| EventTypesForKeyword { keyword: k.k, event_types: k.e }).collect();
    }
    map.use_normal_events_as_compatible_events = file.use_normal_events_as_compatible_events;
}

/// The default item when out of range.
fn at<T: Default + Clone>(list: &[T], i: i32) -> T {
    usize::try_from(i).ok().and_then(|i| list.get(i)).cloned().unwrap_or_default()
}

fn normalize_v4(mut file: DifficultyFile, map: &mut Beatmap) {
    for n in &file.color_notes {
        let d = at(&file.color_notes_data, n.i);
        map.notes.push(Note {
            beat: n.b,
            line_index: d.x,
            line_layer: d.y,
            kind: NoteKind::Note,
            color: ColorType::from_raw(d.c),
            cut_direction: d.d,
            angle_offset: d.a,
            rotation: n.r,
            fake: false,
            custom_data: d.custom_data,
        });
    }
    for n in &file.bomb_notes {
        let d = at(&file.bomb_notes_data, n.i);
        map.notes.push(Note {
            beat: n.b,
            line_index: d.x,
            line_layer: d.y,
            kind: NoteKind::Bomb,
            color: ColorType::None,
            cut_direction: 9,
            angle_offset: 0,
            rotation: n.r,
            fake: false,
            custom_data: d.custom_data,
        });
    }
    for o in &file.obstacles {
        let d = at(&file.obstacles_data, o.i);
        map.obstacles.push(Obstacle {
            beat: o.b,
            duration: d.d,
            line_index: d.x,
            line_layer: d.y,
            width: d.w,
            height: d.h,
            v2_type: None,
            rotation: o.r,
            fake: false,
            custom_data: d.custom_data,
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
    map.rotation_events =
        file.spawn_rotations.iter().map(|s| RotationEvent { beat: s.b, rotation: at(&file.spawn_rotations_data, s.i).r }).collect();
    map.njs_events = file
        .njs_events
        .iter()
        .map(|e| {
            let d = at(&file.njs_event_data, e.i);
            NjsEvent { beat: e.b, use_previous: d.p == 1, ease: d.e, delta: d.d }
        })
        .collect();
    // no mod reads v4 customData: Noodle's fake arrays stay raw
    let (mut rest, custom_events, fakes) = std::mem::take(&mut file.custom_data).into_parts(false);
    rest.entries.extend(fakes);
    map.custom_events = custom_events;
    map.custom_data = rest;
}

fn v4_events<T: Default + Copy, E>(list: &[BeatIndex], table: &[T], f: impl Fn(f32, T) -> E) -> Vec<E> {
    list.iter().map(|bi| f(bi.b, at(table, bi.i))).collect()
}

fn normalize_v4_lightshow(ls: LightshowFile, map: &mut Beatmap) {
    // customData can sit on either entry: merged, index entry last
    for bi in ls.basic_events {
        let d = usize::try_from(bi.i).ok().and_then(|i| ls.basic_events_data.get(i));
        let (event_type, value, float_value, data_cd) = d.map_or((0, 0, 0.0, None), |d| (d.t, d.i, d.f, d.custom_data.as_deref()));
        let custom_data = merge_custom_data(data_cd, bi.custom_data);
        map.basic_events.push(BasicEvent { beat: bi.b, event_type, value, float_value, custom_data });
    }
    map.color_boost_events = v4_events(&ls.color_boost_events, &ls.color_boost_events_data, |beat, d| ColorBoostEvent {
        beat,
        boost: d.b == 1,
        custom_data: None,
    });

    let filter = |i: i32| at(&ls.index_filters, i).v4();
    for g in ls.event_box_groups {
        match g.t {
            1 => {
                let boxes = g
                    .e
                    .iter()
                    .map(|eb| {
                        let b = at(&ls.light_color_event_boxes, eb.e);
                        LightColorEventBox {
                            filter: filter(eb.f),
                            beat_distribution_param: b.w,
                            beat_distribution_type: b.d,
                            brightness_distribution_param: b.s,
                            brightness_distribution_type: b.t,
                            brightness_distribution_affects_first: b.b == 1,
                            brightness_distribution_ease: b.e,
                            events: v4_events(&eb.l, &ls.light_color_events, |beat, e| LightColorEvent {
                                beat,
                                use_previous: e.p == 1,
                                ease: e.e,
                                color: e.c,
                                brightness: e.b,
                                strobe_frequency: e.f,
                                strobe_brightness: e.sb,
                                strobe_fade: e.sf == 1,
                            }),
                        }
                    })
                    .collect();
                map.light_color_event_box_groups.push(EventBoxGroup { beat: g.b, group_id: g.g, boxes, custom_data: g.custom_data });
            }
            2 => {
                let boxes = g
                    .e
                    .iter()
                    .map(|eb| {
                        let b = at(&ls.light_rotation_event_boxes, eb.e);
                        LightRotationEventBox {
                            filter: filter(eb.f),
                            beat_distribution_param: b.w,
                            beat_distribution_type: b.d,
                            rotation_distribution_param: b.s,
                            rotation_distribution_type: b.t,
                            rotation_distribution_affects_first: b.b == 1,
                            rotation_distribution_ease: b.e,
                            axis: b.a,
                            flip: b.f == 1,
                            events: v4_events(&eb.l, &ls.light_rotation_events, |beat, e| LightRotationEvent {
                                beat,
                                use_previous: e.p == 1,
                                ease: e.e,
                                loops: e.l,
                                rotation: e.r,
                                direction: e.d,
                            }),
                        }
                    })
                    .collect();
                map.light_rotation_event_box_groups.push(EventBoxGroup { beat: g.b, group_id: g.g, boxes, custom_data: g.custom_data });
            }
            3 => {
                let boxes = g
                    .e
                    .iter()
                    .map(|eb| {
                        let b = at(&ls.light_translation_event_boxes, eb.e);
                        LightTranslationEventBox {
                            filter: filter(eb.f),
                            beat_distribution_param: b.w,
                            beat_distribution_type: b.d,
                            gap_distribution_param: b.s,
                            gap_distribution_type: b.t,
                            gap_distribution_affects_first: b.b == 1,
                            gap_distribution_ease: b.e,
                            axis: b.a,
                            flip: b.f == 1,
                            events: v4_events(&eb.l, &ls.light_translation_events, |beat, e| LightTranslationEvent {
                                beat,
                                use_previous: e.p == 1,
                                ease: e.e,
                                translation: e.t,
                            }),
                        }
                    })
                    .collect();
                map.light_translation_event_box_groups.push(EventBoxGroup { beat: g.b, group_id: g.g, boxes, custom_data: g.custom_data });
            }
            4 => {
                let boxes = g
                    .e
                    .iter()
                    .map(|eb| {
                        let b = at(&ls.fx_event_boxes, eb.e);
                        FxEventBox {
                            filter: filter(eb.f),
                            beat_distribution_param: b.w,
                            beat_distribution_type: b.d,
                            fx_distribution_param: b.s,
                            fx_distribution_type: b.t,
                            fx_distribution_affects_first: b.b == 1,
                            fx_distribution_ease: b.e,
                            events: v4_events(&eb.l, &ls.float_fx_events, |beat, e| FxEvent { beat, use_previous: e.p == 1, value: e.v, ease: e.e }),
                        }
                    })
                    .collect();
                map.fx_event_box_groups.push(FxEventBoxGroup { beat: g.b, group_id: g.g, kind: FX_FLOAT, boxes, custom_data: g.custom_data });
            }
            _ => {}
        }
    }
    if let Some(k) = ls.keywords {
        map.special_event_keywords = k.d.into_iter().map(|k| EventTypesForKeyword { keyword: k.k, event_types: k.e }).collect();
    }
    map.use_normal_events_as_compatible_events = ls.use_normal_events_as_compatible_events;
    map.lightshow_custom_data = CustomData::from_raw(ls.custom_data.as_deref());
}

/// `Object.assign({}, data, index)`.
fn merge_custom_data(data: Option<&serde_json::value::RawValue>, index: Option<RawJson>) -> Option<RawJson> {
    match (data, index) {
        (None, None) => None,
        (Some(d), None) => Some(d.to_owned()),
        (None, Some(i)) => Some(i),
        (Some(d), Some(i)) => {
            let mut a: serde_json::Map<String, serde_json::Value> = serde_json::from_str(d.get()).unwrap_or_default();
            let b: serde_json::Map<String, serde_json::Value> = serde_json::from_str(i.get()).unwrap_or_default();
            a.extend(b);
            serde_json::value::to_raw_value(&a).ok()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_compare() {
        assert!(v2_before_2_5_0(""));
        assert!(v2_before_2_5_0("2.0.0"));
        assert!(v2_before_2_5_0("2.2.0"));
        assert!(v2_before_2_5_0("2.5"));
        assert!(!v2_before_2_5_0("2.5.0"));
        assert!(!v2_before_2_5_0("2.6.0"));
    }

    #[test]
    fn v2_events_split() {
        let json = br#"{"_version":"2.2.0","_notes":[{"_time":2,"_type":1,"_cutDirection":3},{"_time":1,"_type":3},{"_time":1.5,"_type":2}],
            "_obstacles":[{"_time":1,"_type":1,"_duration":2,"_width":1}],
            "_events":[{"_time":0,"_type":100,"_value":140},{"_time":1,"_type":5,"_value":1},{"_time":2,"_type":14,"_value":3},{"_time":3,"_type":1,"_value":1,"_floatValue":0.5}],
            "_customData":{"_customEvents":[{"_time":4,"_type":"AnimateTrack","_data":{"_track":"a"}}],"_environment":[]}}"#;
        let m = Beatmap::parse(json, None, None).unwrap();
        assert_eq!(m.version, MapVersion::V2);
        assert_eq!(m.notes.len(), 2);
        assert_eq!(m.notes[0].kind, NoteKind::Bomb);
        assert_eq!(m.notes[1].color, ColorType::B);
        assert_eq!((m.obstacles[0].line_layer, m.obstacles[0].height), (2, 3));
        assert_eq!(m.bpm_events, vec![BpmEvent { beat: 0.0, bpm: 140.0 }]);
        assert_eq!(m.color_boost_events.len(), 1);
        assert_eq!(m.rotation_events, vec![RotationEvent { beat: 2.0, rotation: -15.0 }]);
        assert_eq!(m.basic_events.len(), 2);
        // pre-2.5.0: every float value is 1
        assert_eq!(m.basic_events[1].float_value, 1.0);
        assert_eq!(m.custom_events.len(), 1);
        assert_eq!(m.custom_events[0].kind, "AnimateTrack");
        assert!(m.custom_data.get("_environment").is_some() && m.custom_data.get("_customEvents").is_none());
    }

    #[test]
    fn v3_fakes_and_boxes() {
        let json = br#"{"version":"3.3.0","colorNotes":[{"b":2,"c":0,"d":1},{"b":1,"c":1}],"bombNotes":[],"obstacles":[],
            "burstSliders":[{"b":1,"sc":4}],
            "lightColorEventBoxGroups":[{"b":1,"g":2,"e":[{"f":{"f":1,"p":1,"r":1},"e":[{"b":0,"i":2,"c":1,"s":1}]}]}],
            "vfxEventBoxGroups":[{"b":1,"g":3,"t":1,"e":[{"l":[1,0]}]}],"_fxEventsCollection":{"_fl":[{"b":0,"v":0.5},{"b":1,"v":1,"i":3}],"_il":[]},
            "customData":{"fakeColorNotes":[{"b":1.5,"c":0}],"customEvents":[{"b":3,"t":"AssignPathAnimation","d":{}}]}}"#;
        let m = Beatmap::parse(json, None, None).unwrap();
        assert_eq!(m.version, MapVersion::V3);
        assert_eq!(m.notes.iter().map(|n| (n.beat, n.fake)).collect::<Vec<_>>(), vec![(1.0, false), (1.5, true), (2.0, false)]);
        assert_eq!(m.cuttable_count(), 2 + 3);
        let ev = m.light_color_event_box_groups[0].boxes[0].events[0];
        assert!(ev.use_previous && ev.ease == -1);
        assert!(m.light_color_event_box_groups[0].boxes[0].filter.reversed);
        let fx = &m.fx_event_box_groups[0].boxes[0].events;
        assert_eq!((fx[0].value, fx[0].ease, fx[1].value), (1.0, 3, 0.5));
        assert_eq!(m.custom_events.len(), 1);
        assert!(m.custom_data.is_empty());
    }

    #[test]
    fn v4_index_tables() {
        let beatmap = br#"{"version":"4.1.0","colorNotes":[{"b":4},{"b":5,"i":1,"r":15}],"colorNotesData":[{"x":2,"y":1,"d":7},{"y":2,"d":4,"c":1}],
            "arcs":[{"hb":4,"tb":5,"ti":1}],"arcsData":[{"m":1,"tm":0.5}],"obstacles":[{"b":3}],"obstaclesData":[{"y":4,"d":0.5,"w":1,"h":3}]}"#;
        let lightshow = br#"{"version":"4.0.0","basicEvents":[{},{"b":2,"i":1}],"basicEventsData":[{"t":4,"i":5,"f":1},{"t":6}],
            "colorBoostEvents":[{"b":1}],"colorBoostEventsData":[{"b":1}],
            "eventBoxGroups":[{"t":1,"b":8,"g":1,"e":[{"f":0,"e":0,"l":[{"b":0.5,"i":0}]}]}],
            "indexFilters":[{"f":2,"p":1,"r":1}],"lightColorEventBoxes":[{"w":1,"d":1,"s":2,"t":2,"b":1,"e":3}],"lightColorEvents":[{"p":0,"e":5,"c":2,"b":0.75}]}"#;
        let audio = br#"{"version":"4.0.0","songFrequency":44100,"bpmData":[{"si":0,"ei":441000,"sb":0,"eb":20}]}"#;
        let m = Beatmap::parse(beatmap, Some(lightshow), Some(audio)).unwrap();
        assert_eq!(m.version, MapVersion::V4);
        assert_eq!((m.notes[0].line_index, m.notes[0].cut_direction, m.notes[0].rotation), (2, 7, None));
        assert_eq!((m.notes[1].color, m.notes[1].rotation), (ColorType::B, Some(15)));
        assert_eq!((m.arcs[0].tail_line_layer, m.arcs[0].tail_control_point_length_multiplier), (2, 0.5));
        assert_eq!(m.obstacles[0].line_layer, 4);
        assert_eq!(m.basic_events.len(), 2);
        assert_eq!((m.basic_events[0].event_type, m.basic_events[0].value), (4, 5));
        assert!(m.color_boost_events[0].boost);
        let b = &m.light_color_event_box_groups[0].boxes[0];
        assert!(b.filter.reversed && b.brightness_distribution_affects_first);
        assert_eq!((b.events[0].beat, b.events[0].ease, b.events[0].color), (0.5, 5, 2));
        assert_eq!(m.audio_data.as_ref().unwrap().regions.len(), 1);
    }
}
