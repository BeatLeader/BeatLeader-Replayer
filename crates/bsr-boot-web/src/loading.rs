//! bsr_shell_core's loading rules the page's first requests need: loader.ts's score prefetch, which early.ts starts
//! before the engine package (the score's answer, the replay's first byte ranges).

use bsr_shell_core::loading::{self, failure_json, Score};
use bsr_shell_core::sources::{self, ReplayLayout, READY_AHEAD};
use wasm_bindgen::prelude::*;

use crate::parse_json;

/// `answer`: BeatLeader's /score answer as JSON (null unless it answered 200); `site_host`: the page's location.host.
/// {failure} or {id, mode, difficulty, hash, mapHash, mapFolderUrl (absent: unknown), replay, layout, duration}
#[wasm_bindgen]
pub fn read_score(answer: &str, site_host: &str) -> String {
    match Score::read(&parse_json(answer), site_host) {
        Ok(score) => score.page_json(),
        Err(failure) => failure_json(&failure),
    }
    .stringify()
}

#[wasm_bindgen]
pub fn score_url(api: &str, score_id: &str) -> String {
    sources::score_url(api, score_id)
}

/// Seconds of frames past the start a streamed replay is ready with.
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

/// A score's frames up to song time `until` in bytes (a map view leaderboard row's prefetch).
#[wasm_bindgen]
pub fn frames_until(frames_at: f64, frames_end: f64, duration: f64, until: f64) -> f64 {
    loading::frames_until(Some(&layout(frames_at, frames_end)), duration, until) as f64
}

/// The end of a prefetch's first frames (`frame_bytes`; none: PREFETCH_FRAMES of them).
#[wasm_bindgen]
pub fn prefetch_frames_end(frames_at: f64, frames_end: f64, frame_bytes: Option<f64>) -> f64 {
    let bytes = frame_bytes.map_or(loading::PREFETCH_FRAMES * sources::FRAME_SIZE, |b| b as u64);
    layout(frames_at, frames_end).prefetch_frames_end(bytes) as f64
}

#[wasm_bindgen]
pub fn is_other_replay(url: &str) -> bool {
    loading::is_other_replay(url)
}
