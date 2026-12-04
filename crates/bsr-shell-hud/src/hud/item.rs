use bsr_shell_core::number::js_parse_int;

use super::msdf::{text_scale, GlyphQuad, MsdfFont};
use crate::atlas::{ATLAS_HEIGHT, ATLAS_WIDTH};
use crate::overlay_quad::{OverlayQuad, QuadKind};

const TEXT_COLOR: &str = "#FAFAFA";

pub(super) fn hex_rgb(hex: &str) -> [f64; 3] {
    let digits = hex.trim_start_matches('#');
    let digits: String = if digits.len() == 3 {
        digits.chars().flat_map(|c| [c, c]).collect()
    } else {
        digits.to_owned()
    };
    [0, 2, 4].map(|i| js_parse_int(digits.get(i..i + 2).unwrap_or(""), 16) / 255.0)
}

pub(super) struct Placement {
    pub anchor: [f64; 3],
    pub right: [f64; 3],
}

impl Placement {
    pub fn quad(&self, u: f64, v: f64, width: f64, height: f64, kind: QuadKind) -> OverlayQuad {
        let (anchor, right) = (self.anchor, self.right);
        OverlayQuad {
            origin: [
                anchor[0] + right[0] * u,
                anchor[1] + v,
                anchor[2] + right[2] * u,
            ],
            edge_u: [right[0] * width, 0.0, right[2] * width],
            edge_v: [0.0, -height, 0.0],
            kind,
            ..OverlayQuad::default()
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct TextItemOptions {
    pub width: f64,
    pub scale: f64,
    pub wrap_count: f64,
    pub letter_spacing: f64,
    pub line_height: Option<f64>,
    pub rotates: bool,
}

pub(super) const TEXT: TextItemOptions = TextItemOptions {
    width: 1.0,
    scale: 1.0,
    wrap_count: 40.0,
    letter_spacing: 0.0,
    line_height: None,
    rotates: true,
};

pub(super) struct TextItem {
    pub position: [f64; 3],
    pub rotates: bool,
    /// Metres per font unit.
    unit: f64,
    letter_spacing: f64,
    line_height: f64,
    pub text: Option<String>,
    quads: Vec<GlyphQuad>,
    pub visible: bool,
}

impl TextItem {
    pub fn new(font: &MsdfFont, position: [f64; 3], options: TextItemOptions) -> TextItem {
        TextItem {
            position,
            rotates: options.rotates,
            unit: text_scale(options.width, options.wrap_count, font.width_factor) * options.scale,
            letter_spacing: options.letter_spacing,
            line_height: options
                .line_height
                .filter(|height| *height != 0.0 && !height.is_nan())
                .unwrap_or(font.line_height),
            text: None,
            quads: Vec::new(),
            visible: false,
        }
    }

    pub fn set_text(&mut self, font: &MsdfFont, text: &str) {
        if self.text.as_deref() == Some(text) {
            return;
        }
        self.text = Some(text.to_owned());
        self.quads = font.layout(text, self.letter_spacing, self.line_height);
    }

    pub fn emit(&self, out: &mut Vec<f64>, placement: &Placement, opacity: f64, drop: f64) {
        let [r, g, b] = hex_rgb(TEXT_COLOR);
        let (atlas_width, atlas_height) = (ATLAS_WIDTH as f64, ATLAS_HEIGHT as f64);
        for quad in &self.quads {
            let glyph = quad.glyph;
            let uv = [
                glyph.x / atlas_width,
                glyph.y / atlas_height,
                (glyph.x + glyph.width) / atlas_width,
                (glyph.y + glyph.height) / atlas_height,
            ];
            let placed = placement.quad(
                quad.u * self.unit,
                quad.v * self.unit - drop,
                glyph.width * self.unit,
                glyph.height * self.unit,
                QuadKind::Glyph,
            );
            OverlayQuad {
                opacity,
                uv,
                color: [r, g, b, 1.0],
                ..placed
            }
            .write(out);
        }
    }
}
