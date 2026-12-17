use bsr_shell_core::json::Json;

use crate::values::is_integer;

pub const MAX_GROUPS: usize = 4;
pub(crate) const LIST_COUNT: usize = 11;

#[derive(Debug)]
pub struct Category {
    pub id: &'static str,
    pub name: &'static str,
    /// The root types of the portal files it takes.
    pub roots: &'static [u32],
    /// Its bit in the portal's parts.
    pub part: u32,
    pub lists: &'static [&'static str],
    pub drawn: bool,
    /// false: left out of the settings (its lists stay in the setup and are saved with it).
    pub shown: bool,
    pub note: Option<&'static str>,
    /// The bsr-ext category id.
    pub ext: u8,
}

pub static CATEGORIES: [Category; 7] = [
    Category {
        id: "sabers",
        name: "Sabers",
        roots: &[0],
        part: 1,
        lists: &["leftSabers", "rightSabers"],
        drawn: true,
        shown: true,
        note: None,
        ext: 0,
    },
    Category {
        id: "notes",
        name: "Notes",
        roots: &[7, 8, 9, 10, 11, 13],
        part: 2,
        lists: &["leftNotes", "rightNotes"],
        drawn: true,
        shown: true,
        note: None,
        ext: 5,
    },
    Category {
        id: "bombs",
        name: "Bombs",
        roots: &[12],
        part: 4,
        lists: &["bombs"],
        drawn: true,
        shown: true,
        note: None,
        ext: 6,
    },
    Category {
        id: "controllers",
        name: "Controllers",
        roots: &[1],
        part: 8,
        lists: &["leftControllers", "rightControllers"],
        drawn: false,
        shown: false,
        note: Some("Replays don't record the controllers."),
        ext: 1,
    },
    Category {
        id: "menu",
        name: "Menu",
        roots: &[4, 5, 6],
        part: 16,
        lists: &["leftMenu", "rightMenu"],
        drawn: false,
        shown: false,
        note: Some("Menu pointers show only in menus and the pause screen."),
        ext: 2,
    },
    Category {
        id: "platform",
        name: "Platform",
        roots: &[2],
        part: 32,
        lists: &["platform"],
        drawn: true,
        shown: true,
        note: None,
        ext: 3,
    },
    Category {
        id: "headset",
        name: "Headset",
        roots: &[3],
        part: 64,
        lists: &["headset"],
        drawn: true,
        shown: true,
        note: Some("Shows in the free camera and mirrors, never in first person."),
        ext: 4,
    },
];

#[derive(Debug)]
pub struct SetupList {
    pub key: &'static str,
    pub category: &'static str,
    pub name: &'static str,
    pub hand: u8,
}

impl SetupList {
    pub fn category(&self) -> &'static Category {
        category_of(self.category).expect("every list has its category")
    }
}

pub static LISTS: [SetupList; LIST_COUNT] = [
    SetupList {
        key: "leftSabers",
        category: "sabers",
        name: "Left saber",
        hand: 0,
    },
    SetupList {
        key: "rightSabers",
        category: "sabers",
        name: "Right saber",
        hand: 1,
    },
    SetupList {
        key: "leftNotes",
        category: "notes",
        name: "Left notes (color A)",
        hand: 0,
    },
    SetupList {
        key: "rightNotes",
        category: "notes",
        name: "Right notes (color B)",
        hand: 1,
    },
    SetupList {
        key: "bombs",
        category: "bombs",
        name: "Bombs",
        hand: 0,
    },
    SetupList {
        key: "leftControllers",
        category: "controllers",
        name: "Left controller",
        hand: 0,
    },
    SetupList {
        key: "rightControllers",
        category: "controllers",
        name: "Right controller",
        hand: 1,
    },
    SetupList {
        key: "leftMenu",
        category: "menu",
        name: "Left menu",
        hand: 0,
    },
    SetupList {
        key: "rightMenu",
        category: "menu",
        name: "Right menu",
        hand: 1,
    },
    SetupList {
        key: "platform",
        category: "platform",
        name: "Platform",
        hand: 0,
    },
    SetupList {
        key: "headset",
        category: "headset",
        name: "Headset",
        hand: 0,
    },
];

