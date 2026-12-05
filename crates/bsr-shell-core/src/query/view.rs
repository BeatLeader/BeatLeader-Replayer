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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ZenWalls {
    /// The game's Zen Mode.
    #[default]
    NoWalls = 0,
    Decor = 1,
    All = 2,
}

impl ZenWalls {
    const ALL: [ZenWalls; 3] = [ZenWalls::NoWalls, ZenWalls::Decor, ZenWalls::All];

    pub fn as_str(self) -> &'static str {
        match self {
            ZenWalls::NoWalls => "none",
            ZenWalls::Decor => "decor",
            ZenWalls::All => "all",
        }
    }

    pub fn from_name(name: &str) -> Option<ZenWalls> {
        ZenWalls::ALL
            .into_iter()
            .find(|walls| walls.as_str() == name)
    }

    pub fn of_setting(value: Option<&str>) -> ZenWalls {
        value.and_then(ZenWalls::from_name).unwrap_or_default()
    }

    pub fn code(self) -> u32 {
        self as u32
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

fn is_on(value: &str) -> bool {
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
    let zen_walls =
        ZenWalls::from_name(&js_trim(params.get("zenWalls").unwrap_or("")).to_lowercase());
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

pub fn hidden_mask(get: &dyn Fn(&str) -> Option<Json>) -> u32 {
    hidden_kinds(get).fold(0, |mask, kind| mask | kind.hidden_bit())
}

pub fn hidden_names(get: &dyn Fn(&str) -> Option<Json>) -> Vec<&'static str> {
    hidden_kinds(get).map(ObjectKind::name).collect()
}
