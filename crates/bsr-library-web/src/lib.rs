//! The playlists and My maps as a wasm module (site/src/app/pkg-library) the page loads with its first playlist or
//! with My maps, through site/src/app/playlist-library.js and site/src/app/maps-library.ts. Values cross as JSON text
//! in the page's shapes (the playlist API's): a lone surrogate in a text comes back as U+FFFD.
//!
//! Build: `wasm-pack build crates/bsr-library-web --target web --out-dir ../../site/src/app/pkg-library --release`.
#![cfg(target_arch = "wasm32")]

use bsr_shell_core::json::{self, Json, Object};
use bsr_shell_library::mapsfolder;
use bsr_shell_library::playlist::{
    self as pl, hardest_board, mode_boards, play_order, Board, Bplist, DifficultyMode, MapItem,
    ReplayItem,
};
use bsr_shell_library::playlist_edit::{self as edit, Edit, Role, VisibilityIcon};
use bsr_shell_library::playlist_picker::{self as picker, ReplayRef, UserPlaylist};
use bsr_shell_library::playlist_vote::{self as vote, Vote, VoteControl, VoteViewer};
use wasm_bindgen::prelude::*;

fn parse(text: &str) -> Json {
    json::parse(text).unwrap_or(Json::Null)
}

fn object<const N: usize>(entries: [(&str, Json); N]) -> Object {
    entries
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect()
}

fn optional_text(text: Option<&str>) -> Json {
    text.map_or(Json::Null, Json::str)
}

/// JS `String(value)`, undefined for a missing value.
fn js_text(value: Option<&Json>) -> String {
    value.map_or_else(|| "undefined".into(), Json::to_js_string)
}

/// A value set as an element's textContent: null and undefined write nothing.
fn dom_text(value: Option<&Json>) -> String {
    match value {
        None | Some(Json::Null) => String::new(),
        Some(value) => value.to_js_string(),
    }
}

fn list(items: &Json) -> &[Json] {
    items.as_array().unwrap_or(&[])
}

fn boards(text: &str) -> Vec<Board> {
    list(&parse(text)).iter().map(Board::from_json).collect()
}

fn indices(order: Vec<usize>) -> Vec<u32> {
    order.into_iter().map(|i| i as u32).collect()
}

fn status(status: Option<f64>) -> Option<u16> {
    status.map(|status| status as u16)
}

// ---- reading

fn map_item_json(item: &MapItem) -> Json {
    let difficulties = item.difficulties.iter().map(|(name, characteristic)| {
        Json::Obj(object([
            ("name", Json::str(name)),
            ("characteristic", Json::str(characteristic)),
        ]))
    });
    Json::Obj(object([
        ("id", Json::Num(item.id as f64)),
        ("hash", Json::str(&item.hash)),
        ("key", optional_text(item.key.as_deref())),
        ("songName", Json::str(&item.song_name)),
        ("levelAuthorName", Json::str(&item.level_author_name)),
        ("difficulties", Json::Arr(difficulties.collect())),
        ("description", Json::Null),
    ]))
}

fn replay_item_json(item: &ReplayItem) -> Json {
    let player = item.player.as_ref().map_or(Json::Null, |(id, name)| {
        Json::Obj(object([
            ("id", optional_text(id.as_deref())),
            ("name", Json::str(name)),
        ]))
    });
    let leaderboard = object([
        ("id", optional_text(item.leaderboard_id.as_deref())),
        ("songName", Json::str(&item.song_name)),
        ("author", Json::str("")),
        ("mapper", Json::str(&item.mapper)),
        ("coverImage", optional_text(item.cover_image.as_deref())),
        ("difficultyName", Json::str(&item.difficulty)),
        ("modeName", Json::str(&item.mode)),
        ("stars", Json::Null),
    ]);
    let score_id = item
        .score_id
        .as_ref()
        .map_or(Json::Null, |_| Json::Num(item.replay_id));
    Json::Obj(object([
        ("id", Json::Num(item.id as f64)),
        ("fromFile", Json::Bool(true)),
        ("replayType", Json::str(item.replay_type.as_str())),
        ("replayId", Json::Num(item.replay_id)),
        ("scoreId", score_id),
        ("replay", optional_text(item.replay.as_deref())),
        ("hidden", Json::Bool(item.hidden)),
        ("description", optional_text(item.description.as_deref())),
        ("player", player),
        ("leaderboard", Json::Obj(leaderboard)),
    ]))
}

