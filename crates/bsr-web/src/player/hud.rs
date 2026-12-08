use wasm_bindgen::prelude::*;

use super::Player;

#[wasm_bindgen]
impl Player {
    pub fn set_hud_atlas(&mut self, width: u32, height: u32, rgba: Vec<u8>) {
        self.core.set_hud_atlas(width, height, rgba)
    }

    /// bsr_engine::overlay::HudQuad's 28 floats each, world space; empty: no HUD.
    pub fn set_hud(&mut self, quads: &[f32]) {
        self.core.set_hud(quads)
    }

    /// bsr_game::scoring::hit_scores records (HIT_SCORE_RECORD floats each) whose event frame lies in [time - window, time], then the
    /// replay's time scale.
    pub fn hit_scores(&mut self, time: f32, window: f32) -> Vec<f32> {
        self.core.hit_scores(time, window)
    }

    /// EnvironmentSizeData.floorType: 1 CloseTo0, 0 NoFloor, -1 no environment.
    pub fn floor_type(&self) -> i32 {
        self.core.floor_type()
    }

    /// HudQuad's 28 floats each, drawn until replaced.
    pub fn set_hit_score_quads(&mut self, quads: &[f32]) {
        self.core.set_hit_score_quads(quads)
    }

    /// [score, max score, multiplier, multiplier progress, combo, max combo, mistakes, accuracy, energy, full-combo
    /// accuracy]; empty without a session.
    pub fn score_hud(&self) -> Vec<f32> {
        self.core.score_hud()
    }

    /// JSON {accuracy: [[note time, accuracy], ...], markers: [{type, time, accuracy, ...}], frames}.
    pub fn timeline(&self) -> String {
        self.core.timeline()
    }
}
