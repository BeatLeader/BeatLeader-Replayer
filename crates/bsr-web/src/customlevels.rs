//! site/src/app/customlevels.ts's rules: bsr-shell-library's customlevels (a replay's map hash, the folders' search
//! order and their cached hashes) and songcore (SongCore's level hash).

use bsr_shell_core::json::{self, Json};
use bsr_shell_library::customlevels::{self, HashCache, Step};
use bsr_shell_library::songcore;
use wasm_bindgen::prelude::*;

/// A replay's map hash as a folder search uses it (lower case, 40 hex digits), empty when it is none.
#[wasm_bindgen]
pub fn custom_level_hash(hash: &str) -> String {
    customlevels::normalize_replay_hash(hash)
}

/// The order the folders (`names`: a JSON array of folder names) are searched in: those naming the hash first.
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

/// A folder search's next step.
#[wasm_bindgen]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LevelStep {
    /// The folder is the map: its name holds the hash, or its cached hash is the hash.
    Found = 0,
    /// The folder's cached hash is another map's.
    Skip = 1,
    /// The folder's hash is not known yet.
    Hash = 2,
}

/// The CustomLevels folder's hashes by folder name (lower case) and back, kept in IndexedDB per root folder.
#[wasm_bindgen]
pub struct LevelHashes(HashCache);

#[wasm_bindgen]
impl LevelHashes {
    /// `stored`: the IndexedDB record's JSON ({folderHashes, hashFolders}; null: none).
    #[wasm_bindgen(constructor)]
    pub fn new(stored: &str) -> LevelHashes {
        LevelHashes(HashCache::from_json(json::parse(stored).ok().as_ref()))
    }

    /// The record to store.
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

    /// Drops the folders gone (`present`: the folder names there now, lower case, a JSON array).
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

    /// The folder (lower case) of a map hash.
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

/// The files SongCore's hash reads after Info.dat (a JSON array, in its order); null when the info is no JSON.
#[wasm_bindgen]
pub fn songcore_hash_inputs(info: &[u8]) -> String {
    songcore::hash_inputs(info).map_or_else(
        || "null".into(),
        |names| Json::Arr(names.into_iter().map(Json::Str).collect()).stringify(),
    )
}

/// SongCore's hash of a map folder (lower case hex): Info.dat's bytes and `read(name)`'s (a Uint8Array, undefined when
/// the folder has no such file); undefined when the info is no JSON.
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
