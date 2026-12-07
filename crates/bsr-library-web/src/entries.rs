use bsr_shell_core::json::{Json, Object};
use bsr_shell_library::playlist::{
    self as playlists, hardest_board, mode_boards, play_order, DifficultyMode,
};
use wasm_bindgen::prelude::*;

use crate::{boards, indices, list, object, parse, status};

#[wasm_bindgen]
pub fn difficulty_modes() -> String {
    let modes = DifficultyMode::ALL.map(|mode| Json::str(mode.as_str()));
    Json::Arr(modes.to_vec()).stringify()
}

#[wasm_bindgen]
pub fn difficulty_mode(setting: Option<String>) -> String {
    DifficultyMode::from_setting(setting.as_deref().unwrap_or(""))
        .as_str()
        .to_owned()
}

#[wasm_bindgen]
pub fn scores_path(playlist: &str, item_ids: &[f64], pick: &str, mode: &str) -> String {
    playlists::scores_path(playlist, item_ids, pick, DifficultyMode::from_setting(mode))
}

#[wasm_bindgen]
pub fn pick_score(scores: &str, pick: &str) -> Option<u32> {
    let scores = parse(scores);
    let scores = list(&scores);
    let picked = playlists::pick_score(scores, pick)?;
    scores
        .iter()
        .position(|score| std::ptr::eq(score, picked))
        .map(|i| i as u32)
}

#[wasm_bindgen]
pub fn hardest_board_of(leaderboards: &str) -> Option<u32> {
    hardest_board(&boards(leaderboards)).map(|i| i as u32)
}

#[wasm_bindgen]
pub fn play_order_of(leaderboards: &str) -> Vec<u32> {
    let boards = boards(leaderboards);
    indices(play_order(&boards, 0..boards.len()))
}

fn picks(difficulties: &Json) -> Vec<(String, String)> {
    list(difficulties)
        .iter()
        .map(|difficulty| {
            let text = |key: &str| {
                difficulty
                    .get(key)
                    .filter(|v| v.truthy())
                    .map(Json::to_js_string)
            };
            (
                text("name").unwrap_or_default(),
                text("characteristic").unwrap_or_else(|| "Standard".into()),
            )
        })
        .collect()
}

#[wasm_bindgen]
pub fn mode_boards_of(leaderboards: &str, picked: &str, mode: &str) -> Vec<u32> {
    let boards = boards(leaderboards);
    indices(mode_boards(
        &boards,
        &picks(&parse(picked)),
        DifficultyMode::from_setting(mode),
    ))
}

#[wasm_bindgen]
pub fn board_plan(leaderboards: &str, picked: &str, mode: &str, own: &str) -> String {
    let boards = boards(leaderboards);
    let own = parse(own);
    let text = |entry: &Json, key: &str| {
        entry
            .get(key)
            .filter(|v| v.truthy())
            .map(Json::to_js_string)
            .unwrap_or_default()
    };
    let plan = mode_boards(
        &boards,
        &picks(&parse(picked)),
        DifficultyMode::from_setting(mode),
    )
    .into_iter()
    .map(|board| {
        let served = list(&own)
            .iter()
            .position(|entry| boards[board].is(&text(entry, "difficulty"), &text(entry, "mode")));
        Json::Arr(vec![
            Json::Num(board as f64),
            served.map_or(Json::Null, |i| Json::Num(i as f64)),
        ])
    });
    Json::Arr(plan.collect()).stringify()
}

#[wasm_bindgen]
pub fn board_entry(item_id: f64, song: &str, board: &str, score: &str) -> String {
    let (song, board, score) = (parse(song), parse(board), parse(score));
    let difficulty = board.get("difficulty");
    let copy = |into: &mut Object, key: &str, from: Option<&Json>| {
        if let Some(value) = from {
            into.push((key.to_owned(), value.clone()));
        }
    };
    let field = |key: &str| difficulty.and_then(|d| d.get(key));
    let mut leaderboard = Object::new();
    for (key, from) in [
        ("songName", "name"),
        ("subName", "subName"),
        ("author", "author"),
        ("mapper", "mapper"),
        ("coverImage", "coverImage"),
    ] {
        copy(&mut leaderboard, key, song.get(from));
    }
    copy(&mut leaderboard, "difficultyName", field("difficultyName"));
    copy(&mut leaderboard, "modeName", field("modeName"));
    copy(&mut leaderboard, "stars", field("stars"));
    let scored = score.truthy();
    let mut entry = object([("itemId", Json::Num(item_id))]);
    copy(&mut entry, "difficulty", field("difficultyName"));
    copy(&mut entry, "mode", field("modeName"));
    if scored {
        copy(&mut entry, "scoreId", score.get("id"));
    } else {
        entry.push(("scoreId".into(), Json::Null));
    }
    entry.push(("replayType".into(), Json::str("score")));
    for key in ["accuracy", "pp"] {
        if scored {
            copy(&mut entry, key, score.get(key));
        } else {
            entry.push((key.to_owned(), score.clone()));
        }
    }
    let player = score
        .get("player")
        .filter(|_| scored)
        .filter(|p| p.truthy());
    let player = player.map_or(Json::Null, |player| {
        let mut out = Object::new();
        copy(&mut out, "name", player.get("name"));
        copy(&mut out, "avatar", player.get("avatar"));
        Json::Obj(out)
    });
    entry.push(("player".into(), player));
    entry.push(("leaderboard".into(), Json::Obj(leaderboard)));
    Json::Obj(entry).stringify()
}

#[wasm_bindgen]
pub fn entry_order(item_ids: &[f64], entry_items: &[f64]) -> Vec<u32> {
    let position = |id: f64| {
        item_ids
            .iter()
            .position(|item| *item == id)
            .map_or(f64::NAN, |i| i as f64)
    };
    let mut order: Vec<usize> = (0..entry_items.len()).collect();
    order.sort_by(|&a, &b| {
        position(entry_items[a])
            .partial_cmp(&position(entry_items[b]))
            .filter(|ordering| ordering.is_ne())
            .unwrap_or_else(|| a.cmp(&b))
    });
    indices(order)
}

#[wasm_bindgen]
pub fn scores_failed_message(status_code: Option<f64>, pick: &str) -> String {
    playlists::scores_failed_message(status(status_code), pick).to_owned()
}
