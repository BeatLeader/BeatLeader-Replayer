//! The Hit scores editor package, loaded when the editor first shows.
#![cfg(target_arch = "wasm32")]

mod advanced_form;
mod configs;
mod judgments;
mod samples;
mod text_items;

use bsr_shell_core::json::{optional_text, parse_or_null, texts, Json};
use bsr_shell_hud::hsv::{Details, Gameplay};
use bsr_shell_hud::hsvedit::advanced::{self, FormList, RowKind};
use bsr_shell_hud::hsvedit::{
    CutValue, Item, ListSpec, Style, StyleValue, TokenSet, BUILTINS, LISTS, MODES, SAMPLE_CUTS,
    TOKENS,
};
use wasm_bindgen::prelude::*;

fn token_set(name: &str) -> TokenSet {
    name.parse().unwrap_or(TokenSet::Format)
}

fn gameplay(name: &str) -> Gameplay {
    name.parse().unwrap_or(Gameplay::Normal)
}

fn item_of(kind: &str, value: String) -> Item {
    match kind {
        "tok" => Item::Token(value),
        "tag" => Item::Tag(value),
        _ => Item::Text(value),
    }
}

fn items_of(text: &str) -> Vec<Item> {
    let items = parse_or_null(text);
    items
        .as_array()
        .unwrap_or(&[])
        .iter()
        .map(|pair| {
            let pair = pair.as_array().unwrap_or(&[]);
            let part = |k: usize| pair.get(k).and_then(Json::as_str).unwrap_or("");
            item_of(part(0), part(1).to_owned())
        })
        .collect()
}

fn items_json(items: &[Item]) -> String {
    let pairs = items
        .iter()
        .map(|item| Json::Arr(vec![Json::str(item.kind()), Json::str(item.value())]));
    Json::Arr(pairs.collect()).stringify()
}

fn list_of(text: &str) -> Vec<Json> {
    match parse_or_null(text) {
        Json::Arr(items) => items,
        _ => Vec::new(),
    }
}

fn list_json(list: Vec<Json>) -> String {
    Json::Arr(list).stringify()
}

fn style_of(name: &str) -> Option<Style> {
    name.parse().ok()
}

fn style_value(value: &JsValue) -> StyleValue {
    if let Some(on) = value.as_bool() {
        return if on { StyleValue::On } else { StyleValue::None };
    }
    if let Some(n) = value.as_f64() {
        return StyleValue::Num(n);
    }
    value.as_string().map_or(StyleValue::None, StyleValue::Str)
}

fn cut_value(value: CutValue) -> &'static str {
    match value {
        CutValue::Total => "total",
        CutValue::Before => "before",
        CutValue::Center => "center",
        CutValue::After => "after",
        CutValue::TimeDependence => "td",
    }
}

fn list_json_spec(spec: &ListSpec) -> Json {
    let cuts: Vec<&str> = spec.cuts.iter().map(|cut| cut.as_str()).collect();
    Json::object([
        ("key", Json::str(spec.key)),
        ("title", Json::str(spec.title)),
        ("min", Json::Num(spec.min)),
        ("max", Json::Num(spec.max)),
        ("step", Json::Num(spec.step)),
        ("colored", Json::Bool(spec.colored)),
        ("value", Json::str(cut_value(spec.value))),
        ("cuts", texts(&cuts)),
        ("gameplay", Json::str(spec.gameplay.as_str())),
        ("token", optional_text(spec.token)),
        ("ctx", optional_text(spec.time_dependence.then_some("td"))),
        ("hint", Json::str(spec.hint)),
    ])
}

fn form_list_json(list: &FormList) -> Json {
    let (kind, fractional, bad_cut) = match list.kind {
        RowKind::Judgment => ("judgment", false, false),
        RowKind::Segment { fractional } => ("segment", fractional, false),
        RowKind::Display { bad_cut } => ("display", false, bad_cut),
    };
    Json::object([
        ("key", Json::str(list.key)),
        ("label", Json::str(list.label)),
        ("kind", Json::str(kind)),
        ("fractional", Json::Bool(fractional)),
        ("badCut", Json::Bool(bad_cut)),
        ("nullable", Json::Bool(list.nullable)),
    ])
}

fn details_json(details: &Details) -> String {
    let triple = |values: [f64; 3]| Json::Arr(values.map(Json::Num).to_vec());
    Json::object([
        (
            "gameplay",
            Json::str(details.gameplay.map_or("", Gameplay::as_str)),
        ),
        ("before", Json::Num(details.before)),
        ("center", Json::Num(details.center)),
        ("after", Json::Num(details.after)),
        ("total", Json::Num(details.total)),
        ("max", Json::Num(details.max)),
        ("cutNormal", triple(details.cut_normal)),
        ("notePosition", triple(details.note_position)),
        ("cutPoint", triple(details.cut_point)),
    ])
    .stringify()
}

#[wasm_bindgen]
pub fn tables() -> String {
    let tokens = TOKENS.iter().map(|token| {
        Json::object([
            ("letter", Json::str(token.letter)),
            ("label", Json::str(token.label)),
            ("hint", Json::str(token.hint)),
        ])
    });
    let context_tokens = [TokenSet::Format, TokenSet::TimeDependence, TokenSet::Plain]
        .map(|set| (set.as_str().to_owned(), texts(&set.letters())));
    let modes = MODES.iter().map(|mode| {
        Json::object([
            ("name", Json::str(mode.name)),
            ("label", Json::str(mode.label)),
            ("description", Json::str(mode.description)),
        ])
    });
    let samples = SAMPLE_CUTS.iter().map(|cut| {
        Json::object([
            ("label", Json::str(cut.label)),
            ("before", Json::Num(cut.before)),
            ("center", Json::Num(cut.center)),
            ("after", Json::Num(cut.after)),
        ])
    });
    let builtins = BUILTINS.iter().map(|builtin| {
        Json::object([
            ("id", Json::str(builtin.id())),
            ("name", Json::str(builtin.name)),
            ("kind", Json::str(builtin.kind())),
            ("note", Json::str(builtin.note)),
        ])
    });
    Json::object([
        ("TOKENS", Json::Arr(tokens.collect())),
        ("CONTEXT_TOKENS", Json::Obj(context_tokens.to_vec())),
        (
            "LISTS",
            Json::Arr(LISTS.iter().map(list_json_spec).collect()),
        ),
        ("MODES", Json::Arr(modes.collect())),
        ("SAMPLE_CUTS", Json::Arr(samples.collect())),
        ("BUILTINS", Json::Arr(builtins.collect())),
        (
            "FORM_LISTS",
            Json::Arr(advanced::LISTS.iter().map(form_list_json).collect()),
        ),
        ("DISPLAY_MODES", texts(&advanced::DISPLAY_MODES)),
    ])
    .stringify()
}
