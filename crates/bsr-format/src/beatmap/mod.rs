//! Difficulty files v2, v3 and v4 in one model: what each version's BeatmapDataLoader (with CustomJSONData's readers
//! for v2/v3) hands the game. Values a mod's converter replaces stay raw (Mapping Extensions keeps out-of-range
//! indices, layers and cut directions); the base game's converters are in [`convert`]. customData stays raw.
//!
//! List order: v2 and v3 lists stable-sorted by beat (CustomJSONData's OrderBy, the v2 loader's sort), v4 file order.

mod load;

pub use load::MapError;

use crate::json::{CustomData, RawJson};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MapVersion {
    V2,
    V3,
    V4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteKind {
    Note,
    Bomb,
}

/// BeatmapTypeConverters.ConvertNoteColorType: 0 A (left), 1 B (right), anything else None. Bombs are None.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorType {
    A,
    B,
    None,
}

impl ColorType {
    pub fn from_raw(v: i32) -> ColorType {
        match v {
            0 => ColorType::A,
            1 => ColorType::B,
            _ => ColorType::None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Note {
    pub beat: f32,
    pub line_index: i32,
    /// Raw; see [`convert::note_line_layer`].
    pub line_layer: i32,
    pub kind: NoteKind,
    pub color: ColorType,
    /// Raw NoteCutDirection (8 any, 9 none; Mapping Extensions 1000..=1360).
    pub cut_direction: i32,
    /// 0 for v2 and bombs.
    pub angle_offset: i32,
    /// v4.1+ `r`; None: from the rotation events.
    pub rotation: Option<i32>,
    /// Noodle fake: v3 `fake*` customData arrays (appended whenever Noodle is installed), v2 `_fake` (read only when
    /// Noodle is active for the map). Fakes spawn but never score.
    pub fake: bool,
    pub custom_data: Option<RawJson>,
}

#[derive(Clone, Debug)]
pub struct Obstacle {
    pub beat: f32,
    pub duration: f32,
    pub line_index: i32,
    /// v3/v4 raw (see [`convert::obstacle_line_layer`]); v2 from the type (top 2, else 0).
    pub line_layer: i32,
    pub width: i32,
    /// v2 from the type (top 3, else 5).
    pub height: i32,
    /// As written (Mapping Extensions encodes height and start in 1000..=4005000).
    pub v2_type: Option<i32>,
    pub rotation: Option<i32>,
    pub fake: bool,
    pub custom_data: Option<RawJson>,
}

#[derive(Clone, Debug)]
pub struct Arc {
    pub color: ColorType,
    pub beat: f32,
    pub line_index: i32,
    pub line_layer: i32,
    pub control_point_length_multiplier: f32,
    pub cut_direction: i32,
    pub tail_beat: f32,
    pub tail_line_index: i32,
    pub tail_line_layer: i32,
    pub tail_control_point_length_multiplier: f32,
    pub tail_cut_direction: i32,
    /// SliderMidAnchorMode: 0 straight, 1 clockwise, 2 counter-clockwise (others straight).
    pub mid_anchor_mode: i32,
    pub rotation: Option<i32>,
    pub tail_rotation: Option<i32>,
    pub fake: bool,
    /// v4: the head note data's customData.
    pub custom_data: Option<RawJson>,
    /// v4 only: the tail note data's customData.
    pub tail_custom_data: Option<RawJson>,
}

/// Burst slider.
#[derive(Clone, Debug)]
pub struct Chain {
    pub color: ColorType,
    pub beat: f32,
    pub line_index: i32,
    pub line_layer: i32,
    pub cut_direction: i32,
    pub tail_beat: f32,
    pub tail_line_index: i32,
    pub tail_line_layer: i32,
    /// Including the head.
    pub slice_count: i32,
    pub squish_amount: f32,
    pub rotation: Option<i32>,
    pub tail_rotation: Option<i32>,
    pub fake: bool,
    /// v4: the head note data's customData.
    pub custom_data: Option<RawJson>,
    /// v4 only: the chain data's customData (Noodle `tailCoordinates`).
    pub tail_custom_data: Option<RawJson>,
}

#[derive(Clone, Debug)]
pub struct BasicEvent {
    pub beat: f32,
    pub event_type: i32,
    pub value: i32,
    /// 1 for every event of v2 files older than 2.5.0 or without a version (CustomJSONData's
    /// ConvertBeatmapSaveDataPreV2_5_0).
    pub float_value: f32,
    pub custom_data: Option<RawJson>,
}

#[derive(Clone, Debug)]
pub struct ColorBoostEvent {
    pub beat: f32,
    pub boost: bool,
    pub custom_data: Option<RawJson>,
}

/// A 90/360 lane rotation step. RotationTimeProcessor ignores the execution time (early/late) and accumulates
/// `(int)rotation` per event.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RotationEvent {
    pub beat: f32,
    pub rotation: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BpmEvent {
    pub beat: f32,
    pub bpm: f32,
}

/// v4 audio data: BPM regions in samples and beats.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioData {
    pub song_frequency: i32,
    pub song_sample_count: i32,
    pub regions: Vec<BpmRegionSamples>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BpmRegionSamples {
    pub start_sample: i32,
    pub end_sample: i32,
    pub start_beat: f32,
    pub end_beat: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NjsEvent {
    pub beat: f32,
    /// Keep the previous event's delta.
    pub use_previous: bool,
    /// Save-data EaseType (-1 none, 0 linear, ...).
    pub ease: i32,
    pub delta: f32,
}

#[derive(Clone, Debug)]
pub struct CustomEvent {
    pub beat: f32,
    pub kind: String,
    pub data: Option<RawJson>,
}

/// Special event types unlocked by an environment keyword.
#[derive(Clone, Debug, PartialEq)]
pub struct EventTypesForKeyword {
    pub keyword: String,
    pub event_types: Vec<i32>,
}

/// Index filter as saved (the lighting runtime converts it: it needs the light group's size). `kind`: 1 division,
/// 2 step and offset; anything else drops the box.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct IndexFilter {
    pub kind: i32,
    pub param0: i32,
    pub param1: i32,
    pub reversed: bool,
    pub chunks: i32,
    /// IndexFilterRandomType flags.
    pub random: i32,
    pub seed: i32,
    pub limit: f32,
    /// IndexFilterLimitAlsoAffectType flags.
    pub limit_also_affects: i32,
}

#[derive(Clone, Debug)]
pub struct EventBoxGroup<B> {
    pub beat: f32,
    pub group_id: i32,
    pub boxes: Vec<B>,
    pub custom_data: Option<RawJson>,
}

/// Distribution types: 1 wave, 2 step (others step).
#[derive(Clone, Debug)]
pub struct LightColorEventBox {
    pub filter: IndexFilter,
    pub beat_distribution_param: f32,
    pub beat_distribution_type: i32,
    pub brightness_distribution_param: f32,
    pub brightness_distribution_type: i32,
    pub brightness_distribution_affects_first: bool,
    pub brightness_distribution_ease: i32,
    pub events: Vec<LightColorEvent>,
}

/// v3 transition `i`: 0 instant (ease none), 1 interpolate (ease linear), 2 extend (use previous).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LightColorEvent {
    pub beat: f32,
    pub use_previous: bool,
    pub ease: i32,
    /// EnvironmentColorType: 0 color 0, 1 color 1, 2 white (others color 0).
    pub color: i32,
    pub brightness: f32,
    pub strobe_frequency: i32,
    pub strobe_brightness: f32,
    pub strobe_fade: bool,
}

#[derive(Clone, Debug)]
pub struct LightRotationEventBox {
    pub filter: IndexFilter,
    pub beat_distribution_param: f32,
    pub beat_distribution_type: i32,
    pub rotation_distribution_param: f32,
    pub rotation_distribution_type: i32,
    pub rotation_distribution_affects_first: bool,
    pub rotation_distribution_ease: i32,
    /// 0 x, 1 y, 2 z.
    pub axis: i32,
    pub flip: bool,
    pub events: Vec<LightRotationEvent>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LightRotationEvent {
    pub beat: f32,
    pub use_previous: bool,
    pub ease: i32,
    pub loops: i32,
    pub rotation: f32,
    /// RotationDirection: 0 automatic, 1 clockwise, 2 counter-clockwise.
    pub direction: i32,
}

#[derive(Clone, Debug)]
pub struct LightTranslationEventBox {
    pub filter: IndexFilter,
    pub beat_distribution_param: f32,
    pub beat_distribution_type: i32,
    pub gap_distribution_param: f32,
    pub gap_distribution_type: i32,
    pub gap_distribution_affects_first: bool,
    pub gap_distribution_ease: i32,
    pub axis: i32,
    pub flip: bool,
    pub events: Vec<LightTranslationEvent>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LightTranslationEvent {
    pub beat: f32,
    pub use_previous: bool,
    pub ease: i32,
    pub translation: f32,
}

/// FxEventType of a v3 vfx group: 0 int, 1 float. v4 FloatFx groups are float.
pub const FX_INT: i32 = 0;
pub const FX_FLOAT: i32 = 1;

#[derive(Clone, Debug)]
pub struct FxEventBoxGroup {
    pub beat: f32,
    pub group_id: i32,
    pub kind: i32,
    pub boxes: Vec<FxEventBox>,
    pub custom_data: Option<RawJson>,
}

#[derive(Clone, Debug)]
pub struct FxEventBox {
    pub filter: IndexFilter,
    pub beat_distribution_param: f32,
    pub beat_distribution_type: i32,
    pub fx_distribution_param: f32,
    pub fx_distribution_type: i32,
    pub fx_distribution_affects_first: bool,
    pub fx_distribution_ease: i32,
    /// v3 `_fl` / `_il` by the group's type.
    pub events: Vec<FxEvent>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FxEvent {
    pub beat: f32,
    pub use_previous: bool,
    pub value: f32,
    /// 0 for int events.
    pub ease: i32,
}

#[derive(Clone, Debug)]
pub struct Beatmap {
    pub version: MapVersion,
    /// Empty when absent.
    pub version_string: String,
    /// v2: notes and bombs in one list. v3/v4: color notes, then bombs.
    pub notes: Vec<Note>,
    pub obstacles: Vec<Obstacle>,
    pub arcs: Vec<Arc>,
    pub chains: Vec<Chain>,
    pub basic_events: Vec<BasicEvent>,
    pub color_boost_events: Vec<ColorBoostEvent>,
    pub rotation_events: Vec<RotationEvent>,
    /// v2/v3 only (v4: `audio_data`).
    pub bpm_events: Vec<BpmEvent>,
    pub audio_data: Option<AudioData>,
    pub njs_events: Vec<NjsEvent>,
    pub light_color_event_box_groups: Vec<EventBoxGroup<LightColorEventBox>>,
    pub light_rotation_event_box_groups: Vec<EventBoxGroup<LightRotationEventBox>>,
    pub light_translation_event_box_groups: Vec<EventBoxGroup<LightTranslationEventBox>>,
    pub fx_event_box_groups: Vec<FxEventBoxGroup>,
    pub special_event_keywords: Vec<EventTypesForKeyword>,
    pub use_normal_events_as_compatible_events: bool,
    pub custom_events: Vec<CustomEvent>,
    /// Without the members moved into typed lists (custom events, Noodle fake arrays).
    pub custom_data: CustomData,
    pub lightshow_custom_data: CustomData,
}

impl Beatmap {
    /// `lightshow` and `audio_data` are used by v4 beatmaps only (the game's v2/v3 loaders never read them).
    pub fn parse(beatmap: &[u8], lightshow: Option<&[u8]>, audio_data: Option<&[u8]>) -> Result<Beatmap, MapError> {
        load::parse(beatmap, lightshow, audio_data)
    }

    /// BeatmapDataLoaderVersion4.LoadLightshow (every version's loader calls it for an environment's default
    /// lightshow): adds its events at their beats on this difficulty's timeline; its color boost events replace ours.
    pub fn load_lightshow(&mut self, lightshow: &[u8]) -> Result<(), MapError> {
        load::load_lightshow(self, lightshow)
    }

    /// BeatmapDataBasicInfo's cuttable scoring objects: color notes and chain links.
    pub fn cuttable_count(&self) -> usize {
        let notes = self.notes.iter().filter(|n| n.kind == NoteKind::Note && !n.fake).count();
        let links: usize = self.chains.iter().filter(|c| !c.fake).map(|c| (c.slice_count - 1).max(0) as usize).sum();
        notes + links
    }
}

/// BeatmapTypeConverters (skipped where Mapping Extensions replaces them).
pub mod convert {
    use super::MapVersion;

    /// ConvertNoteLineLayer: out of 0..=2 is 0.
    pub fn note_line_layer(layer: i32) -> i32 {
        if (0..=2).contains(&layer) {
            layer
        } else {
            0
        }
    }

    /// v3 GetNoteLineLayer (0..=2), v4 ConvertObstacleLineLayer (0..=4), else 0.
    pub fn obstacle_line_layer(version: MapVersion, layer: i32) -> i32 {
        let max = if version == MapVersion::V4 { 4 } else { 2 };
        if (0..=max).contains(&layer) {
            layer
        } else {
            0
        }
    }

    /// ConvertNoteCutDirection: out of 0..=9 is Any (8).
    pub fn cut_direction(dir: i32) -> i32 {
        if (0..=9).contains(&dir) {
            dir
        } else {
            8
        }
    }

    /// RotationTimeProcessor._spawnRotations: v2 event 14/15 value -> degrees.
    pub fn v2_spawn_rotation(value: i32) -> i32 {
        const SPAWN_ROTATIONS: [i32; 8] = [-60, -45, -30, -15, 15, 30, 45, 60];
        if (0..8).contains(&value) {
            SPAWN_ROTATIONS[value as usize]
        } else {
            0
        }
    }
}
