mod arrows;
mod look;
mod motion;
mod record;
mod stats;

use std::collections::HashMap;

use bsr_shell_core::number::js_number;

use crate::atlas::{AtlasPatch, ATLAS_HEIGHT, ATLAS_WIDTH, FALLBACK_ORIGIN, FALLBACK_SIZE};
use crate::hsv::{self, Details};
use crate::overlay_quad::{OverlayQuad, QuadKind};
use crate::tmp_text::{
    text_quads, Align, Fallback, GlyphSource, TextOptions, TmpFont, TmpQuad, VAlign, BOLD, ITALIC,
};
use motion::{evaluate, inverse, lerp, rotate, SCORE_FADE, SCORE_MOVE, SPRITE_FADE, SPRITE_MOVE};

pub use arrows::{add_arrow_glyphs, ARROW_BAND};
pub use look::{BuiltinLook, Look};
pub use record::{decode, HitKind, HitScoreRecord, ScoreDefinition, RECORD_LEN};
pub use stats::{CutSample, CutStats};

const SCORE_SECONDS: f64 = 0.7;
const SCORE_COLOR: [f64; 3] = [0.8, 0.8, 0.8];
const SPRITE_SECONDS: f64 = 0.7;
const SPRITE_X_SPREAD: f64 = 2.0;
const SPRITE_Y: f64 = 1.3;
const SPRITE_Z: f64 = 14.0;
const GOLF_CONTEXT: i64 = 16;
const FONT_ATLAS_Y: f64 = 512.0;
const SPRITES_ATLAS_X: f64 = 512.0;
const SPRITE_GAP: f64 = 2.0;
const SPRITE_PIXELS_PER_UNIT: [f64; 3] = [150.0, 100.0, 100.0];
const MISSED_SPRITE: usize = 0;
const BAD_SPRITE: usize = 1;
const LINE_SPRITE: usize = 2;
const TEXT_CACHE_LIMIT: usize = 400;

/// FlyingScoreEffect's TextMeshPro (Teko-Medium SDF).
pub fn score_text() -> TextOptions {
    TextOptions {
        font_size: 2.2,
        style: BOLD | ITALIC,
        character_spacing: -2.0,
        line_spacing: -10.0,
        align: Align::Center,
        v_align: VAlign::Capline,
        rect: [0.7, 0.7],
        offset: [-0.01, 0.0],
        rich_text: false,
        parse_control_characters: false,
    }
}

/// HsvFlyingEffect's TextMeshPro.
pub fn hsv_text() -> TextOptions {
    TextOptions {
        font_size: 4.5,
        style: BOLD | ITALIC,
        character_spacing: 0.0,
        line_spacing: 0.0,
        align: Align::Center,
        v_align: VAlign::Capline,
        rect: [20.0, 5.0],
        offset: [0.0, 0.0],
        rich_text: true,
        parse_control_characters: true,
    }
}

