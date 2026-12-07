//! The ReeSabers setups as a wasm module (site/src/app/pkg-reesabers) the page loads on its first ReeSabers use,
//! through site/src/app/reesabers-setup.js. Values cross as JSON text: a lone surrogate in a text comes back as U+FFFD.
//!
//! Build: `wasm-pack build crates/bsr-reesabers-web --target web --out-dir ../../site/src/app/pkg-reesabers --release`.
#![cfg(target_arch = "wasm32")]

mod plan;
mod portal;

use std::cell::RefCell;

use bsr_shell_core::json::{self, Json, Object};
use bsr_shell_reesabers::{
    self as reesabers, Category, Failure, Group, Input, Link, Origin, PlayerSetup, PresetEntry,
    ProfileBody, ProfileChange, ProfileLoad, ProfileReply, RecordFailure, Reesetup, RemoveAnswer,
    Scope, Setup, Shown, Situation, SlotInfo, Sort, Source, CATEGORIES, COLOR_INPUTS,
    COLOR_SOURCES, COLOR_TYPES, FILE_CACHE, LISTS, MAX_GROUPS, NOTES_COLOR, ROOT_NAMES, SOURCES,
    TAGS, TWEAK_INPUTS, UNREADABLE_LINK, VISIBILITY_FLAGS,
};
use wasm_bindgen::prelude::*;

pub use plan::ExtPlan;

fn parse(text: &str) -> Json {
    json::parse(text).unwrap_or(Json::Null)
}

fn setup(text: &str) -> Setup {
    Setup::normalize(Some(&parse(text)))
}

/// A number or a text; anything else is null.
fn scalar(value: &JsValue) -> Json {
    value
        .as_f64()
        .map(Json::Num)
        .or_else(|| value.as_string().map(Json::Str))
        .unwrap_or(Json::Null)
}

pub(crate) fn object<const N: usize>(entries: [(&str, Json); N]) -> Object {
    entries
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect()
}

fn texts(items: &[&str]) -> Json {
    Json::Arr(items.iter().map(|item| Json::str(item)).collect())
}

fn range(bounds: [f64; 2]) -> Json {
    Json::Arr(bounds.map(Json::Num).to_vec())
}

fn bit_name((bit, name): (u32, &str)) -> Json {
    Json::Obj(object([
        ("bit", Json::Num(f64::from(bit))),
        ("name", Json::str(name)),
    ]))
}

fn category_json(category: &Category) -> Json {
    let roots = category
        .roots
        .iter()
        .map(|&root| Json::Num(f64::from(root)));
    let mut out = object([
        ("id", Json::str(category.id)),
        ("name", Json::str(category.name)),
        ("roots", Json::Arr(roots.collect())),
        ("part", Json::Num(f64::from(category.part))),
        ("lists", texts(category.lists)),
        ("drawn", Json::Bool(category.drawn)),
        ("shown", Json::Bool(category.shown)),
    ]);
    if let Some(note) = category.note {
        out.push(("note".to_owned(), Json::str(note)));
    }
    Json::Obj(out)
}

fn input_json(input: &Input) -> Json {
    let mut out = object([
        ("key", Json::str(input.key)),
        ("label", Json::str(input.label)),
        ("slider", range(input.slider)),
        ("field", range(input.field)),
        ("percent", Json::Bool(input.percent)),
    ]);
    if let Some(types) = input.types {
        let types = types.iter().map(|&kind| Json::Num(f64::from(kind)));
        out.push(("types".to_owned(), Json::Arr(types.collect())));
    }
    Json::Obj(out)
}

fn category_index(category: Option<&Category>) -> Option<usize> {
    let category = category?;
    CATEGORIES
        .iter()
        .position(|known| std::ptr::eq(known, category))
}

