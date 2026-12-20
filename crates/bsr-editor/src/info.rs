use crate::load::clean;
use crate::model::Raw;
use bsr_format::info::{InfoColorScheme, SchemeColor};
use bsr_format::Info;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Rgba {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    #[serde(default = "one")]
    pub a: f64,
}

fn one() -> f64 {
    1.0
}

fn yes() -> bool {
    true
}

impl From<SchemeColor> for Rgba {
    fn from(c: SchemeColor) -> Rgba {
        Rgba {
            r: clean(c.r),
            g: clean(c.g),
            b: clean(c.b),
            a: c.a.map_or(1.0, clean),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ColorSchemeDoc {
    pub name: String,
    pub use_override: bool,
    #[serde(default = "yes")]
    pub override_notes: bool,
    #[serde(default = "yes")]
    pub override_lights: bool,
    pub saber_a: Rgba,
    pub saber_b: Rgba,
    pub obstacles: Rgba,
    pub environment0: Rgba,
    pub environment1: Rgba,
    pub environment0_boost: Rgba,
    pub environment1_boost: Rgba,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment_w: Option<Rgba>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment_w_boost: Option<Rgba>,
}

impl From<&InfoColorScheme> for ColorSchemeDoc {
    fn from(s: &InfoColorScheme) -> ColorSchemeDoc {
        ColorSchemeDoc {
            name: s.name.clone(),
            use_override: s.use_override,
            override_notes: s.override_notes,
            override_lights: s.override_lights,
            saber_a: s.saber_a.into(),
            saber_b: s.saber_b.into(),
            obstacles: s.obstacles.into(),
            environment0: s.environment0.into(),
            environment1: s.environment1.into(),
            environment0_boost: s.environment0_boost.into(),
            environment1_boost: s.environment1_boost.into(),
            environment_w: s.environment_w.map(Into::into),
            environment_w_boost: s.environment_w_boost.map(Into::into),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DifficultyDoc {
    pub difficulty: String,
    pub rank: i32,
    pub filename: String,
    pub njs: f64,
    pub offset: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_scheme: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lightshow_filename: Option<String>,
    #[serde(default)]
    pub mappers: Vec<String>,
    #[serde(default)]
    pub lighters: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_data: Option<Raw>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetDoc {
    pub characteristic: String,
    pub difficulties: Vec<DifficultyDoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_data: Option<Raw>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InfoDoc {
    pub song_name: String,
    pub song_sub_name: String,
    pub song_author_name: String,
    pub level_author_name: String,
    pub bpm: f64,
    pub shuffle: f64,
    pub shuffle_period: f64,
    pub preview_start_time: f64,
    pub preview_duration: f64,
    pub song_filename: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub song_preview_filename: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_data_filename: Option<String>,
    #[serde(default)]
    pub lufs: f64,
    pub cover_image_filename: String,
    pub environment_name: String,
    pub all_directions_environment_name: String,
    pub environment_names: Vec<String>,
    pub color_schemes: Vec<ColorSchemeDoc>,
    pub sets: Vec<SetDoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_data: Option<Raw>,
}

pub const DIFFICULTY_RANKS: [(&str, i32); 5] = [
    ("Easy", 1),
    ("Normal", 3),
    ("Hard", 5),
    ("Expert", 7),
    ("ExpertPlus", 9),
];

impl InfoDoc {
    pub fn from_info(info: &Info) -> InfoDoc {
        InfoDoc {
            song_name: info.song_name.clone(),
            song_sub_name: info.song_sub_name.clone(),
            song_author_name: info.song_author_name.clone(),
            level_author_name: info.level_author_name.clone(),
            bpm: clean(info.beats_per_minute),
            shuffle: clean(info.shuffle),
            shuffle_period: clean(info.shuffle_period),
            preview_start_time: clean(info.preview_start_time),
            preview_duration: clean(info.preview_duration),
            song_filename: info.song_filename.clone(),
            song_preview_filename: info.song_preview_filename.clone(),
            audio_data_filename: info.audio_data_filename.clone(),
            lufs: clean(info.lufs),
            cover_image_filename: info.cover_image_filename.clone(),
            environment_name: info.environment_name.clone(),
            all_directions_environment_name: info.all_directions_environment_name.clone(),
            environment_names: info.environment_names.clone(),
            color_schemes: info.color_schemes.iter().map(Into::into).collect(),
            sets: info
                .difficulty_sets
                .iter()
                .map(|s| SetDoc {
                    characteristic: s.characteristic.clone(),
                    custom_data: s.custom_data.clone(),
                    difficulties: s
                        .difficulties
                        .iter()
                        .map(|d| DifficultyDoc {
                            difficulty: d.difficulty.clone(),
                            rank: d.difficulty_rank,
                            filename: d.beatmap_filename.clone(),
                            njs: clean(d.note_jump_movement_speed),
                            offset: clean(d.note_jump_start_beat_offset),
                            color_scheme: d.beatmap_color_scheme_idx,
                            environment: d.environment_name_idx,
                            lightshow_filename: d.lightshow_filename.clone(),
                            mappers: d.mappers.clone(),
                            lighters: d.lighters.clone(),
                            custom_data: d.custom_data.clone(),
                        })
                        .collect(),
                })
                .collect(),
            custom_data: info.custom_data.clone(),
        }
    }

    pub fn new_map(song_filename: &str, bpm: f64) -> InfoDoc {
        InfoDoc {
            song_name: String::new(),
            song_sub_name: String::new(),
            song_author_name: String::new(),
            level_author_name: String::new(),
            bpm,
            shuffle: 0.0,
            shuffle_period: 0.5,
            preview_start_time: 12.0,
            preview_duration: 10.0,
            song_filename: song_filename.to_string(),
            song_preview_filename: None,
            audio_data_filename: None,
            lufs: 0.0,
            cover_image_filename: "cover.jpg".to_string(),
            environment_name: "DefaultEnvironment".to_string(),
            all_directions_environment_name: "GlassDesertEnvironment".to_string(),
            environment_names: Vec::new(),
            color_schemes: Vec::new(),
            sets: vec![SetDoc {
                characteristic: "Standard".to_string(),
                custom_data: None,
                difficulties: vec![DifficultyDoc {
                    difficulty: "ExpertPlus".to_string(),
                    rank: 9,
                    filename: "ExpertPlusStandard.dat".to_string(),
                    njs: 18.0,
                    offset: 0.0,
                    color_scheme: None,
                    environment: None,
                    lightshow_filename: None,
                    mappers: Vec::new(),
                    lighters: Vec::new(),
                    custom_data: None,
                }],
            }],
            custom_data: None,
        }
    }

    pub fn find(&self, characteristic: &str, difficulty: &str) -> Option<&DifficultyDoc> {
        self.sets
            .iter()
            .find(|s| s.characteristic == characteristic)?
            .difficulties
            .iter()
            .find(|d| d.difficulty == difficulty)
    }

    pub fn environment_for(&self, characteristic: &str, difficulty: &str) -> &str {
        let index = self
            .find(characteristic, difficulty)
            .and_then(|d| d.environment);
        match index.and_then(|i| self.environment_names.get(i as usize)) {
            Some(name) => name,
            None if characteristic == "360Degree" || characteristic == "90Degree" => {
                &self.all_directions_environment_name
            }
            None => &self.environment_name,
        }
    }
}
