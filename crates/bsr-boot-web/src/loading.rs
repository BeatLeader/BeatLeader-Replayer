use bsr_shell_core::json::parse_or_null;
use bsr_shell_core::loading::{self, failure_json, BeatSaverMap, MapSources, Score};
use bsr_shell_core::sources::{self, ReplayLayout, READY_AHEAD};
use wasm_bindgen::prelude::*;

/// {failure} or {id, mode, difficulty, hash, mapHash, mapFolderUrl, replay, layout, duration}.
#[wasm_bindgen]
pub fn read_score(answer: &str, site_host: &str) -> String {
    match Score::read(&parse_or_null(answer), site_host) {
        Ok(score) => score.page_json(),
        Err(failure) => failure_json(&failure),
    }
    .stringify()
}

#[wasm_bindgen]
pub fn score_url(api: &str, score_id: &str) -> String {
    sources::score_url(api, score_id)
}

#[wasm_bindgen]
pub fn ready_ahead() -> f64 {
    READY_AHEAD
}

fn layout(frames_at: f64, frames_end: f64) -> ReplayLayout {
    ReplayLayout {
        frames_at: frames_at as u64,
        frames_end: frames_end as u64,
        custom_data_at: None,
    }
}

#[wasm_bindgen]
pub fn frames_until(frames_at: f64, frames_end: f64, duration: f64, until: f64) -> f64 {
    loading::frames_until(Some(&layout(frames_at, frames_end)), duration, until) as f64
}

#[wasm_bindgen]
pub fn prefetch_frames_end(frames_at: f64, frames_end: f64, frame_bytes: Option<f64>) -> f64 {
    let bytes = frame_bytes.map_or(loading::PREFETCH_FRAMES * sources::FRAME_SIZE, |b| b as u64);
    layout(frames_at, frames_end).prefetch_frames_end(bytes) as f64
}

#[wasm_bindgen]
pub fn is_other_replay(url: &str) -> bool {
    loading::is_other_replay(url)
}

// A map preview's first answers, before the engine package is in.

#[wasm_bindgen]
pub fn beatsaver_key_url(key: &str) -> String {
    sources::beatsaver_by_id(key)
}

/// {hash, sets, song, mapper} or {failure}
#[wasm_bindgen]
pub fn read_beatsaver_key(key: &str, status: u16, answer: &str) -> String {
    match BeatSaverMap::read_key(key, status, &parse_or_null(answer)) {
        Ok(map) => map.page_json(),
        Err(failure) => failure_json(&failure),
    }
    .stringify()
}

/// The key BeatLeader's map folder is looked up by; None: the map has no mirror.
#[wasm_bindgen]
pub fn map_key(hash: &str) -> Option<String> {
    MapSources::of(hash).key().map(str::to_owned)
}

#[wasm_bindgen]
pub fn map_by_hash_url(api: &str, key: &str) -> String {
    sources::map_by_hash_url(api, key)
}

#[wasm_bindgen]
pub fn lookup_folder(answer: &str) -> Option<String> {
    loading::lookup_folder(&parse_or_null(answer))
}
