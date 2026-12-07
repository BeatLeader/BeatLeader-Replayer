//! BeatLeader's leaderboards and the start page's trending lists: bsr-shell-library's leaderboard.

use bsr_shell_core::json::{self, Json};
use bsr_shell_library::leaderboard::{self, ScoreRow, TrendingList};
use wasm_bindgen::prelude::*;

fn parse(text: &str) -> Json {
    json::parse(text).unwrap_or(Json::Null)
}

/// A difficulty's leaderboard by the map's hash.
#[wasm_bindgen]
pub fn board_id_url(api: &str, hash: &str, difficulty: &str, mode: &str) -> String {
    leaderboard::board_id_url(api, hash, difficulty, mode)
}

/// A leaderboard's page of its rows' count.
#[wasm_bindgen]
pub fn board_page_url(api: &str, id: &str, page: u32) -> String {
    leaderboard::board_page_url(api, id, page, leaderboard::PAGE_SIZE)
}

fn row(r: ScoreRow) -> Json {
    Json::Obj(vec![
        ("id".into(), r.id),
        ("rank".into(), r.rank),
        ("name".into(), Json::Str(r.name)),
        ("avatar".into(), Json::Str(r.avatar)),
        ("country".into(), Json::Str(r.country)),
        ("accuracy".into(), Json::Num(r.accuracy)),
        ("pp".into(), Json::Num(r.pp)),
        ("modifiers".into(), Json::Str(r.modifiers)),
        ("fc".into(), Json::Bool(r.fc)),
        ("misses".into(), Json::Num(r.misses)),
    ])
}

/// A leaderboard page's reply (JSON, null for a 404) as JSON {scores: [{id, rank, name, avatar, country, accuracy, pp,
/// modifiers, fc, misses}], pages}.
#[wasm_bindgen]
pub fn board_page(reply: &str) -> String {
    let (rows, pages) = leaderboard::board_page(&parse(reply));
    Json::Obj(vec![
        (
            "scores".into(),
            Json::Arr(rows.into_iter().map(row).collect()),
        ),
        ("pages".into(), Json::Num(f64::from(pages))),
    ])
    .stringify()
}

/// The best replay of a map: the leaderboard by its hash (Expert+ Standard without a difficulty), the scores tried,
/// a BeatSaver map by its key.
#[wasm_bindgen]
pub fn top_board_id_url(
    api: &str,
    hash: &str,
    difficulty: Option<String>,
    mode: Option<String>,
) -> String {
    leaderboard::top_board_id_url(api, hash, difficulty.as_deref(), mode.as_deref())
}

#[wasm_bindgen]
pub fn top_candidates_url(api: &str, id: &str) -> String {
    leaderboard::board_page_url(api, id, 1, leaderboard::TOP_CANDIDATES)
}

#[wasm_bindgen]
pub fn score_info_url(api: &str, score_id: &str) -> String {
    leaderboard::score_info_url(api, score_id)
}

#[wasm_bindgen]
pub fn beatsaver_map_url(key: &str) -> String {
    leaderboard::beatsaver_map_url(key)
}

fn list_of(name: &str) -> TrendingList {
    if name == "replays" {
        TrendingList::Replays
    } else {
        TrendingList::Maps
    }
}

/// The trending list ("replays" or "maps") at `now_seconds`.
#[wasm_bindgen]
pub fn trending_url(list: &str, api: &str, now_seconds: f64) -> String {
    leaderboard::trending_url(list_of(list), api, now_seconds)
}

/// The list's reply (JSON) as its items (JSON; undefined when the reply has no list): replays' {id, song, mapper,
/// cover, difficulty, mode, player, avatar, accuracy, views}, maps' {hash, song, mapper, cover, plays, difficulties}.
#[wasm_bindgen]
pub fn trending_items(list: &str, reply: &str) -> Option<String> {
    leaderboard::trending_items(list_of(list), &parse(reply))
        .map(|items| Json::Arr(items).stringify())
}

/// A count as the lists show it: 1.2k, 34k, 5.6M.
#[wasm_bindgen]
pub fn compact_count(n: f64) -> String {
    leaderboard::compact(n)
}

/// A trending score's accuracy: "95.12%", '' without one.
#[wasm_bindgen]
pub fn trending_accuracy(accuracy: f64) -> String {
    leaderboard::accuracy_text(accuracy)
}

/// "3 difficulties".
#[wasm_bindgen]
pub fn difficulties_text(count: f64) -> String {
    leaderboard::difficulties_text(count)
}
