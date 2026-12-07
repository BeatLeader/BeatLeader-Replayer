//! Names and defaults follow CustomJSONData's v2/v3 deserializers and the v4 save classes (JsonUtility: absent fields
//! are 0).

mod custom_data;
#[cfg(test)]
mod tests;
mod v2;
mod v3;
mod v4;
mod v4_lightshow;

use std::fmt;

use serde::Deserialize;

use super::*;
use crate::json::{
    self, bool_, f32_, i32_, i32_opt, i32_seq, raw_opt, seq, string_, string_opt, CustomData,
    RawJson,
};
use custom_data::MapCustomData;
use v2::{normalize_v2, V2Event, V2KeywordFilters, V2Note, V2Obstacle, V2Slider};
use v3::{
    normalize_v3, V3BasicEvent, V3BpmEvent, V3BurstSlider, V3ColorBoostEvent, V3ColorBox,
    V3FxCollection, V3FxGroup, V3Group, V3RotationBox, V3RotationEvent, V3Slider, V3TranslationBox,
};
use v4::{
    normalize_v4, V4ArcData, V4ArcIndex, V4ChainData, V4ChainIndex, V4NjsEventData,
    V4SpawnRotationData,
};
use v4_lightshow::{normalize_v4_lightshow, LightshowFile};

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
struct AudioDataFile {
    #[serde(
        rename = "songFrequency",
        alias = "_songFrequency",
        deserialize_with = "i32_"
    )]
    song_frequency: i32,
    #[serde(
        rename = "songSampleCount",
        alias = "_songSampleCount",
        deserialize_with = "i32_"
    )]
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
    #[serde(
        rename = "useNormalEventsAsCompatibleEvents",
        deserialize_with = "bool_"
    )]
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
    let version_string = file
        .version
        .clone()
        .or_else(|| file.v2_version.clone())
        .unwrap_or_default();
    let major: i32 = version_string
        .trim()
        .split('.')
        .next()
        .and_then(|m| m.parse().ok())
        .unwrap_or(2);
    let version = match major {
        m if m >= 4 => MapVersion::V4,
        3 => MapVersion::V3,
        _ => MapVersion::V2,
    };
    (version, version_string)
}

fn stable_sort_by_beat<T>(items: &mut [T], beat: impl Fn(&T) -> f32) {
    if items.windows(2).any(|w| beat(&w[1]) < beat(&w[0])) {
        items.sort_by(|a, b| {
            beat(a)
                .partial_cmp(&beat(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    }
}

/// Unparsable lists are skipped.
fn parse_list<'a, T: serde::de::DeserializeOwned>(
    raws: impl Iterator<Item = &'a RawJson>,
) -> Vec<T> {
    raws.flat_map(|raw| serde_json::from_str::<Vec<T>>(raw.get()).unwrap_or_default())
        .collect()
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

pub(super) fn parse(
    beatmap: &[u8],
    lightshow: Option<&[u8]>,
    audio_data: Option<&[u8]>,
) -> Result<Beatmap, MapError> {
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
                    ad.bpm_data
                        .iter()
                        .map(|r| BpmRegionSamples {
                            start_sample: r.si,
                            end_sample: r.ei,
                            start_beat: r.sb,
                            end_beat: r.eb,
                        })
                        .collect()
                } else {
                    ad.v2_regions
                        .iter()
                        .map(|r| BpmRegionSamples {
                            start_sample: r.si,
                            end_sample: r.ei,
                            start_beat: r.sb,
                            end_beat: r.eb,
                        })
                        .collect()
                };
                map.audio_data = Some(AudioData {
                    song_frequency: ad.song_frequency,
                    song_sample_count: ad.song_sample_count,
                    regions,
                });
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

fn at<T: Default + Clone>(list: &[T], i: i32) -> T {
    usize::try_from(i)
        .ok()
        .and_then(|i| list.get(i))
        .cloned()
        .unwrap_or_default()
}

fn v4_events<T: Default + Copy, E>(
    list: &[BeatIndex],
    table: &[T],
    f: impl Fn(f32, T) -> E,
) -> Vec<E> {
    list.iter().map(|bi| f(bi.b, at(table, bi.i))).collect()
}

/// `Object.assign({}, data, index)`.
fn merge_custom_data(
    data: Option<&serde_json::value::RawValue>,
    index: Option<RawJson>,
) -> Option<RawJson> {
    match (data, index) {
        (None, None) => None,
        (Some(d), None) => Some(d.to_owned()),
        (None, Some(i)) => Some(i),
        (Some(d), Some(i)) => {
            let mut a: serde_json::Map<String, serde_json::Value> =
                serde_json::from_str(d.get()).unwrap_or_default();
            let b: serde_json::Map<String, serde_json::Value> =
                serde_json::from_str(i.get()).unwrap_or_default();
            a.extend(b);
            serde_json::value::to_raw_value(&a).ok()
        }
    }
}
