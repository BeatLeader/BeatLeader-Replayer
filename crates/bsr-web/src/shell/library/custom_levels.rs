use bsr_shell_core::json::{self, Json};
use bsr_shell_library::customlevels::{self, HashCache, Step};
use bsr_shell_library::songcore;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn custom_level_hash(hash: &str) -> String {
    customlevels::normalize_replay_hash(hash)
}

#[wasm_bindgen]
pub fn custom_levels_order(names: &str, target: &str) -> Vec<u32> {
    let names: Vec<String> = json::parse(names)
        .ok()
        .and_then(|names| {
            names
                .as_array()
                .map(|names| names.iter().map(Json::to_js_string).collect())
        })
        .unwrap_or_default();
    customlevels::search_order(&names, target)
        .into_iter()
        .map(|i| i as u32)
        .collect()
}

#[wasm_bindgen]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LevelStep {
    Found = 0,
    Skip = 1,
    Hash = 2,
}

#[wasm_bindgen]
pub struct LevelHashes(HashCache);

#[wasm_bindgen]
impl LevelHashes {
    #[wasm_bindgen(constructor)]
    pub fn new(stored: &str) -> LevelHashes {
        LevelHashes(HashCache::from_json(json::parse(stored).ok().as_ref()))
    }

    pub fn stored(&self) -> String {
        self.0.to_json().stringify()
    }

    #[wasm_bindgen(getter)]
    pub fn dirty(&self) -> bool {
        self.0.dirty
    }

    #[wasm_bindgen(setter)]
    pub fn set_dirty(&mut self, dirty: bool) {
        self.0.dirty = dirty;
    }

    pub fn prune(&mut self, present: &str) {
        let present: Vec<String> = json::parse(present)
            .ok()
            .and_then(|names| {
                names
                    .as_array()
                    .map(|names| names.iter().map(Json::to_js_string).collect())
            })
            .unwrap_or_default();
        self.0.prune(&|name| present.iter().any(|p| p == name));
    }

    pub fn folder_of(&self, hash: &str) -> Option<String> {
        self.0.folder_of(hash).map(str::to_owned)
    }

    pub fn set(&mut self, name_lower: &str, hash: &str) {
        self.0.set(name_lower, hash);
    }

    pub fn step(&self, name_lower: &str, target: &str) -> LevelStep {
        match customlevels::step(&self.0, name_lower, target) {
            Step::Found => LevelStep::Found,
            Step::Skip => LevelStep::Skip,
            Step::Hash => LevelStep::Hash,
        }
    }
}

#[wasm_bindgen]
pub fn songcore_hash_inputs(info: &[u8]) -> String {
    songcore::hash_inputs(info).map_or_else(
        || "null".into(),
        |names| Json::Arr(names.into_iter().map(Json::Str).collect()).stringify(),
    )
}

#[wasm_bindgen]
pub fn songcore_hash(info: &[u8], read: &js_sys::Function) -> Option<String> {
    songcore::level_hash(info, &mut |name| {
        let bytes = read.call1(&JsValue::NULL, &JsValue::from_str(name)).ok()?;
        if bytes.is_undefined() || bytes.is_null() {
            return None;
        }
        Some(js_sys::Uint8Array::new(&bytes).to_vec())
    })
}