fn local_playlist(
    kind: &str,
    title: &str,
    author: &str,
    description: &str,
    cover: &str,
    items: Vec<Json>,
) -> Json {
    let playlist = object([
        ("id", Json::Null),
        ("local", Json::Bool(true)),
        ("type", Json::str(kind)),
        ("title", Json::str(title)),
        ("author", Json::str(author)),
        ("description", Json::str(description)),
        ("cover", Json::str(cover)),
        ("isPublic", Json::Bool(false)),
        ("role", Json::str("viewer")),
        ("owner", Json::Null),
        ("itemCount", Json::Num(items.len() as f64)),
    ]);
    Json::Obj(object([
        ("playlist", Json::Obj(playlist)),
        ("items", Json::Arr(items)),
    ]))
}

/// A .bplist or .bsorlist file: `{id}` (a BeatLeader playlist by its sync URL), `{playlist, items}` (a local one,
/// `playlist.items` left to the caller) or `{error}` (not JSON). `playlist_id`: the page's parsePlaylistId.
#[wasm_bindgen]
pub fn read_bplist(text: &str, file_name: &str, playlist_id: &js_sys::Function) -> String {
    let parse_id = |url: &str| {
        playlist_id
            .call1(&JsValue::NULL, &JsValue::from_str(url))
            .ok()
            .and_then(|id| id.as_string())
    };
    let answer = match pl::read_bplist_with(text, file_name, parse_id) {
        Err(error) => Json::Obj(object([("error", Json::Str(error))])),
        Ok(Bplist::Remote(id)) => Json::Obj(object([("id", Json::Str(id))])),
        Ok(Bplist::Local {
            title,
            author,
            description,
            cover,
            items,
        }) => local_playlist(
            "maps",
            &title,
            &author,
            &description,
            &cover,
            items.iter().map(map_item_json).collect(),
        ),
        Ok(Bplist::Replays {
            title,
            author,
            description,
            cover,
            items,
        }) => local_playlist(
            "replays",
            &title,
            &author,
            &description,
            &cover,
            items.iter().map(replay_item_json).collect(),
        ),
    };
    answer.stringify()
}

#[wasm_bindgen]
pub fn website_url(site_host: &str) -> String {
    pl::website_url(site_host).to_owned()
}

/// A row's difficulty badge: [text, color or null].
#[wasm_bindgen]
pub fn difficulty_badge(difficulty: &str, mode: &str) -> String {
    let (text, color) = pl::difficulty_badge(difficulty, mode);
    Json::Arr(vec![Json::Str(text), optional_text(color)]).stringify()
}

#[wasm_bindgen]
pub fn is_guid(id: &str) -> bool {
    edit::is_guid(id)
}

#[wasm_bindgen]
pub fn read_path(playlist: &str) -> String {
    pl::read_path(playlist)
}

#[wasm_bindgen]
pub fn open_error(status_code: Option<f64>, guid: bool) -> String {
    pl::open_error(status(status_code), guid).to_owned()
}

// ---- a map playlist's entries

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
    pl::scores_path(playlist, item_ids, pick, DifficultyMode::from_setting(mode))
}

/// An index into `scores`, None for none.
#[wasm_bindgen]
pub fn pick_score(scores: &str, pick: &str) -> Option<u32> {
    let scores = parse(scores);
    let scores = list(&scores);
    let picked = pl::pick_score(scores, pick)?;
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

/// `picked`: the item's difficulties [{name, characteristic}].
#[wasm_bindgen]
pub fn mode_boards_of(leaderboards: &str, picked: &str, mode: &str) -> Vec<u32> {
    let boards = boards(leaderboards);
    indices(mode_boards(
        &boards,
        &picks(&parse(picked)),
        DifficultyMode::from_setting(mode),
    ))
}

/// The boards a map plays under `mode`: [board index, index of `own`'s entry for that board or null], `own` being
/// the entries /scores returned for the item.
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

/// An entry the page scores itself: `board` of the item's map (`song`: /leaderboards/hash's), `score` the picked
/// score or null.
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

/// The entries in their items' order (`item_ids`: the batch's), each item's in the order given.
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
    pl::scores_failed_message(status(status_code), pick).to_owned()
}

// ---- the panel's head and edits

