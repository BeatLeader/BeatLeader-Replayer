use super::Params;
use crate::json::{Json, Object};
use crate::number::js_trim;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectKind {
    Notes,
    Bombs,
    Chains,
    Arcs,
    Walls,
    Decor,
    Sabers,
    Headset,
}

impl ObjectKind {
    pub const ALL: [ObjectKind; 8] = [
        ObjectKind::Notes,
        ObjectKind::Bombs,
        ObjectKind::Chains,
        ObjectKind::Arcs,
        ObjectKind::Walls,
        ObjectKind::Decor,
        ObjectKind::Sabers,
        ObjectKind::Headset,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ObjectKind::Notes => "notes",
            ObjectKind::Bombs => "bombs",
            ObjectKind::Chains => "chains",
            ObjectKind::Arcs => "arcs",
            ObjectKind::Walls => "walls",
            ObjectKind::Decor => "decor",
            ObjectKind::Sabers => "sabers",
            ObjectKind::Headset => "headset",
        }
    }

    pub fn setting_key(self) -> &'static str {
        match self {
            ObjectKind::Notes => "showNotes",
            ObjectKind::Bombs => "showBombs",
            ObjectKind::Chains => "showChains",
            ObjectKind::Arcs => "showArcs",
            ObjectKind::Walls => "showWalls",
            ObjectKind::Decor => "showDecorWalls",
            ObjectKind::Sabers => "showSabers",
            ObjectKind::Headset => "showHeadset",
        }
    }

    pub fn hidden_bit(self) -> u32 {
        match self {
            ObjectKind::Notes => 1,
            ObjectKind::Bombs => 2,
            ObjectKind::Chains => 4,
            ObjectKind::Arcs => 8,
            ObjectKind::Walls => 16,
            ObjectKind::Sabers => 32,
            ObjectKind::Headset => 64,
            ObjectKind::Decor => 128,
        }
    }
}

/// Player::set_hidden_objects' bit for every potentially interactable wall.
pub const INTERACTABLE_WALLS: u32 = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ZenWalls {
    /// The game's Zen Mode.
    #[default]
    NoWalls = 0,
    Decor = 1,
    All = 2,
    NonInteractable = 3,
}

impl ZenWalls {
    const ALL: [ZenWalls; 4] = [
        ZenWalls::NoWalls,
        ZenWalls::Decor,
        ZenWalls::All,
        ZenWalls::NonInteractable,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ZenWalls::NoWalls => "none",
            ZenWalls::Decor => "decor",
            ZenWalls::All => "all",
            ZenWalls::NonInteractable => "nonInteractable",
        }
    }

    pub fn from_name(name: &str) -> Option<ZenWalls> {
        ZenWalls::ALL
            .into_iter()
            .find(|walls| walls.as_str() == name)
    }

    /// A link's spelling: any case.
    pub fn from_link(name: &str) -> Option<ZenWalls> {
        let name = name.to_lowercase();
        ZenWalls::ALL
            .into_iter()
            .find(|walls| walls.as_str().to_lowercase() == name)
    }

    pub fn of_setting(value: Option<&str>) -> ZenWalls {
        value.and_then(ZenWalls::from_name).unwrap_or_default()
    }

    pub fn code(self) -> u32 {
        self as u32
    }
}

/// The lightshowMode setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LightshowMode {
    #[default]
    Full,
    /// The environment alone: no gameplay objects, HUD, hit sounds or hit scores.
    LightshowOnly,
}

impl LightshowMode {
    pub const KEY: &'static str = "lightshowMode";

    pub fn as_str(self) -> &'static str {
        match self {
            LightshowMode::Full => "full",
            LightshowMode::LightshowOnly => "full-lightshow",
        }
    }

    pub fn of_setting(value: Option<&str>) -> LightshowMode {
        if value == Some(LightshowMode::LightshowOnly.as_str()) {
            LightshowMode::LightshowOnly
        } else {
            LightshowMode::Full
        }
    }

    pub fn is_lightshow_only(self) -> bool {
        self == LightshowMode::LightshowOnly
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    pub zen: bool,
    pub zen_walls: Option<ZenWalls>,
    pub hide: Vec<ObjectKind>,
    pub hud: Option<bool>,
    pub stream: bool,
}

pub(super) fn is_on(value: &str) -> bool {
    ["1", "true", "yes", "on"].contains(&js_trim(value).to_lowercase().as_str())
}

pub fn view_of(params: &Params) -> View {
    let names: Vec<String> = params
        .get("hide")
        .unwrap_or("")
        .split(',')
        .map(|name| js_trim(name).to_lowercase())
        .filter(|name| !name.is_empty())
        .collect();
    let all = names.iter().any(|name| name == "all");
    let hide = ObjectKind::ALL
        .into_iter()
        .filter(|kind| all || names.iter().any(|name| name == kind.name()))
        .collect();
    let hud = params
        .get("hud")
        .filter(|hud| !js_trim(hud).is_empty())
        .map(is_on);
    let zen_walls = ZenWalls::from_link(js_trim(params.get("zenWalls").unwrap_or("")));
    View {
        zen: params.get("zen").is_some_and(is_on),
        zen_walls,
        hide,
        hud,
        stream: params.get("stream").is_some_and(is_on),
    }
}

const STREAM_PAGE: [(&str, bool); 5] = [
    ("autoplayOnLoad", true),
    ("loopReplays", true),
    ("orthographicBackEnabled", false),
    ("orthographicRightEnabled", false),
    ("orthographicTopEnabled", false),
];

pub fn view_page(view: &View) -> Object {
    let mut page: Object = ObjectKind::ALL
        .iter()
        .map(|kind| {
            (
                kind.setting_key().to_owned(),
                Json::Bool(!view.hide.contains(kind)),
            )
        })
        .collect();
    if let Some(hud) = view.hud {
        page.push(("showHud".into(), Json::Bool(hud)));
    }
    if let Some(walls) = view.zen_walls {
        page.push(("zenWalls".into(), Json::str(walls.as_str())));
    }
    if view.stream {
        page.extend(
            STREAM_PAGE
                .iter()
                .map(|(key, value)| ((*key).to_owned(), Json::Bool(*value))),
        );
    }
    page
}

fn hidden_kinds(get: &dyn Fn(&str) -> Option<Json>) -> impl Iterator<Item = ObjectKind> + '_ {
    ObjectKind::ALL
        .into_iter()
        .filter(move |kind| get(kind.setting_key()) == Some(Json::Bool(false)))
}

const LIGHTSHOW_HIDDEN: [ObjectKind; 6] = [
    ObjectKind::Notes,
    ObjectKind::Bombs,
    ObjectKind::Chains,
    ObjectKind::Arcs,
    ObjectKind::Sabers,
    ObjectKind::Headset,
];

pub fn hidden_mask(get: &dyn Fn(&str) -> Option<Json>) -> u32 {
    let mask = hidden_kinds(get).fold(0, |mask, kind| mask | kind.hidden_bit());
    let mode = get(LightshowMode::KEY);
    if LightshowMode::of_setting(mode.as_ref().and_then(Json::as_str)).is_lightshow_only() {
        LIGHTSHOW_HIDDEN
            .iter()
            .fold(mask | INTERACTABLE_WALLS, |mask, kind| {
                mask | kind.hidden_bit()
            })
    } else {
        mask
    }
}

pub fn hidden_names(get: &dyn Fn(&str) -> Option<Json>) -> Vec<&'static str> {
    hidden_kinds(get).map(ObjectKind::name).collect()
}
