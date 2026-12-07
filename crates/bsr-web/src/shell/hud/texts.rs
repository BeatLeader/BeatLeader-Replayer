use bsr_shell_hud::atlas::{ATLAS_HEIGHT, ATLAS_WIDTH};
use bsr_shell_hud::hud::{Hud, HudSettings, HudUi, MsdfFont};
use wasm_bindgen::prelude::*;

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
    #[wasm_bindgen(constructor)]
    pub fn new(font_json: &str) -> Result<HudTexts, JsValue> {
        let error = |e: String| JsValue::from_str(&e);
        Ok(HudTexts {
            hud: Hud::new(font_json).map_err(error)?,
            font: MsdfFont::from_json(font_json).map_err(error)?,
        })
    }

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

    pub fn set_button_hover(&mut self, on: bool) {
        self.hud.button_hover = on;
    }

    pub fn button_visible(&self) -> bool {
        self.hud.button_visible
    }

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