fn stable_random(n: f64, salt: u64) -> f64 {
    let mut x = ((n as i64 as u64)
        .wrapping_mul(2654435761)
        .wrapping_add(salt * 40503)) as u32;
    x ^= x >> 16;
    x = x.wrapping_mul(2246822507);
    x ^= x >> 13;
    x = x.wrapping_mul(3266489909);
    x ^= x >> 16;
    x as f64 / 4294967296.0
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Sprite {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub size: [f64; 2],
}

impl Sprite {
    fn uv(&self) -> [f64; 4] {
        let (atlas_width, atlas_height) = (ATLAS_WIDTH as f64, ATLAS_HEIGHT as f64);
        [
            self.x / atlas_width,
            self.y / atlas_height,
            (self.x + self.width) / atlas_width,
            (self.y + self.height) / atlas_height,
        ]
    }
}

fn plane_quad(
    position: [f64; 3],
    rotation: [f64; 4],
    top_left: [f64; 2],
    top_right: [f64; 2],
    bottom_left: [f64; 2],
) -> OverlayQuad {
    let world = |corner: [f64; 2]| {
        let turned = rotate(rotation, [corner[0], corner[1], 0.0]);
        [
            position[0] + turned[0],
            position[1] + turned[1],
            position[2] + turned[2],
        ]
    };
    let (origin, right, down) = (world(top_left), world(top_right), world(bottom_left));
    OverlayQuad {
        origin,
        edge_u: [
            right[0] - origin[0],
            right[1] - origin[1],
            right[2] - origin[2],
        ],
        edge_v: [
            down[0] - origin[0],
            down[1] - origin[1],
            down[2] - origin[2],
        ],
        ..OverlayQuad::default()
    }
}

pub struct HitScores {
    pub font: TmpFont,
    pub sprites: [Sprite; 3],
    pub look: Look,
    text_cache: HashMap<String, Vec<TmpQuad>>,
    fallback: Option<Fallback>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FrameInputs {
    /// 0: NoFloor.
    pub floor_type: i32,
    pub italics_off: bool,
    /// HitScoreVisualizer's Bloom font: the configs' scores write the bloom mask.
    pub bloom: bool,
    /// The score's validContexts.
    pub context: Option<f64>,
}

impl HitScores {
    pub fn new(mut font: TmpFont, sprite_sizes: [(usize, usize); 3]) -> (HitScores, AtlasPatch) {
        font.atlas_x = 0.0;
        font.atlas_y = FONT_ATLAS_Y;
        let alpha = add_arrow_glyphs(&mut font);
        let (band_x, band_y, width, height) = ARROW_BAND;
        let arrows = AtlasPatch {
            x: (font.atlas_x + band_x) as usize,
            y: (font.atlas_y + band_y) as usize,
            width,
            height,
            rgba: alpha
                .iter()
                .flat_map(|&a| [255 - a, 255 - a, 255 - a, 255])
                .collect(),
        };
        let mut sprites = [Sprite::default(); 3];
        let mut x = SPRITES_ATLAS_X;
        for (k, (&(width, height), pixels_per_unit)) in
            sprite_sizes.iter().zip(SPRITE_PIXELS_PER_UNIT).enumerate()
        {
            let (width, height) = (width as f64, height as f64);
            sprites[k] = Sprite {
                x,
                y: 0.0,
                width,
                height,
                size: [width / pixels_per_unit, height / pixels_per_unit],
            };
            x += width + SPRITE_GAP;
        }
        let hit_scores = HitScores {
            font,
            sprites,
            look: Look::Master(hsv::master_config()),
            text_cache: HashMap::new(),
            fallback: None,
        };
        (hit_scores, arrows)
    }

    /// The fonts for characters Teko-Medium SDF lacks, as BSML's fallbacks.
    pub fn set_glyph_source(&mut self, source: Box<dyn GlyphSource>) {
        self.font.fallbacks.clear();
        self.text_cache.clear();
        let origin = FALLBACK_ORIGIN.map(|v| v as f64);
        self.fallback = Some(Fallback::new(source, origin, FALLBACK_SIZE));
    }

    /// The atlas texels new fallback glyphs need, as the game's SDF is stored.
    pub fn take_patches(&mut self) -> Vec<AtlasPatch> {
        let Some(fallback) = &mut self.fallback else {
            return Vec::new();
        };
        fallback
            .take_patches()
            .into_iter()
            .map(|patch| AtlasPatch {
                x: FALLBACK_ORIGIN[0] + patch.x,
                y: FALLBACK_ORIGIN[1] + patch.y,
                width: patch.width,
                height: patch.height,
                rgba: patch
                    .sdf
                    .iter()
                    .flat_map(|&a| [255 - a, 255 - a, 255 - a, 255])
                    .collect(),
            })
            .collect()
    }

    pub fn set_look(&mut self, look: Look) {
        self.look = look;
        self.text_cache.clear();
    }

    pub fn quads(&mut self, records: &[f32], time: f64, inputs: FrameInputs) -> Vec<f32> {
        let values: Vec<f64> = records.iter().map(|&v| v as f64).collect();
        let count = values.len() / RECORD_LEN;
        let time_scale = values.last().copied().unwrap_or(1.0);
        let look = self.look.clone();
        let mut out = Vec::new();
        for k in 0..count {
            self.draw(
                &mut out,
                &decode(&values, k),
                time,
                time_scale,
                &look,
                inputs,
            );
        }
        out.into_iter().map(|v| v as f32).collect()
    }

    fn draw(
        &mut self,
        out: &mut Vec<f64>,
        record: &HitScoreRecord,
        time: f64,
        time_scale: f64,
        look: &Look,
        inputs: FrameInputs,
    ) {
        if time < record.spawn {
            return;
        }
        let time_scale = if time_scale == 0.0 || time_scale.is_nan() {
            1.0
        } else {
            time_scale
        };
        let elapsed = (time - record.anim_start).max(0.0) / time_scale;
        if record.kind == Some(HitKind::Good) {
            if elapsed >= SCORE_SECONDS {
                return;
            }
            self.flying_score(out, record, elapsed / SCORE_SECONDS, look, inputs);
            return;
        }
        if elapsed >= SPRITE_SECONDS {
            return;
        }
        if matches!(record.kind, Some(HitKind::Bad | HitKind::Bomb)) && record.late {
            return;
        }
        if matches!(look, Look::Master(_)) && record.kind == Some(HitKind::Bomb) {
            return;
        }
        let t = elapsed / SPRITE_SECONDS;
        let missed = record.kind == Some(HitKind::Miss);
        let display: Option<(String, [f64; 4])> = match look {
            Look::Master(_) => Some((
                if missed { "MISS" } else { "X" }.into(),
                [1.0, 0.0, 0.0, 1.0],
            )),
            Look::Hsv(config) => {
                let kind = record.kind.unwrap_or(HitKind::Bad);
                let random = stable_random(record.event, 7);
                hsv::pick_display(config, kind, record.saber_type_ok, record.ordinal, random)
                    .map(|display| (display.text.clone().unwrap_or_default(), display.color))
            }
            Look::Game => None,
        };
        let start = record.position;
        let local = rotate(inverse(record.rotation), start);
        let side = if local[0] < 0.0 { -1.0 } else { 1.0 };
        let target = rotate(
            record.rotation,
            [side * SPRITE_X_SPREAD, SPRITE_Y, SPRITE_Z],
        );
        let position = lerp(start, target, evaluate(&SPRITE_MOVE, t));
        let fade = evaluate(&SPRITE_FADE, t);
        if let Some((text, color)) = display {
            let quads = self.text(&text, &hsv_text());
            self.emit_text(
                out,
                &quads,
                position,
                record.rotation,
                [color[0], color[1], color[2]],
                fade,
                false,
            );
            return;
        }
        let sprite = self.sprites[if missed { MISSED_SPRITE } else { BAD_SPRITE }];
        let [width, height] = sprite.size;
        let quad = plane_quad(
            position,
            record.rotation,
            [-width / 2.0, height / 2.0],
            [width / 2.0, height / 2.0],
            [-width / 2.0, -height / 2.0],
        );
        OverlayQuad {
            kind: QuadKind::Sprite,
            uv: sprite.uv(),
            color: [1.0, 1.0, 1.0, fade],
            ..quad
        }
        .write(out);
    }

    fn flying_score(
        &mut self,
        out: &mut Vec<f64>,
        record: &HitScoreRecord,
        t: f64,
        look: &Look,
        inputs: FrameInputs,
    ) {
        let definition = record.definition;
        let max =
            definition.max_center + definition.max_before + definition.max_after + definition.fixed;
        let mut start = record.position;
        let local = rotate(inverse(record.rotation), start);
        let floor_above = inputs.floor_type != 0;
        let target_y = if floor_above { 0.25 - 0.1 } else { -0.24 };
        let mut target = rotate(record.rotation, [local[0], target_y, 7.55]);
        let details = |after: f64, total: f64| Details {
            gameplay: record.gameplay,
            before: record.before,
            center: record.center,
            after,
            total,
            max,
            cut_normal: record.cut_normal,
            note_position: record.note_position,
            cut_point: record.cut_point,
        };
        let cut_score = |after: f64| record.before + record.center + after + definition.fixed;
        let (text, rgb, alpha, line) = match look {
            Look::Hsv(config) => {
                let (text, color) = if record.finished_spawn
                    || (!record.finished && !config.do_intermediate_updates)
                {
                    let after = if config.assume_max_post_swing {
                        definition.max_after
                    } else {
                        record.after_spawn
                    };
                    hsv::judge(config, &details(after, cut_score(record.after_spawn)))
                } else {
                    hsv::judge(config, &details(record.after, cut_score(record.after)))
                };
                if let Some(fixed) = config.fixed_position {
                    start = fixed;
                    target = fixed;
                } else if let Some(offset) = config.target_position_offset {
                    target = [
                        target[0] + offset[0],
                        target[1] + offset[1],
                        target[2] + offset[2],
                    ];
                }
                (text, [color[0], color[1], color[2]], 1.0, false)
            }
            Look::Master(master) => {
                let score = cut_score(record.after_final);
                let mut relative = (score / max) * 115.0;
                if inputs
                    .context
                    .is_some_and(|context| (context as i64 & GOLF_CONTEXT) == GOLF_CONTEXT)
                {
                    relative = 115.0 - relative;
                }
                let judgment = master
                    .judgments
                    .iter()
                    .flatten()
                    .find(|judgment| judgment.threshold <= relative);
                let rgb = judgment.map_or([1.0; 3], |judgment| {
                    [judgment.color[0], judgment.color[1], judgment.color[2]]
                });
                (js_number(score), rgb, 1.0, false)
            }
            Look::Game => {
                let score = cut_score(record.after);
                let alpha = if score > max * 0.9 { 1.0 } else { 0.3 };
                (
                    js_number(score),
                    SCORE_COLOR,
                    alpha,
                    record.center == definition.max_center,
                )
            }
        };
        let position = lerp(start, target, evaluate(&SCORE_MOVE, t));
        let fade = evaluate(&SCORE_FADE, t) * alpha;
        if fade <= 0.0 {
            return;
        }
        let options = if matches!(look, Look::Hsv(_)) {
            TextOptions {
                rich_text: true,
                style: if inputs.italics_off { 0 } else { ITALIC },
                ..score_text()
            }
        } else {
            score_text()
        };
        let quads = self.text(&text, &options);
        let glow = inputs.bloom && matches!(look, Look::Hsv(_));
        self.emit_text(out, &quads, position, record.rotation, rgb, fade, glow);
        if line {
            let sprite = self.sprites[LINE_SPRITE];
            let [width, height] = sprite.size;
            let quad = plane_quad(
                position,
                record.rotation,
                [-width / 2.0, -0.15 + height / 2.0],
                [width / 2.0, -0.15 + height / 2.0],
                [-width / 2.0, -0.15 - height / 2.0],
            );
            OverlayQuad {
                kind: QuadKind::Sprite,
                uv: sprite.uv(),
                color: [rgb[0], rgb[1], rgb[2], fade],
                ..quad
            }
            .write(out);
        }
    }

    fn text(&mut self, text: &str, options: &TextOptions) -> Vec<TmpQuad> {
        let key = format!(
            "{}|{}|{}|{text}",
            options.font_size, options.style, options.rich_text
        );
        if let Some(quads) = self.text_cache.get(&key) {
            return quads.clone();
        }
        if self.text_cache.len() > TEXT_CACHE_LIMIT {
            self.text_cache.clear();
        }
        if let Some(fallback) = &mut self.fallback {
            if fallback.ensure(&mut self.font, text) {
                self.text_cache.clear();
            }
        }
        let quads = text_quads(text, &self.font, options);
        self.text_cache.insert(key, quads.clone());
        quads
    }

    /// Vertex colours are Unity Color32 (8-bit).
    #[allow(clippy::too_many_arguments)]
    fn emit_text(
        &self,
        out: &mut Vec<f64>,
        quads: &[TmpQuad],
        position: [f64; 3],
        rotation: [f64; 4],
        rgb: [f64; 3],
        fade: f64,
        glow: bool,
    ) {
        let byte = |v: f64| (v.max(0.0).min(1.0) * 255.0 + 0.5).floor();
        let base = [byte(rgb[0]), byte(rgb[1]), byte(rgb[2])];
        let fade_alpha = byte(fade);
        let (atlas_width, atlas_height) = (ATLAS_WIDTH as f64, ATLAS_HEIGHT as f64);
        for glyph in quads {
            let glyph_rgb = glyph.color.unwrap_or(base);
            let alpha = fade_alpha.min(glyph.alpha.unwrap_or(255.0));
            if alpha <= 0.0 {
                continue;
            }
            let color = [
                glyph_rgb[0] / 255.0,
                glyph_rgb[1] / 255.0,
                glyph_rgb[2] / 255.0,
                alpha / 255.0,
            ];
            let [top_left, bottom_left, top_right, _] = glyph.corners;
            let quad = plane_quad(position, rotation, top_left, top_right, bottom_left);
            if glyph.solid {
                OverlayQuad {
                    kind: QuadKind::Solid,
                    color,
                    glow,
                    ..quad
                }
                .write(out);
                continue;
            }
            let font = self.font.face_font(glyph.font);
            let uv = [
                (glyph.uv[0] + font.atlas_x) / atlas_width,
                (glyph.uv[1] + font.atlas_y) / atlas_height,
                (glyph.uv[2] + font.atlas_x) / atlas_width,
                (glyph.uv[3] + font.atlas_y) / atlas_height,
            ];
            let weight = if glyph.bold {
                font.weight_bold
            } else {
                font.weight_normal
            };
            OverlayQuad {
                kind: QuadKind::Glyph,
                uv,
                color,
                params: [weight, 1.0, font.gradient_scale, font.softness],
                glow,
                ..quad
            }
            .write(out);
        }
    }
}
