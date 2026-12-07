//! The chrome's chips, cards and page title: bsr-shell-library's cards.

use bsr_shell_core::json::{self, Json};
use bsr_shell_library::cards::{self, Badge, Facts, PlayerLine, StatIcon};
use wasm_bindgen::prelude::*;

fn str_or_null(text: Option<String>) -> Json {
    text.map_or(Json::Null, Json::Str)
}

/// The fields a badge has (the page's markup leaves the others' attributes out).
fn badge(b: Badge) -> Json {
    let mut fields = vec![("text".into(), Json::Str(b.text))];
    if !b.title.is_empty() {
        fields.push(("title".into(), Json::Str(b.title)));
    }
    if !b.class.css().is_empty() {
        fields.push(("class".into(), Json::str(b.class.css())));
    }
    if let Some(background) = b.background {
        fields.push(("background".into(), Json::str(background)));
    }
    if b.star {
        fields.push(("star".into(), Json::Bool(true)));
    }
    Json::Obj(fields)
}

/// The chips', the cards' and the page title's texts. `state`: JSON {score, player, replay, session, board (the
/// leaderboard's {bpm, stats}), difficulty, mode, label, modifiers, outdated, leaderboardId, key, song: {name, subName,
/// author, mapper}, isPreview}; `host`: the page's (the website's links). Answers JSON {replayPlayer: {name, id} (the
/// player shown without a profile), difficultyBadge, difficultyColor, playerSub, songBadges: [{text, title, class,
/// star, background?}], mapTypes: [{bit, name, title, fg, bg, file}], mapStats: [{icon: {fa} | {file}, parts: [{label,
/// value, title, after}]}], playerBadges, playerRanks (the shown player's), playerStats: [{label, value, class}],
/// playerLines: [{text, bold?, date? (ms: the platform writes it bold)}], songLink: {href, site}, leaderboardUrl,
/// beatsaverUrl, playerLink, title: {title, description, album, artist} (null without a song name)}.
#[wasm_bindgen]
pub fn info_cards(state: &str, host: &str) -> String {
    let state = json::parse(state).unwrap_or(Json::Null);
    let field = |key: &str| state.get(key).filter(|v| **v != Json::Null);
    let text = |key: &str| field(key).and_then(Json::as_str);
    let facts = Facts {
        score: field("score"),
        player: field("player"),
        replay: field("replay"),
        session: field("session"),
        board: field("board"),
        difficulty: text("difficulty"),
        mode: text("mode"),
        label: text("label"),
        modifiers: text("modifiers").unwrap_or(""),
        outdated: field("outdated").is_some_and(Json::truthy),
    };
    let replay_player = match (facts.player, facts.shown_player()) {
        (None, Some((name, id))) => Json::Obj(vec![
            ("name".into(), Json::Str(name)),
            ("id".into(), Json::Str(id)),
        ]),
        _ => Json::Null,
    };
    let leaderboard_url = text("leaderboardId")
        .filter(|id| !id.is_empty())
        .map(|id| cards::leaderboard_url(host, id));
    let beatsaver_url = text("key")
        .filter(|key| !key.is_empty())
        .map(cards::beatsaver_url);
    let song_link = match (&leaderboard_url, &beatsaver_url) {
        (Some(href), _) => Json::Obj(vec![
            ("href".into(), Json::str(href)),
            ("site".into(), Json::Bool(true)),
        ]),
        (None, Some(href)) => Json::Obj(vec![
            ("href".into(), Json::str(href)),
            ("site".into(), Json::Bool(false)),
        ]),
        _ => Json::Null,
    };
    let map_types = facts
        .map_types()
        .into_iter()
        .map(|t| {
            Json::Obj(vec![
                ("bit".into(), Json::Num(f64::from(t.bit))),
                ("name".into(), Json::str(t.name)),
                ("title".into(), Json::str(t.title)),
                ("fg".into(), Json::str(t.fg)),
                ("bg".into(), Json::str(t.bg)),
                ("file".into(), Json::Str(format!("{}.svg", t.icon))),
            ])
        })
        .collect();
    let map_stats = facts
        .map_stats()
        .into_iter()
        .map(|line| {
            let icon = match line.icon {
                StatIcon::Fa(name) => ("fa", name),
                StatIcon::File(name) => ("file", name),
            };
            let parts = line
                .parts
                .into_iter()
                .map(|p| {
                    Json::Obj(vec![
                        ("label".into(), Json::Str(p.label)),
                        ("value".into(), Json::Str(p.value)),
                        ("title".into(), Json::Str(p.title)),
                        ("after".into(), Json::Bool(p.after)),
                    ])
                })
                .collect();
            Json::Obj(vec![
                (
                    "icon".into(),
                    Json::Obj(vec![(icon.0.into(), Json::str(icon.1))]),
                ),
                ("parts".into(), Json::Arr(parts)),
            ])
        })
        .collect();
    let player_stats = facts
        .player_stats()
        .into_iter()
        .map(|p| {
            Json::Obj(vec![
                ("label".into(), Json::Str(p.label)),
                ("value".into(), Json::Str(p.value)),
                ("class".into(), Json::str(p.class.css())),
            ])
        })
        .collect();
    let player_lines = facts
        .player_lines()
        .into_iter()
        .map(|line| match line {
            PlayerLine::Played { ms } => Json::Obj(vec![
                ("text".into(), Json::str("Played ")),
                ("date".into(), Json::Num(ms)),
            ]),
            PlayerLine::On { headset } => Json::Obj(vec![
                ("text".into(), Json::str("On ")),
                ("bold".into(), Json::Str(headset)),
            ]),
            PlayerLine::Game { text } => Json::Obj(vec![("text".into(), Json::Str(text))]),
        })
        .collect();
    let song = field("song");
    let song_text = |key: &str| {
        song.and_then(|s| s.get(key))
            .filter(|v| v.truthy())
            .map_or_else(String::new, Json::to_js_string)
    };
    let title = if song_text("name").is_empty() {
        Json::Null
    } else {
        let player_name = facts
            .player
            .and_then(|p| p.get("name"))
            .map_or_else(String::new, Json::to_js_string);
        let t = cards::page_title(
            &cards::Song {
                name: song_text("name"),
                sub_name: song_text("subName"),
                author: song_text("author"),
                mapper: song_text("mapper"),
            },
            &player_name,
            facts.difficulty,
            facts.mode,
            field("isPreview").is_some_and(Json::truthy),
        );
        Json::Obj(vec![
            ("title".into(), Json::Str(t.title)),
            ("description".into(), Json::Str(t.description)),
            ("album".into(), Json::Str(t.album)),
            ("artist".into(), Json::Str(t.artist)),
        ])
    };
    let texts = |list: Vec<String>| Json::Arr(list.into_iter().map(Json::Str).collect());
    Json::Obj(vec![
        ("replayPlayer".into(), replay_player),
        (
            "difficultyBadge".into(),
            Json::Str(facts.difficulty_badge()),
        ),
        (
            "difficultyColor".into(),
            facts
                .difficulty
                .and_then(cards::difficulty)
                .map_or(Json::Null, |d| Json::str(d.1)),
        ),
        ("playerSub".into(), Json::Str(facts.player_sub())),
        (
            "songBadges".into(),
            Json::Arr(facts.song_badges().into_iter().map(badge).collect()),
        ),
        ("mapTypes".into(), Json::Arr(map_types)),
        ("mapStats".into(), Json::Arr(map_stats)),
        (
            "playerBadges".into(),
            Json::Arr(facts.player_badges().into_iter().map(badge).collect()),
        ),
        // the replay's name alone has no ranks
        (
            "playerRanks".into(),
            texts(Facts::player_ranks(facts.player)),
        ),
        ("playerStats".into(), Json::Arr(player_stats)),
        ("playerLines".into(), Json::Arr(player_lines)),
        ("songLink".into(), song_link),
        ("leaderboardUrl".into(), str_or_null(leaderboard_url)),
        ("beatsaverUrl".into(), str_or_null(beatsaver_url)),
        (
            "playerLink".into(),
            str_or_null(facts.player.map(|p| cards::player_url(host, p))),
        ),
        ("title".into(), title),
    ])
    .stringify()
}

/// A BSOR header's map hash: lowercase, without custom_level_, 40 characters.
#[wasm_bindgen]
pub fn replay_map_hash(hash: &str) -> String {
    cards::replay_hash(hash)
}

/// A BeatSaver zip whose URL lacks the replay's hash is another version of the map.
#[wasm_bindgen]
pub fn map_outdated(zip_url: Option<String>, hash: &str) -> bool {
    cards::outdated(zip_url.as_deref(), hash)
}