/// The head's parts for `playlist` (the API's, or a local file's), opened by `opened` (an id or guid).
#[wasm_bindgen]
pub fn header(playlist: &str, opened: &str, logged_in: bool, website: &str, now_ms: f64) -> String {
    let playlist = parse(playlist);
    let truthy = |key: &str| playlist.get(key).is_some_and(Json::truthy);
    let text = |key: &str| {
        playlist
            .get(key)
            .filter(|v| v.truthy())
            .map(Json::to_js_string)
            .unwrap_or_default()
    };
    let local = truthy("local");
    let role = Role::from_name(playlist.get("role").and_then(Json::as_str).unwrap_or(""));
    let badge = edit::visibility_badge(local, truthy("isPublic"), role);
    let href = (!local).then(|| {
        let id = if edit::is_guid(opened) {
            opened.to_owned()
        } else {
            playlist
                .get("id")
                .map(Json::to_js_string)
                .unwrap_or_default()
        };
        format!("{website}/playlist/{id}")
    });
    let owner = playlist.get("owner").filter(|owner| owner.truthy());
    let owner_field = |key: &str| owner.and_then(|owner| owner.get(key));
    let owner_href = owner.map(|_| {
        let who = owner_field("alias")
            .filter(|alias| alias.truthy())
            .or_else(|| owner_field("id"));
        format!("{website}/u/{}", js_text(who))
    });
    let icon = match badge.icon {
        VisibilityIcon::FolderOpen => "folder-open",
        VisibilityIcon::Globe => "globe",
        VisibilityIcon::Lock => "lock",
    };
    let voting = playlist
        .get("vote")
        .filter(|vote| vote.truthy())
        .is_some_and(|summary| Vote::from_json(summary).is_running(now_ms));
    let answer = object([
        (
            "cover",
            Json::Str(picker::playlist_cover_on(&playlist, website)),
        ),
        ("title", Json::Str(dom_text(playlist.get("title")))),
        ("href", optional_text(href.as_deref())),
        (
            "ownerShown",
            Json::Bool(owner.is_some() || truthy("author")),
        ),
        ("ownerHref", optional_text(owner_href.as_deref())),
        (
            "ownerAvatar",
            owner.map_or(Json::Null, |_| Json::Str(js_text(owner_field("avatar")))),
        ),
        (
            "ownerName",
            Json::Str(match owner {
                Some(_) => dom_text(owner_field("name")),
                None => text("author"),
            }),
        ),
        (
            "visibility",
            Json::Obj(object([
                ("icon", Json::str(icon)),
                ("label", Json::str(badge.label)),
                ("public", Json::Bool(badge.public)),
                ("enabled", Json::Bool(badge.enabled)),
                ("title", Json::str(badge.title)),
            ])),
        ),
        ("editor", Json::Bool(role == Role::Editor)),
        ("copy", Json::Bool(logged_in && !local)),
        ("description", Json::Str(text("description"))),
        ("owner", Json::Bool(role == Role::Owner)),
        ("canEdit", Json::Bool(role.can_edit())),
        (
            "canEditItems",
            Json::Bool(role.can_edit() && !truthy("source") && !voting),
        ),
    ]);
    Json::Obj(answer).stringify()
}

/// The info form's submit: [title, description], null when nothing changes.
#[wasm_bindgen]
pub fn info_change(
    title_input: &str,
    description_input: &str,
    title: &str,
    description: &str,
) -> String {
    match edit::info_change(title_input, description_input, title, description) {
        Some((title, description)) => Json::Arr(vec![Json::Str(title), Json::Str(description)]),
        None => Json::Null,
    }
    .stringify()
}

/// An item's note as saved, undefined when it stays.
#[wasm_bindgen]
pub fn note_change(note: &str, description: &str) -> Option<String> {
    edit::note_change(note, description)
}

fn number_of(edit: &Json, key: &str) -> f64 {
    edit.get(key).and_then(Json::as_f64).unwrap_or(f64::NAN)
}

