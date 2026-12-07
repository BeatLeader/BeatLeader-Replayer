//! site/src/app/hit-score-configs.svelte.ts's rules: bsr-shell-hud's hsvedit choice (which config plays and its line, the
//! list's rows, a config by its id, the name rules). The page keeps the configs; they cross as JSON.

use bsr_shell_core::json::{self, Json, Object};
use bsr_shell_hud::hsvedit::choice::{self, Choice, Entry, Place, Plays, ServerConfig};
use wasm_bindgen::prelude::*;

use crate::hsv::HsvConfig;

fn parse(text: &str) -> Json {
    json::parse(text).unwrap_or(Json::Null)
}

fn servers(text: &str) -> Vec<ServerConfig> {
    parse(text)
        .as_array()
        .unwrap_or(&[])
        .iter()
        .map(ServerConfig::from_json)
        .collect()
}

fn place_json(out: &mut Object, place: Place) {
    match place {
        Place::Builtin(_) => {}
        Place::Local(i) => out.push(("local".to_owned(), Json::Num(i as f64))),
        Place::Server(i) => out.push(("server".to_owned(), Json::Num(i as f64))),
    }
}

/// What plays: the answer and, for a config of the list, that config.
#[wasm_bindgen]
pub struct HsvPlaying {
    answer: String,
    config: Option<HsvConfig>,
}

#[wasm_bindgen]
impl HsvPlaying {
    /// JSON {plays: "shared", "player", "recorded", "game", "master" or "hsv", label, load: the BeatLeader config to
    /// load or null}.
    pub fn answer(&self) -> String {
        self.answer.clone()
    }

    /// The "hsv" config, once.
    pub fn take_config(&mut self) -> Option<HsvConfig> {
        self.config.take()
    }
}

/// `settings`: {hitScores, applyPlayerSettings, hitScoreConfig}; `shared` / `player`: the names of the page link's and
/// the replay player's configs once loaded and usable; `recorded`: the replay's recorded profile is usable; `local`: the
/// hitScoreConfigs setting; `server`: the BeatLeader configs; `server_configs`: [id, JSON] of those loaded.
#[allow(clippy::too_many_arguments)]
#[wasm_bindgen]
pub fn hsv_playing(
    settings: &str,
    game_view: bool,
    shared: Option<String>,
    player: Option<String>,
    recorded: bool,
    local: &str,
    server: &str,
    server_configs: &str,
) -> HsvPlaying {
    let settings = parse(settings);
    let flag = |key: &str| settings.get(key).is_some_and(Json::truthy);
    let selected = choice::selected_id(settings.get("hitScoreConfig"));
    let local = parse(local);
    let server = servers(server);
    let loaded = parse(server_configs);
    let server_json = |id: &str| {
        loaded
            .as_array()
            .unwrap_or(&[])
            .iter()
            .find_map(|pair| match pair.as_array()? {
                [key, config] if key.to_js_string() == id => Some(config),
                _ => None,
            })
    };
    let playing = choice::playing(&Choice {
        hit_scores: flag("hitScores"),
        apply_player_settings: flag("applyPlayerSettings"),
        game_view,
        shared: shared.as_deref(),
        player: player.as_deref(),
        recorded,
        selected: &selected,
        local: local.as_array().unwrap_or(&[]),
        server: &server,
        server_json: &server_json,
    });
    let (plays, config) = match playing.plays {
        Plays::Shared => ("shared", None),
        Plays::Player => ("player", None),
        Plays::Recorded => ("recorded", None),
        Plays::Game => ("game", None),
        Plays::Classic => ("master", None),
        Plays::Hsv(config) => ("hsv", Some(HsvConfig::new(*config))),
    };
    let answer = Json::Obj(vec![
        ("plays".to_owned(), Json::str(plays)),
        ("label".to_owned(), Json::Str(playing.label)),
        (
            "load".to_owned(),
            playing.load.map_or(Json::Null, Json::Str),
        ),
    ]);
    HsvPlaying {
        answer: answer.stringify(),
        config,
    }
}

/// The configs list: JSON [{id, name, note, tag, local or server: the index}].
#[wasm_bindgen]
pub fn hsv_rows(local: &str, server: &str) -> String {
    let local = parse(local);
    let rows = choice::rows(local.as_array().unwrap_or(&[]), &servers(server));
    let rows = rows.into_iter().map(|row| {
        let mut out = vec![
            ("id".to_owned(), Json::Str(row.id)),
            ("name".to_owned(), Json::Str(row.name)),
            ("note".to_owned(), Json::Str(row.note)),
            ("tag".to_owned(), Json::Str(row.tag)),
        ];
        place_json(&mut out, row.place);
        Json::Obj(out)
    });
    Json::Arr(rows.collect()).stringify()
}

/// The config of `id`: JSON {id, name, kind, note (a built-in's), editable, local or server: the index}; none when the
/// list has none.
#[wasm_bindgen]
pub fn hsv_entry(id: &str, local: &str, server: &str) -> Option<String> {
    let local = parse(local);
    let Entry {
        id,
        name,
        kind,
        note,
        editable,
        place,
    } = choice::entry_of(id, local.as_array().unwrap_or(&[]), &servers(server))?;
    let mut out = vec![
        ("id".to_owned(), Json::Str(id)),
        ("name".to_owned(), Json::Str(name)),
        ("kind".to_owned(), Json::str(kind.as_str())),
    ];
    if let Some(note) = note {
        out.push(("note".to_owned(), Json::str(note)));
    }
    out.push(("editable".to_owned(), Json::Bool(editable)));
    place_json(&mut out, place);
    Some(Json::Obj(out).stringify())
}

/// The list's id of a config of the viewer's own ("local:<id>").
#[wasm_bindgen]
pub fn hsv_local_id(id: &str) -> String {
    choice::local_config_id(id)
}

/// The list's id of a BeatLeader config ("server:<id>").
#[wasm_bindgen]
pub fn hsv_server_id(id: &str) -> String {
    choice::server_config_id(id)
}

/// A new config of the viewer's own.
#[wasm_bindgen]
pub fn hsv_local_name(name: &str) -> String {
    choice::local_name(name)
}

/// The new config dialog's config.
#[wasm_bindgen]
pub fn hsv_new_name(name: &str) -> String {
    choice::new_name(name)
}

/// A config of the viewer's own renamed.
#[wasm_bindgen]
pub fn hsv_clip_name(name: &str) -> String {
    choice::clip_name(name)
}

/// A local config saved as a BeatLeader one.
#[wasm_bindgen]
pub fn hsv_save_name(name: &str) -> String {
    choice::save_name(name)
}

/// A BeatLeader config's new name: JSON {name} or {error}.
#[wasm_bindgen]
pub fn hsv_server_name(name: &str) -> String {
    let (key, value) = match choice::server_name(name) {
        Ok(name) => ("name", name),
        Err(refused) => ("error", refused.to_owned()),
    };
    Json::Obj(vec![(key.to_owned(), Json::Str(value))]).stringify()
}

#[wasm_bindgen]
pub fn hsv_created_message(name: &str, from: &str) -> String {
    choice::created_message(name, from)
}

#[wasm_bindgen]
pub fn hsv_deleted_message(name: &str) -> String {
    choice::deleted_message(name)
}

#[wasm_bindgen]
pub fn hsv_restored_message(name: &str) -> String {
    choice::restored_message(name)
}
