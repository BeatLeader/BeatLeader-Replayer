use bsr_shell_core::json::parse_or_null;
use bsr_shell_core::loading::{self, failure_json, Score};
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
