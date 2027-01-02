use bsr_shell_core::sources;
use wasm_bindgen::prelude::*;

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

#[wasm_bindgen]
pub fn map_folder_difficulty_path(mode: &str, difficulty: &str) -> String {
    sources::map_folder_difficulty_path(mode, difficulty)
}

#[wasm_bindgen]
pub fn normalize_hash(hash: &str) -> String {
    sources::normalize_hash(hash)
}

#[wasm_bindgen]
pub fn level_hash(hash: &str) -> String {
    bsr_shell_core::loading::level_hash(hash)
}

/// A YouTube or YouTube Music link's video id (or the id itself); undefined when the text is neither.
#[wasm_bindgen]
pub fn youtube_video_id(text: &str) -> Option<String> {
    bsr_shell_core::youtube::video_id(text)
}
