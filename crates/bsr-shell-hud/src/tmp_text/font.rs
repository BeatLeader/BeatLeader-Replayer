use std::collections::HashMap;

use bsr_shell_core::json::{self, Json};

#[derive(Clone, Debug, Default)]
pub struct Face {
    pub point_size: f64,
    pub scale: f64,
    pub line_height: f64,
    pub ascent_line: f64,
    pub cap_line: f64,
    pub mean_line: f64,
    pub baseline: f64,
    pub descent_line: f64,
    pub superscript_offset: f64,
    pub superscript_size: f64,
    pub subscript_offset: f64,
    pub subscript_size: f64,
    pub underline_offset: f64,
    pub underline_thickness: f64,
    pub strikethrough_offset: f64,
    pub strikethrough_thickness: f64,
    pub tab_width: f64,
}

/// Atlas rect in texels, top-left origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub bearing_x: f64,
    pub bearing_y: f64,
    pub advance: f64,
    pub scale: f64,
}

#[derive(Clone, Debug)]
pub struct TmpFont {
    pub face: Face,
    pub glyphs: HashMap<u32, Glyph>,
    pub padding: f64,
    pub gradient_scale: f64,
    pub scale_ratio_a: f64,
    pub weight_normal: f64,
    pub weight_bold: f64,
    pub softness: f64,
    pub bold_padding: f64,
    pub atlas_x: f64,
    pub atlas_y: f64,
    pub atlas_w: f64,
    pub atlas_h: f64,
    pub italic_style: f64,
    pub normal_style: f64,
    pub normal_spacing_offset: f64,
    pub bold_spacing: f64,
    pub tab_size: f64,
    pub underscore: Option<Glyph>,
    /// Searched in order for a character the font lacks.
    pub fallbacks: Vec<TmpFont>,
}

impl TmpFont {
    pub fn from_json(text: &str) -> Result<TmpFont, String> {
        let font = json::parse(text)?;
        let number = |value: Option<&Json>| value.and_then(Json::as_f64).unwrap_or(f64::NAN);
        let face = font.get("face").ok_or("tmp font: no face")?;
        let face_value = |key: &str| number(face.get(key));
        let face = Face {
            point_size: face_value("pointSize"),
            scale: face_value("scale"),
            line_height: face_value("lineHeight"),
            ascent_line: face_value("ascentLine"),
            cap_line: face_value("capLine"),
            mean_line: face_value("meanLine"),
            baseline: face_value("baseline"),
            descent_line: face_value("descentLine"),
            superscript_offset: face_value("superscriptOffset"),
            superscript_size: face_value("superscriptSize"),
            subscript_offset: face_value("subscriptOffset"),
            subscript_size: face_value("subscriptSize"),
            underline_offset: face_value("underlineOffset"),
            underline_thickness: face_value("underlineThickness"),
            strikethrough_offset: face_value("strikethroughOffset"),
            strikethrough_thickness: face_value("strikethroughThickness"),
            tab_width: face_value("tabWidth"),
        };
        let mut glyphs = HashMap::new();
        for entry in font.get("glyphs").and_then(Json::as_array).unwrap_or(&[]) {
            let values: Vec<f64> = entry
                .as_array()
                .unwrap_or(&[])
                .iter()
                .map(|v| v.as_f64().unwrap_or(f64::NAN))
                .collect();
            if let &[code, x, y, width, height, bearing_x, bearing_y, advance, scale, ..] =
                values.as_slice()
            {
                let glyph = Glyph {
                    x,
                    y,
                    width,
                    height,
                    bearing_x,
                    bearing_y,
                    advance,
                    scale,
                };
                glyphs.insert(code as u32, glyph);
            }
        }
        let atlas = |key: &str| number(font.get("atlas").and_then(|atlas| atlas.get(key)));
        let material =
            |key: &str| number(font.get("material").and_then(|material| material.get(key)));
        let top = |key: &str| number(font.get(key));
        let underscore = glyphs.get(&95).copied();
        Ok(TmpFont {
            face,
            padding: atlas("padding"),
            gradient_scale: material("_GradientScale"),
            scale_ratio_a: material("_ScaleRatioA"),
            weight_normal: (material("_WeightNormal") / 4.0 + material("_FaceDilate"))
                * material("_ScaleRatioA")
                * 0.5,
            weight_bold: (material("_WeightBold") / 4.0 + material("_FaceDilate"))
                * material("_ScaleRatioA")
                * 0.5,
            softness: material("_OutlineSoftness") * material("_ScaleRatioA"),
            bold_padding: (top("boldStyle") / 4.0)
                * material("_GradientScale")
                * material("_ScaleRatioA"),
            atlas_x: 0.0,
            atlas_y: 0.0,
            atlas_w: atlas("width"),
            atlas_h: atlas("height"),
            italic_style: top("italicStyle"),
            normal_style: top("normalStyle"),
            normal_spacing_offset: top("normalSpacingOffset"),
            bold_spacing: top("boldSpacing"),
            tab_size: top("tabSize"),
            underscore,
            glyphs,
            fallbacks: Vec::new(),
        })
    }

    pub fn glyph(&self, code: u32) -> Option<Glyph> {
        self.glyphs.get(&code).copied()
    }

    /// 0 the font itself, then its fallbacks.
    pub fn face_font(&self, index: usize) -> &TmpFont {
        index
            .checked_sub(1)
            .and_then(|k| self.fallbacks.get(k))
            .unwrap_or(self)
    }

    /// The first of the font and its fallbacks to have the character: its index for [`TmpFont::face_font`].
    pub fn find(&self, code: u32) -> Option<(usize, &TmpFont, Glyph)> {
        if let Some(glyph) = self.glyph(code) {
            return Some((0, self, glyph));
        }
        (1..)
            .zip(&self.fallbacks)
            .find_map(|(k, font)| font.glyph(code).map(|glyph| (k, font, glyph)))
    }
}
