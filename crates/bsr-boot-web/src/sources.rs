//! site/src/app/net.ts's host rules and loader.ts's helpers.

use bsr_shell_core::sources;
use wasm_bindgen::prelude::*;

/// `site_host`: the page's location.host.
#[wasm_bindgen]
pub fn api_url(site_host: &str) -> String {
    sources::api_url(site_host).to_owned()
}

#[wasm_bindgen]
pub fn replace_cdn_url(url: &str, site_host: &str) -> String {
    sources::replace_cdn_url(url, site_host)
}

#[wasm_bindgen]
pub fn normalize_link(file: &str, api: &str) -> String {
    sources::normalize_link(file, api)
}

/// A game-derived data file on BeatLeader's CDN.
#[wasm_bindgen]
pub fn data_url(name: &str) -> String {
    sources::data_url(name)
}

#[wasm_bindgen]
pub fn vivify_mirror_bundle(crc: u32) -> String {
    sources::vivify_mirror_bundle(crc)
}

#[wasm_bindgen]
pub fn vivify_repository_info(crc: u32) -> String {
    sources::vivify_repository_info(crc)
}

/// `mode` / `difficulty`: as the page's template strings write them.
#[wasm_bindgen]
pub fn map_folder_difficulty_path(mode: &str, difficulty: &str) -> String {
    sources::map_folder_difficulty_path(mode, difficulty)
}

#[wasm_bindgen]
pub fn normalize_hash(hash: &str) -> String {
    sources::normalize_hash(hash)
}
