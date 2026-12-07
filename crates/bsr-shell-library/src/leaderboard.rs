//! BeatLeader's leaderboards: a difficulty's id by the map's hash, its pages of scores as rows, the best replay of a
//! map's leaderboard; the start page's trending lists (the most viewed replays among scores set in the past 14 days,
//! the most played maps of the past 7 days).

use bsr_shell_core::json::Json;
use bsr_shell_core::number::{js_number, js_to_fixed};
use bsr_shell_core::sources::encode_component;

pub const PAGE_SIZE: u32 = 10;

/// A difficulty's leaderboard by the map's hash.
pub fn board_id_url(api: &str, hash: &str, difficulty: &str, mode: &str) -> String {
    format!(
        "{api}/leaderboard/{}/{}/{}",
        encode_component(hash),
        encode_component(difficulty),
        encode_component(mode)
    )
}

/// A leaderboard's page of `count` scores.
pub fn board_page_url(api: &str, id: &str, page: u32, count: u32) -> String {
    format!(
        "{api}/leaderboard/{}?page={page}&count={count}",
        encode_component(id)
    )
}

/// The leaderboard's pages of [`PAGE_SIZE`] scores: at least one.
pub fn pages(plays: f64) -> u32 {
    let pages = (plays / f64::from(PAGE_SIZE)).ceil();
    if pages > 1.0 {
        pages as u32
    } else {
        1
    }
}

fn field<'a>(value: &'a Json, key: &str) -> Option<&'a Json> {
    value.get(key).filter(|v| v.truthy())
}

fn text_or_empty(value: Option<&Json>) -> String {
    value.map_or_else(String::new, Json::to_js_string)
}

fn number_or_zero(value: Option<&Json>) -> f64 {
    value.and_then(Json::as_f64).unwrap_or(0.0)
}

/// A score of a leaderboard page as its row shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct ScoreRow {
    /// As the API gave them.
    pub id: Json,
    pub rank: Json,
    pub name: String,
    pub avatar: String,
    /// The player's, else the score's.
    pub country: String,
    pub accuracy: f64,
    pub pp: f64,
    pub modifiers: String,
    pub fc: bool,
    /// Misses and bad cuts.
    pub misses: f64,
}

impl ScoreRow {
    pub fn of(score: &Json) -> ScoreRow {
        let player = field(score, "player");
        let of_player = |key: &str| player.and_then(|p| field(p, key));
        ScoreRow {
            id: score.get("id").cloned().unwrap_or(Json::Null),
            rank: score.get("rank").cloned().unwrap_or(Json::Null),
            name: text_or_empty(of_player("name")),
            avatar: text_or_empty(of_player("avatar")),
            country: text_or_empty(of_player("country").or_else(|| field(score, "country"))),
            accuracy: number_or_zero(field(score, "accuracy")),
            pp: number_or_zero(field(score, "pp")),
            modifiers: text_or_empty(field(score, "modifiers")),
            fc: field(score, "fullCombo").is_some(),
            misses: number_or_zero(field(score, "missedNotes"))
                + number_or_zero(field(score, "badCuts")),
        }
    }
}

/// A leaderboard page's reply: its rows and how many pages there are.
pub fn board_page(reply: &Json) -> (Vec<ScoreRow>, u32) {
    let scores = field(reply, "scores")
        .and_then(Json::as_array)
        .unwrap_or_default()
        .iter()
        .map(ScoreRow::of)
        .collect();
    (scores, pages(number_or_zero(field(reply, "plays"))))
}

/// The best replay of a map: this many of its best scores are tried (BeatLeader's CDN has lost some replays).
pub const TOP_CANDIDATES: u32 = 5;

/// BeatLeader's leaderboard needs a difficulty: without one, Expert+ Standard.
pub fn top_board_id_url(
    api: &str,
    hash: &str,
    difficulty: Option<&str>,
    mode: Option<&str>,
) -> String {
    board_id_url(
        api,
        hash,
        difficulty.filter(|d| !d.is_empty()).unwrap_or("ExpertPlus"),
        mode.filter(|m| !m.is_empty()).unwrap_or("Standard"),
    )
}

/// A score's API record (its replay's URL).
pub fn score_info_url(api: &str, score_id: &str) -> String {
    format!("{api}/score/{}", encode_component(score_id))
}

