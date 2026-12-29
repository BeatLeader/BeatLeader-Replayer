use bsr_shell_hud::atlas::AtlasPatch;
use bsr_shell_hud::hit_scores::{
    self, add_arrow_glyphs, CutStats, FrameInputs, HitScores, Look, ARROW_BAND,
};
use bsr_shell_hud::hsv::Gameplay;
use bsr_shell_hud::tmp_text::{
    text_quads, FaceLines, Fallback, GlyphRaster, GlyphSource, SdfPatch, TextOptions, TmpFont,
    TmpQuad,
};
use wasm_bindgen::prelude::*;

use super::hsv::HsvConfig;

/// Missed note, bad cut, perfect-center line.
const SPRITES: usize = 3;
const QUAD_FLOATS: usize = 19;
/// TmpText's own fallback atlas.
const FALLBACK_SIZE: [usize; 2] = [1024, 512];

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
    out.push(quad.font as f64);
}

/// The page's glyphs: `lines(em)` gives [ascent, descent, cap, mean, line height] (null: no fonts), `glyph(code, em)`
/// [left, top, width, height, advance, coverage] (null: no font has it).
struct PageGlyphs {
    lines: js_sys::Function,
    glyph: js_sys::Function,
}

impl GlyphSource for PageGlyphs {
    fn lines(&mut self, em: f64) -> Option<FaceLines> {
        let value = self.lines.call1(&JsValue::NULL, &em.into()).ok()?;
        let values: Vec<f64> = value
            .dyn_into::<js_sys::Array>()
            .ok()?
            .iter()
            .map(|v| v.as_f64().unwrap_or(f64::NAN))
            .collect();
        let &[ascent, descent, cap, mean, line_height] = values.as_slice() else {
            return None;
        };
        Some(FaceLines {
            ascent,
            descent,
            cap,
            mean,
            line_height,
        })
    }

    fn glyph(&mut self, code: u32, em: f64) -> Option<GlyphRaster> {
        let value = self
            .glyph
            .call2(&JsValue::NULL, &code.into(), &em.into())
            .ok()?;
        let values = value.dyn_into::<js_sys::Array>().ok()?;
        let number = |k: u32| values.get(k).as_f64().filter(|v| v.is_finite());
        let (width, height) = (number(2)? as usize, number(3)? as usize);
        let (left, top, advance) = (number(0)? as i32, number(1)? as i32, number(4)?);
        let coverage = values
            .get(5)
            .dyn_into::<js_sys::Uint8Array>()
            .ok()?
            .to_vec();
        (coverage.len() == width * height).then_some(GlyphRaster {
            coverage,
            width,
            height,
            left,
            top,
            advance,
        })
    }
}

fn patch_array(x: usize, y: usize, width: usize, height: usize, bytes: &[u8]) -> js_sys::Array {
    let out = js_sys::Array::new();
    for v in [x, y, width, height] {
        out.push(&(v as u32).into());
    }
    out.push(&js_sys::Uint8Array::from(bytes));
    out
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

    /// See PageGlyphs.
    pub fn set_glyph_source(&mut self, lines: js_sys::Function, glyph: js_sys::Function) {
        self.hits
            .set_glyph_source(Box::new(PageGlyphs { lines, glyph }));
    }

    /// [x, y, width, height, rgba] for the atlas, once each.
    pub fn take_patches(&mut self) -> js_sys::Array {
        self.hits
            .take_patches()
            .iter()
            .map(|p| patch_array(p.x, p.y, p.width, p.height, &p.rgba))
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
        bloom: bool,
        context: Option<f64>,
    ) -> Vec<f32> {
        let inputs = FrameInputs {
            floor_type,
            italics_off,
            bloom,
            context,
        };
        self.hits.quads(records, time, inputs)
    }
}

#[wasm_bindgen]
pub struct TmpText {
    font: TmpFont,
    arrows: Vec<u8>,
    fallback: Option<Fallback>,
}

#[wasm_bindgen]
impl TmpText {
    #[wasm_bindgen(constructor)]
    pub fn new(font_json: &str) -> Result<TmpText, JsValue> {
        let mut font = font(font_json)?;
        let arrows = add_arrow_glyphs(&mut font);
        Ok(TmpText {
            font,
            arrows,
            fallback: None,
        })
    }

    /// See PageGlyphs. Its glyphs are in their own atlas, `fallback_size()` texels.
    pub fn set_glyph_source(&mut self, lines: js_sys::Function, glyph: js_sys::Function) {
        self.font.fallbacks.clear();
        let source = Box::new(PageGlyphs { lines, glyph });
        self.fallback = Some(Fallback::new(source, [0.0, 0.0], FALLBACK_SIZE));
    }

    pub fn fallback_size(&self) -> Vec<u32> {
        FALLBACK_SIZE.map(|v| v as u32).to_vec()
    }

    /// [x, y, width, height, the SDF's alpha] for the fallback atlas, once each.
    pub fn take_patches(&mut self) -> js_sys::Array {
        let Some(fallback) = &mut self.fallback else {
            return js_sys::Array::new();
        };
        fallback
            .take_patches()
            .iter()
            .map(|p: &SdfPatch| patch_array(p.x, p.y, p.width, p.height, &p.sdf))
            .collect()
    }

    pub fn arrows_place(&self) -> Vec<f64> {
        let (x, y, width, height) = ARROW_BAND;
        vec![x, y, width as f64, height as f64]
    }

    pub fn arrows_alpha(&self) -> Vec<u8> {
        self.arrows.clone()
    }

    /// `font`: a quad's font, 0 the game's.
    pub fn weight(&self, bold: bool, font: usize) -> f64 {
        let font = self.font.face_font(font);
        if bold {
            font.weight_bold
        } else {
            font.weight_normal
        }
    }

    /// May add fallback glyphs: take_patches after.
    pub fn quads(&mut self, text: &str, hsv: bool, rich_text: bool, style: u32) -> Vec<f64> {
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
        if let Some(fallback) = &mut self.fallback {
            fallback.ensure(&mut self.font, text);
        }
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
