use bsr_shell_core::json::{Json, Object};
use bsr_shell_reesabers::{self as reesabers, EffectMode, Group, SlotInfo, Source};
use std::cell::RefCell;
use wasm_bindgen::prelude::*;

use crate::links::link_of;
use crate::{object, parse, scalar, setup};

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

/// JSON {setup} or {} (no other hand, or it's empty).
#[wasm_bindgen]
pub fn copy_other_hand(setup_document: &str, key: &str) -> String {
    Json::Obj(
        reesabers::copy_other_hand(&setup(setup_document), key)
            .map_or_else(Object::new, |next| object([("setup", next.to_json())])),
    )
    .stringify()
}

/// JSON {label, title, question, enabled} or null.
#[wasm_bindgen]
pub fn copy_hand(setup_document: &str, key: &str) -> String {
    reesabers::copy_hand(&setup(setup_document), key)
        .map_or(Json::Null, |copy| {
            Json::Obj(object([
                ("label", Json::str(&copy.label)),
                ("title", Json::str(&copy.title)),
                (
                    "question",
                    copy.question.as_deref().map_or(Json::Null, Json::str),
                ),
                ("enabled", Json::Bool(copy.enabled)),
            ]))
        })
        .stringify()
}

#[wasm_bindgen]
pub fn effect_title(key: &str, mode: usize) -> String {
    let mode = EffectMode::from_index(mode).unwrap_or_default();
    reesabers::EFFECTS
        .iter()
        .find(|effect| effect.key == key)
        .map_or_else(String::new, |effect| reesabers::effect_title(effect, mode))
}

pub(crate) fn added_json(added: &reesabers::Added) -> Object {
    object([
        ("setup", added.setup.to_json()),
        ("showMine", Json::Bool(added.show_mine)),
        ("message", Json::str(&added.message)),
    ])
}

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
    Json::Obj(added_json(&added)).stringify()
}

pub(crate) fn slots_of(slots: &Json) -> Vec<SlotInfo> {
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