/// A map on BeatSaver by its key.
pub fn beatsaver_map_url(key: &str) -> String {
    format!(
        "https://api.beatsaver.com/maps/id/{}",
        encode_component(key)
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrendingList {
    Replays,
    Maps,
}

const TRENDING_COUNT: u32 = 12;
const DAY: f64 = 86400.0;

pub fn trending_url(list: TrendingList, api: &str, now_seconds: f64) -> String {
    match list {
        TrendingList::Replays => format!(
            "{api}/scores/all?sortBy=replaysWatched&order=desc&date_from={}&leaderboardContext=general&count={TRENDING_COUNT}",
            js_number(now_seconds - 14.0 * DAY)
        ),
        TrendingList::Maps => format!(
            "{api}/maps?leaderboardContext=general&page=1&type=all&date_from={}&date_range=score&sortBy=playcount&order=desc&count={TRENDING_COUNT}&allTypes=0&allRequirements=0&duration_from=40",
            js_number(now_seconds - 7.0 * DAY)
        ),
    }
}

/// An object field as JSON writes it: absent when undefined.
fn put(fields: &mut Vec<(String, Json)>, key: &str, value: Option<&Json>) {
    if let Some(value) = value {
        fields.push((key.to_owned(), value.clone()));
    }
}

fn object_or_empty(value: Option<&Json>) -> Option<&Json> {
    value.filter(|v| v.truthy())
}

/// A trending score as the list keeps it: {id, song, mapper, cover, difficulty, mode, player, avatar, accuracy,
/// views}, the API's values as they are.
pub fn score_item(score: &Json) -> Json {
    let board = object_or_empty(score.get("leaderboard"));
    let song = board.and_then(|b| object_or_empty(b.get("song")));
    let difficulty = board.and_then(|b| object_or_empty(b.get("difficulty")));
    let player = object_or_empty(score.get("player"));
    let mut fields = Vec::new();
    put(&mut fields, "id", score.get("id"));
    put(&mut fields, "song", song.and_then(|s| s.get("name")));
    put(&mut fields, "mapper", song.and_then(|s| s.get("mapper")));
    put(&mut fields, "cover", song.and_then(|s| s.get("coverImage")));
    put(
        &mut fields,
        "difficulty",
        difficulty.and_then(|d| d.get("difficultyName")),
    );
    put(
        &mut fields,
        "mode",
        difficulty.and_then(|d| d.get("modeName")),
    );
    put(&mut fields, "player", player.and_then(|p| p.get("name")));
    put(&mut fields, "avatar", player.and_then(|p| p.get("avatar")));
    put(&mut fields, "accuracy", score.get("accuracy"));
    put(&mut fields, "views", score.get("replaysWatched"));
    Json::Obj(fields)
}

/// A trending map as the list keeps it: {hash, song, mapper, cover, plays (its difficulties' together),
/// difficulties (how many)}.
pub fn map_item(map: &Json) -> Json {
    let difficulties = object_or_empty(map.get("difficulties"))
        .and_then(Json::as_array)
        .unwrap_or_default();
    let plays: f64 = difficulties
        .iter()
        .map(|d| number_or_zero(field(d, "plays")))
        .sum();
    let mut fields = Vec::new();
    put(&mut fields, "hash", map.get("hash"));
    put(&mut fields, "song", map.get("name"));
    put(&mut fields, "mapper", map.get("mapper"));
    put(&mut fields, "cover", map.get("coverImage"));
    fields.push(("plays".into(), Json::Num(plays)));
    fields.push(("difficulties".into(), Json::Num(difficulties.len() as f64)));
    Json::Obj(fields)
}

/// The API's list reply (`data`) as the list's items; None when it is no list.
pub fn trending_items(list: TrendingList, reply: &Json) -> Option<Vec<Json>> {
    let data = reply.get("data")?.as_array()?;
    Some(
        data.iter()
            .map(|item| match list {
                TrendingList::Replays => score_item(item),
                TrendingList::Maps => map_item(item),
            })
            .collect(),
    )
}

/// 1.2k, 34k, 5.6M (NaN: 0).
pub fn compact(n: f64) -> String {
    let n = if n.is_nan() { 0.0 } else { n };
    if n >= 1e6 {
        format!("{}M", js_to_fixed(n / 1e6, if n >= 1e7 { 0 } else { 1 }))
    } else if n >= 1e3 {
        format!("{}k", js_to_fixed(n / 1e3, if n >= 1e4 { 0 } else { 1 }))
    } else {
        js_number(n)
    }
}

/// A trending score's accuracy: "95.12%", '' without one.
pub fn accuracy_text(accuracy: f64) -> String {
    if accuracy > 0.0 {
        format!("{}%", js_to_fixed(accuracy * 100.0, 2))
    } else {
        String::new()
    }
}

/// "1 difficulty", "3 difficulties".
pub fn difficulties_text(count: f64) -> String {
    format!(
        "{} difficult{}",
        js_number(count),
        if count == 1.0 { "y" } else { "ies" }
    )
}
