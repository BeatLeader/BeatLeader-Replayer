//! site/src/app/hit-scores.ts's flying scores and bad-cut / miss effects (bsr-shell-hud's hit_scores) and the Hit scores
//! editor's TextMeshPro layouts (tmp_text) and the replay's cuts. Numbers and typed arrays cross, no JSON.

use bsr_shell_hud::atlas::AtlasPatch;
use bsr_shell_hud::hit_scores::{
    self, add_arrow_glyphs, CutStats, FrameInputs, HitScores, Look, ARROW_BAND,
};
use bsr_shell_hud::hsv::Gameplay;
use bsr_shell_hud::tmp_text::{text_quads, TextOptions, TmpFont, TmpQuad};
use wasm_bindgen::prelude::*;

use crate::hsv::HsvConfig;

/// The sprites in HitScores' order: missed note, bad cut, perfect-center line.
const SPRITES: usize = 3;
/// A [`TmpQuad`] as floats: corners TL, BL, TR, BR (x, y), uv (atlas texels), bold, rgb (NaN: the component's), alpha
/// (NaN: the component's), solid.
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

/// The effects of Player.hit_scores' records as overlay quads, in one of three looks.
#[wasm_bindgen]
pub struct HitScoreEffects {
    hits: HitScores,
    arrows: AtlasPatch,
}

#[wasm_bindgen]
impl HitScoreEffects {
    /// `font_json`: Teko-Medium SDF's (web/assets/hitscores); `sprite_sizes`: [width, height] of the missed-note, bad-cut
    /// and perfect-center-line sprites (px). The look starts as the Classic one.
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

    /// Where the hit score font goes in the overlay's atlas: [x, y].
    pub fn font_place(&self) -> Vec<u32> {
        vec![self.hits.font.atlas_x as u32, self.hits.font.atlas_y as u32]
    }

    /// The %d arrows' band in the overlay's atlas: [x, y, width, height].
    pub fn arrows_place(&self) -> Vec<u32> {
        let a = &self.arrows;
        [a.x, a.y, a.width, a.height].map(|v| v as u32).to_vec()
    }

    /// The arrows' band as the atlas stores the font (RGBA, 1 - alpha in rgb).
    pub fn arrows_rgba(&self) -> Vec<u8> {
        self.arrows.rgba.clone()
    }

    /// The sprites' places in the overlay's atlas: [x, y] each, in the constructor's order.
    pub fn sprite_places(&self) -> Vec<u32> {
        self.hits
            .sprites
            .iter()
            .flat_map(|sprite| [sprite.x as u32, sprite.y as u32])
            .collect()
    }

    /// The game's own effects.
    pub fn set_game(&mut self) {
        self.hits.set_look(Look::Game);
    }

    /// The Classic look, coloured by `config`'s judgments.
    pub fn set_master(&mut self, config: &HsvConfig) {
        self.hits.set_look(Look::Master(config.config().clone()));
    }

    /// A HitScoreVisualizer config.
    pub fn set_hsv(&mut self, config: &HsvConfig) {
        self.hits.set_look(Look::Hsv(config.config().clone()));
    }

    /// The overlay quads (Player.set_hit_score_quads) of `records` = Player.hit_scores(time, ...) at song time `time`;
    /// `floor_type` = Player.floor_type(), `italics_off` = hitScoreItalics false, `context`: the score's validContexts.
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

/// The Hit scores editor's previews: Teko-Medium SDF with the %d arrows, laid out as the flying effects' texts.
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

    /// The arrows' band in the font's atlas coordinates: [x, y, width, height] (y above the atlas: negative).
    pub fn arrows_place(&self) -> Vec<f64> {
        let (x, y, width, height) = ARROW_BAND;
        vec![x, y, width as f64, height as f64]
    }

    /// The arrows' band as alpha (0.5 at the edge), one byte per texel.
    pub fn arrows_alpha(&self) -> Vec<u8> {
        self.arrows.clone()
    }

    /// The SDF shader's edge weight of normal / bold glyphs.
    pub fn weight(&self, bold: bool) -> f64 {
        if bold {
            self.font.weight_bold
        } else {
            self.font.weight_normal
        }
    }

    /// `text`'s quads ([`QUAD_FLOATS`] each, highlights first): `hsv` = HsvFlyingEffect's text (else the flying score's),
    /// with `rich_text` and `style` (FontStyles bits).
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

/// The Hit scores editor's bars: the replay's good cuts and miss / bad-cut / bomb counts, gathered from windows of
/// Player.hit_scores' records (each event once).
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

    /// The good cuts' [total, before, center, after, td] each, in order (their gameplay: [`ReplayCuts::gameplays`]).
    pub fn cuts(&self) -> Vec<f64> {
        self.0
            .cuts
            .iter()
            .flat_map(|cut| [cut.total, cut.before, cut.center, cut.after, cut.td])
            .collect()
    }

    /// The good cuts' gameplay: "normal", "chainHead", "chainLink", "bomb", or "" for none.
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