pub const TAGS: [(u32, &str); 5] = [
    (1, "Minimal"),
    (2, "For videos"),
    (4, "GPU heavy"),
    (8, "Recreation"),
    (16, "Scenery"),
];
pub const ROOT_NAMES: [&str; 14] = [
    "Saber",
    "Controller",
    "Platform",
    "Headset",
    "Menu pointer",
    "Menu laser",
    "Menu cursor",
    "Note body",
    "Note arrow",
    "Note dot",
    "Chain head",
    "Chain link",
    "Bomb",
    "Chain tail",
];
pub const COLOR_TYPES: [&str; 4] = ["Original", "Hue override", "Hue shift", "Notes color"];
pub const COLOR_SOURCES: [&str; 4] = ["Same hand", "Opposite hand", "Left", "Right"];
pub const NOTES_COLOR: u8 = 3;

/// `field`: a typed value's range; `types`: the color modes that show it (None: all).
#[derive(Debug)]
pub struct Input {
    pub key: &'static str,
    pub label: &'static str,
    pub slider: [f64; 2],
    pub field: [f64; 2],
    pub percent: bool,
    pub types: Option<&'static [u8]>,
}

pub const COLOR_INPUTS: [Input; 5] = [
    Input {
        key: "fakeGlowMultiplier",
        label: "Glow",
        slider: [0.0, 1.0],
        field: [0.0, 2.0],
        percent: true,
        types: None,
    },
    Input {
        key: "hue",
        label: "Hue",
        slider: [0.0, 1.0],
        field: [0.0, 1.0],
        percent: false,
        types: Some(&[1, 2]),
    },
    Input {
        key: "saturation",
        label: "Saturation",
        slider: [0.0, 1.0],
        field: [0.0, 5.0],
        percent: false,
        types: Some(&[1, 2]),
    },
    Input {
        key: "value",
        label: "Value",
        slider: [0.0, 1.0],
        field: [0.0, 1.0],
        percent: false,
        types: Some(&[1, 2]),
    },
    Input {
        key: "hueShiftPerSecond",
        label: "Hue scroll",
        slider: [-1.0, 1.0],
        field: [-2.0, 2.0],
        percent: false,
        types: Some(&[1, 2]),
    },
];

pub const TWEAKS: [(&str, &str); 7] = [
    ("scaleMultiplier", "Scale"),
    ("thicknessMultiplier", "Thickness"),
    ("blurMultiplier", "Motion blur"),
    ("trailLengthMultiplier", "Trail length"),
    ("trailWidthMultiplier", "Tip trail width"),
    ("particlesCountMultiplier", "Particles count"),
    ("distortionMultiplier", "Distortion"),
];
pub const TWEAK_MAX: f64 = 10.0;

const fn tweak(key: &'static str, label: &'static str, slider: [f64; 2], min: f64) -> Input {
    Input {
        key,
        label,
        slider,
        field: [min, TWEAK_MAX],
        percent: true,
        types: None,
    }
}

pub const TWEAK_INPUTS: [Input; 7] = [
    tweak("scaleMultiplier", "Scale", [0.1, 2.0], 0.01),
    tweak("thicknessMultiplier", "Thickness", [0.0, 1.0], 0.0),
    tweak("blurMultiplier", "Motion blur", [0.0, 1.0], 0.0),
    tweak("trailLengthMultiplier", "Trail length", [0.0, 2.0], 0.0),
    tweak("trailWidthMultiplier", "Tip trail width", [0.0, 2.0], 0.0),
    tweak(
        "particlesCountMultiplier",
        "Particles count",
        [0.0, 2.0],
        0.0,
    ),
    tweak("distortionMultiplier", "Distortion", [0.0, 2.0], 0.0),
];

/// A base game effect (the mod's VanillaEffect, in its order) as the mod's preferences show it.
#[derive(Debug)]
pub struct Effect {
    /// BeatLeader's `setup.preferences.effects` key.
    pub key: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// The category whose base game settings list it.
    pub category: &'static str,
    /// The viewer draws it.
    pub drawn: bool,
}

pub(crate) const EFFECT_COUNT: usize = 7;

