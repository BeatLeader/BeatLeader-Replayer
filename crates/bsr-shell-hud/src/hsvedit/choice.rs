//! The Hit scores tab's configs: built-ins, the viewer's own (the hitScoreConfigs setting: {id, name, config, updated,
//! from}, selected as "local:<id>") and the logged-in viewer's BeatLeader configs ("server:<id>"). Which one plays and
//! the line saying so, the list's rows, a config by its id, the name rules.

use bsr_shell_core::json::Json;
use bsr_shell_core::number::js_trim;

use super::configs::{builtin_json, Builtin, BUILTINS};
use crate::hsv::{self, Config, ConfigState};

pub const CLASSIC: &str = "master";
pub const LOCAL_PREFIX: &str = "local:";
pub const SERVER_PREFIX: &str = "server:";
/// A name's length limit in UTF-16 code units (String.prototype.slice, an input's maxlength).
pub const NAME_UNITS: usize = 64;
pub const NAME_REFUSED: &str = "A name takes 1 to 64 characters.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    /// The game's own flying scores.
    Game,
    /// The classic viewer's look.
    Master,
    Hsv,
}

impl EntryKind {
    pub fn as_str(self) -> &'static str {
        match self {
            EntryKind::Game => "game",
            EntryKind::Master => "master",
            EntryKind::Hsv => "hsv",
        }
    }
}

/// A BeatLeader config of the viewer's (GET /user/hsvconfigs's entry).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerConfig {
    pub id: String,
    pub name: String,
    pub is_public: bool,
    pub selected: bool,
}

impl ServerConfig {
    pub fn from_json(value: &Json) -> ServerConfig {
        let flag = |key: &str| value.get(key).is_some_and(Json::truthy);
        ServerConfig {
            id: js_text(value.get("id")),
            name: js_text(value.get("name")),
            is_public: flag("isPublic"),
            selected: flag("selected"),
        }
    }
}

/// A value as a template literal writes it ("undefined" when missing).
fn js_text(value: Option<&Json>) -> String {
    value.map_or_else(|| "undefined".to_owned(), Json::to_js_string)
}

/// The selected config's id: the hitScoreConfig setting, the Classic look when it is unset or falsy.
pub fn selected_id(setting: Option<&Json>) -> String {
    setting
        .filter(|value| value.truthy())
        .map_or_else(|| CLASSIC.to_owned(), Json::to_js_string)
}

/// The list's id of a config of the viewer's own ("local:<id>").
pub fn local_config_id(id: &str) -> String {
    format!("{LOCAL_PREFIX}{id}")
}

/// The list's id of a BeatLeader config ("server:<id>").
pub fn server_config_id(id: &str) -> String {
    format!("{SERVER_PREFIX}{id}")
}

/// A local config's id in the list ("local:<id>").
pub fn local_id(local: &Json) -> String {
    local_config_id(&js_text(local.get("id")))
}

/// Where a config of the list is: a built-in, the index of the viewer's own or of a BeatLeader one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    Builtin(&'static Builtin),
    Local(usize),
    Server(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub kind: EntryKind,
    pub note: Option<&'static str>,
    pub editable: bool,
    pub place: Place,
}

