//! The Hit scores tab's editor (bsr_shell_hud::hsvedit) as a wasm module (site/src/app/pkg-hsvedit) the page loads when
//! the editor first shows, through site/src/app/hsv-edit.ts. Values cross as JSON text in the page's shapes: a text's
//! items as [kind, value] pairs, a judgment list as its JSON array; a lone surrogate in a text comes back as U+FFFD. An
//! index past a list leaves the list as it is.
//!
//! Build: `wasm-pack build crates/bsr-hsvedit-web --target web --out-dir ../../site/src/app/pkg-hsvedit --release`.
#![cfg(target_arch = "wasm32")]

use bsr_shell_core::json::{self, Json, Object};
use bsr_shell_hud::hsv::{Details, Gameplay};
use bsr_shell_hud::hsvedit::advanced::{self, FormList, RowKind};
use bsr_shell_hud::hsvedit::{
    self as e, CutValue, Item, ListSpec, Style, StyleValue, TokenSet, View, BUILTINS, LISTS, MODES,
    SAMPLE_CUTS, TOKENS,
};
use wasm_bindgen::prelude::*;

fn parse_json(text: &str) -> Json {
    json::parse(text).unwrap_or(Json::Null)
}

fn object<const N: usize>(entries: [(&str, Json); N]) -> Json {
    Json::Obj(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect::<Object>(),
    )
}

fn texts(items: &[&str]) -> Json {
    Json::Arr(items.iter().map(|item| Json::str(item)).collect())
}

