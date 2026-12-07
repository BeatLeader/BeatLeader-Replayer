//! site/src/app/hud.ts's in-world HUD: bsr-shell-hud's hud (the gameplay texts, the multiplier ring, the energy bar, the
//! RESTART SONG panel) and the loading screen's DOM texts' layout. Numbers and typed arrays cross, no JSON.

use bsr_shell_hud::atlas::{ATLAS_HEIGHT, ATLAS_WIDTH};
use bsr_shell_hud::hud::{Hud, HudSettings, HudUi, MsdfFont};
use wasm_bindgen::prelude::*;

/// The overlay's glyph atlas (Player.set_hud_atlas): [width, height] in texels, RGBA.
#[wasm_bindgen]
pub fn overlay_atlas_size() -> Vec<u32> {
    vec![ATLAS_WIDTH as u32, ATLAS_HEIGHT as u32]
}

#[wasm_bindgen]
pub struct HudTexts {
    hud: Hud,
    font: MsdfFont,
}

#[wasm_bindgen]
impl HudTexts {
    /// `font_json`: Teko-Bold's MSDF font JSON (web/assets/fonts).
    #[wasm_bindgen(constructor)]
    pub fn new(font_json: &str) -> Result<HudTexts, JsValue> {
        let error = |e: String| JsValue::from_str(&e);
        Ok(HudTexts {
            hud: Hud::new(font_json).map_err(error)?,
            font: MsdfFont::from_json(font_json).map_err(error)?,
        })
    }

    /// One frame after Player.frame: `score` = Player.score_hud() (empty without a session or in a preview), `camera` =
    /// Player.camera_state(), `now` in ms. The overlay quads for Player.set_hud when they changed, else undefined.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        session: bool,
        preview: bool,
        paused: bool,
        finished: bool,
        fps: f64,
        replay_fps: f64,
        show_hud: bool,
        show_fps: bool,
        lightshow_only: bool,
        score: &[f32],
        camera: &[f32],
        now: f64,
    ) -> Option<Vec<f32>> {
        let ui = HudUi {
            session,
            preview,
            paused,
            finished,
            fps,
            replay_fps,
        };
        let settings = HudSettings {
            show_hud,
            show_fps,
            lightshow_only,
        };
        self.hud.update(&ui, settings, score, camera, now)
    }

    /// The pointer is over the RESTART SONG panel's click target.
    pub fn set_button_hover(&mut self, on: bool) {
        self.hud.button_hover = on;
    }

    /// The RESTART SONG panel shows (after the last update).
    pub fn button_visible(&self) -> bool {
        self.hud.button_visible
    }

    /// A DOM text's layout (A-Frame text, centred): [metres per font unit, the bounds u0, v0, u1, v1 (font units, v up),
    /// then per glyph its atlas x, y and its quad u, v (top left), width, height].
    pub fn dom_text(
        &self,
        text: &str,
        width: f64,
        wrap_count: f64,
        letter_spacing: f64,
    ) -> Vec<f64> {
        let layout = self.font.dom_text(text, width, wrap_count, letter_spacing);
        let mut out = Vec::with_capacity(5 + layout.quads.len() * 6);
        out.push(layout.unit);
        out.extend_from_slice(&layout.bounds);
        for ([x, y], quad) in &layout.quads {
            out.extend_from_slice(&[*x, *y]);
            out.extend_from_slice(quad);
        }
        out
    }
}