pub fn entry_of(id: &str, local: &[Json], server: &[ServerConfig]) -> Option<Entry> {
    if let Some(builtin) = BUILTINS.iter().find(|builtin| builtin.id() == id) {
        return Some(Entry {
            id: id.to_owned(),
            name: builtin.name.to_owned(),
            kind: builtin.entry_kind(),
            note: Some(builtin.note),
            editable: false,
            place: Place::Builtin(builtin),
        });
    }
    let (name, place) = if id.starts_with(LOCAL_PREFIX) {
        let index = local.iter().position(|entry| local_id(entry) == id)?;
        (js_text(local[index].get("name")), Place::Local(index))
    } else {
        let server_id = id.strip_prefix(SERVER_PREFIX)?;
        let index = server.iter().position(|info| info.id == server_id)?;
        (server[index].name.clone(), Place::Server(index))
    };
    Some(Entry {
        id: id.to_owned(),
        name,
        kind: EntryKind::Hsv,
        note: None,
        editable: true,
        place,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: String,
    pub name: String,
    pub note: String,
    pub tag: String,
    pub place: Place,
}

/// A viewer's own config's row: its name, its state.
pub fn local_row(index: usize, local: &Json) -> Row {
    let loaded = hsv::load_config(local.get("config").unwrap_or(&Json::Null));
    let tag = if loaded.usable {
        "yours"
    } else if loaded.state == ConfigState::ValidationFailed {
        "invalid"
    } else {
        loaded.state.as_str()
    };
    Row {
        id: local_id(local),
        name: js_text(local.get("name")),
        note: hsv::state_description(loaded.state, loaded.config.as_ref()),
        tag: tag.to_owned(),
        place: Place::Local(index),
    }
}

/// A BeatLeader config's row: public or not, shown on the viewer's replays (★) or not.
pub fn server_row(index: usize, info: &ServerConfig) -> Row {
    let public = if info.is_public { ", public" } else { "" };
    Row {
        id: format!("{SERVER_PREFIX}{}", info.id),
        name: info.name.clone(),
        note: format!("BeatLeader config {}{public}", info.id),
        tag: if info.selected {
            "BeatLeader ★"
        } else {
            "BeatLeader"
        }
        .to_owned(),
        place: Place::Server(index),
    }
}

pub fn builtin_row(builtin: &'static Builtin) -> Row {
    Row {
        id: builtin.id().to_owned(),
        name: builtin.name.to_owned(),
        note: builtin.note.to_owned(),
        tag: "built-in".to_owned(),
        place: Place::Builtin(builtin),
    }
}

/// The list: the built-ins, the viewer's own, the BeatLeader configs.
pub fn rows(local: &[Json], server: &[ServerConfig]) -> Vec<Row> {
    let builtins = BUILTINS.iter().map(builtin_row);
    let own = local
        .iter()
        .enumerate()
        .map(|(i, entry)| local_row(i, entry));
    let theirs = server
        .iter()
        .enumerate()
        .map(|(i, info)| server_row(i, info));
    builtins.chain(own).chain(theirs).collect()
}

/// What decides the look the hit scores play.
pub struct Choice<'a> {
    /// The hitScores setting.
    pub hit_scores: bool,
    /// The applyPlayerSettings setting.
    pub apply_player_settings: bool,
    pub game_view: bool,
    /// The page link's shared config (?hsvConfig=), loaded and usable: its name.
    pub shared: Option<&'a str>,
    /// The replay player's config (their profile's), loaded and usable: its name.
    pub player: Option<&'a str>,
    /// The replay's recorded HitScoreVisualizer profile is usable.
    pub recorded: bool,
    pub selected: &'a str,
    pub local: &'a [Json],
    pub server: &'a [ServerConfig],
    /// A BeatLeader config's JSON once loaded.
    pub server_json: &'a dyn Fn(&str) -> Option<&'a Json>,
}

#[derive(Clone, Debug)]
pub enum Plays {
    Shared,
    Player,
    Recorded,
    Game,
    /// The Classic look: the selected one, or the one an unusable config gives way to.
    Classic,
    Hsv(Box<Config>),
}

#[derive(Clone, Debug)]
pub struct Playing {
    pub plays: Plays,
    /// The line on what plays.
    pub label: String,
    /// The selected BeatLeader config whose JSON is still to load.
    pub load: Option<String>,
}

/// The link's shared config, else the replay player's or the replay's recorded profile (with Apply player's settings,
/// never in the game's view), else the selected one (one that is gone: the Classic look).
pub fn playing(choice: &Choice) -> Playing {
    let apply_player = choice.apply_player_settings && !choice.game_view;
    let (plays, label, load) = if let Some(name) = choice.shared {
        let label = format!("Shared config \"{name}\" (this page's link)");
        (Plays::Shared, label, None)
    } else if let Some(name) = choice.player.filter(|_| apply_player) {
        let label = format!("The replay player's config \"{name}\" (Apply player's settings)");
        (Plays::Player, label, None)
    } else if apply_player && choice.recorded {
        let label = "The replay's recorded HitScoreVisualizer profile".to_owned();
        (Plays::Recorded, label, None)
    } else {
        let entry = entry_of(choice.selected, choice.local, choice.server)
            .or_else(|| entry_of(CLASSIC, choice.local, choice.server))
            .expect("the Classic look is a built-in");
        let json = match entry.place {
            Place::Builtin(builtin) => builtin_json(builtin.id()),
            Place::Local(i) => choice.local[i].get("config").cloned(),
            Place::Server(i) => (choice.server_json)(&choice.server[i].id).cloned(),
        }
        .filter(Json::truthy);
        let load = match entry.place {
            Place::Server(i) if json.is_none() => Some(choice.server[i].id.clone()),
            _ => None,
        };
        let config = json
            .as_ref()
            .filter(|_| entry.kind == EntryKind::Hsv)
            .map(hsv::load_config)
            .filter(|loaded| loaded.usable)
            .and_then(|loaded| loaded.config);
        let suffix = match (entry.kind, &config, &json) {
            (EntryKind::Hsv, None, Some(_)) => " (not usable: the Classic look plays)",
            (EntryKind::Hsv, None, None) => " (loading)",
            _ => "",
        };
        let plays = match (entry.kind, config) {
            (EntryKind::Game, _) => Plays::Game,
            (EntryKind::Hsv, Some(config)) => Plays::Hsv(Box::new(config)),
            _ => Plays::Classic,
        };
        (plays, format!("Playing: {}{suffix}", entry.name), load)
    };
    Playing {
        plays,
        label: if choice.hit_scores {
            label
        } else {
            "Hit scores are off.".to_owned()
        },
        load,
    }
}

/// The first NAME_UNITS UTF-16 code units, as String.prototype.slice keeps them; a pair the cut would split is left out
/// whole (JavaScript keeps its lone first half, which a Rust string can't hold).
pub fn clip_name(name: &str) -> String {
    let mut units = 0;
    let end = name
        .char_indices()
        .find(|(_, c)| {
            units += c.len_utf16();
            units > NAME_UNITS
        })
        .map_or(name.len(), |(at, _)| at);
    name[..end].to_owned()
}

/// A new config of the viewer's own (added, imported, copied).
pub fn local_name(name: &str) -> String {
    let name = clip_name(name);
    if name.is_empty() {
        "Config".to_owned()
    } else {
        name
    }
}

/// The new config dialog's name, as it opens and for an empty one.
pub const NEW_NAME: &str = "My config";

/// A config the new config dialog makes.
pub fn new_name(name: &str) -> String {
    let name = clip_name(js_trim(name));
    if name.is_empty() {
        NEW_NAME.to_owned()
    } else {
        name
    }
}

/// A local config saved as a BeatLeader one.
pub fn save_name(name: &str) -> String {
    local_name(js_trim(name))
}

/// A BeatLeader config's new name: trimmed, 1 to NAME_UNITS long.
pub fn server_name(name: &str) -> Result<String, &'static str> {
    let name = js_trim(name);
    let units = name.encode_utf16().count();
    if (1..=NAME_UNITS).contains(&units) {
        Ok(name.to_owned())
    } else {
        Err(NAME_REFUSED)
    }
}

pub fn created_message(name: &str, from: &str) -> String {
    format!("Created \"{name}\" from {from}.")
}

pub fn deleted_message(name: &str) -> String {
    format!("Deleted \"{name}\".")
}

pub fn restored_message(name: &str) -> String {
    format!("Restored \"{name}\".")
}