fn optional_text(value: Option<&str>) -> Json {
    value.map_or(Json::Null, Json::str)
}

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
    let items = parse_json(text);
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
    match parse_json(text) {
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

/// null, undefined and false take the style off; true sets it; a number or a text is its value.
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
    object([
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
    object([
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
    object([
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

/// The tables the page reads, as one JSON object.
#[wasm_bindgen]
pub fn tables() -> String {
    let tokens = TOKENS.iter().map(|token| {
        object([
            ("letter", Json::str(token.letter)),
            ("label", Json::str(token.label)),
            ("hint", Json::str(token.hint)),
        ])
    });
    let context_tokens = [TokenSet::Format, TokenSet::TimeDependence, TokenSet::Plain]
        .map(|set| (set.as_str().to_owned(), texts(&set.letters())));
    let modes = MODES.iter().map(|mode| {
        object([
            ("name", Json::str(mode.name)),
            ("label", Json::str(mode.label)),
            ("description", Json::str(mode.description)),
        ])
    });
    let samples = SAMPLE_CUTS.iter().map(|cut| {
        object([
            ("label", Json::str(cut.label)),
            ("before", Json::Num(cut.before)),
            ("center", Json::Num(cut.center)),
            ("after", Json::Num(cut.after)),
        ])
    });
    let builtins = BUILTINS.iter().map(|builtin| {
        object([
            ("id", Json::str(builtin.id())),
            ("name", Json::str(builtin.name)),
            ("kind", Json::str(builtin.kind())),
            ("note", Json::str(builtin.note)),
        ])
    });
    object([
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

// ---- texts

#[wasm_bindgen]
pub fn parse(text: &str, tokens: &str) -> String {
    items_json(&e::parse(text, token_set(tokens)))
}

#[wasm_bindgen]
pub fn serialize(items: &str, tokens: &str) -> String {
    e::serialize(&items_of(items), token_set(tokens))
}

/// Each item's plain name.
#[wasm_bindgen]
pub fn labels(items: &str) -> Vec<String> {
    items_of(items).iter().map(e::label).collect()
}

/// {name, value (null for none), close}
#[wasm_bindgen]
pub fn tag_info(raw: &str) -> String {
    let info = e::tag_info(raw);
    object([
        ("name", Json::Str(info.name)),
        ("value", info.value.map_or(Json::Null, Json::Str)),
        ("close", Json::Bool(info.close)),
    ])
    .stringify()
}

/// The tag at `i`'s partner, -1 for none.
#[wasm_bindgen]
pub fn partner(items: &str, i: usize) -> i32 {
    let items = items_of(items);
    if i >= items.len() {
        return -1;
    }
    e::partner(&items, i).map_or(-1, |k| k as i32)
}

#[wasm_bindgen]
pub fn apply_style(items: &str, from: usize, to: usize, style: &str, value: &JsValue) -> String {
    let items = items_of(items);
    match style_of(style) {
        Some(style) if from <= to && to < items.len() => items_json(&e::apply_style(
            &items,
            from,
            to,
            style,
            &style_value(value),
        )),
        _ => items_json(&items),
    }
}

#[wasm_bindgen]
pub fn wrapped_by(items: &str, from: usize, to: usize, style: &str) -> bool {
    style_of(style).is_some_and(|style| e::wrapped_by(&items_of(items), from, to, style))
}

/// The size in effect at item `i` (a size tag's value as written).
#[wasm_bindgen]
pub fn size_at(items: &str, i: usize) -> Option<String> {
    e::size_at(&items_of(items), i)
}

/// A tag takes its partner with it.
#[wasm_bindgen]
pub fn remove_item(items: &str, i: usize) -> String {
    let items = items_of(items);
    if i >= items.len() {
        return items_json(&items);
    }
    items_json(&e::remove_item(&items, i))
}

#[wasm_bindgen]
pub fn insert_item(items: &str, at: usize, kind: &str, value: String) -> String {
    items_json(&e::insert_item(&items_of(items), at, item_of(kind, value)))
}

/// 0-255: the text's leading <alpha> tag, 255 without one.
#[wasm_bindgen]
pub fn opacity_of(text: &str) -> f64 {
    e::opacity_of(text)
}

#[wasm_bindgen]
pub fn with_opacity(text: &str, opacity: u32) -> String {
    e::with_opacity(text, opacity)
}

// ---- judgment lists

/// [{index, from, to}], ascending.
#[wasm_bindgen]
pub fn regions(list: &str, max: f64) -> String {
    let regions = e::regions(&list_of(list), max).into_iter().map(|region| {
        object([
            ("index", Json::Num(region.index as f64)),
            ("from", Json::Num(region.from)),
            ("to", Json::Num(region.to)),
        ])
    });
    Json::Arr(regions.collect()).stringify()
}

/// HSV's region for the value, -1 for none.
#[wasm_bindgen]
pub fn region_at(list: &str, value: f64) -> i32 {
    e::region_at(&list_of(list), value).map_or(-1, |i| i as i32)
}

#[wasm_bindgen]
pub fn split_region(list: &str, index: usize, value: f64) -> String {
    let list = list_of(list);
    if index >= list.len() {
        return list_json(list);
    }
    list_json(e::split_region(&list, index, value))
}

#[wasm_bindgen]
pub fn move_threshold(list: &str, index: usize, value: f64, step: f64) -> String {
    let list = list_of(list);
    if index >= list.len() {
        return list_json(list);
    }
    list_json(e::move_threshold(&list, index, value, step))
}

#[wasm_bindgen]
pub fn remove_region(list: &str, index: usize) -> String {
    let list = list_of(list);
    if index >= list.len() {
        return list_json(list);
    }
    list_json(e::remove_region(&list, index))
}

/// A note on the values no region covers.
#[wasm_bindgen]
pub fn coverage(list: &str, min: f64, required: bool) -> Option<String> {
    e::coverage(Some(&parse_json(list)), min, required)
}

/// The region's colour at the value, faded toward the one above.
#[wasm_bindgen]
pub fn color_at(list: &str, value: f64) -> Vec<f64> {
    e::color_at(&list_of(list), value)
}

fn spec(key: &str) -> &'static ListSpec {
    e::list_spec(key)
}

/// {min, max, step, cells, zoomed, zoomable}: the bar's range over the list's regions and the replay's values.
#[wasm_bindgen]
pub fn view_of(key: &str, list: &str, values: Option<Vec<f64>>, zoom: bool) -> String {
    let view = e::view_of(spec(key), &list_of(list), values.as_deref(), zoom);
    object([
        ("min", Json::Num(view.min)),
        ("max", Json::Num(view.max)),
        ("step", Json::Num(view.step)),
        ("cells", Json::Num(view.cells)),
        ("zoomed", Json::Bool(view.zoomed)),
        ("zoomable", Json::Bool(view.zoomable)),
    ])
    .stringify()
}

/// A bar cell's value: `min` and `step` are its view's.
#[wasm_bindgen]
pub fn cell_value(min: f64, step: f64, k: f64) -> f64 {
    let view = View {
        min,
        max: f64::NAN,
        step,
        cells: f64::NAN,
        zoomed: false,
        zoomable: false,
    };
    view.cell_value(k)
}

#[wasm_bindgen]
pub fn format_value(key: &str, value: f64) -> String {
    spec(key).format_value(value)
}

/// {middle, canSplit, upper}: the region's split point and its upper end's text.
#[wasm_bindgen]
pub fn region_numbers(key: &str, list: &str, i: usize) -> String {
    let numbers = spec(key).region_numbers(&list_of(list), i);
    object([
        ("middle", Json::Num(numbers.middle)),
        ("canSplit", Json::Bool(numbers.can_split)),
        ("upper", Json::Str(numbers.upper)),
    ])
    .stringify()
}

#[wasm_bindgen]
pub fn new_region(key: &str) -> String {
    spec(key).new_region().stringify()
}

// ---- samples

/// A cut of the total, its parts in proportion to their maximums (hsv-config.js judge's details).
#[wasm_bindgen]
pub fn sample_at(total: f64, gameplay_name: &str, time_dependence: f64) -> String {
    details_json(&e::sample_at(
        total,
        gameplay(gameplay_name),
        time_dependence,
    ))
}

#[wasm_bindgen]
pub fn sample_details(
    before: f64,
    center: f64,
    after: f64,
    gameplay_name: &str,
    time_dependence: f64,
) -> String {
    details_json(&e::sample_details(
        before,
        center,
        after,
        gameplay(gameplay_name),
        time_dependence,
    ))
}

/// The time dependency text's segment with a sample value.
#[wasm_bindgen]
pub fn time_dependence_preview(text: &str, config: &str) -> String {
    e::time_dependence_preview(text, &parse_json(config))
}

/// A time dependency as the config's %t shows it.
#[wasm_bindgen]
pub fn time_dependence_text(config: &str, time_dependence: f64) -> String {
    e::time_dependence_text(&parse_json(config), time_dependence)
}

/// 'format' or 'plain': a judgment's tokens are filled in only in Format mode.
#[wasm_bindgen]
pub fn token_set_for(config: &str) -> String {
    e::token_set_for(&parse_json(config)).as_str().to_owned()
}

// ---- checks

/// [{list, message, label}]: what is wrong with the config, each with a fix.
#[wasm_bindgen]
pub fn explain(config: &str) -> String {
    let problems = e::explain(&parse_json(config)).into_iter().map(|problem| {
        object([
            ("list", Json::str(problem.list)),
            ("message", Json::Str(problem.message)),
            ("label", Json::str(problem.label)),
        ])
    });
    Json::Arr(problems.collect()).stringify()
}

/// The config with explain's problem `index` fixed.
#[wasm_bindgen]
pub fn apply_fix(config: &str, index: usize) -> String {
    let mut config = parse_json(config);
    if let Some(problem) = e::explain(&config).get(index) {
        e::apply_fix(&mut config, &problem.fix);
    }
    config.stringify()
}

/// {config, renamed}: the keys that differ from HSV's only in case renamed.
#[wasm_bindgen]
pub fn canonical_keys(config: &str) -> String {
    let mut config = parse_json(config);
    let renamed = e::canonical_keys(&mut config);
    object([("config", config), ("renamed", Json::Num(renamed as f64))]).stringify()
}

// ---- configs

/// [{id, name, note, json}]: a new config's start points, a copy of `name`'s `config` first when given.
#[wasm_bindgen]
pub fn start_points(name: Option<String>, config: Option<String>) -> String {
    let current = config.map(|config| parse_json(&config));
    let current = name.as_deref().zip(current.as_ref());
    let points = e::start_points(current).into_iter().map(|point| {
        object([
            ("id", Json::str(point.id)),
            ("name", Json::Str(point.name)),
            ("note", Json::str(point.note)),
            ("json", point.json),
        ])
    });
    Json::Arr(points.collect()).stringify()
}

/// From an id, a ?hsvConfig= link or a /hsvconfig/<id> API URL.
#[wasm_bindgen]
pub fn config_id_of(text: &str) -> Option<String> {
    e::config_id_of(text)
}

#[wasm_bindgen]
pub fn to_hex(color: Vec<f64>) -> String {
    e::to_hex(&color)
}

#[wasm_bindgen]
pub fn from_hex(hex: &str) -> Vec<f64> {
    e::from_hex(hex).to_vec()
}

/// {config, message, warns}, or {error}: broken, incompatible and newer configs are refused.
#[wasm_bindgen]
pub fn import_text(text: &str, name: &str) -> String {
    match e::import_text(text, name) {
        Ok(imported) => object([
            ("config", imported.config),
            ("message", Json::Str(imported.message)),
            ("warns", Json::Bool(imported.warns)),
        ]),
        Err(error) => object([("error", Json::Str(error))]),
    }
    .stringify()
}

#[wasm_bindgen]
pub fn export_name(name: &str) -> String {
    e::export_name(name)
}

#[wasm_bindgen]
pub fn import_name(file: &str) -> String {
    e::import_name(file)
}

// ---- the Advanced form

fn form_list(key: &str) -> Option<&'static FormList> {
    advanced::LISTS.iter().find(|list| list.key == key)
}

fn edited(config: &str, edit: impl FnOnce(&mut Json)) -> String {
    let mut config = parse_json(config);
    edit(&mut config);
    config.stringify()
}

/// A new row of the form's list `key`.
#[wasm_bindgen]
pub fn new_item(key: &str) -> Option<String> {
    form_list(key).map(|list| advanced::new_item(list.kind).stringify())
}

#[wasm_bindgen]
pub fn new_chain_link() -> String {
    advanced::new_chain_link().stringify()
}

/// A number field's value: empty is `default`, `integer` truncates.
#[wasm_bindgen]
pub fn form_number(text: &str, integer: bool, default: f64) -> f64 {
    advanced::number(text, integer, default)
}

/// JS Number(text) || 0.
#[wasm_bindgen]
pub fn number_or_zero(text: &str) -> f64 {
    advanced::number_or_zero(text)
}

/// The display mode's index in DISPLAY_MODES (any case, none = "None"), -1 for another text.
#[wasm_bindgen]
pub fn display_mode(config: &str) -> i32 {
    advanced::display_mode(&parse_json(config)).map_or(-1, |i| i as i32)
}

/// [x, y, z] of the config's vector `key` (an array or an object), none without one.
#[wasm_bindgen]
pub fn vector(config: &str, key: &str) -> Option<Vec<f64>> {
    advanced::vector(&parse_json(config), key).map(|v| v.to_vec())
}

#[wasm_bindgen]
pub fn vector_toggle(config: &str, key: &str, on: bool) -> String {
    edited(config, |config| advanced::vector_toggle(config, key, on))
}

#[wasm_bindgen]
pub fn vector_set(config: &str, key: &str, axis: usize, value: f64) -> String {
    edited(config, |config| {
        advanced::vector_set(config, key, axis, value)
    })
}

/// The item with the colour's red, green and blue from `hex` (its 4th value kept).
#[wasm_bindgen]
pub fn color_rgb(item: &str, hex: &str) -> String {
    edited(item, |item| advanced::color_rgb(item, hex))
}

/// The item with the colour's 4th value from the field's text.
#[wasm_bindgen]
pub fn color_alpha(item: &str, text: &str) -> String {
    edited(item, |item| advanced::color_alpha(item, text))
}

#[wasm_bindgen]
pub fn list_up(config: &str, key: &str, i: usize) -> String {
    edited(config, |config| advanced::list_up(config, key, i))
}

#[wasm_bindgen]
pub fn list_remove(config: &str, key: &str, i: usize) -> String {
    edited(config, |config| advanced::list_remove(config, key, i))
}

#[wasm_bindgen]
pub fn list_add(config: &str, key: &str) -> String {
    edited(config, |config| {
        if let Some(list) = form_list(key) {
            advanced::list_add(config, key, list.kind);
        }
    })
}

#[wasm_bindgen]
pub fn list_enable(config: &str, key: &str, on: bool) -> String {
    edited(config, |config| advanced::list_enable(config, key, on))
}
