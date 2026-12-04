use std::collections::HashMap;

use bsr_shell_core::json::{self, Json};

#[derive(Clone, Copy, Debug)]
pub(super) struct MsdfGlyph {
    pub id: f64,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub x_offset: f64,
    pub y_offset: f64,
    pub x_advance: f64,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct GlyphQuad {
    pub glyph: MsdfGlyph,
    pub u: f64,
    pub v: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DomText {
    /// Per glyph: atlas [x, y] and quad [u, v, w, h].
    pub quads: Vec<([f64; 2], [f64; 4])>,
    pub bounds: [f64; 4],
    /// Metres per font unit.
    pub unit: f64,
}

pub struct MsdfFont {
    glyphs: HashMap<u32, MsdfGlyph>,
    kernings: HashMap<i64, f64>,
    pub(super) width_factor: f64,
    pub(super) line_height: f64,
    base: f64,
}

fn kerning_key(first: f64, second: f64) -> i64 {
    (first * 65536.0 + second) as i64
}

/// A-Frame text's metres per font unit.
pub(super) fn text_scale(width: f64, wrap_count: f64, width_factor: f64) -> f64 {
    width / ((0.5 + wrap_count) * width_factor)
}

struct LaidLine {
    glyphs: Vec<(MsdfGlyph, f64)>,
    width: f64,
}

impl MsdfFont {
    pub fn from_json(text: &str) -> Result<MsdfFont, String> {
        let font = json::parse(text)?;
        let number =
            |value: &Json, key: &str| value.get(key).and_then(Json::as_f64).unwrap_or(f64::NAN);
        let mut glyphs = HashMap::new();
        let mut digit_advances = Vec::new();
        for entry in font.get("chars").and_then(Json::as_array).unwrap_or(&[]) {
            let glyph = MsdfGlyph {
                id: number(entry, "id"),
                x: number(entry, "x"),
                y: number(entry, "y"),
                width: number(entry, "width"),
                height: number(entry, "height"),
                x_offset: number(entry, "xoffset"),
                y_offset: number(entry, "yoffset"),
                x_advance: number(entry, "xadvance"),
            };
            if (48.0..=57.0).contains(&glyph.id) {
                digit_advances.push(glyph.x_advance);
            }
            glyphs.insert(glyph.id as u32, glyph);
        }
        let mut kernings = HashMap::new();
        for kerning in font.get("kernings").and_then(Json::as_array).unwrap_or(&[]) {
            let key = kerning_key(number(kerning, "first"), number(kerning, "second"));
            kernings.insert(key, number(kerning, "amount"));
        }
        let common = |key: &str| {
            font.get("common")
                .map_or(f64::NAN, |common| number(common, key))
        };
        let digit_advance_sum = digit_advances
            .iter()
            .fold(0.0, |sum, advance| sum + advance);
        Ok(MsdfFont {
            glyphs,
            kernings,
            width_factor: digit_advance_sum / digit_advances.len() as f64,
            line_height: common("lineHeight"),
            base: common("base"),
        })
    }

    pub fn dom_text(
        &self,
        text: &str,
        width: f64,
        wrap_count: f64,
        letter_spacing: f64,
    ) -> DomText {
        let quads: Vec<([f64; 2], [f64; 4])> = self
            .layout(text, letter_spacing, self.line_height)
            .iter()
            .map(|quad| {
                let glyph = quad.glyph;
                (
                    [glyph.x, glyph.y],
                    [quad.u, quad.v, glyph.width, glyph.height],
                )
            })
            .collect();
        let mut bounds = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for (_, [u, v, w, h]) in &quads {
            bounds = [
                bounds[0].min(*u),
                bounds[1].min(v - h),
                bounds[2].max(u + w),
                bounds[3].max(*v),
            ];
        }
        DomText {
            bounds: if quads.is_empty() {
                [0.0, 0.0, 1.0, 1.0]
            } else {
                bounds
            },
            quads,
            unit: text_scale(width, wrap_count, self.width_factor),
        }
    }

    fn lay_line(&self, line: &str, letter_spacing: f64) -> LaidLine {
        let (mut pen, mut width) = (0.0, 0.0);
        let mut previous: Option<MsdfGlyph> = None;
        let mut glyphs = Vec::new();
        for ch in line.chars() {
            let Some(glyph) = self.glyphs.get(&(ch as u32)).copied() else {
                continue;
            };
            if let Some(previous) = previous {
                let kerning = self
                    .kernings
                    .get(&kerning_key(previous.id, glyph.id))
                    .copied()
                    .unwrap_or(0.0);
                pen += if kerning.is_nan() { 0.0 } else { kerning };
            }
            glyphs.push((glyph, pen));
            width = pen + glyph.width + glyph.x_offset;
            pen += glyph.x_advance + letter_spacing;
            previous = Some(glyph);
        }
        LaidLine { glyphs, width }
    }

    /// layout-bmfont-text (no wrapping) and A-Frame's anchoring; font units, v up.
    pub(super) fn layout(
        &self,
        text: &str,
        letter_spacing: f64,
        line_height: f64,
    ) -> Vec<GlyphQuad> {
        let lines: Vec<LaidLine> = text
            .split('\n')
            .map(|line| self.lay_line(line, letter_spacing))
            .collect();
        let max_width = lines
            .iter()
            .fold(0.0f64, |widest, line| widest.max(line.width));
        let descender = line_height - self.base;
        let height = line_height * lines.len() as f64 - descender;
        let mut quads = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            let shift = (max_width - line.width) / 2.0;
            for &(glyph, x) in &line.glyphs {
                let u = -max_width / 2.0 + shift + x + glyph.x_offset;
                let v = height / 2.0 - i as f64 * line_height - glyph.y_offset;
                quads.push(GlyphQuad { glyph, u, v });
            }
        }
        quads
    }
}
