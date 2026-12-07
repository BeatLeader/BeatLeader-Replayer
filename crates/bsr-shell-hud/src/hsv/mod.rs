//! HitScoreVisualizer configs, from HitScoreVisualizer 3.7.4 (github.com/ErisApps/HitScoreVisualizer, MIT License,
//! Copyright (c) 2020 Eris).

mod builtins;
mod judge;
mod load;
mod read;
mod write;

use std::str::FromStr;

pub(crate) use builtins::hsv_vanilla_config;
pub use builtins::{hsv_default_config, master_config};
pub use judge::{judge, off_direction, pick_display, Details};
pub use load::{
    load_config, load_document, state_description, version_state_description, ConfigState, Loaded,
};
pub use read::{lenient_json, read_color};
pub use write::write_config;

const WHITE: [f64; 4] = [1.0; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gameplay {
    Normal,
    ChainHead,
    ChainLink,
    Bomb,
}

impl Gameplay {
    pub fn as_str(self) -> &'static str {
        match self {
            Gameplay::Normal => "normal",
            Gameplay::ChainHead => "chainHead",
            Gameplay::ChainLink => "chainLink",
            Gameplay::Bomb => "bomb",
        }
    }
}

impl FromStr for Gameplay {
    type Err = ();

    fn from_str(name: &str) -> Result<Gameplay, ()> {
        Ok(match name {
            "normal" => Gameplay::Normal,
            "chainHead" => Gameplay::ChainHead,
            "chainLink" => Gameplay::ChainLink,
            "bomb" => Gameplay::Bomb,
            _ => return Err(()),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayMode {
    None,
    Format,
    TextOnly,
    Numeric,
    ScoreOnTop,
    Directions,
}

impl DisplayMode {
    const ALL: [DisplayMode; 6] = [
        DisplayMode::None,
        DisplayMode::Format,
        DisplayMode::TextOnly,
        DisplayMode::Numeric,
        DisplayMode::ScoreOnTop,
        DisplayMode::Directions,
    ];
    const NAMES: [&'static str; 6] = [
        "none",
        "format",
        "textOnly",
        "numeric",
        "scoreOnTop",
        "directions",
    ];

    /// The page's name.
    pub fn as_str(self) -> &'static str {
        DisplayMode::NAMES[self as usize]
    }

    pub(crate) fn hsv_name(self) -> &'static str {
        match self {
            DisplayMode::None => "None",
            DisplayMode::Format => "Format",
            DisplayMode::TextOnly => "TextOnly",
            DisplayMode::Numeric => "Numeric",
            DisplayMode::ScoreOnTop => "ScoreOnTop",
            DisplayMode::Directions => "Directions",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadCutType {
    All,
    WrongDirection,
    WrongColor,
    Bomb,
}

impl BadCutType {
    const ALL: [BadCutType; 4] = [
        BadCutType::All,
        BadCutType::WrongDirection,
        BadCutType::WrongColor,
        BadCutType::Bomb,
    ];
    const NAMES: [&'static str; 4] = ["All", "WrongDirection", "WrongColor", "Bomb"];

    pub fn as_str(self) -> &'static str {
        BadCutType::NAMES[self as usize]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Judgment {
    pub threshold: f64,
    pub text: Option<String>,
    pub color: [f64; 4],
    pub fade: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    pub threshold: f64,
    pub text: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    pub text: Option<String>,
    pub color: [f64; 4],
    pub kind: Option<BadCutType>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub major: f64,
    pub minor: f64,
    pub patch: f64,
    pub display_mode: DisplayMode,
    pub use_fixed_pos: bool,
    pub fixed_pos: [f64; 3],
    pub fixed_position: Option<[f64; 3]>,
    pub target_position_offset: Option<[f64; 3]>,
    pub do_intermediate_updates: bool,
    pub assume_max_post_swing: bool,
    pub judgments: Option<Vec<Judgment>>,
    pub chain_head_judgments: Option<Vec<Judgment>>,
    pub chain_link_display: Option<Display>,
    pub before_cut_angle_judgments: Option<Vec<Segment>>,
    pub accuracy_judgments: Option<Vec<Segment>>,
    pub after_cut_angle_judgments: Option<Vec<Segment>>,
    pub time_dependence_decimal_precision: f64,
    pub time_dependence_decimal_offset: f64,
    pub time_dependence_judgments: Option<Vec<Segment>>,
    pub randomize_bad_cut_displays: bool,
    pub bad_cut_displays: Option<Vec<Display>>,
    pub randomize_miss_displays: bool,
    pub miss_displays: Option<Vec<Display>>,
}

impl Config {
    pub fn version(&self) -> [f64; 3] {
        [self.major, self.minor, self.patch]
    }
}
