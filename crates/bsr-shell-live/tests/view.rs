//! The live view's texts against web/live.js's render / onRefused / holdText / loadingText (tests/fixtures/js-live.json).

mod common;

use bsr_shell_core::json::Json;
use bsr_shell_live::view::{
    card_buttons, card_lines, hold_text, loading_text, pill, CardKind, HoldInput, PillInput,
    PillLoad,
};
use common::*;

/// live.js's esc().
fn esc(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '&' => "&amp;".to_owned(),
            '<' => "&lt;".to_owned(),
            '>' => "&gt;".to_owned(),
            '"' => "&quot;".to_owned(),
            '\'' => "&#39;".to_owned(),
            c => c.to_string(),
        })
        .collect()
}

fn flag(v: &Json, key: &str) -> bool {
    get(v, key) == &Json::Bool(true)
}

fn optional_text(v: &Json, key: &str) -> Option<String> {
    get(v, key).as_str().map(str::to_owned)
}

#[test]
fn the_pill_as_the_page() {
    let fx = fixture();
    let cases = arr(get(get(&fx, "view"), "pills"));
    assert!(cases.len() > 100);
    for c in cases {
        let i = get(c, "input");
        let load = get(i, "load");
        let input = PillInput {
            reconnecting: flag(i, "reconnecting"),
            load: load.truthy().then(|| PillLoad {
                menu: flag(load, "menu"),
                started: flag(load, "started"),
                keep_canvas: flag(load, "keepCanvas"),
                finished: flag(load, "finished"),
                edge: get(load, "edge").as_f64(),
            }),
            since_end: get(i, "sinceEnd").as_f64(),
            end_type: optional_text(i, "endType"),
            following: flag(i, "following"),
            delay: num(get(i, "delay")),
            song_time: num(get(i, "t")),
            newer: flag(i, "newer"),
            channel_in_menu: flag(i, "inMenu"),
            status: optional_text(i, "status"),
            viewers: get(i, "viewers").as_f64(),
        };
        let p = pill(&input);
        let mut html = format!(
            "<span class=\"liveDot\"></span><span class=\"liveText\">{}</span>",
            esc(&p.text)
        );
        if let Some(status) = &p.status {
            html += &format!("<span class=\"liveSub\">{}</span>", esc(status));
        }
        if let Some(viewers) = &p.viewers {
            html += &format!("<span class=\"liveViewers\" title=\"Watching now\">{viewers}</span>");
        }
        let o = get(c, "output");
        assert_eq!(
            (html.as_str(), p.state.as_str(), p.title.as_str()),
            (
                text(get(o, "html")),
                text(get(o, "state")),
                text(get(o, "title"))
            ),
            "{}",
            i.stringify()
        );
    }
}

#[test]
fn the_card_as_the_page() {
    let fx = fixture();
    let view = get(&fx, "view");
    for c in arr(get(view, "cards")) {
        let kind = match text(get(c, "kind")) {
            "connecting" => CardKind::Connecting,
            "offline" => CardKind::Offline,
            "private" => CardKind::Private,
            "friends" => CardKind::Friends,
            "login" => CardKind::Login,
            "missing" => CardKind::Missing,
            _ => CardKind::Refused,
        };
        let you = get(c, "you");
        let logged_in = you.truthy() && you.get("role").and_then(Json::as_str) != Some("anonymous");
        // the page escapes what it puts in its lines
        let (title, line) = card_lines(
            kind,
            &esc(text(get(c, "name"))),
            &esc(text(get(c, "playerId"))),
            &esc(text(get(c, "detail"))),
            logged_in,
        );
        let (login, profile) = card_buttons(kind);
        assert_eq!(
            (title.as_str(), line.as_str(), login, profile),
            (
                text(get(c, "title")),
                text(get(c, "text")),
                flag(c, "login"),
                flag(c, "profile")
            ),
            "{}",
            c.stringify()
        );
        assert_eq!(kind.as_str(), text(get(c, "kind")));
    }
    for c in arr(get(view, "refusals")) {
        let c = arr(c);
        assert_eq!(CardKind::of_refusal(text(&c[0])).as_str(), text(&c[1]));
    }
}

#[test]
fn the_hold_and_loading_lines_as_the_page() {
    let fx = fixture();
    let view = get(&fx, "view");
    for c in arr(get(view, "holds")) {
        let i = get(c, "input");
        let got = hold_text(&HoldInput {
            holding: flag(i, "holding"),
            user_paused: flag(i, "userPaused"),
            reconnecting: flag(i, "reconnecting"),
            paused_by_streamer: text(get(i, "status")) == "paused",
            next_map_coming: text(get(i, "kind")) == "menu" && flag(i, "over"),
            name: "Ann".into(),
        });
        assert_eq!(
            got.map_or(Json::Null, Json::Str),
            *get(c, "output"),
            "{}",
            i.stringify()
        );
    }
    for c in arr(get(view, "loadings")) {
        let i = get(c, "input");
        let got = loading_text(
            text(get(i, "kind")) == "menu",
            flag(i, "replayReady"),
            flag(i, "mapReady"),
            flag(i, "reconnecting"),
        );
        assert_eq!(got, text(get(c, "output")), "{}", i.stringify());
    }
}