/// The tables the page reads, as one JSON object.
#[wasm_bindgen]
pub fn tables() -> String {
    let lists = LISTS.iter().map(|list| {
        Json::Obj(object([
            ("key", Json::str(list.key)),
            ("category", Json::str(list.category)),
            ("name", Json::str(list.name)),
        ]))
    });
    let flags = VISIBILITY_FLAGS
        .iter()
        .map(|&(key, label)| texts(&[key, label]));
    let sources = SOURCES
        .iter()
        .map(|&(source, name)| texts(&[source.as_str(), name]));
    let sorts = Sort::ALL
        .iter()
        .map(|sort| texts(&[sort.id(), sort.label()]));
    let scopes = Scope::ALL.map(|scope| {
        let categories: Vec<&str> = scope.categories().map(|category| category.id).collect();
        Json::Obj(object([
            ("tab", Json::str(scope.tab())),
            ("categories", texts(&categories)),
            ("lists", texts(&scope.lists().collect::<Vec<_>>())),
            ("parts", Json::Num(f64::from(scope.parts()))),
            ("one", Json::str(scope.one())),
            ("many", Json::str(scope.many())),
        ]))
    });
    Json::Obj(object([
        ("MAX_GROUPS", Json::Num(MAX_GROUPS as f64)),
        ("UNREADABLE_LINK", Json::str(UNREADABLE_LINK)),
        (
            "CATEGORIES",
            Json::Arr(CATEGORIES.iter().map(category_json).collect()),
        ),
        ("LISTS", Json::Arr(lists.collect())),
        (
            "PARTS",
            Json::Arr(reesabers::parts().map(bit_name).collect()),
        ),
        ("TAGS", Json::Arr(TAGS.into_iter().map(bit_name).collect())),
        ("ROOT_NAMES", texts(&ROOT_NAMES)),
        ("COLOR_TYPES", texts(&COLOR_TYPES)),
        ("COLOR_SOURCES", texts(&COLOR_SOURCES)),
        (
            "COLOR_INPUTS",
            Json::Arr(COLOR_INPUTS.iter().map(input_json).collect()),
        ),
        ("NOTES_COLOR", Json::Num(f64::from(NOTES_COLOR))),
        (
            "TWEAK_INPUTS",
            Json::Arr(TWEAK_INPUTS.iter().map(input_json).collect()),
        ),
        ("VISIBILITY_FLAGS", Json::Arr(flags.collect())),
        ("SOURCES", Json::Arr(sources.collect())),
        ("SCOPES", Json::Arr(scopes.to_vec())),
        ("SAVING", Json::str(reesabers::SAVING)),
        ("KEPT", Json::str(reesabers::KEPT)),
        ("LINK_COPIED", Json::str(reesabers::LINK_COPIED)),
        ("SORTS", Json::Arr(sorts.collect())),
        ("FILE_CACHE", Json::Num(FILE_CACHE as f64)),
    ]))
    .stringify()
}

/// An index into the tables' LISTS.
#[wasm_bindgen]
pub fn list_of(key: &JsValue) -> Option<usize> {
    reesabers::list_index(&key.as_string()?)
}

/// An index into the tables' CATEGORIES.
#[wasm_bindgen]
pub fn category_of(id: &JsValue) -> Option<usize> {
    category_index(reesabers::category_of(&id.as_string()?))
}

/// An index into the tables' CATEGORIES.
#[wasm_bindgen]
pub fn category_of_root(root_type: &JsValue) -> Option<usize> {
    let root_type = root_type.as_f64().map(Json::Num);
    category_index(reesabers::category_of_root(root_type.as_ref()))
}

#[wasm_bindgen]
pub fn id_of(value: &JsValue) -> Option<f64> {
    reesabers::id_of(Some(&scalar(value)))
}

#[wasm_bindgen]
pub fn normalize_record(record: &str) -> String {
    reesabers::normalize_record(&parse(record))
        .unwrap_or(Json::Null)
        .stringify()
}

thread_local! {
    /// normalize_setup's last document and answer: the page normalizes its stored setup many times a render, and
    /// parsing dominates the call.
    static LAST_SETUP: RefCell<(String, String)> = const { RefCell::new((String::new(), String::new())) };
}

