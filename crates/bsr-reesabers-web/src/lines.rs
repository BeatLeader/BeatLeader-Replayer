use bsr_shell_core::json::Json;
use bsr_shell_reesabers::{self as reesabers, Failure, RecordFailure, Scope, Situation, Source};
use wasm_bindgen::prelude::*;

use crate::links::link_of;
use crate::links::player_of;
use crate::links::records_of;
use crate::setup::slots_of;
use crate::{object, parse, setup};

fn failure(status: Option<u16>, error: &Option<String>) -> Failure<'_> {
    match status {
        Some(status) => Failure::Status(status),
        None => Failure::Failed(error.as_deref().unwrap_or("")),
    }
}

#[wasm_bindgen]
pub fn record_error(preset_id: f64, status: Option<u16>, error: Option<String>) -> String {
    let why = if status.is_none() && error.is_none() {
        RecordFailure::NotRecord
    } else {
        RecordFailure::Request(failure(status, &error))
    };
    reesabers::record_error(preset_id, why)
}

#[wasm_bindgen]
pub fn file_error(link: &str, status: Option<u16>, error: Option<String>) -> String {
    reesabers::file_error(link, failure(status, &error))
}

#[wasm_bindgen]
pub fn browse_error(status: Option<u16>, error: Option<String>) -> String {
    reesabers::browse_error(failure(status, &error))
}

#[allow(clippy::too_many_arguments)]
#[wasm_bindgen]
pub fn status_lines(
    tab: &str,
    link: &str,
    game_view: bool,
    source: &str,
    player: &str,
    mine: &str,
    uploads: &str,
    slots: &str,
    failure: &str,
    apply_error: &str,
    link_error: &str,
) -> String {
    let Some(scope) = Scope::ALL.into_iter().find(|scope| scope.tab() == tab) else {
        return Json::Null.stringify();
    };
    let (link, player, mine) = (link_of(link), player_of(player), setup(mine));
    let source = source.parse().unwrap_or(Source::Player);
    let shown = reesabers::effective(link.as_ref(), game_view, source, player.as_ref(), &mine);
    let uploads = parse(uploads);
    let uploads: Vec<&str> = uploads
        .as_array()
        .unwrap_or(&[])
        .iter()
        .filter_map(Json::as_str)
        .collect();
    let slots = parse(slots);
    let drawn = slots.as_array().map(|_| slots_of(&slots));
    let situation = Situation {
        shown,
        link: link.as_ref(),
        uploads: &uploads,
        drawn: drawn.as_deref(),
        failure,
        apply_error,
    };
    Json::Obj(object([
        ("status", Json::str(&scope.status(&situation))),
        (
            "errors",
            Json::str(&reesabers::errors_line(link_error, apply_error, failure)),
        ),
        ("note", Json::str(&scope.not_drawn_note(&shown))),
    ]))
    .stringify()
}

#[wasm_bindgen]
pub fn player_line(
    player: &str,
    name: &str,
    game_view: bool,
    source: &str,
    link: &str,
    records: &str,
) -> String {
    let player = player_of(player);
    let source = source.parse().unwrap_or(Source::Player);
    let link = link_of(link);
    let line = reesabers::player_line(
        player.as_ref().map(|setup| (name, setup)),
        game_view,
        source,
        link.as_ref(),
        &records_of(records),
    );
    Json::Obj(object([
        ("text", Json::str(&line.text)),
        ("copy", Json::Bool(line.copy)),
    ]))
    .stringify()
}

#[wasm_bindgen]
pub fn mine_note(
    link: &str,
    game_view: bool,
    source: &str,
    player: &str,
    mine: &str,
) -> Option<String> {
    let (link, player, mine) = (link_of(link), player_of(player), setup(mine));
    let source = source.parse().unwrap_or(Source::Player);
    let shown = reesabers::effective(link.as_ref(), game_view, source, player.as_ref(), &mine);
    let note = reesabers::mine_note(&shown, &mine, link.as_ref())?;
    Some(
        Json::Obj(object([
            ("text", Json::str(&note.text)),
            ("showMine", Json::Bool(note.show_mine)),
        ]))
        .stringify(),
    )
}
