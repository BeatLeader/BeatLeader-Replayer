use bsr_shell_core::json::Json;
use bsr_shell_library::playlist::edit;
use bsr_shell_library::playlist::{self as playlists, Bplist, MapItem, ReplayItem};
use wasm_bindgen::prelude::*;

use crate::{object, optional_text, status};

fn map_item_json(item: &MapItem) -> Json {
    let difficulties = item.difficulties.iter().map(|(name, characteristic)| {
        Json::Obj(object([
            ("name", Json::str(name)),
            ("characteristic", Json::str(characteristic)),
        ]))
    });
    Json::Obj(object([
        ("id", Json::Num(item.id as f64)),
        ("hash", Json::str(&item.hash)),
        ("key", optional_text(item.key.as_deref())),
        ("songName", Json::str(&item.song_name)),
        ("levelAuthorName", Json::str(&item.level_author_name)),
        ("difficulties", Json::Arr(difficulties.collect())),
        ("description", Json::Null),
    ]))
}

fn replay_item_json(item: &ReplayItem) -> Json {
    let player = item.player.as_ref().map_or(Json::Null, |(id, name)| {
        Json::Obj(object([
            ("id", optional_text(id.as_deref())),
            ("name", Json::str(name)),
        ]))
    });
    let leaderboard = object([
        ("id", optional_text(item.leaderboard_id.as_deref())),
        ("songName", Json::str(&item.song_name)),
        ("author", Json::str("")),
        ("mapper", Json::str(&item.mapper)),
        ("coverImage", optional_text(item.cover_image.as_deref())),
        ("difficultyName", Json::str(&item.difficulty)),
        ("modeName", Json::str(&item.mode)),
        ("stars", Json::Null),
    ]);
    let score_id = item
        .score_id
        .as_ref()
        .map_or(Json::Null, |_| Json::Num(item.replay_id));
    Json::Obj(object([
        ("id", Json::Num(item.id as f64)),
        ("fromFile", Json::Bool(true)),
        ("replayType", Json::str(item.replay_type.as_str())),
        ("replayId", Json::Num(item.replay_id)),
        ("scoreId", score_id),
        ("replay", optional_text(item.replay.as_deref())),
        ("hidden", Json::Bool(item.hidden)),
        ("description", optional_text(item.description.as_deref())),
        ("player", player),
        ("leaderboard", Json::Obj(leaderboard)),
    ]))
}

fn local_playlist(
    kind: &str,
    title: &str,
    author: &str,
    description: &str,
    cover: &str,
    items: Vec<Json>,
) -> Json {
    let playlist = object([
        ("id", Json::Null),
        ("local", Json::Bool(true)),
        ("type", Json::str(kind)),
        ("title", Json::str(title)),
        ("author", Json::str(author)),
        ("description", Json::str(description)),
        ("cover", Json::str(cover)),
        ("isPublic", Json::Bool(false)),
        ("role", Json::str("viewer")),
        ("owner", Json::Null),
        ("itemCount", Json::Num(items.len() as f64)),
    ]);
    Json::Obj(object([
        ("playlist", Json::Obj(playlist)),
        ("items", Json::Arr(items)),
    ]))
}

#[wasm_bindgen]
pub fn read_bplist(text: &str, file_name: &str, playlist_id: &js_sys::Function) -> String {
    let parse_id = |url: &str| {
        playlist_id
            .call1(&JsValue::NULL, &JsValue::from_str(url))
            .ok()
            .and_then(|id| id.as_string())
    };
    let answer = match playlists::read_bplist_with(text, file_name, parse_id) {
        Err(error) => Json::Obj(object([("error", Json::Str(error))])),
        Ok(Bplist::Remote(id)) => Json::Obj(object([("id", Json::Str(id))])),
        Ok(Bplist::Local {
            title,
            author,
            description,
            cover,
            items,
        }) => local_playlist(
            "maps",
            &title,
            &author,
            &description,
            &cover,
            items.iter().map(map_item_json).collect(),
        ),
        Ok(Bplist::Replays {
            title,
            author,
            description,
            cover,
            items,
        }) => local_playlist(
            "replays",
            &title,
            &author,
            &description,
            &cover,
            items.iter().map(replay_item_json).collect(),
        ),
    };
    answer.stringify()
}

#[wasm_bindgen]
pub fn website_url(site_host: &str) -> String {
    playlists::website_url(site_host).to_owned()
}

#[wasm_bindgen]
pub fn difficulty_badge(difficulty: &str, mode: &str) -> String {
    let (text, color) = playlists::difficulty_badge(difficulty, mode);
    Json::Arr(vec![Json::Str(text), optional_text(color)]).stringify()
}

#[wasm_bindgen]
pub fn is_guid(id: &str) -> bool {
    edit::is_guid(id)
}

#[wasm_bindgen]
pub fn read_path(playlist: &str) -> String {
    playlists::read_path(playlist)
}

#[wasm_bindgen]
pub fn open_error(status_code: Option<f64>, guid: bool) -> String {
    playlists::open_error(status(status_code), guid).to_owned()
}
