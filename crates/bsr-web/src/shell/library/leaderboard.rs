use bsr_shell_core::json::{parse_or_null, Json};
use bsr_shell_library::leaderboard::{self, ScoreRow, TrendingList};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn board_id_url(api: &str, hash: &str, difficulty: &str, mode: &str) -> String {
    leaderboard::board_id_url(api, hash, difficulty, mode)
}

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

#[wasm_bindgen]
pub fn board_page(reply: &str) -> String {
    let (rows, pages) = leaderboard::board_page(&parse_or_null(reply));
    Json::Obj(vec![
        (
            "scores".into(),
            Json::Arr(rows.into_iter().map(row).collect()),
        ),
        ("pages".into(), Json::Num(f64::from(pages))),
    ])
    .stringify()
}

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

#[wasm_bindgen]
pub fn trending_url(list: &str, api: &str, now_seconds: f64) -> String {
    leaderboard::trending_url(list_of(list), api, now_seconds)
}

#[wasm_bindgen]
pub fn trending_items(list: &str, reply: &str) -> Option<String> {
    leaderboard::trending_items(list_of(list), &parse_or_null(reply))
        .map(|items| Json::Arr(items).stringify())
}

#[wasm_bindgen]
pub fn compact_count(n: f64) -> String {
    leaderboard::compact(n)
}

#[wasm_bindgen]
pub fn trending_accuracy(accuracy: f64) -> String {
    leaderboard::accuracy_text(accuracy)
}

#[wasm_bindgen]
pub fn difficulties_text(count: f64) -> String {
    leaderboard::difficulties_text(count)
}
