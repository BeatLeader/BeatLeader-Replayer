use bsr_shell_core::json::{parse_or_null, Json};
use bsr_shell_core::loading::{
    self, failure_json, BeatSaverMap, Leaderboard, LoadFailure, MapSources, MAP_NOT_FOUND,
};
use bsr_shell_core::sources::{self, ReplayLayout, REPLAY_HEAD_SIZE};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn watched_url(api: &str, score_id: &str) -> String {
    sources::watched_url(api, score_id)
}

#[wasm_bindgen]
pub fn replay_layout(frames_at: f64, frames_end: f64) -> String {
    ReplayLayout {
        frames_at: frames_at as u64,
        frames_end: frames_end as u64,
        custom_data_at: None,
    }
    .page_json()
    .stringify()
}

#[wasm_bindgen]
pub fn replay_head_size() -> f64 {
    REPLAY_HEAD_SIZE as f64
}

#[wasm_bindgen]
pub fn ready_at(start: f64, now: Option<f64>) -> f64 {
    loading::ready_at(start, now)
}

#[wasm_bindgen]
pub fn map_sources(hash: &str) -> String {
    MapSources::of(hash).page_json().stringify()
}

#[wasm_bindgen]
pub fn map_by_hash_url(api: &str, key: &str) -> String {
    sources::map_by_hash_url(api, key)
}

#[wasm_bindgen]
pub fn lookup_folder(answer: &str) -> Option<String> {
    loading::lookup_folder(&parse_or_null(answer))
}

#[wasm_bindgen]
pub fn beatsaver_key_url(key: &str) -> String {
    sources::beatsaver_by_id(key)
}

#[wasm_bindgen]
pub fn beatsaver_hash_url(hash: &str) -> String {
    sources::beatsaver_by_hash(hash)
}

#[wasm_bindgen]
pub fn leaderboard_url(api: &str, id: &str) -> String {
    sources::leaderboard_url(api, id, 1, 1)
}

#[wasm_bindgen]
pub fn player_score_url(
    api: &str,
    context: &str,
    player: &str,
    hash: &str,
    difficulty: &str,
    mode: &str,
) -> String {
    sources::player_score_url(api, context, player, hash, difficulty, mode)
}

#[wasm_bindgen]
pub fn read_player_score_map(key: &str, answer: &str) -> String {
    match loading::beatsaver_newest_hash(&parse_or_null(answer)) {
        Some(hash) => Json::Obj(vec![("hash".into(), Json::Str(hash))]),
        None => failure_json(&LoadFailure::NoBeatSaverKey(key.to_owned())),
    }
    .stringify()
}

#[wasm_bindgen]
pub fn read_player_score(answer: &str, player: &str, difficulty: &str, mode: &str) -> String {
    match loading::player_score_id(&parse_or_null(answer)) {
        Some(id) => Json::Obj(vec![("id".into(), Json::Str(id))]),
        None => failure_json(&LoadFailure::NoPlayerScore {
            player: player.to_owned(),
            difficulty: difficulty.to_owned(),
            mode: mode.to_owned(),
        }),
    }
    .stringify()
}

#[wasm_bindgen]
pub fn player_score_error(message: &str) -> String {
    loading::player_score_error(message)
}

#[wasm_bindgen]
pub fn read_leaderboard(id: &str, status: u16, answer: &str) -> String {
    match Leaderboard::read(id, status, &parse_or_null(answer)) {
        Ok(leaderboard) => leaderboard.page_json(),
        Err(failure) => failure_json(&failure),
    }
    .stringify()
}

#[wasm_bindgen]
pub fn read_beatsaver_key(key: &str, status: u16, answer: &str) -> String {
    match BeatSaverMap::read_key(key, status, &parse_or_null(answer)) {
        Ok(map) => map.page_json(),
        Err(failure) => failure_json(&failure),
    }
    .stringify()
}

#[wasm_bindgen]
pub fn read_beatsaver_hash(hash: &str, answer: &str) -> String {
    BeatSaverMap::read_hash(hash, &parse_or_null(answer))
        .map_or(Json::Null, |map| map.page_json())
        .stringify()
}

#[wasm_bindgen]
pub fn zip_fallbacks(key: &str, answer: &str) -> Vec<String> {
    loading::zip_fallbacks(key, &parse_or_null(answer))
}

#[wasm_bindgen]
#[derive(Clone, Copy)]
pub enum LoadText {
    NoPlayableDifficulty,
    NoZipMap,
    NotInCustomLevels,
    MapNotFound,
}

#[wasm_bindgen]
pub fn load_text(text: LoadText) -> String {
    match text {
        LoadText::NoPlayableDifficulty => LoadFailure::NoPlayableDifficulty.to_string(),
        LoadText::NoZipMap => LoadFailure::NoZipMap.to_string(),
        LoadText::NotInCustomLevels => LoadFailure::NotInCustomLevels.to_string(),
        LoadText::MapNotFound => MAP_NOT_FOUND.to_owned(),
    }
}

#[wasm_bindgen]
pub fn no_folder_map(folder: &str) -> String {
    LoadFailure::NoFolderMap(folder.to_owned()).to_string()
}

#[wasm_bindgen]
pub fn zip_link_failure(status: Option<u16>, host: &str) -> String {
    match status {
        Some(status) => LoadFailure::ZipLinkStatus(status),
        None => LoadFailure::ZipLinkBlocked {
            host: host.to_owned(),
        },
    }
    .to_string()
}

#[wasm_bindgen]
pub fn preview_failure(message: &str) -> String {
    loading::preview_failure(message)
}

#[wasm_bindgen]
pub fn preview_map_failure(id: &str, message: &str) -> String {
    loading::preview_map_failure(id, message)
}

#[wasm_bindgen]
pub fn replay_map_failure(error: &str) -> String {
    loading::replay_map_failure(error)
}

#[wasm_bindgen]
pub fn replay_failure(error: &str) -> String {
    loading::replay_failure(error)
}
