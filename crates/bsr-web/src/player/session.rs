use wasm_bindgen::prelude::*;

use super::Player;
use crate::browser::js_error;

#[wasm_bindgen]
impl Player {
    pub fn reset(&mut self, mode: &str, difficulty: &str) {
        self.core.reset(mode, difficulty)
    }

    /// Keeps the map's files, its parsed difficulty, the environment and the Vivify content; false unless `mode` /
    /// `difficulty` are the played ones and their files are in.
    pub fn swap_replay(&mut self, mode: &str, difficulty: &str) -> bool {
        self.core.swap_replay(mode, difficulty)
    }

    /// Fed inside `stage_focus` pairs, made the session by `stage_commit`; false unless the session plays `mode` /
    /// `difficulty`.
    pub fn stage_replay(&mut self, mode: &str, difficulty: &str) -> bool {
        self.core.stage_replay(mode, difficulty)
    }

    pub fn stage_load(&mut self, mode: &str, difficulty: &str) -> bool {
        self.core.stage_load(mode, difficulty)
    }

    pub fn stage_focus(&mut self, on: bool) -> bool {
        self.core.stage_focus(on)
    }

    pub fn stage_ready(&self) -> bool {
        self.core.stage_ready()
    }

    pub fn stage_commit(&mut self) -> Result<Option<String>, JsValue> {
        self.core.stage_commit().map_err(js_error)
    }

    pub fn stage_cancel(&mut self) {
        self.core.stage_cancel()
    }

    pub fn set_played(&mut self, mode: &str, difficulty: &str) {
        self.core.set_played(mode, difficulty)
    }

    pub fn start(&mut self) -> Result<bool, JsValue> {
        self.core.start().map_err(js_error)
    }

    pub fn setup_step(&mut self, ms: f64) -> Result<Option<String>, JsValue> {
        self.core.setup_step(ms).map_err(js_error)
    }

    pub fn load_replay(&mut self, map_zip: &[u8], bsor: &[u8]) -> Result<String, JsValue> {
        self.core.load_replay(map_zip, bsor).map_err(js_error)
    }

    pub fn start_preview(&mut self, pass_through: bool) -> Result<bool, JsValue> {
        self.core.start_preview(pass_through).map_err(js_error)
    }

    pub fn set_preview_pass_through(&mut self, pass_through: bool) {
        self.core.set_preview_pass_through(pass_through)
    }

    pub fn preview_mode(&self) -> Option<bool> {
        self.core.preview_mode()
    }

    /// `walls`: 0 none (the game's Zen Mode), 1 the decorative walls, 2 all (Chroma's Force Zen Mode Walls).
    pub fn start_preview_zen(&mut self, walls: u32) -> Result<bool, JsValue> {
        self.core.start_preview_zen(walls).map_err(js_error)
    }

    pub fn preview_zen(&self) -> Option<u32> {
        self.core.preview_zen()
    }

    /// `kind` 0: the replay's jump; 3: `value` metres (?jd=).
    pub fn set_start_jump(&mut self, kind: u32, value: f32) {
        self.core.set_start_jump(kind, value)
    }

    /// The JD slider's fixed half jump duration JD / (2 · base NJS); the song time stays.
    pub fn set_jump(&mut self, kind: u32, value: f32) {
        self.core.set_jump(kind, value)
    }

    /// [jump distance at `time`, the map's default, the replay's (0 when not over 5), 1 with NJS events else 0, the
    /// override (0: none)]; empty without a session.
    pub fn jump_info(&self, time: f32) -> Vec<f32> {
        self.core.jump_info(time)
    }

    pub fn has_eye_tracking(&mut self) -> bool {
        self.core.has_eye_tracking()
    }

    pub fn has_tricks(&self) -> bool {
        self.core.has_tricks()
    }

    /// [first, last] object time (walls one lane wide in the outer lanes left out); empty without a session.
    pub fn object_span(&self) -> Vec<f32> {
        self.core.object_span()
    }

    /// Renders a 3D head-on perspective preview at `time` into pixel rect `[x, y, width, height]` on the main canvas.
    /// The lane is `animated` as in the game, or static at `speed` m/beat (`per_second`: m/s); 0 uses accurate
    /// (`njs * spb`). `resolution`: rendered pixels per canvas pixel.
    #[allow(clippy::too_many_arguments)]
    pub fn set_timeline_preview(
        &mut self,
        time: f32,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        animated: bool,
        speed: f32,
        per_second: bool,
        resolution: f32,
    ) {
        let lane = bsr_player::PreviewLane::new(animated, speed, per_second);
        self.core
            .set_timeline_preview(time, [x, y, width, height], lane, resolution);
    }

    pub fn clear_timeline_preview(&mut self) {
        self.core.clear_timeline_preview();
    }

    pub fn time_to_beat(&self, time: f32) -> f32 {
        self.core.time_to_beat(time)
    }

    pub fn beat_to_time(&self, beat: f32) -> f32 {
        self.core.beat_to_time(beat)
    }

    pub fn replay_fps(&self, time: f32) -> u32 {
        self.core.replay_fps(time)
    }

    /// The song time of the recorded frame at or before `time` ("Interpolate replay frames" off).
    pub fn frame_time(&self, time: f64) -> f64 {
        self.core.frame_time(time)
    }

    /// JSON [{beat, time, name, color: [r, g, b, a] | null}] in time order.
    pub fn map_bookmarks(&self) -> String {
        self.core.map_bookmarks()
    }

    /// [start beat, start time, bpm, ...]; empty without a session.
    pub fn bpm_regions(&self) -> Vec<f32> {
        self.core.bpm_regions()
    }
}
