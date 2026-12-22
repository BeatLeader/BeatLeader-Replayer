use bsr_shell_core::json::Json;
use bsr_shell_reesabers::{
    self as reesabers, Category, EffectMode, Input, Scope, Sort, VisibilityFlag, VisibilityMode,
    VisibilityOf, CATEGORIES, COLOR_INPUTS, COLOR_SOURCES, COLOR_TYPES, EFFECTS, EFFECT_MODES,
    FILE_CACHE, LISTS, LOCAL_HINT, LOCAL_URL_INVALID, MAX_GROUPS, MAX_LOCAL_BYTES, NOTES_COLOR,
    ROOT_NAMES, SOURCES, TAGS, TWEAK_INPUTS, UNREADABLE_LINK, VISIBILITY_FLAGS, VISIBILITY_LAYERS,
    VISIBILITY_MODES,
};
use wasm_bindgen::prelude::*;

use crate::{bit_name, object, range, scalar, texts};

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
            ("one", Json::str(scope.noun())),
            ("many", Json::str(scope.plural())),
        ]))
    });
    let effects = EFFECTS.iter().map(|effect| {
        Json::Obj(object([
            ("key", Json::str(effect.key)),
            ("name", Json::str(effect.name)),
            ("description", Json::str(effect.description)),
            ("category", Json::str(effect.category)),
            ("drawn", Json::Bool(effect.drawn)),
        ]))
    });
    let modes = EFFECT_MODES
        .iter()
        .map(|&(name, description)| texts(&[name, description]));
    // per owner, per mode (VISIBILITY_MODES' order): the flags shown
    let shown_flags = VisibilityOf::ALL.map(|of| {
        let per_mode = VisibilityMode::ALL.map(|mode| {
            let keys: Vec<&str> = VisibilityFlag::ALL
                .into_iter()
                .filter(|flag| flag.shown(mode, of))
                .map(VisibilityFlag::key)
                .collect();
            texts(&keys)
        });
        (of.key(), Json::Arr(per_mode.to_vec()))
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
        ("VISIBILITY_MODES", texts(&VISIBILITY_MODES)),
        (
            "VISIBILITY_ADVANCED",
            Json::Num(f64::from(VisibilityMode::Advanced as u8)),
        ),
        ("VISIBILITY_SHOWN", Json::Obj(object(shown_flags))),
        ("VISIBILITY_LAYERS", texts(&VISIBILITY_LAYERS)),
        ("SOURCES", Json::Arr(sources.collect())),
        ("SCOPES", Json::Arr(scopes.to_vec())),
        ("SAVING", Json::str(reesabers::SAVING)),
        ("KEPT", Json::str(reesabers::KEPT)),
        ("LINK_COPIED", Json::str(reesabers::LINK_COPIED)),
        ("PICK_CHECKING", Json::str(reesabers::PICK_CHECKING)),
        ("PICK_LOG_IN", Json::str(reesabers::PICK_LOG_IN)),
        ("PICK_SUPPORTERS", Json::str(reesabers::PICK_SUPPORTERS)),
        ("SORTS", Json::Arr(sorts.collect())),
        ("FILE_CACHE", Json::Num(FILE_CACHE as f64)),
        ("EFFECTS", Json::Arr(effects.collect())),
        ("EFFECT_MODES", Json::Arr(modes.collect())),
        (
            "EFFECT_CUSTOM",
            Json::Num(f64::from(EffectMode::Custom as u8)),
        ),
        ("LOCAL_HINT", Json::str(LOCAL_HINT)),
        ("LOCAL_URL_INVALID", Json::str(LOCAL_URL_INVALID)),
        ("MAX_LOCAL_BYTES", Json::Num(MAX_LOCAL_BYTES as f64)),
    ]))
    .stringify()
}

#[wasm_bindgen]
pub fn list_of(key: &JsValue) -> Option<usize> {
    reesabers::list_index(&key.as_string()?)
}

#[wasm_bindgen]
pub fn category_of(id: &JsValue) -> Option<usize> {
    category_index(reesabers::category_of(&id.as_string()?))
}

#[wasm_bindgen]
pub fn category_of_root(root_type: &JsValue) -> Option<usize> {
    let root_type = root_type.as_f64().map(Json::Num);
    category_index(reesabers::category_of_root(root_type.as_ref()))
}

#[wasm_bindgen]
pub fn id_of(value: &JsValue) -> Option<f64> {
    reesabers::id_of(Some(&scalar(value)))
}
