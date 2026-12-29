use wasm_bindgen::prelude::*;

use super::Player;
use crate::browser::{copy_external_image, js_error};

#[wasm_bindgen]
impl Player {
    pub fn vivify_reload(&mut self) {
        self.core.vivify_reload()
    }

    pub fn set_local_player_name(&mut self, name: Option<String>) {
        self.core.set_local_player_name(name.as_deref())
    }

    /// JSON {request: {prefabs, materials, windows_crc, android_crc}, bundles: {windows, android}}; null without Vivify.
    pub fn vivify_request(&self) -> String {
        self.core.vivify_request()
    }

    pub fn vivify_begin(&mut self, pack: Vec<u8>) -> Result<(), JsValue> {
        self.core.vivify_begin(pack).map_err(js_error)
    }

    /// 2 once the content draws, 1 while only pipeline compiles are left, 0 with more work to do.
    pub fn vivify_step(&mut self, ms: f64) -> Result<u32, JsValue> {
        self.core.vivify_step(ms).map_err(js_error)
    }

    /// JSON {trails, sabers, notes, settings: [settings keys]}; null without Vivify objects.
    pub fn vivify_controlled(&self) -> String {
        self.core.vivify_controlled()
    }

    pub fn vivify_report(&self) -> String {
        self.core.vivify_report()
    }

    /// JSON [[video, texture, time, playing]].
    pub fn vivify_video_frames(&self) -> String {
        self.core.vivify_video_frames()
    }

    pub fn vivify_video_clip(&self, video: usize) -> Option<Vec<u8>> {
        self.core.vivify_video_clip(video)
    }

    pub fn vivify_video_clip_type(&self, video: usize) -> Option<String> {
        self.core.vivify_video_clip_type(video)
    }

    /// Rows flipped (Unity's textures are stored bottom-up); a VideoPlayer's scaling to its target is not reproduced.
    /// Returns the browser's error message.
    pub fn vivify_video_frame(
        &self,
        texture: usize,
        source: JsValue,
        width: u32,
        height: u32,
    ) -> Option<String> {
        let tex = self
            .core
            .renderer()
            .vivify
            .as_ref()
            .and_then(|v| v.video_target(texture))?;
        let (w, h) = (width.min(tex.width()), height.min(tex.height()));
        if w == 0 || h == 0 {
            return None;
        }
        copy_external_image(&self.core.gpu().queue, tex, &source, w, h, true)
    }

    pub fn vivify_video_texture(&self, texture: usize) -> JsValue {
        let tex = self
            .core
            .renderer()
            .vivify
            .as_ref()
            .and_then(|v| v.video_target(texture));
        tex.and_then(|t| t.as_webgpu())
            .map_or(JsValue::NULL, |t| JsValue::from(t.clone()))
    }

    pub fn custom_begin(&mut self, source: u32, kind: &str, bytes: Vec<u8>) -> Result<(), JsValue> {
        self.core
            .custom_begin(source as usize, kind, bytes)
            .map_err(js_error)
    }

    pub fn custom_step(&mut self, source: u32, ms: f64) -> Result<u32, JsValue> {
        self.core.custom_step(source as usize, ms).map_err(js_error)
    }

    pub fn custom_cancel(&mut self, source: u32) -> Result<(), JsValue> {
        self.core.custom_cancel(source as usize).map_err(js_error)
    }

    pub fn custom_clear(&mut self, source: u32) -> Result<(), JsValue> {
        self.core.custom_clear(source as usize).map_err(js_error)
    }

    pub fn custom_parts(&mut self, source: u32, mask: u32) -> Result<(), JsValue> {
        self.core
            .custom_parts(source as usize, mask)
            .map_err(js_error)
    }

    pub fn custom_report(&self, source: u32) -> Result<String, JsValue> {
        self.core.custom_report(source as usize).map_err(js_error)
    }
}
