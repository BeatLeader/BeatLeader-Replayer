use wasm_bindgen::prelude::*;

use super::Player;
use crate::browser::js_error;

#[wasm_bindgen]
impl Player {
    /// JSON {on, markers: "models" | "dots" | "blades", boxes, cuts: "none" | "flagged" | "all", hold, path, ahead,
    /// frames, hilts, floor, links, placeNotes, highlight: [from, to, hand]} (docs/anticheat.md); "null" ends the
    /// inspection.
    pub fn set_inspection(&mut self, json: &str) -> Result<(), JsValue> {
        self.core.set_inspection(json).map_err(js_error)
    }

    /// JSON {follow: "room" | "head" | "left" | "right" | "sabers" | "cut", offset: [x, y, z], yaw, pitch, halfHeight,
    /// depth, objectsOnly, grid}: the scene drawn flat over the whole canvas; "null" goes back to the camera.
    pub fn set_free_view(&mut self, json: &str) -> Result<(), JsValue> {
        self.core.set_free_view(json).map_err(js_error)
    }

    /// The cuts against the notes' boxes, as JSON; undefined while the replay is still on its way.
    pub fn inspect_cuts(&mut self) -> Option<String> {
        self.core.inspect_cuts()
    }

    /// A cut by its index in the replay's note events: its figure stays. Negative: none.
    pub fn inspect_pick(&mut self, event: i32) {
        self.core.inspect_pick(event)
    }

    /// Another recording (BSOR) beside the play, in an sRGB color and at the play's time plus `offset` seconds. Returns
    /// its index.
    pub fn add_ghost(
        &mut self,
        bsor: &[u8],
        r: f32,
        g: f32,
        b: f32,
        offset: f32,
    ) -> Result<u32, JsValue> {
        self.core
            .add_ghost(bsor, [r, g, b], offset)
            .map_err(js_error)
    }

    pub fn set_ghost(&mut self, index: u32, shown: bool, offset: f32) {
        self.core.set_ghost(index, shown, offset)
    }

    pub fn clear_ghosts(&mut self) {
        self.core.clear_ghosts()
    }

    /// Per part of the song the largest [seconds, left tip, right tip, head] (mm) between the play and a ghost.
    pub fn ghost_distances(&self, index: u32, parts: u32) -> Vec<f32> {
        self.core.ghost_distances(index, parts)
    }

    /// The hands, the head and the ghosts at the drawn time, as JSON.
    pub fn inspect_motion(&self) -> String {
        self.core.inspect_motion()
    }

    /// The song time of the recorded frame `steps` after (negative: before) the one shown at `time`.
    pub fn step_frame(&self, time: f64, steps: i32) -> f64 {
        self.core.step_frame(time, steps)
    }
}