/// An edit `{kind, ...}` as its request: `{method, path, body}` (body undefined for none), path after
/// /v2/playlist/<id>.
#[wasm_bindgen]
pub fn edit_request(edit: &str) -> String {
    let edit = parse(edit);
    let text = |key: &str| edit.get(key).map(Json::to_js_string).unwrap_or_default();
    let request = match edit.get("kind").and_then(Json::as_str).unwrap_or("") {
        "info" => Edit::Info {
            title: text("title"),
            description: text("description"),
        },
        "visibility" => Edit::Visibility {
            public: edit.get("public").is_some_and(Json::truthy),
        },
        "move" => Edit::MoveItem {
            item: number_of(&edit, "item"),
            after: edit.get("after").and_then(Json::as_f64),
        },
        "remove" => Edit::RemoveItem {
            item: number_of(&edit, "item"),
        },
        "note" => Edit::ItemNote {
            item: number_of(&edit, "item"),
            description: text("description"),
        },
        _ => Edit::Cover,
    };
    let mut out = object([
        ("method", Json::str(request.method())),
        ("path", Json::Str(request.path())),
    ]);
    if let Some(body) = request.body() {
        out.push(("body".into(), body));
    }
    Json::Obj(out).stringify()
}

/// A row dragged from position `from` to before (or `after`) the row at `target`: `{order, after}` (the positions in
/// their new order, the position the row follows or null), null when the order stays.
#[wasm_bindgen]
pub fn moved(count: u32, from: u32, target: u32, after: bool) -> String {
    match edit::moved(count as usize, from as usize, target as usize, after) {
        Some((order, follows)) => Json::Obj(object([
            (
                "order",
                Json::Arr(order.into_iter().map(|i| Json::Num(i as f64)).collect()),
            ),
            ("after", follows.map_or(Json::Null, |i| Json::Num(i as f64))),
        ])),
        None => Json::Null,
    }
    .stringify()
}

#[wasm_bindgen]
pub fn is_next_revision(sent: Option<f64>, answer: &str) -> bool {
    edit::is_next_revision(sent, &parse(answer))
}

#[wasm_bindgen]
pub fn cover_too_big(bytes: f64) -> bool {
    bytes > edit::MAX_COVER_BYTES
}

#[wasm_bindgen]
pub fn error_text(status_code: Option<f64>, body: &str, fallback: &str) -> String {
    edit::error_text(status(status_code), body, fallback)
}

#[wasm_bindgen]
pub fn save_error(status_code: Option<f64>, body: &str) -> String {
    edit::save_error(status(status_code), body)
}

#[wasm_bindgen]
pub fn copy_message(skipped: f64) -> String {
    edit::copy_message(if skipped > 0.0 { skipped as u64 } else { 0 })
}

#[wasm_bindgen]
pub fn copy_error(status_code: Option<f64>, body: &str) -> String {
    edit::copy_error(status(status_code), body)
}

// ---- votes

#[wasm_bindgen]
pub fn vote_running(summary: &str, now_ms: f64) -> bool {
    let summary = parse(summary);
    summary.truthy() && Vote::from_json(&summary).is_running(now_ms)
}

#[wasm_bindgen]
pub fn vote_path(playlist: &str, server_id: f64, vote_id: f64, action: &str) -> String {
    vote::vote_path(playlist, server_id as i64, vote_id as i64, action)
}

#[wasm_bindgen]
pub fn vote_time(vote: &str, now_ms: f64) -> String {
    vote::time_text(&Vote::from_json(&parse(vote)), now_ms)
}

/// The picks after a click on `option`.
#[wasm_bindgen]
pub fn toggle_pick(vote: &str, picks: &[f64], option: f64) -> Vec<f64> {
    let max_choices = Vote::from_json(&parse(vote)).max_choices;
    let mut picks: Vec<i64> = picks.iter().map(|id| *id as i64).collect();
    vote::toggle_pick(&mut picks, option as i64, max_choices);
    picks.into_iter().map(|id| id as f64).collect()
}

#[wasm_bindgen]
pub fn can_pick(vote: &str, logged_in: bool, now_ms: f64) -> bool {
    let vote = parse(vote);
    vote.truthy() && Vote::from_json(&vote).can_pick(logged_in, now_ms)
}

#[wasm_bindgen]
pub fn has_voted(vote: &str) -> bool {
    Vote::from_json(&parse(vote)).has_voted()
}