pub static EFFECTS: [Effect; EFFECT_COUNT] = [
    Effect {
        key: "cutSparks",
        name: "Cut Sparks",
        description: "The sparks and flash where a note is cut",
        category: "notes",
        drawn: true,
    },
    Effect {
        key: "arcSparks",
        name: "Arc Sparks",
        description: "Sparks while a saber follows an arc",
        category: "notes",
        drawn: false,
    },
    Effect {
        key: "bombExplosion",
        name: "Explosion",
        description: "The burst when a saber hits a bomb",
        category: "bombs",
        drawn: true,
    },
    Effect {
        key: "saberClash",
        name: "Clash",
        description: "Sparks where your two sabers touch",
        category: "sabers",
        drawn: false,
    },
    Effect {
        key: "wallSparks",
        name: "Wall Sparks",
        description: "Sparks while a saber cuts through a wall",
        category: "sabers",
        drawn: false,
    },
    Effect {
        key: "floorSparks",
        name: "Floor Sparks",
        description: "Sparks where a saber touches the floor",
        category: "sabers",
        drawn: false,
    },
    Effect {
        key: "burnMarks",
        name: "Burn Marks",
        description: "The lines a saber burns into the floor",
        category: "sabers",
        drawn: false,
    },
];

/// VanillaVisibilityMode's names and the mod's descriptions of them for an effect (Custom shows its visibility).
pub const EFFECT_MODES: [(&str, &str); 4] = [
    ("Auto", "Shown: no preset can replace this effect yet."),
    ("Show", "Always drawn, even under an equipped preset."),
    ("Hide", "Never drawn."),
    ("Custom", ""),
];

/// The category's effects the settings show: those the viewer draws (the others' settings stay in the setup and are
/// saved with it).
pub fn effects_of(category: &str) -> impl Iterator<Item = &'static Effect> + '_ {
    EFFECTS
        .iter()
        .filter(move |effect| effect.drawn && effect.category == category)
}

pub const VISIBILITY_MODES: [&str; 2] = ["Simple", "Advanced"];

pub const VISIBILITY_FLAGS: [(&str, &str); 7] = [
    ("hmd", "Headset view"),
    ("desktop", "Desktop view"),
    ("reflections", "Reflections"),
    ("inGame", "In songs"),
    ("inMenu", "In the menu"),
    ("inVR", "In VR"),
    ("inFPFC", "In FPFC"),
];

/// CameraUtils VisibilityLayer: the layers a visibility override can name.
pub const VISIBILITY_LAYERS: [&str; 32] = [
    "Default",
    "TransparentFX",
    "Ignore raycast",
    "Third person",
    "Water",
    "UI",
    "First person",
    "HMD only",
    "Note",
    "Note debris",
    "Avatar",
    "Obstacle",
    "Saber",
    "Neon light",
    "Environment",
    "Grab pass texture",
    "Cut effect particles",
    "Screen displacement",
    "Desktop only",
    "Non-reflected particles",
    "Environment physics",
    "Always visible",
    "Event",
    "Desktop only and reflected",
    "HMD only and reflected",
    "Fix MR alpha",
    "Always visible and reflected",
    "Don't show in external MR camera",
    "Players place",
    "Skybox",
    "MR foreground clip plane",
    "Reserved",
];

pub fn list_index(key: &str) -> Option<usize> {
    LISTS.iter().position(|list| list.key == key)
}

pub fn list_of(key: &str) -> Option<&'static SetupList> {
    LISTS.iter().find(|list| list.key == key)
}

pub fn category_of(id: &str) -> Option<&'static Category> {
    CATEGORIES.iter().find(|category| category.id == id)
}

pub fn category_of_root(root_type: Option<&Json>) -> Option<&'static Category> {
    match root_type {
        Some(Json::Num(n)) if is_integer(*n) => CATEGORIES
            .iter()
            .find(|category| category.roots.iter().any(|&root| f64::from(root) == *n)),
        _ => None,
    }
}

pub fn parts() -> impl Iterator<Item = (u32, &'static str)> {
    CATEGORIES
        .iter()
        .map(|category| (category.part, category.name))
}
