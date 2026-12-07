use bsr_shell_core::json::Json;
use bsr_shell_library::mapsfolder;
use wasm_bindgen::prelude::*;

use crate::{list, object, optional_text, parse};

#[wasm_bindgen]
pub fn classify_folder(name: &str, children: &str) -> String {
    let children: Vec<String> = list(&parse(children))
        .iter()
        .map(Json::to_js_string)
        .collect();
    let children: Vec<&str> = children.iter().map(String::as_str).collect();
    mapsfolder::classify_folder(name, &children)
        .as_str()
        .to_owned()
}

#[wasm_bindgen]
pub fn read_map_info(text: &str) -> String {
    let Some(info) = mapsfolder::parse_info(text) else {
        return "null".into();
    };
    let badges = mapsfolder::badges(&info);
    let sets = info
        .sets
        .iter()
        .map(|set| {
            let difficulties = set
                .difficulties
                .iter()
                .map(|d| {
                    Json::Obj(object([
                        ("difficulty", optional_text(d.difficulty.as_deref())),
                        ("label", optional_text(d.label.as_deref())),
                    ]))
                })
                .collect();
            Json::Obj(object([
                ("characteristic", Json::str(&set.characteristic)),
                ("difficulties", Json::Arr(difficulties)),
            ]))
        })
        .collect();
    Json::Obj(object([
        ("song", Json::str(&info.song)),
        ("sub", Json::str(&info.sub)),
        ("artist", Json::str(&info.artist)),
        ("mapper", Json::str(&info.mapper)),
        ("bpm", Json::Num(info.bpm)),
        ("cover", Json::str(&info.cover)),
        ("songFile", Json::str(&info.song_file)),
        ("environment", Json::str(&info.environment)),
        ("sets", Json::Arr(sets)),
        (
            "badges",
            Json::Obj(object([
                ("characteristic", Json::str(&badges.characteristic)),
                (
                    "list",
                    Json::Arr(badges.list.iter().map(|d| Json::str(d)).collect()),
                ),
                ("others", Json::Num(badges.others as f64)),
            ])),
        ),
    ]))
    .stringify()
}

#[wasm_bindgen]
pub fn map_matches(
    folder: &str,
    song: &str,
    sub: &str,
    artist: &str,
    mapper: &str,
    query: &str,
) -> bool {
    let info = mapsfolder::MapInfo {
        song: song.to_owned(),
        sub: sub.to_owned(),
        artist: artist.to_owned(),
        mapper: mapper.to_owned(),
        bpm: 0.0,
        cover: String::new(),
        song_file: String::new(),
        environment: String::new(),
        sets: Vec::new(),
    };
    mapsfolder::matches_filter(folder, Some(&info), query)
}

#[wasm_bindgen]
pub fn modified_ago(ms: f64, now_ms: f64) -> String {
    mapsfolder::ago(ms, now_ms)
}