#[wasm_bindgen]
pub fn normalize_setup(document: &str) -> String {
    LAST_SETUP.with_borrow_mut(|(last, answer)| {
        if last != document {
            *answer = setup(document).to_json().stringify();
            *last = document.to_owned();
        }
        answer.clone()
    })
}

#[wasm_bindgen]
pub fn is_empty(setup_document: &str) -> bool {
    setup(setup_document).is_empty()
}

#[wasm_bindgen]
pub fn preset_ids(setup_document: &str) -> Vec<f64> {
    setup(setup_document).preset_ids()
}

#[wasm_bindgen]
pub fn new_group(preset_id: &JsValue, file_id: &JsValue) -> String {
    Group::new(&scalar(preset_id), &scalar(file_id))
        .map_or(Json::Null, |group| group.to_json())
        .stringify()
}

#[wasm_bindgen]
pub fn encode_setup(setup_document: &str) -> String {
    reesabers::encode_setup(&setup(setup_document))
}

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

/// `entries`: parseReesaberParam's; `records`: [presetId, record] pairs.
#[wasm_bindgen]
pub fn setup_from_presets(entries: &str, records: &str) -> String {
    reesabers::setup_from_presets(&entries_of(entries), &records_of(records))
        .to_json()
        .stringify()
}

/// parseReesaberParam's entries. A fileId other than null or a number matches no file, as `===` does.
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

