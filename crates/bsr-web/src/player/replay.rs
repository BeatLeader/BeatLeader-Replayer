use wasm_bindgen::prelude::*;

use super::Player;
use crate::browser::js_error;

#[wasm_bindgen]
impl Player {
    pub fn replay_head(&mut self, bytes: &[u8]) -> Result<Option<String>, JsValue> {
        self.core.replay_head(bytes).map_err(js_error)
    }

    pub fn replay_tail(&mut self, bytes: &[u8]) -> Result<(), JsValue> {
        self.core.replay_tail(bytes).map_err(js_error)
    }

    pub fn replay_custom_data(&mut self, bytes: &[u8]) -> Result<(), JsValue> {
        self.core.replay_custom_data(bytes).map_err(js_error)
    }

    pub fn replay_last_frame(&mut self, bytes: &[u8]) {
        self.core.replay_last_frame(bytes)
    }

    /// Frame bytes in any chunking; returns the last received frame's song time (-1: none).
    pub fn replay_frames(&mut self, bytes: &[u8]) -> f64 {
        self.core.replay_frames(bytes)
    }

    pub fn replay_frames_done(&mut self) {
        self.core.replay_frames_done()
    }

    pub fn replay_whole(&mut self, bytes: &[u8]) -> Result<String, JsValue> {
        self.core.replay_whole(bytes).map_err(js_error)
    }

    /// JSON {info, tail, framesReceived, frameCount, lastFrameTime, framesComplete, replayEnd, live?}.
    pub fn replay_status(&self) -> String {
        self.core.replay_status()
    }

    pub fn live_info(&mut self, bytes: &[u8]) -> Result<String, JsValue> {
        self.core.live_info(bytes).map_err(js_error)
    }

    pub fn live_events(&mut self, bytes: &[u8]) -> Result<u32, JsValue> {
        self.core.live_events(bytes).map_err(js_error)
    }

    pub fn live_end_info(
        &mut self,
        bytes: &[u8],
        end_type: i32,
        fail_time: f32,
    ) -> Result<(), JsValue> {
        self.core
            .live_end_info(bytes, end_type, fail_time)
            .map_err(js_error)
    }

    /// Applies the received live events once the song time is within `lead` s of the earliest.
    pub fn live_apply(&mut self, time: f64, lead: f32) -> bool {
        self.core.live_apply(time, lead)
    }
}
