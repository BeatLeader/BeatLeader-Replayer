use bsr_shell_core::json::Json;
use bsr_shell_reesabers::{
    self as reesabers, Link, Origin, PlayerSetup, PresetEntry, Reesetup, Scope, Setup, Shown,
    Source,
};
use wasm_bindgen::prelude::*;

use crate::{object, parse, scalar, setup};

#[wasm_bindgen]
pub fn parse_reesetup_param(text: Option<String>) -> String {
    let answer = match reesabers::parse_reesetup_param(text.as_deref()) {
        None => return Json::Null.stringify(),
        Some(Reesetup::Source(source)) => object([("source", Json::str(source.as_str()))]),
        Some(Reesetup::Setup(setup)) => object([("setup", setup.to_json())]),
        Some(Reesetup::Unreadable) => object([("unreadable", Json::Bool(true))]),
    };
    Json::Obj(answer).stringify()
}

#[wasm_bindgen]
pub fn parse_reesaber_param(text: Option<String>) -> String {
    entries_json(&reesabers::parse_reesaber_param(text.as_deref())).stringify()
}

#[wasm_bindgen]
pub fn setup_from_presets(entries: &str, records: &str) -> String {
    reesabers::setup_from_presets(&entries_of(entries), &records_of(records))
        .to_json()
        .stringify()
}

/// A fileId other than null or a number matches no file, as `===` does.
fn entries_of(entries: &str) -> Vec<PresetEntry> {
    let number = |value: Option<&Json>| value.and_then(Json::as_f64).unwrap_or(f64::NAN);
    parse(entries)
        .as_array()
        .unwrap_or(&[])
        .iter()
        .map(|entry| PresetEntry {
            preset_id: number(entry.get("presetId")),
            file_id: match entry.get("fileId") {
                Some(Json::Null) => None,
                file_id => Some(number(file_id)),
            },
        })
        .collect()
}

fn entries_json(entries: &[PresetEntry]) -> Json {
    let entries = entries.iter().map(|entry| {
        Json::Obj(object([
            ("presetId", Json::Num(entry.preset_id)),
            ("fileId", entry.file_id.map_or(Json::Null, Json::Num)),
        ]))
    });
    Json::Arr(entries.collect())
}

pub(crate) fn records_of(records: &str) -> Vec<(f64, Json)> {
    parse(records)
        .as_array()
        .unwrap_or(&[])
        .iter()
        .filter_map(|pair| match pair.as_array()? {
            [Json::Num(id), record] => Some((*id, record.clone())),
            _ => None,
        })
        .collect()
}

pub(crate) fn link_of(text: &str) -> Option<Link> {
    let value = parse(text);
    let text = value
        .get("text")
        .map(Json::to_js_string)
        .unwrap_or_default();
    if let Some(setup) = value.get("setup").filter(|setup| setup.truthy()) {
        let setup = Setup::normalize(Some(setup));
        return Some(Link::Setup { setup, text });
    }
    if value.get("pending").is_some_and(Json::truthy) {
        let entries = Vec::new();
        return Some(Link::Pending { entries, text });
    }
    let source = value.get("source").and_then(Json::as_str)?.parse().ok()?;
    Some(Link::Source { source, text })
}

fn link_json(link: &Link) -> Json {
    Json::Obj(match link {
        Link::Setup { setup, text } => {
            object([("setup", setup.to_json()), ("text", Json::str(text))])
        }
        Link::Pending { text, .. } => {
            object([("pending", Json::Bool(true)), ("text", Json::str(text))])
        }
        Link::Source { source, text } => object([
            ("source", Json::str(source.as_str())),
            ("text", Json::str(text)),
        ]),
    })
}

pub(crate) fn player_of(text: &str) -> Option<PlayerSetup> {
    let value = parse(text);
    if !value.truthy() {
        return None;
    }
    if value.get("loading").is_some_and(Json::truthy) {
        return Some(PlayerSetup::Loading);
    }
    Some(match value.get("setup").filter(|setup| setup.truthy()) {
        Some(setup) => PlayerSetup::Setup(Setup::normalize(Some(setup))),
        None => PlayerSetup::Missing,
    })
}

#[wasm_bindgen]
pub fn source_of(link: &str, setting: &JsValue) -> String {
    let source = reesabers::source_of(link_of(link).as_ref(), Some(&scalar(setting)));
    source.as_str().to_owned()
}

#[wasm_bindgen]
pub fn show_control(source: &str, game_view: bool, player: &str, name: &str) -> String {
    let source = source.parse().unwrap_or(Source::Player);
    let player = player_of(player);
    let control = reesabers::show_control(
        source,
        game_view,
        player.as_ref().map(|setup| (name, setup)),
    );
    Json::Obj(object([
        ("source", Json::str(control.source.as_str())),
        (
            "playerOff",
            control.player_off.as_deref().map_or(Json::Null, Json::str),
        ),
    ]))
    .stringify()
}

#[wasm_bindgen]
pub fn effective(
    link: &str,
    game_view: bool,
    source: &str,
    player: &str,
    mine: &str,
) -> Option<String> {
    let (link, player, mine) = (link_of(link), player_of(player), setup(mine));
    let source = source.parse().unwrap_or(Source::Player);
    let shown = reesabers::effective(link.as_ref(), game_view, source, player.as_ref(), &mine);
    let from = match shown {
        Shown::Wait => "wait",
        Shown::Nothing => return None,
        Shown::Setup(_, Origin::Link) => "link",
        Shown::Setup(_, Origin::Player) => "player",
        Shown::Setup(_, Origin::Mine) => "mine",
    };
    Some(from.to_owned())
}

#[wasm_bindgen]
pub fn read_link(reesetup: Option<String>, reesaber: Option<String>) -> String {
    let (link, error) = Link::read(reesetup.as_deref(), reesaber.as_deref());
    let entries = match &link {
        Some(Link::Pending { entries, .. }) => entries_json(entries),
        _ => Json::Arr(Vec::new()),
    };
    Json::Obj(object([
        ("link", link.as_ref().map_or(Json::Null, link_json)),
        ("entries", entries),
        ("error", Json::str(error.unwrap_or(""))),
    ]))
    .stringify()
}

#[wasm_bindgen]
pub fn resolve_link(text: &str, entries: &str, records: &str) -> String {
    let mut link = Link::Pending {
        entries: entries_of(entries),
        text: text.to_owned(),
    };
    let error = link.resolve(&records_of(records)).unwrap_or_default();
    let setup = match &link {
        Link::Setup { setup, .. } => setup.to_json(),
        _ => Json::Null,
    };
    Json::Obj(object([("setup", setup), ("error", Json::str(&error))])).stringify()
}

#[wasm_bindgen]
pub fn auto_opens(link: &str, from_player: bool, slots: &str) -> Vec<String> {
    let slots = parse(slots);
    let drawn: Vec<&str> = slots
        .as_array()
        .filter(|_| from_player)
        .unwrap_or(&[])
        .iter()
        .filter(|slot| slot.get("drawn").is_some_and(Json::truthy))
        .filter_map(|slot| slot.get("list").and_then(Json::as_str))
        .collect();
    let link = link_of(link);
    Scope::ALL
        .into_iter()
        .filter(|scope| scope.auto_open(link.as_ref(), &drawn))
        .map(|scope| scope.tab().to_owned())
        .collect()
}
