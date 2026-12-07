use bsr_shell_core::json::Json;
use bsr_shell_library::playlist::vote::{self, Vote, VoteControl, VoteViewer};
use wasm_bindgen::prelude::*;

use crate::{object, optional_text, parse, status};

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
