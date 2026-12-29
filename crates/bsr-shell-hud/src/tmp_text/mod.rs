//! The tag reader indexes UTF-16 units while the layout loop counts code points, as the page does.

mod fallback;
mod font;
mod layout;
mod mesh;
mod rich_text;
mod tag;

use std::str::FromStr;

pub use fallback::{FaceLines, Fallback, GlyphRaster, GlyphSource, SdfPatch};
pub use font::{Face, Glyph, TmpFont};

/// FontStyles bits.
pub(crate) const BOLD: u32 = 1;
pub const ITALIC: u32 = 2;
const UNDERLINE: u32 = 4;
const LOWERCASE: u32 = 8;
const UPPERCASE: u32 = 16;
const SMALLCAPS: u32 = 32;
const STRIKETHROUGH: u32 = 64;
const SUPERSCRIPT: u32 = 128;
const SUBSCRIPT: u32 = 256;
const HIGHLIGHT: u32 = 512;

/// TMP scales a text that isn't orthographic by 0.1.
const WORLD_SCALE: f64 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
    Justified,
    Flush,
}

impl FromStr for Align {
    type Err = ();

    fn from_str(name: &str) -> Result<Align, ()> {
        Ok(match name {
            "left" => Align::Left,
            "center" => Align::Center,
            "right" => Align::Right,
            "justified" => Align::Justified,
            "flush" => Align::Flush,
            _ => return Err(()),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VAlign {
    Capline,
    Middle,
    Top,
    Bottom,
    Baseline,
}

#[derive(Clone, Debug)]
pub struct TextOptions {
    pub font_size: f64,
    pub style: u32,
    pub character_spacing: f64,
    pub line_spacing: f64,
    pub align: Align,
    pub v_align: VAlign,
    /// [width, height], pivot centered.
    pub rect: [f64; 2],
    pub offset: [f64; 2],
    pub rich_text: bool,
    pub parse_control_characters: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TmpQuad {
    /// [TL, BL, TR, BR].
    pub corners: [[f64; 2]; 4],
    /// [u0, v0, u1, v1] in atlas texels (top-left origin).
    pub uv: [f64; 4],
    pub bold: bool,
    /// 0..255; None: the component's.
    pub color: Option<[f64; 3]>,
    pub alpha: Option<f64>,
    pub solid: bool,
    /// [`TmpFont::face_font`]'s index: its atlas and SDF parameters.
    pub font: usize,
}

pub fn text_quads(text: &str, font: &TmpFont, options: &TextOptions) -> Vec<TmpQuad> {
    layout::Layout::run(text, font, options).map_or_else(Vec::new, |layout| layout.quads(font))
}
