use wasm_bindgen::prelude::*;

use super::Player;
use crate::browser::js_error;

#[wasm_bindgen]
impl Player {
    /// JSON {files: [[name, mirror path]...], environment, songFilename, songDuration, songName, bpm}.
    pub fn map_info(&mut self, bytes: &[u8]) -> Result<String, JsValue> {
        self.core.map_info(bytes).map_err(js_error)
    }

    pub fn map_reset(&mut self) {
        self.core.map_reset()
    }

    pub fn environment(&self) -> Option<String> {
        self.core.environment()
    }

    pub fn map_file(&mut self, name: &str, bytes: &[u8]) {
        self.core.map_file(name, bytes)
    }

    pub fn map_files_done(&mut self) {
        self.core.map_files_done()
    }

    pub fn map_zip_push(&mut self, bytes: &[u8]) -> Result<u32, JsValue> {
        self.core.map_zip_push(bytes).map_err(js_error)
    }

    pub fn map_zip_end(&mut self) -> Result<(), JsValue> {
        self.core.map_zip_end().map_err(js_error)
    }

    /// Ok(false) while a file the played difficulty needs is missing; an error when the map cannot play it.
    pub fn map_ready(&self) -> Result<bool, JsValue> {
        self.core.map_ready().map_err(js_error)
    }

    /// JSON [{characteristic, difficulties: [{difficulty, rank, label}]}] in the info's order; null before the info.
    pub fn map_difficulties(&self) -> String {
        self.core.map_difficulties()
    }

    pub fn map_cover(&self) -> Option<Vec<u8>> {
        self.core.map_cover()
    }

    pub fn map_cover_name(&self) -> String {
        self.core.map_cover_name()
    }

    pub fn map_extra_file(&self, name: &str) -> Option<Vec<u8>> {
        self.core.map_extra_file(name)
    }

    /// JSON {required, suggested, legacy, active}; "null" before the info.
    pub fn map_chroma_capability(&self) -> String {
        self.core.map_chroma_capability()
    }

    /// JSON {any, played}; "null" before the info.
    pub fn map_cinema_capability(&self) -> String {
        self.core.map_cinema_capability()
    }

    /// JSON {difficulty, settings (the info's raw `_settings`, null without)}; "null" before the info.
    pub fn map_settings(&self) -> String {
        self.core.map_settings()
    }

    pub fn load_objects(&mut self, bytes: &[u8]) -> Result<String, JsValue> {
        self.core.load_objects(bytes).map_err(js_error)
    }

    pub fn env_stream_begin(&mut self) {
        self.core.env_stream_begin()
    }

    /// 0 while the tables arrive, 1 once the scene is begun on them, 2 once every texture level is written.
    pub fn env_push(&mut self, chunk: &[u8]) -> Result<u32, JsValue> {
        self.core.env_push(chunk).map_err(js_error)
    }

    pub fn env_stream_end(&mut self) -> Result<(), JsValue> {
        self.core.env_stream_end().map_err(js_error)
    }

    pub fn step_env(&mut self, max_pipelines: u32) -> Result<Option<String>, JsValue> {
        self.core.step_env(max_pipelines).map_err(js_error)
    }

    pub fn load_env(&mut self, bytes: &[u8]) -> Result<String, JsValue> {
        self.core.load_env(bytes).map_err(js_error)
    }
}
