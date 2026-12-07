use serde::Deserialize;

use crate::beatmap::MapError;
use crate::json::{
    self, bool_, f32_, i32_, i32_opt, raw_opt, seq, string_, string_opt, string_seq, RawJson,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InfoFormat {
    V2,
    V4,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SchemeColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    /// None when a v2 color omits it: CustomJSONData's ReadAsColor reads 0, SongCore's own parse 1.
    pub a: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InfoColorScheme {
    pub name: String,
    /// v2 `useOverride`: without it the game keeps no scheme for the entry. Always true for v4.
    pub use_override: bool,
    /// Always true for v2.
    pub override_notes: bool,
    pub override_lights: bool,
    pub saber_a: SchemeColor,
    pub saber_b: SchemeColor,
    pub obstacles: SchemeColor,
    pub environment0: SchemeColor,
    pub environment1: SchemeColor,
    pub environment0_boost: SchemeColor,
    pub environment1_boost: SchemeColor,
    /// v2 only, read by SongCore (the game's scheme takes white).
    pub environment_w: Option<SchemeColor>,
    pub environment_w_boost: Option<SchemeColor>,
}

#[derive(Clone, Debug)]
pub struct DifficultyInfo {
    pub difficulty: String,
    /// v4: from the name.
    pub difficulty_rank: i32,
    pub beatmap_filename: String,
    pub lightshow_filename: Option<String>,
    pub note_jump_movement_speed: f32,
    pub note_jump_start_beat_offset: f32,
    /// None when absent (CustomJSONData reads an absent v2 index as 0, the JS player as no scheme).
    pub beatmap_color_scheme_idx: Option<i32>,
    pub environment_name_idx: Option<i32>,
    pub mappers: Vec<String>,
    pub lighters: Vec<String>,
    pub custom_data: Option<RawJson>,
}

#[derive(Clone, Debug)]
pub struct DifficultySet {
    pub characteristic: String,
    pub difficulties: Vec<DifficultyInfo>,
    pub custom_data: Option<RawJson>,
}

#[derive(Clone, Debug)]
pub struct Info {
    pub format: InfoFormat,
    pub version: String,
    pub song_name: String,
    pub song_sub_name: String,
    pub song_author_name: String,
    /// v4: the first mapper of the first difficulty.
    pub level_author_name: String,
    pub beats_per_minute: f32,
    pub song_time_offset: f32,
    pub shuffle: f32,
    pub shuffle_period: f32,
    pub preview_start_time: f32,
    pub preview_duration: f32,
    pub song_filename: String,
    pub song_preview_filename: Option<String>,
    /// 0 for v2.
    pub song_duration: f32,
    pub lufs: f32,
    pub cover_image_filename: String,
    pub audio_data_filename: Option<String>,
    /// v4: `environmentNames[0]`.
    pub environment_name: String,
    /// v4: `environmentNames[1]`.
    pub all_directions_environment_name: String,
    pub environment_names: Vec<String>,
    pub color_schemes: Vec<InfoColorScheme>,
    pub difficulty_sets: Vec<DifficultySet>,
    pub custom_data: Option<RawJson>,
}

/// BeatLeader's chirality modes: the Standard set mirrored.
pub const CHIRALITY_MODES: [&str; 4] = [
    "VerticalStandard",
    "HorizontalStandard",
    "InverseStandard",
    "InvertedStandard",
];

impl Info {
    pub fn parse(bytes: &[u8]) -> Result<Info, MapError> {
        let file: InfoFile = json::parse_json(bytes)?;
        Ok(file.normalize())
    }

    /// The (set, difficulty) a replay plays: the first set listing the pair wins (CustomLevelLoader's TryAdd). A
    /// missing characteristic falls back: chirality modes to Standard, else the first set whose name the requested
    /// one contains. Names compare exactly first, then ignoring case.
    pub fn find_difficulty(
        &self,
        characteristic: &str,
        difficulty: &str,
    ) -> Option<(&DifficultySet, &DifficultyInfo)> {
        let pick = |pred: &dyn Fn(&str) -> bool| -> Option<(&DifficultySet, &DifficultyInfo)> {
            for set in self
                .difficulty_sets
                .iter()
                .filter(|s| pred(&s.characteristic))
            {
                if let Some(d) = set.difficulties.iter().find(|d| d.difficulty == difficulty) {
                    return Some((set, d));
                }
            }
            for set in self
                .difficulty_sets
                .iter()
                .filter(|s| pred(&s.characteristic))
            {
                if let Some(d) = set
                    .difficulties
                    .iter()
                    .find(|d| d.difficulty.eq_ignore_ascii_case(difficulty))
                {
                    return Some((set, d));
                }
            }
            None
        };
        pick(&|c| c == characteristic)
            .or_else(|| pick(&|c| c.eq_ignore_ascii_case(characteristic)))
            .or_else(|| {
                if CHIRALITY_MODES
                    .iter()
                    .any(|m| m.eq_ignore_ascii_case(characteristic))
                {
                    pick(&|c| c == "Standard")
                } else {
                    None
                }
            })
            .or_else(|| {
                let wanted = characteristic.to_ascii_lowercase();
                pick(&|c| !c.is_empty() && wanted.contains(&c.to_ascii_lowercase()))
            })
    }
}

impl DifficultyInfo {
    /// The capabilities Heck's ModuleManager reads. CustomJSONData fills them only for v2 infos, so Chroma / Noodle
    /// stay off for v4-info difficulties in the game.
    pub fn requirements(&self, format: InfoFormat) -> Vec<String> {
        self.capability_list(format, "_requirements")
    }

    pub fn suggestions(&self, format: InfoFormat) -> Vec<String> {
        self.capability_list(format, "_suggestions")
    }

    fn capability_list(&self, format: InfoFormat, key: &str) -> Vec<String> {
        if format != InfoFormat::V2 {
            return Vec::new();
        }
        #[derive(Deserialize)]
        struct L(#[serde(deserialize_with = "string_seq")] Vec<String>);
        json::CustomData::from_raw(self.custom_data.as_deref())
            .parse::<L>(key)
            .map(|l| l.0)
            .unwrap_or_default()
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct V2Color {
    #[serde(deserialize_with = "f32_")]
    r: f32,
    #[serde(deserialize_with = "f32_")]
    g: f32,
    #[serde(deserialize_with = "f32_")]
    b: f32,
    #[serde(deserialize_with = "json::f32_opt")]
    a: Option<f32>,
}

impl V2Color {
    fn color(&self) -> SchemeColor {
        SchemeColor {
            r: self.r,
            g: self.g,
            b: self.b,
            a: self.a,
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct V2ColorSchemeBody {
    #[serde(rename = "colorSchemeId", deserialize_with = "string_")]
    id: String,
    #[serde(rename = "saberAColor")]
    saber_a: V2Color,
    #[serde(rename = "saberBColor")]
    saber_b: V2Color,
    #[serde(rename = "environmentColor0")]
    environment0: V2Color,
    #[serde(rename = "environmentColor1")]
    environment1: V2Color,
    #[serde(rename = "obstaclesColor")]
    obstacles: V2Color,
    #[serde(rename = "environmentColor0Boost")]
    environment0_boost: V2Color,
    #[serde(rename = "environmentColor1Boost")]
    environment1_boost: V2Color,
    #[serde(rename = "environmentColorW")]
    environment_w: Option<V2Color>,
    #[serde(rename = "environmentColorWBoost")]
    environment_w_boost: Option<V2Color>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct V2ColorScheme {
    #[serde(rename = "useOverride", deserialize_with = "bool_")]
    use_override: bool,
    #[serde(rename = "colorScheme")]
    scheme: V2ColorSchemeBody,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct V2Difficulty {
    #[serde(rename = "_difficulty", deserialize_with = "string_")]
    difficulty: String,
    #[serde(rename = "_difficultyRank", deserialize_with = "i32_")]
    rank: i32,
    #[serde(rename = "_beatmapFilename", deserialize_with = "string_")]
    beatmap_filename: String,
    #[serde(rename = "_noteJumpMovementSpeed", deserialize_with = "f32_")]
    njs: f32,
    #[serde(rename = "_noteJumpStartBeatOffset", deserialize_with = "f32_")]
    offset: f32,
    #[serde(rename = "_beatmapColorSchemeIdx", deserialize_with = "i32_opt")]
    color_scheme_idx: Option<i32>,
    #[serde(rename = "_environmentNameIdx", deserialize_with = "i32_opt")]
    environment_name_idx: Option<i32>,
    #[serde(rename = "_customData", deserialize_with = "raw_opt")]
    custom_data: Option<RawJson>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct V2Set {
    #[serde(rename = "_beatmapCharacteristicName", deserialize_with = "string_")]
    characteristic: String,
    #[serde(rename = "_difficultyBeatmaps", deserialize_with = "seq")]
    difficulties: Vec<V2Difficulty>,
    #[serde(rename = "_customData", deserialize_with = "raw_opt")]
    custom_data: Option<RawJson>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct V4Song {
    #[serde(deserialize_with = "string_")]
    title: String,
    #[serde(rename = "subTitle", deserialize_with = "string_")]
    sub_title: String,
    #[serde(deserialize_with = "string_")]
    author: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct V4Audio {
    #[serde(rename = "songFilename", deserialize_with = "string_")]
    song_filename: String,
    #[serde(rename = "songDuration", deserialize_with = "f32_")]
    song_duration: f32,
    #[serde(rename = "audioDataFilename", deserialize_with = "string_opt")]
    audio_data_filename: Option<String>,
    #[serde(deserialize_with = "f32_")]
    bpm: f32,
    #[serde(deserialize_with = "f32_")]
    lufs: f32,
    #[serde(rename = "previewStartTime", deserialize_with = "f32_")]
    preview_start_time: f32,
    #[serde(rename = "previewDuration", deserialize_with = "f32_")]
    preview_duration: f32,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct V4ColorScheme {
    #[serde(rename = "colorSchemeName", deserialize_with = "string_")]
    name: String,
    #[serde(rename = "overrideNotes", deserialize_with = "bool_")]
    override_notes: bool,
    #[serde(rename = "overrideLights", deserialize_with = "bool_")]
    override_lights: bool,
    #[serde(rename = "saberAColor", deserialize_with = "string_opt")]
    saber_a: Option<String>,
    #[serde(rename = "saberBColor", deserialize_with = "string_opt")]
    saber_b: Option<String>,
    #[serde(rename = "obstaclesColor", deserialize_with = "string_opt")]
    obstacles: Option<String>,
    #[serde(rename = "environmentColor0", deserialize_with = "string_opt")]
    environment0: Option<String>,
    #[serde(rename = "environmentColor1", deserialize_with = "string_opt")]
    environment1: Option<String>,
    #[serde(rename = "environmentColor0Boost", deserialize_with = "string_opt")]
    environment0_boost: Option<String>,
    #[serde(rename = "environmentColor1Boost", deserialize_with = "string_opt")]
    environment1_boost: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct V4Authors {
    #[serde(deserialize_with = "string_seq")]
    mappers: Vec<String>,
    #[serde(deserialize_with = "string_seq")]
    lighters: Vec<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct V4Difficulty {
    #[serde(deserialize_with = "string_")]
    characteristic: String,
    #[serde(deserialize_with = "string_")]
    difficulty: String,
    #[serde(rename = "beatmapAuthors")]
    authors: V4Authors,
    #[serde(rename = "environmentNameIdx", deserialize_with = "i32_opt")]
    environment_name_idx: Option<i32>,
    #[serde(rename = "beatmapColorSchemeIdx", deserialize_with = "i32_opt")]
    color_scheme_idx: Option<i32>,
    #[serde(rename = "noteJumpMovementSpeed", deserialize_with = "f32_")]
    njs: f32,
    #[serde(rename = "noteJumpStartBeatOffset", deserialize_with = "f32_")]
    offset: f32,
    #[serde(rename = "lightshowDataFilename", deserialize_with = "string_opt")]
    lightshow_filename: Option<String>,
    #[serde(rename = "beatmapDataFilename", deserialize_with = "string_")]
    beatmap_filename: String,
    #[serde(rename = "customData", deserialize_with = "raw_opt")]
    custom_data: Option<RawJson>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct InfoFile {
    #[serde(deserialize_with = "string_opt")]
    version: Option<String>,
    song: V4Song,
    audio: V4Audio,
    #[serde(rename = "songPreviewFilename", deserialize_with = "string_opt")]
    song_preview_filename: Option<String>,
    #[serde(rename = "coverImageFilename", deserialize_with = "string_")]
    cover_image_filename: String,
    #[serde(rename = "environmentNames", deserialize_with = "string_seq")]
    environment_names: Vec<String>,
    #[serde(rename = "colorSchemes", deserialize_with = "seq")]
    color_schemes: Vec<V4ColorScheme>,
    #[serde(rename = "difficultyBeatmaps", deserialize_with = "seq")]
    difficulty_beatmaps: Vec<V4Difficulty>,
    #[serde(rename = "customData", deserialize_with = "raw_opt")]
    custom_data: Option<RawJson>,

    #[serde(rename = "_version", deserialize_with = "string_opt")]
    v2_version: Option<String>,
    #[serde(rename = "_songName", deserialize_with = "string_")]
    song_name: String,
    #[serde(rename = "_songSubName", deserialize_with = "string_")]
    song_sub_name: String,
    #[serde(rename = "_songAuthorName", deserialize_with = "string_")]
    song_author_name: String,
    #[serde(rename = "_levelAuthorName", deserialize_with = "string_")]
    level_author_name: String,
    #[serde(rename = "_beatsPerMinute", deserialize_with = "f32_")]
    bpm: f32,
    #[serde(rename = "_songTimeOffset", deserialize_with = "f32_")]
    song_time_offset: f32,
    #[serde(rename = "_shuffle", deserialize_with = "f32_")]
    shuffle: f32,
    #[serde(rename = "_shufflePeriod", deserialize_with = "f32_")]
    shuffle_period: f32,
    #[serde(rename = "_previewStartTime", deserialize_with = "f32_")]
    preview_start_time: f32,
    #[serde(rename = "_previewDuration", deserialize_with = "f32_")]
    preview_duration: f32,
    #[serde(rename = "_songFilename", deserialize_with = "string_")]
    song_filename: String,
    #[serde(rename = "_coverImageFilename", deserialize_with = "string_")]
    v2_cover_image_filename: String,
    #[serde(rename = "_environmentName", deserialize_with = "string_")]
    environment_name: String,
    #[serde(rename = "_allDirectionsEnvironmentName", deserialize_with = "string_")]
    all_directions_environment_name: String,
    #[serde(rename = "_environmentNames", deserialize_with = "string_seq")]
    v2_environment_names: Vec<String>,
    #[serde(rename = "_colorSchemes", deserialize_with = "seq")]
    v2_color_schemes: Vec<V2ColorScheme>,
    #[serde(rename = "_difficultyBeatmapSets", deserialize_with = "seq")]
    sets: Vec<V2Set>,
    #[serde(rename = "_customData", deserialize_with = "raw_opt")]
    v2_custom_data: Option<RawJson>,
}

/// ColorExtensions.GetColorFromHtmlString: RRGGBB (alpha 1) or RRGGBBAA; any other length opaque black.
pub(crate) fn html_color(s: Option<&str>) -> SchemeColor {
    let h = s.unwrap_or("");
    let h = h.strip_prefix('#').unwrap_or(h);
    let byte = |i: usize| {
        h.get(i..i + 2)
            .and_then(|b| u8::from_str_radix(b, 16).ok())
            .map_or(0.0, |v| v as f32 / 255.0)
    };
    match h.len() {
        6 => SchemeColor {
            r: byte(0),
            g: byte(2),
            b: byte(4),
            a: Some(1.0),
        },
        8 => SchemeColor {
            r: byte(0),
            g: byte(2),
            b: byte(4),
            a: Some(byte(6)),
        },
        _ => SchemeColor {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: Some(1.0),
        },
    }
}

fn rank_for(difficulty: &str) -> i32 {
    match difficulty {
        "Easy" => 1,
        "Normal" => 3,
        "Hard" => 5,
        "Expert" => 7,
        "ExpertPlus" => 9,
        _ => 1,
    }
}

impl InfoFile {
    fn normalize(self) -> Info {
        // BeatmapSaveDataHelpers.GetVersion: v4 files have `version` "4.x"
        if self
            .version
            .as_deref()
            .is_some_and(|v| v.trim_start().starts_with('4'))
        {
            self.v4()
        } else {
            self.v2()
        }
    }

    fn v4(self) -> Info {
        let mut sets: Vec<DifficultySet> = Vec::new();
        let level_author_name = self
            .difficulty_beatmaps
            .first()
            .and_then(|d| d.authors.mappers.first().cloned())
            .unwrap_or_default();
        for d in self.difficulty_beatmaps {
            let characteristic = if d.characteristic.is_empty() {
                "Standard".to_owned()
            } else {
                d.characteristic.clone()
            };
            let info = DifficultyInfo {
                difficulty_rank: rank_for(&d.difficulty),
                difficulty: d.difficulty,
                beatmap_filename: d.beatmap_filename,
                lightshow_filename: d.lightshow_filename,
                note_jump_movement_speed: d.njs,
                note_jump_start_beat_offset: d.offset,
                beatmap_color_scheme_idx: d.color_scheme_idx,
                environment_name_idx: d.environment_name_idx,
                mappers: d.authors.mappers,
                lighters: d.authors.lighters,
                custom_data: d.custom_data,
            };
            match sets.iter_mut().find(|s| s.characteristic == characteristic) {
                Some(set) => set.difficulties.push(info),
                None => sets.push(DifficultySet {
                    characteristic,
                    difficulties: vec![info],
                    custom_data: None,
                }),
            }
        }
        let color_schemes = self
            .color_schemes
            .iter()
            .map(|c| InfoColorScheme {
                name: c.name.clone(),
                use_override: true,
                override_notes: c.override_notes,
                override_lights: c.override_lights,
                saber_a: html_color(c.saber_a.as_deref()),
                saber_b: html_color(c.saber_b.as_deref()),
                obstacles: html_color(c.obstacles.as_deref()),
                environment0: html_color(c.environment0.as_deref()),
                environment1: html_color(c.environment1.as_deref()),
                environment0_boost: html_color(c.environment0_boost.as_deref()),
                environment1_boost: html_color(c.environment1_boost.as_deref()),
                environment_w: None,
                environment_w_boost: None,
            })
            .collect();
        Info {
            format: InfoFormat::V4,
            version: self.version.unwrap_or_default(),
            song_name: self.song.title,
            song_sub_name: self.song.sub_title,
            song_author_name: self.song.author,
            level_author_name,
            beats_per_minute: self.audio.bpm,
            song_time_offset: 0.0,
            shuffle: 0.0,
            shuffle_period: 0.0,
            preview_start_time: self.audio.preview_start_time,
            preview_duration: self.audio.preview_duration,
            song_filename: self.audio.song_filename,
            song_preview_filename: self.song_preview_filename,
            song_duration: self.audio.song_duration,
            lufs: self.audio.lufs,
            cover_image_filename: self.cover_image_filename,
            audio_data_filename: self.audio.audio_data_filename,
            environment_name: self.environment_names.first().cloned().unwrap_or_default(),
            all_directions_environment_name: self
                .environment_names
                .get(1)
                .cloned()
                .unwrap_or_default(),
            environment_names: self.environment_names,
            color_schemes,
            difficulty_sets: sets,
            custom_data: self.custom_data,
        }
    }

    fn v2(self) -> Info {
        let color_schemes = self
            .v2_color_schemes
            .iter()
            .map(|c| InfoColorScheme {
                name: c.scheme.id.clone(),
                use_override: c.use_override,
                override_notes: true,
                override_lights: true,
                saber_a: c.scheme.saber_a.color(),
                saber_b: c.scheme.saber_b.color(),
                obstacles: c.scheme.obstacles.color(),
                environment0: c.scheme.environment0.color(),
                environment1: c.scheme.environment1.color(),
                environment0_boost: c.scheme.environment0_boost.color(),
                environment1_boost: c.scheme.environment1_boost.color(),
                environment_w: c.scheme.environment_w.as_ref().map(V2Color::color),
                environment_w_boost: c.scheme.environment_w_boost.as_ref().map(V2Color::color),
            })
            .collect();
        let sets = self
            .sets
            .into_iter()
            .map(|s| DifficultySet {
                characteristic: s.characteristic,
                difficulties: s
                    .difficulties
                    .into_iter()
                    .map(|d| DifficultyInfo {
                        difficulty: d.difficulty,
                        difficulty_rank: d.rank,
                        beatmap_filename: d.beatmap_filename,
                        lightshow_filename: None,
                        note_jump_movement_speed: d.njs,
                        note_jump_start_beat_offset: d.offset,
                        beatmap_color_scheme_idx: d.color_scheme_idx,
                        environment_name_idx: d.environment_name_idx,
                        mappers: Vec::new(),
                        lighters: Vec::new(),
                        custom_data: d.custom_data,
                    })
                    .collect(),
                custom_data: s.custom_data,
            })
            .collect();
        Info {
            format: InfoFormat::V2,
            version: self.v2_version.unwrap_or_default(),
            song_name: self.song_name,
            song_sub_name: self.song_sub_name,
            song_author_name: self.song_author_name,
            level_author_name: self.level_author_name,
            beats_per_minute: self.bpm,
            song_time_offset: self.song_time_offset,
            shuffle: self.shuffle,
            shuffle_period: self.shuffle_period,
            preview_start_time: self.preview_start_time,
            preview_duration: self.preview_duration,
            song_filename: self.song_filename,
            song_preview_filename: None,
            song_duration: 0.0,
            lufs: 0.0,
            cover_image_filename: self.v2_cover_image_filename,
            audio_data_filename: None,
            environment_name: self.environment_name,
            all_directions_environment_name: self.all_directions_environment_name,
            environment_names: self.v2_environment_names,
            color_schemes,
            difficulty_sets: sets,
            custom_data: self.v2_custom_data,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v2_info() {
        let json = br#"{"_version":"2.1.0","_songName":"S","_beatsPerMinute":128,"_songFilename":"song.egg","_environmentName":"BigMirrorEnvironment",
            "_colorSchemes":[{"useOverride":true,"colorScheme":{"colorSchemeId":"x","saberAColor":{"r":1,"g":0.5,"b":0}}}],
            "_difficultyBeatmapSets":[{"_beatmapCharacteristicName":"Standard","_difficultyBeatmaps":[
                {"_difficulty":"Expert","_difficultyRank":7,"_beatmapFilename":"ExpertStandard.dat","_noteJumpMovementSpeed":16,
                 "_customData":{"_requirements":["Noodle Extensions"],"_suggestions":["Chroma"]}}]}]}"#;
        let info = Info::parse(json).unwrap();
        assert_eq!(info.format, InfoFormat::V2);
        assert_eq!(info.beats_per_minute, 128.0);
        assert_eq!(
            info.color_schemes[0].saber_a,
            SchemeColor {
                r: 1.0,
                g: 0.5,
                b: 0.0,
                a: None
            }
        );
        let (set, d) = info
            .find_difficulty("HorizontalStandard", "Expert")
            .unwrap();
        assert_eq!(set.characteristic, "Standard");
        assert_eq!(
            d.requirements(info.format),
            vec!["Noodle Extensions".to_owned()]
        );
        assert_eq!(d.suggestions(info.format), vec!["Chroma".to_owned()]);
        assert!(info.find_difficulty("Standard", "Easy").is_none());
    }

    #[test]
    fn v4_info() {
        let json = br##"{"version":"4.0.1","song":{"title":"T","author":"A"},"audio":{"songFilename":"song.egg","audioDataFilename":"AudioData.dat","bpm":148},
            "environmentNames":["GridEnvironment"],"colorSchemes":[{"colorSchemeName":"c","overrideNotes":true,"saberAColor":"#FF000080","saberBColor":"00ff00"}],
            "difficultyBeatmaps":[{"characteristic":"Standard","difficulty":"Hard","beatmapAuthors":{"mappers":["M"]},"beatmapDataFilename":"Hard.beatmap.dat","lightshowDataFilename":"L.dat",
            "customData":{"requirements":["Noodle Extensions"]}}]}"##;
        let info = Info::parse(json).unwrap();
        assert_eq!(info.format, InfoFormat::V4);
        assert_eq!(info.level_author_name, "M");
        assert_eq!(info.environment_name, "GridEnvironment");
        let cs = &info.color_schemes[0];
        assert!(cs.override_notes && !cs.override_lights);
        assert_eq!(cs.saber_a.a, Some(128.0 / 255.0));
        assert_eq!(cs.saber_b.g, 1.0);
        assert_eq!(
            cs.obstacles,
            SchemeColor {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: Some(1.0)
            }
        );
        let (_, d) = info.find_difficulty("Standard", "Hard").unwrap();
        assert_eq!(
            (d.difficulty_rank, d.lightshow_filename.as_deref()),
            (5, Some("L.dat"))
        );
        assert!(d.requirements(info.format).is_empty());
    }
}