fn control_json(control: &VoteControl) -> Json {
    let kind = |name: &str| ("kind", Json::str(name));
    Json::Obj(match control {
        VoteControl::Text(text) => object([kind("text"), ("text", Json::str(text))]),
        VoteControl::Submit { label, enabled } => object([
            kind("submit"),
            ("label", Json::str(label)),
            ("enabled", Json::Bool(*enabled)),
        ]),
        VoteControl::TakeBack { enabled } => {
            object([kind("takeBack"), ("enabled", Json::Bool(*enabled))])
        }
        VoteControl::End => object([kind("end")]),
    })
}

/// The vote box and each option's row parts: `viewer` {loggedIn, owner, canEdit, maps, busy}, `picks` the option ids
/// picked.
#[wasm_bindgen]
pub fn vote_view(vote: &str, picks: &[f64], viewer: &str, now_ms: f64) -> String {
    let vote = Vote::from_json(&parse(vote));
    let picks: Vec<i64> = picks.iter().map(|id| *id as i64).collect();
    let viewer_json = parse(viewer);
    let flag = |key: &str| viewer_json.get(key).is_some_and(Json::truthy);
    let viewer = VoteViewer {
        logged_in: flag("loggedIn"),
        owner: flag("owner"),
        can_edit: flag("canEdit"),
        maps: flag("maps"),
        busy: flag("busy"),
    };
    let shown = vote::vote_box(&vote, &picks, viewer, now_ms);
    let vote_box = object([
        ("question", Json::Str(shown.question)),
        ("time", Json::Str(vote::time_text(&vote, now_ms))),
        ("picks", Json::Str(shown.picks)),
        ("voters", Json::Str(shown.voters)),
        ("votesFinal", Json::Bool(shown.votes_final)),
        (
            "controls",
            Json::Arr(shown.controls.iter().map(control_json).collect()),
        ),
        ("note", optional_text(shown.note.as_deref())),
    ]);
    let options = vote.options.iter().map(|option| {
        let pick = vote::pick_box(&vote, &picks, option, viewer.logged_in, now_ms);
        let pick = pick.map_or(Json::Null, |pick| {
            Json::Obj(object([
                ("on", Json::Bool(pick.on)),
                ("single", Json::Bool(pick.single)),
                ("ghost", Json::Bool(pick.ghost)),
                ("enabled", Json::Bool(pick.enabled)),
                ("title", Json::Str(pick.title)),
            ]))
        });
        let tally = vote::tally(&vote, option).map_or(Json::Null, |tally| {
            Json::Obj(object([
                ("votes", Json::Num(tally.votes as f64)),
                ("percent", Json::Num(tally.percent)),
                ("title", Json::Str(tally.title)),
            ]))
        });
        Json::Obj(object([
            ("id", Json::Num(option.id as f64)),
            ("itemId", Json::Num(option.item_id as f64)),
            ("pick", pick),
            ("tally", tally),
        ]))
    });
    Json::Obj(object([
        ("box", Json::Obj(vote_box)),
        ("options", Json::Arr(options.collect())),
    ]))
    .stringify()
}

#[wasm_bindgen]
pub fn ballot_message(option_count: u32, voted_before: bool) -> String {
    vote::ballot_message(option_count as usize, voted_before).to_owned()
}

#[wasm_bindgen]
pub fn ballot_error(status_code: Option<f64>, body: &str) -> String {
    vote::ballot_error(status(status_code), body)
}

#[wasm_bindgen]
pub fn end_error(status_code: Option<f64>, body: &str) -> String {
    vote::end_error(status(status_code), body)
}

// ---- "Add to playlist"

/// `{replayType, id}`; an id JSON wrote as null (NaN) matches no item.
fn replay_ref(replay: &str) -> Option<ReplayRef> {
    let replay = parse(replay);
    Some(ReplayRef {
        replay_type: replay.get("replayType")?.as_str()?.parse().ok()?,
        id: replay.get("id").and_then(Json::as_f64).unwrap_or(f64::NAN),
    })
}

fn user_playlists(playlists: &str) -> Vec<UserPlaylist> {
    list(&parse(playlists))
        .iter()
        .map(UserPlaylist::from_json)
        .collect()
}

/// /v2/user/playlists' replay playlists the viewer can add to: indices into `list`.
#[wasm_bindgen]
pub fn editable_playlists(playlists: &str, now_ms: f64) -> Vec<u32> {
    let playlists = parse(playlists);
    let editable = list(&playlists)
        .iter()
        .enumerate()
        .filter(|(_, playlist)| picker::is_editable_replay_playlist(playlist, now_ms))
        .map(|(i, _)| i as u32);
    editable.collect()
}

