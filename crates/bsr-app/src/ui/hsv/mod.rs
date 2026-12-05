mod advanced;
mod config_json;
mod configs;
mod controls;
mod displays;
mod lists;
mod server;
mod start;
mod text;
mod visual;

use std::collections::HashMap;

use bsr_shell_core::json::Json;
use bsr_shell_core::settings::Settings;
use bsr_shell_hud::hsvedit as e;

use crate::app::hsv::{ServerView, SERVER_PREFIX};
use crate::ui::hsvpreview::Preview;

const BAD_TYPES: [(&str, &str); 4] = [
    ("All", "Any bad cut"),
    ("WrongDirection", "Wrong direction"),
    ("WrongColor", "Wrong saber"),
    ("Bomb", "Bomb hit"),
];
const NAME_MAX_CHARS: usize = 64;
const DEFAULT_NEW_NAME: &str = "My config";

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum EditorTab {
    #[default]
    Scores,
    Chains,
    Parts,
    Misses,
    Position,
    Advanced,
}

impl EditorTab {
    const ALL: [EditorTab; 6] = [
        Self::Scores,
        Self::Chains,
        Self::Parts,
        Self::Misses,
        Self::Position,
        Self::Advanced,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Scores => "Scores",
            Self::Chains => "Chains",
            Self::Parts => "Score parts",
            Self::Misses => "Misses",
            Self::Position => "Position",
            Self::Advanced => "Advanced",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ImportSource {
    Paste,
    Url,
}

struct Work {
    id: String,
    json: Json,
    stored: Json,
    read_only: bool,
}

struct ChipDrag {
    key: String,
    range: [usize; 2],
    from: egui::Pos2,
    dragging: bool,
    gap: Option<usize>,
}

#[derive(Default)]
pub(super) struct HsvUi {
    preview: Option<Result<Preview, String>>,
    creating: bool,
    new_name: String,
    new_pick: String,
    import_source: Option<ImportSource>,
    import_text: String,
    import_link: String,
    import_pending_serial: Option<u32>,
    work: Option<Work>,
    editor_tab: EditorTab,
    selected_region: HashMap<&'static str, usize>,
    zoom: HashMap<&'static str, bool>,
    chip_selections: HashMap<String, ([usize; 2], String)>,
    selection_field: Option<(String, [usize; 2], String)>,
    focus_edit: bool,
    chip_drag: Option<ChipDrag>,
    boundary_drag: Option<(&'static str, usize, f64)>,
    typed_numbers: HashMap<String, String>,
    name_field: Option<(String, String)>,
    raw_json: Option<(Json, String)>,
    raw_open: bool,
    rules_open: bool,
    pub(super) open_select: Option<String>,
    /// A BeatLeader config being renamed: (id, the name typed).
    server_rename: Option<(String, String)>,
    /// A BeatLeader config to delete once confirmed (id, asked from the configs list).
    server_delete: Option<(String, bool)>,
}

struct ConfigEntry {
    id: String,
    name: String,
    kind: &'static str,
    json: Option<Json>,
    editable: bool,
    server: bool,
}

fn entry(s: &Settings, server: &ServerView, id: &str) -> Option<ConfigEntry> {
    if let Some(b) = e::BUILTINS.iter().find(|b| b.id() == id) {
        return Some(ConfigEntry {
            id: id.to_owned(),
            name: b.name.to_owned(),
            kind: b.kind(),
            json: e::builtin_json(id),
            editable: false,
            server: false,
        });
    }
    if let Some(sid) = id.strip_prefix(SERVER_PREFIX) {
        let info = server.info(sid)?;
        return Some(ConfigEntry {
            id: id.to_owned(),
            name: info.name.clone(),
            kind: "hsv",
            json: server.configs.get(sid).cloned(),
            editable: true,
            server: true,
        });
    }
    let l = id.strip_prefix("local:")?;
    let item = s
        .get("hitScoreConfigs")?
        .as_array()?
        .iter()
        .find(|x| x.get("id").map(Json::to_js_string).as_deref() == Some(l))?
        .clone();
    Some(ConfigEntry {
        id: id.to_owned(),
        name: item.get("name").map(Json::to_js_string).unwrap_or_default(),
        kind: "hsv",
        json: item.get("config").cloned(),
        editable: true,
        server: false,
    })
}

impl HsvUi {
    fn selected(s: &Settings) -> String {
        s.get("hitScoreConfig")
            .filter(|v| v.truthy())
            .map_or_else(|| "master".to_owned(), Json::to_js_string)
    }
}
