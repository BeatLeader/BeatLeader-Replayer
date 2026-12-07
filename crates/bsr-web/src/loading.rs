//! site/src/app/loader.ts's rules past the first requests (bsr-shell-core's loading): a player's score by the map, a
//! map preview's source (a leaderboard, a BeatSaver key or hash, a zip link), the zips in order and the failures'
//! texts. Answers cross as JSON text; readers answer {failure} with the text a load shows.

use bsr_shell_core::json::{self, Json};
use bsr_shell_core::loading::{
    self, failure_json, BeatSaverMap, Leaderboard, LoadFailure, MapSources, MAP_NOT_FOUND,
};
use bsr_shell_core::sources::{self, ReplayLayout, REPLAY_HEAD_SIZE};
use wasm_bindgen::prelude::*;

fn parse(text: &str) -> Json {
    json::parse(text).unwrap_or(Json::Null)
}

#[wasm_bindgen]
pub fn watched_url(api: &str, score_id: &str) -> String {
    sources::watched_url(api, score_id)
}

/// The layout the replay's head names (its custom data's offset unknown): {framesAt, framesEnd, customDataAt,
/// framesFrom, tailFrom, lead}.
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

/// The head request's length when the score names no offsets.
#[wasm_bindgen]
pub fn replay_head_size() -> f64 {
    REPLAY_HEAD_SIZE as f64
}

/// The song time a streamed replay's frames must reach (`now`: the song's time for a switch staged while it plays).
#[wasm_bindgen]
pub fn ready_at(start: f64, now: Option<f64>) -> f64 {
    loading::ready_at(start, now)
}

/// {key, coverZips} (a 40-character hash) or {zip, coverZips}
#[wasm_bindgen]
pub fn map_sources(hash: &str) -> String {
    MapSources::of(hash).page_json().stringify()
}

#[wasm_bindgen]
pub fn map_by_hash_url(api: &str, key: &str) -> String {
    sources::map_by_hash_url(api, key)
}

/// `answer`: /map/hash/<key>'s JSON (null unless ok). The mirror's folder.
#[wasm_bindgen]
pub fn lookup_folder(answer: &str) -> Option<String> {
    loading::lookup_folder(&parse(answer))
}

#[wasm_bindgen]
pub fn beatsaver_key_url(key: &str) -> String {
    sources::beatsaver_by_id(key)
}

#[wasm_bindgen]
pub fn beatsaver_hash_url(hash: &str) -> String {
    sources::beatsaver_by_hash(hash)
}

/// The map preview's leaderboard (its first page of one score).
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

/// `answer`: /maps/id/<key>'s JSON (null unless ok). {hash} or {failure}
#[wasm_bindgen]
pub fn read_player_score_map(key: &str, answer: &str) -> String {
    match loading::beatsaver_newest_hash(&parse(answer)) {
        Some(hash) => Json::Obj(vec![("hash".into(), Json::Str(hash))]),
        None => failure_json(&LoadFailure::NoBeatSaverKey(key.to_owned())),
    }
    .stringify()
}

/// `answer`: the player's score's JSON (null unless ok). {id} or {failure}
#[wasm_bindgen]
pub fn read_player_score(answer: &str, player: &str, difficulty: &str, mode: &str) -> String {
    match loading::player_score_id(&parse(answer)) {
        Some(id) => Json::Obj(vec![("id".into(), Json::Str(id))]),
        None => failure_json(&LoadFailure::NoPlayerScore {
            player: player.to_owned(),
            difficulty: difficulty.to_owned(),
            mode: mode.to_owned(),
        }),
    }
    .stringify()
}

/// The player's score's request threw `message`.
#[wasm_bindgen]
pub fn player_score_error(message: &str) -> String {
    loading::player_score_error(message)
}

/// `answer`: JSON (null unless ok). {failure} or {hash, mapFolderUrl (absent: unknown), song, mapper, difficulty:
/// {difficulty, mode} | null, sets: [...] | null}
#[wasm_bindgen]
pub fn read_leaderboard(id: &str, status: u16, answer: &str) -> String {
    match Leaderboard::read(id, status, &parse(answer)) {
        Ok(leaderboard) => leaderboard.page_json(),
        Err(failure) => failure_json(&failure),
    }
    .stringify()
}

/// `answer`: /maps/id/<key>'s JSON (null unless ok). {failure} or {hash, sets, song, mapper}
#[wasm_bindgen]
pub fn read_beatsaver_key(key: &str, status: u16, answer: &str) -> String {
    match BeatSaverMap::read_key(key, status, &parse(answer)) {
        Ok(map) => map.page_json(),
        Err(failure) => failure_json(&failure),
    }
    .stringify()
}

/// `answer`: /maps/hash/<hash>'s JSON (null unless ok). {hash, sets, song, mapper} of that version, or null.
#[wasm_bindgen]
pub fn read_beatsaver_hash(hash: &str, answer: &str) -> String {
    BeatSaverMap::read_hash(hash, &parse(answer))
        .map_or(Json::Null, |map| map.page_json())
        .stringify()
}

/// A 40-character `key`'s zips in the order they are tried, by BeatSaver's /maps/hash/<key> answer (null when it
/// failed).
#[wasm_bindgen]
pub fn zip_fallbacks(key: &str, answer: &str) -> Vec<String> {
    loading::zip_fallbacks(key, &parse(answer))
}

/// The fixed texts of a failed load.
#[wasm_bindgen]
#[derive(Clone, Copy)]
pub enum LoadText {
    NoPlayableDifficulty,
    NoZipMap,
    NotInCustomLevels,
    /// Every zip of the map failed.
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

/// A local folder without an Info.dat.
#[wasm_bindgen]
pub fn no_folder_map(folder: &str) -> String {
    LoadFailure::NoFolderMap(folder.to_owned()).to_string()
}

/// A zip link's failure: its answer's `status`, none when the browser could not fetch it from `host`.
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

/// A map preview's failure (`message`: the error's message).
#[wasm_bindgen]
pub fn preview_failure(message: &str) -> String {
    loading::preview_failure(message)
}

/// A map preview's map by its hash (`id`, normalized) did not load.
#[wasm_bindgen]
pub fn preview_map_failure(id: &str, message: &str) -> String {
    loading::preview_map_failure(id, message)
}

/// A replay's map did not load (`error`: JavaScript's String of it).
#[wasm_bindgen]
pub fn replay_map_failure(error: &str) -> String {
    loading::replay_map_failure(error)
}

/// The replay did not load (`error`: JavaScript's String of it).
#[wasm_bindgen]
pub fn replay_failure(error: &str) -> String {
    loading::replay_failure(error)
}