/// The index of the replay's item in `playlist`, None when it has none.
#[wasm_bindgen]
pub fn entry_index(playlist: &str, replay: &str) -> Option<u32> {
    let replay = replay_ref(replay)?;
    UserPlaylist::from_json(&parse(playlist))
        .entry_index(replay)
        .map(|i| i as u32)
}

/// The dialog's rows: {title, cover, details, in, rowTitle} per playlist.
#[wasm_bindgen]
pub fn picker_rows(playlists: &str, replay: &str, website: &str) -> String {
    let replay = replay_ref(replay);
    let playlists = parse(playlists);
    let rows = list(&playlists).iter().map(|playlist| {
        let user = UserPlaylist::from_json(playlist);
        let is_in = replay.is_some_and(|replay| user.entry(replay).is_some());
        Json::Obj(object([
            ("title", Json::Str(user.title.clone())),
            (
                "cover",
                Json::Str(picker::playlist_cover_on(playlist, website)),
            ),
            ("details", Json::Str(user.details())),
            ("in", Json::Bool(is_in)),
            ("rowTitle", Json::str(picker::row_title(is_in))),
        ]))
    });
    Json::Arr(rows.collect()).stringify()
}

/// The note the dialog opens with: {value, placeholder}.
#[wasm_bindgen]
pub fn picker_note(playlists: &str, replay: &str) -> String {
    let note = match replay_ref(replay) {
        Some(replay) => picker::picker_note(&user_playlists(playlists), replay),
        None => picker::PickerNote {
            value: String::new(),
            placeholder: picker::NOTE_PLACEHOLDER.into(),
        },
    };
    Json::Obj(object([
        ("value", Json::Str(note.value)),
        ("placeholder", Json::Str(note.placeholder)),
    ]))
    .stringify()
}

#[wasm_bindgen]
pub fn note_hint(playlists: &str, replay: &str, saved: bool) -> String {
    let count = replay_ref(replay).map_or(0, |replay| {
        picker::containing_count(&user_playlists(playlists), replay)
    });
    picker::note_hint(count, saved)
}

/// The items whose note differs from `note`: [playlist index, item index] pairs.
#[wasm_bindgen]
pub fn note_targets(playlists: &str, replay: &str, note: &str) -> String {
    let Some(replay) = replay_ref(replay) else {
        return "[]".into();
    };
    let description = bsr_shell_core::number::js_trim(note);
    let targets = user_playlists(playlists)
        .iter()
        .enumerate()
        .filter_map(|(i, playlist)| {
            let at = playlist.entry_index(replay)?;
            (playlist.items[at].description != description)
                .then(|| Json::Arr(vec![Json::Num(i as f64), Json::Num(at as f64)]))
        })
        .collect();
    Json::Arr(targets).stringify()
}

/// The POST body adding the replay with `note`.
#[wasm_bindgen]
pub fn add_body(replay: &str, note: &str) -> String {
    replay_ref(replay)
        .map_or(Json::Null, |replay| Json::Arr(vec![replay.item(note)]))
        .stringify()
}

#[wasm_bindgen]
pub fn create_body(title: &str, replay: &str, note: &str) -> String {
    replay_ref(replay)
        .map_or(Json::Null, |replay| {
            picker::create_body(title, replay, note)
        })
        .stringify()
}

// ---- My maps (site/src/islands/start/maps-folder.svelte.ts)

/// What a picked folder is by its name and its entries' names (a JSON array): "map" (an Info.dat in it), "game" (Beat
/// Saber_Data in it), "data" (the levels folders in it), "wip" (CustomWIPLevels itself) or "levels" (a folder of maps).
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

/// An Info.dat's card (v2 / v4) as {song, sub, artist, mapper, bpm, cover, songFile, environment, sets:
/// [{characteristic, difficulties: [{difficulty, label}]}], badges: {characteristic, list (the Standard set's, else the
/// first set's difficulties in the game's order), others (the other sets' count)}}; null when it is no map info.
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

/// Whether a map (its folder and card texts) has every word of the filter `query`.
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

/// How long ago a map was saved ("3 min ago", a date past 60 days); ms since the epoch.
#[wasm_bindgen]
pub fn modified_ago(ms: f64, now_ms: f64) -> String {
    mapsfolder::ago(ms, now_ms)
}
