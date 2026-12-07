use bsr_shell_hud::atlas::AtlasPatch;
use bsr_shell_hud::hit_scores::{
    self, add_arrow_glyphs, CutStats, FrameInputs, HitScores, Look, ARROW_BAND,
};
use bsr_shell_hud::hsv::Gameplay;
use bsr_shell_hud::tmp_text::{text_quads, TextOptions, TmpFont, TmpQuad};
use wasm_bindgen::prelude::*;

use super::hsv::HsvConfig;

/// Missed note, bad cut, perfect-center line.
const SPRITES: usize = 3;
const QUAD_FLOATS: usize = 18;

fn font(json: &str) -> Result<TmpFont, JsValue> {
    TmpFont::from_json(json).map_err(|e| JsValue::from_str(&e))
}

fn write_quad(out: &mut Vec<f64>, quad: &TmpQuad) {
    for corner in quad.corners {
        out.extend_from_slice(&corner);
    }
    out.extend_from_slice(&quad.uv);
    out.push(f64::from(u8::from(quad.bold)));
    out.extend_from_slice(&quad.color.unwrap_or([f64::NAN; 3]));
    out.push(quad.alpha.unwrap_or(f64::NAN));
    out.push(f64::from(u8::from(quad.solid)));
}

#[wasm_bindgen]
pub struct HitScoreEffects {
    hits: HitScores,
    arrows: AtlasPatch,
}

#[wasm_bindgen]
impl HitScoreEffects {
    #[wasm_bindgen(constructor)]
    pub fn new(font_json: &str, sprite_sizes: &[u32]) -> Result<HitScoreEffects, JsValue> {
        if sprite_sizes.len() != SPRITES * 2 {
            return Err(JsValue::from_str("hit scores: three sprite sizes"));
        }
        let size = |k: usize| {
            (
                sprite_sizes[k * 2] as usize,
                sprite_sizes[k * 2 + 1] as usize,
            )
        };
        let (hits, arrows) = HitScores::new(font(font_json)?, [size(0), size(1), size(2)]);
        Ok(HitScoreEffects { hits, arrows })
    }

    pub fn font_place(&self) -> Vec<u32> {
        vec![self.hits.font.atlas_x as u32, self.hits.font.atlas_y as u32]
    }

    pub fn arrows_place(&self) -> Vec<u32> {
        let arrows = &self.arrows;
        [arrows.x, arrows.y, arrows.width, arrows.height]
            .map(|v| v as u32)
            .to_vec()
    }

    pub fn arrows_rgba(&self) -> Vec<u8> {
        self.arrows.rgba.clone()
    }

    pub fn sprite_places(&self) -> Vec<u32> {
        self.hits
            .sprites
            .iter()
            .flat_map(|sprite| [sprite.x as u32, sprite.y as u32])
            .collect()
    }

    pub fn set_game(&mut self) {
        self.hits.set_look(Look::Game);
    }

    pub fn set_master(&mut self, config: &HsvConfig) {
        self.hits.set_look(Look::Master(config.config().clone()));
    }

    pub fn set_hsv(&mut self, config: &HsvConfig) {
        self.hits.set_look(Look::Hsv(config.config().clone()));
    }

    pub fn quads(
        &mut self,
        records: &[f32],
        time: f64,
        floor_type: i32,
        italics_off: bool,
        context: Option<f64>,
    ) -> Vec<f32> {
        let inputs = FrameInputs {
            floor_type,
            italics_off,
            context,
        };
        self.hits.quads(records, time, inputs)
    }
}

#[wasm_bindgen]
pub struct TmpText {
    font: TmpFont,
    arrows: Vec<u8>,
}

#[wasm_bindgen]
impl TmpText {
    #[wasm_bindgen(constructor)]
    pub fn new(font_json: &str) -> Result<TmpText, JsValue> {
        let mut font = font(font_json)?;
        let arrows = add_arrow_glyphs(&mut font);
        Ok(TmpText { font, arrows })
    }

    pub fn arrows_place(&self) -> Vec<f64> {
        let (x, y, width, height) = ARROW_BAND;
        vec![x, y, width as f64, height as f64]
    }

    pub fn arrows_alpha(&self) -> Vec<u8> {
        self.arrows.clone()
    }

    pub fn weight(&self, bold: bool) -> f64 {
        if bold {
            self.font.weight_bold
        } else {
            self.font.weight_normal
        }
    }

    pub fn quads(&self, text: &str, hsv: bool, rich_text: bool, style: u32) -> Vec<f64> {
        let base = if hsv {
            hit_scores::hsv_text()
        } else {
            hit_scores::score_text()
        };
        let options = TextOptions {
            rich_text,
            style,
            ..base
        };
        let quads = text_quads(text, &self.font, &options);
        let mut out = Vec::with_capacity(quads.len() * QUAD_FLOATS);
        for quad in &quads {
            write_quad(&mut out, quad);
        }
        out
    }
}

#[wasm_bindgen]
#[derive(Default)]
pub struct ReplayCuts(CutStats);

#[wasm_bindgen]
impl ReplayCuts {
    #[wasm_bindgen(constructor)]
    pub fn new() -> ReplayCuts {
        ReplayCuts::default()
    }

    pub fn add(&mut self, records: &[f32]) {
        let records: Vec<f64> = records.iter().copied().map(f64::from).collect();
        self.0.add(&records);
    }

    pub fn cuts(&self) -> Vec<f64> {
        self.0
            .cuts
            .iter()
            .flat_map(|cut| [cut.total, cut.before, cut.center, cut.after, cut.td])
            .collect()
    }

    pub fn gameplays(&self) -> Vec<String> {
        self.0
            .cuts
            .iter()
            .map(|cut| cut.gameplay.map_or("", Gameplay::as_str).to_owned())
            .collect()
    }

    pub fn misses(&self) -> u32 {
        self.0.misses as u32
    }

    pub fn bad(&self) -> u32 {
        self.0.bad as u32
    }

    pub fn bombs(&self) -> u32 {
        self.0.bombs as u32
    }
}
