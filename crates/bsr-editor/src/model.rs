use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

pub type Raw = Box<RawValue>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Note,
    Bomb,
    Wall,
    Arc,
    Chain,
    Event,
    Boost,
    Bpm,
    Rotation,
    LightColor,
    LightRotation,
    LightTranslation,
    Fx,
}

impl Kind {
    pub const ALL: [Kind; 13] = [
        Kind::Note,
        Kind::Bomb,
        Kind::Wall,
        Kind::Arc,
        Kind::Chain,
        Kind::Event,
        Kind::Boost,
        Kind::Bpm,
        Kind::Rotation,
        Kind::LightColor,
        Kind::LightRotation,
        Kind::LightTranslation,
        Kind::Fx,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Note => "note",
            Kind::Bomb => "bomb",
            Kind::Wall => "wall",
            Kind::Arc => "arc",
            Kind::Chain => "chain",
            Kind::Event => "event",
            Kind::Boost => "boost",
            Kind::Bpm => "bpm",
            Kind::Rotation => "rotation",
            Kind::LightColor => "lightColor",
            Kind::LightRotation => "lightRotation",
            Kind::LightTranslation => "lightTranslation",
            Kind::Fx => "fx",
        }
    }

    pub fn from_name(name: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.name() == name)
    }
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn is_zero(v: &i32) -> bool {
    *v == 0
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Note {
    pub b: f64,
    pub x: i32,
    pub y: i32,
    pub c: i32,
    pub d: i32,
    #[serde(default)]
    pub a: i32,
    #[serde(default, skip_serializing_if = "is_false")]
    pub fake: bool,
    #[serde(
        rename = "customData",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub custom_data: Option<Raw>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bomb {
    pub b: f64,
    pub x: i32,
    pub y: i32,
    #[serde(default, skip_serializing_if = "is_false")]
    pub fake: bool,
    #[serde(
        rename = "customData",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub custom_data: Option<Raw>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Wall {
    pub b: f64,
    pub x: i32,
    pub y: i32,
    pub d: f64,
    pub w: i32,
    pub h: i32,
    #[serde(default, skip_serializing_if = "is_false")]
    pub fake: bool,
    #[serde(
        rename = "customData",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub custom_data: Option<Raw>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Arc {
    pub c: i32,
    pub b: f64,
    pub x: i32,
    pub y: i32,
    pub d: i32,
    pub mu: f64,
    pub tb: f64,
    pub tx: i32,
    pub ty: i32,
    pub tc: i32,
    pub tmu: f64,
    pub m: i32,
    #[serde(default, skip_serializing_if = "is_false")]
    pub fake: bool,
    #[serde(
        rename = "customData",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub custom_data: Option<Raw>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Chain {
    pub c: i32,
    pub b: f64,
    pub x: i32,
    pub y: i32,
    pub d: i32,
    pub tb: f64,
    pub tx: i32,
    pub ty: i32,
    pub sc: i32,
    pub s: f64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub fake: bool,
    #[serde(
        rename = "customData",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub custom_data: Option<Raw>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BasicEvent {
    pub b: f64,
    pub et: i32,
    pub i: i32,
    pub f: f64,
    #[serde(
        rename = "customData",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub custom_data: Option<Raw>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Boost {
    pub b: f64,
    pub o: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bpm {
    pub b: f64,
    pub m: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Rotation {
    pub b: f64,
    #[serde(default)]
    pub e: i32,
    pub r: f64,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Filter {
    pub f: i32,
    pub p: i32,
    pub t: i32,
    pub r: i32,
    #[serde(default)]
    pub c: i32,
    #[serde(default)]
    pub n: i32,
    #[serde(default)]
    pub s: i32,
    #[serde(default)]
    pub l: f64,
    #[serde(default)]
    pub d: i32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ColorEvent {
    pub b: f64,
    pub i: i32,
    pub c: i32,
    pub s: f64,
    pub f: i32,
    #[serde(default)]
    pub sb: f64,
    #[serde(default)]
    pub sf: i32,
    /// A v4 ease; None = v3's (linear for a transition, none otherwise).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub e: Option<i32>,
}

impl ColorEvent {
    pub fn ease(&self) -> i32 {
        match self.i {
            0 => -1,
            1 => self.e.unwrap_or(0),
            _ => self.e.unwrap_or(-1),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ColorBox {
    pub f: Filter,
    pub w: f64,
    pub d: i32,
    pub r: f64,
    pub t: i32,
    pub b: i32,
    #[serde(default)]
    pub i: i32,
    pub e: Vec<ColorEvent>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RotationEvent {
    pub b: f64,
    pub p: i32,
    pub e: i32,
    pub l: i32,
    pub r: f64,
    pub o: i32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RotationBox {
    pub f: Filter,
    pub w: f64,
    pub d: i32,
    pub s: f64,
    pub t: i32,
    pub b: i32,
    #[serde(default)]
    pub i: i32,
    pub a: i32,
    pub r: i32,
    pub l: Vec<RotationEvent>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TranslationEvent {
    pub b: f64,
    pub p: i32,
    pub e: i32,
    pub t: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TranslationBox {
    pub f: Filter,
    pub w: f64,
    pub d: i32,
    pub s: f64,
    pub t: i32,
    pub b: i32,
    #[serde(default)]
    pub i: i32,
    pub a: i32,
    pub r: i32,
    pub l: Vec<TranslationEvent>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FxEvent {
    pub b: f64,
    pub p: i32,
    #[serde(default)]
    pub i: i32,
    pub v: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FxBox {
    pub f: Filter,
    pub w: f64,
    pub d: i32,
    pub s: f64,
    pub t: i32,
    pub b: i32,
    #[serde(default)]
    pub i: i32,
    pub l: Vec<FxEvent>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Group<B> {
    pub b: f64,
    pub g: i32,
    pub e: Vec<B>,
    #[serde(
        rename = "customData",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub custom_data: Option<Raw>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FxGroup {
    pub b: f64,
    pub g: i32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub t: i32,
    pub e: Vec<FxBox>,
    #[serde(
        rename = "customData",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub custom_data: Option<Raw>,
}

pub trait Item: Clone + Serialize + for<'de> Deserialize<'de> {
    const KIND: Kind;
    fn beat(&self) -> f64;
    fn set_beat(&mut self, beat: f64);
}

macro_rules! item {
    ($t:ty, $kind:expr) => {
        impl Item for $t {
            const KIND: Kind = $kind;
            fn beat(&self) -> f64 {
                self.b
            }
            fn set_beat(&mut self, beat: f64) {
                self.b = beat;
            }
        }
    };
}

item!(Note, Kind::Note);
item!(Bomb, Kind::Bomb);
item!(Wall, Kind::Wall);
item!(BasicEvent, Kind::Event);
item!(Boost, Kind::Boost);
item!(Bpm, Kind::Bpm);
item!(Rotation, Kind::Rotation);
item!(Group<ColorBox>, Kind::LightColor);
item!(Group<RotationBox>, Kind::LightRotation);
item!(Group<TranslationBox>, Kind::LightTranslation);
item!(FxGroup, Kind::Fx);

impl Item for Arc {
    const KIND: Kind = Kind::Arc;
    fn beat(&self) -> f64 {
        self.b
    }
    fn set_beat(&mut self, beat: f64) {
        self.tb += beat - self.b;
        self.b = beat;
    }
}

impl Item for Chain {
    const KIND: Kind = Kind::Chain;
    fn beat(&self) -> f64 {
        self.b
    }
    fn set_beat(&mut self, beat: f64) {
        self.tb += beat - self.b;
        self.b = beat;
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Keyword {
    pub k: String,
    pub e: Vec<i32>,
}

/// v4 only.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct NjsEvent {
    pub b: f64,
    pub p: i32,
    pub e: i32,
    pub d: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CustomEvent {
    pub b: f64,
    pub t: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub d: Option<Raw>,
}