/// [presetId, record] pairs.
fn records_of(records: &str) -> Vec<(f64, Json)> {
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

/// The page's link: {setup, text}, {pending, text} or {source, text} (a pending one's entries aren't needed here).
fn link_of(text: &str) -> Option<Link> {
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

/// The replay player's: {loading}, {setup} or {none}; null for no replay player.
fn player_of(text: &str) -> Option<PlayerSetup> {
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

/// Where the setup that shows comes from: "link", "player", "mine", "wait" (the link's presets or the player's setup
/// load), none for nothing. `mine`: the viewer's stored setup document.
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

/// The page's ?reesetup= / ?reesaber=: {link, entries (a pending link's presets), error}.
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

/// A pending link (`text`, its `entries`) once its presets are in (`records`: [presetId, record] pairs): {setup, error}.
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

/// The tabs whose ReeSabers sub-tab opens: by the page's link, or by the replay player's setup (`from_player`) drawing
/// in them (`slots`: loadSetup's).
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

/// Group `index` of list `key` on the other hand too: {setup}, {error} when that hand is full, {} for a list without one.
#[wasm_bindgen]
pub fn mirror_group(setup_document: &str, key: &str, index: usize) -> String {
    Json::Obj(
        match reesabers::mirror_group(&setup(setup_document), key, index) {
            Ok(Some(next)) => object([("setup", next.to_json())]),
            Ok(None) => Object::new(),
            Err(full) => object([("error", Json::str(&full))]),
        },
    )
    .stringify()
}

/// A portal file added to lists (`lists`: their keys, JSON) of the viewer's own setup: {setup, showMine, message}.
/// `source`: what shows; `link`: the page's link.
#[wasm_bindgen]
pub fn add_file(
    setup_document: &str,
    record: &str,
    file_id: f64,
    lists: &str,
    source: &str,
    link: &str,
) -> String {
    let lists = parse(lists);
    let lists: Vec<&str> = lists
        .as_array()
        .unwrap_or(&[])
        .iter()
        .filter_map(Json::as_str)
        .collect();
    let source = source.parse().unwrap_or(Source::Player);
    let link = link_of(link);
    let record = parse(record);
    let added = reesabers::add_file(
        &setup(setup_document),
        &record,
        file_id,
        &lists,
        source,
        link.as_ref(),
    );
    Json::Obj(object([
        ("setup", added.setup.to_json()),
        ("showMine", Json::Bool(added.show_mine)),
        ("message", Json::str(&added.message)),
    ]))
    .stringify()
}

fn reply_object(reply: ProfileReply) -> Object {
    let change = match reply.change {
        ProfileChange::Saved => "saved",
        ProfileChange::Cleared => "cleared",
        ProfileChange::LoggedOut => "loggedOut",
        ProfileChange::Unchanged => "unchanged",
    };
    object([
        ("change", Json::str(change)),
        ("text", Json::str(&reply.text)),
        ("error", Json::Bool(reply.error)),
    ])
}

fn reply_json(reply: ProfileReply) -> String {
    Json::Obj(reply_object(reply)).stringify()
}

/// The page's profile: {setup, shown, updated, presets}.
pub(crate) fn body_json(body: &ProfileBody) -> Json {
    Json::Obj(object([
        ("setup", body.setup.to_json()),
        ("shown", Json::Bool(body.shown)),
        ("updated", body.updated.clone().unwrap_or(Json::Null)),
        ("presets", Json::Arr(body.presets.clone())),
    ]))
}

/// PUT /user/reesabers's answer: {change, text, error}, a saved one's with {profile: {setup, shown, updated, presets}}.
/// `status` none when the request failed (`text`: its error), else `text` the answer's.
#[wasm_bindgen]
pub fn save_reply(status: Option<u16>, text: &str) -> String {
    let (answer, body) = reesabers::save_answer(status, text);
    let mut out = reply_object(reesabers::save_reply(answer));
    if let Some(body) = body {
        out.push(("profile".to_owned(), body_json(&body)));
    }
    Json::Obj(out).stringify()
}

/// GET /user/reesabers's answer: {profile: {setup, shown, updated, presets}, {none: true} or null (not read)}, or
/// {loggedOut: true}. `status` none when the request failed; `text`: the answer's.
#[wasm_bindgen]
pub fn load_profile(status: Option<u16>, text: &str) -> String {
    let profile = match reesabers::load_answer(status, text) {
        ProfileLoad::LoggedOut => {
            return Json::Obj(object([("loggedOut", Json::Bool(true))])).stringify()
        }
        ProfileLoad::Setup(body) => body_json(&body),
        ProfileLoad::Empty => Json::Obj(object([("none", Json::Bool(true))])),
        ProfileLoad::Unread => Json::Null,
    };
    Json::Obj(object([("profile", profile)])).stringify()
}

/// The page's profile ([`load_profile`]'s) as the shell reads it.
fn profile_of(text: &str) -> Option<ProfileLoad> {
    let profile = parse(text);
    if !profile.truthy() {
        return None;
    }
    let none = profile.get("none").is_some_and(Json::truthy);
    let setup = profile.get("setup").filter(|setup| setup.truthy());
    Some(match setup {
        Some(setup) if !none => ProfileLoad::Setup(Box::new(ProfileBody {
            setup: Setup::normalize(Some(setup)),
            shown: profile.get("shown").is_some_and(Json::truthy),
            presets: Vec::new(),
            updated: None,
        })),
        _ => ProfileLoad::Empty,
    })
}

/// The profile box's line for the page's profile ([`load_profile`]'s).
#[wasm_bindgen]
pub fn profile_line(profile: &str, supporter: bool) -> String {
    reesabers::profile_line(profile_of(profile).as_ref(), supporter)
}

/// DELETE /user/reesabers's answer, as [`save_reply`].
#[wasm_bindgen]
pub fn remove_reply(status: Option<u16>, text: &str) -> String {
    reply_json(reesabers::remove_reply(match status {
        None => RemoveAnswer::Failed(text),
        Some(status) => RemoveAnswer::Status(status),
    }))
}

#[wasm_bindgen]
pub fn files_for(preset: &str, list_key: &JsValue) -> String {
    let preset = parse(preset);
    let list_key = list_key.as_string().unwrap_or_default();
    let files = reesabers::files_for(&preset, &list_key);
    Json::Arr(files.into_iter().cloned().collect()).stringify()
}

#[wasm_bindgen]
pub fn save_hint(message: Option<String>) -> String {
    reesabers::save_hint(message.as_deref().unwrap_or("")).to_owned()
}

/// loadSetup's slots (ext.ts): a slot's file, preset and author only when the records have them.
fn slots_of(slots: &Json) -> Vec<SlotInfo> {
    let number = |slot: &Json, key: &str| slot.get(key).and_then(Json::as_f64).unwrap_or(f64::NAN);
    slots
        .as_array()
        .unwrap_or(&[])
        .iter()
        .filter_map(|slot| {
            let list = reesabers::list_of(slot.get("list")?.as_str()?)?;
            Some(SlotInfo {
                list: list.key,
                index: number(slot, "index") as u8,
                preset_id: number(slot, "presetId"),
                file_id: number(slot, "fileId"),
                file: slot.get("file").cloned(),
                preset: slot.get("preset").cloned(),
                author: slot.get("author").cloned(),
                drawn: slot.get("drawn").is_some_and(Json::truthy),
            })
        })
        .collect()
}

/// The first drawn saber slot of loadSetup's `slots`: its index.
#[wasm_bindgen]
pub fn first_saber(slots: &str) -> Option<usize> {
    let slots = slots_of(&parse(slots));
    let outcome = reesabers::Outcome {
        slots,
        errors: Vec::new(),
    };
    let first = outcome.first_saber()?;
    outcome
        .slots
        .iter()
        .position(|slot| std::ptr::eq(slot, first))
}

/// The setup without the presets the portal doesn't have (`missing`: [presetId, error] pairs) and `known` has no
/// record of: {setup, errors} (those presets' errors in the setup's order).
#[wasm_bindgen]
pub fn leave_out(setup_document: &str, missing: &str, known: Vec<f64>) -> String {
    let missing: Vec<(f64, String)> = parse(missing)
        .as_array()
        .unwrap_or(&[])
        .iter()
        .filter_map(|pair| match pair.as_array()? {
            [Json::Num(id), error] => Some((*id, error.to_js_string())),
            _ => None,
        })
        .collect();
    let (setup, errors) =
        reesabers::leave_out(&setup(setup_document), &missing, |id| known.contains(&id));
    let errors = errors.iter().map(|error| Json::str(error)).collect();
    Json::Obj(object([
        ("setup", setup.to_json()),
        ("errors", Json::Arr(errors)),
    ]))
    .stringify()
}

fn failure(status: Option<u16>, error: &Option<String>) -> Failure<'_> {
    match status {
        Some(status) => Failure::Status(status),
        None => Failure::Failed(error.as_deref().unwrap_or("")),
    }
}

/// A preset's viewer record that did not come: `status` an HTTP error's, else `error` the request's own message;
/// neither: the answer is no preset record.
#[wasm_bindgen]
pub fn record_error(preset_id: f64, status: Option<u16>, error: Option<String>) -> String {
    let why = if status.is_none() && error.is_none() {
        RecordFailure::NotRecord
    } else {
        RecordFailure::Request(failure(status, &error))
    };
    reesabers::record_error(preset_id, why)
}

/// A preset file's download (`link`) that failed: `status` an HTTP error's, else `error` the request's own message.
#[wasm_bindgen]
pub fn file_error(link: &str, status: Option<u16>, error: Option<String>) -> String {
    reesabers::file_error(link, failure(status, &error))
}

/// The browser's page that did not load: `status` an HTTP error's, else `error` the request's own message.
#[wasm_bindgen]
pub fn browse_error(status: Option<u16>, error: Option<String>) -> String {
    reesabers::browse_error(failure(status, &error))
}

/// A tab's (`tab`) lines: {status, errors, note}. `link`, `game_view`, `source`, `player` and `mine` as
/// [`effective`]'s; `uploads`: the categories uploaded models draw instead (JSON); `slots`: the module's (loadSetup's,
/// JSON; null: nothing applied).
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

/// The replay player's line: {text, copy} (copy: the setup can be copied to the viewer's own). `player` as
/// [`effective`]'s, `name` the player's; `records`: [presetId, record] pairs.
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

/// When the viewer's own setup shows while another one does: JSON {text, showMine}, none when it shows or is empty.
/// The arguments as [`effective`]'s.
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
