use bsr_shell_core::json::{parse_or_null, Json, Object};
use bsr_shell_hud::hsvedit::choice::{self, Choice, Entry, Place, Plays, ServerConfig};
use wasm_bindgen::prelude::*;

use super::hsv::HsvConfig;

fn servers(text: &str) -> Vec<ServerConfig> {
    parse_or_null(text)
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

#[wasm_bindgen]
pub struct HsvPlaying {
    answer: String,
    config: Option<HsvConfig>,
}

#[wasm_bindgen]
impl HsvPlaying {
    pub fn answer(&self) -> String {
        self.answer.clone()
    }

    pub fn take_config(&mut self) -> Option<HsvConfig> {
        self.config.take()
    }
}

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
    let settings = parse_or_null(settings);
    let flag = |key: &str| settings.get(key).is_some_and(Json::truthy);
    let selected = choice::selected_id(settings.get("hitScoreConfig"));
    let local = parse_or_null(local);
    let server = servers(server);
    let loaded = parse_or_null(server_configs);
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

#[wasm_bindgen]
pub fn hsv_rows(local: &str, server: &str) -> String {
    let local = parse_or_null(local);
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

#[wasm_bindgen]
pub fn hsv_entry(id: &str, local: &str, server: &str) -> Option<String> {
    let local = parse_or_null(local);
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

#[wasm_bindgen]
pub fn hsv_local_id(id: &str) -> String {
    choice::local_config_id(id)
}

#[wasm_bindgen]
pub fn hsv_server_id(id: &str) -> String {
    choice::server_config_id(id)
}

#[wasm_bindgen]
pub fn hsv_local_name(name: &str) -> String {
    choice::local_name(name)
}

#[wasm_bindgen]
pub fn hsv_new_name(name: &str) -> String {
    choice::new_name(name)
}

#[wasm_bindgen]
pub fn hsv_clip_name(name: &str) -> String {
    choice::clip_name(name)
}

#[wasm_bindgen]
pub fn hsv_save_name(name: &str) -> String {
    choice::save_name(name)
}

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
