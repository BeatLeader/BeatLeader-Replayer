//! web/tmp-text.js: TextMesh Pro's layout of a world-space TextMeshPro without wrapping (the flying scores' texts), as
//! the game's TextMeshPro.GenerateTextMesh, TMP_Text.ValidateHtmlTag and DrawUnderlineMesh do it. Glyph quads
//! (parallelograms: italics shear them) in the text's plane (x right, y up, metres). The tag reader indexes UTF-16 units
//! while the layout loop counts code points, as the JS does.

use std::collections::HashMap;

use bsr_shell_core::json::Json;

const ORTHO: f64 = 0.1;

const BOLD: u32 = 1;
const ITALIC: u32 = 2;
const UNDERLINE: u32 = 4;
const LOWERCASE: u32 = 8;
const UPPERCASE: u32 = 16;
const SMALLCAPS: u32 = 32;
const STRIKETHROUGH: u32 = 64;
const SUPERSCRIPT: u32 = 128;
const SUBSCRIPT: u32 = 256;
const HIGHLIGHT: u32 = 512;

const NAMED_COLORS: [(&str, [f64; 4]); 10] = [
    ("red", [255.0, 0.0, 0.0, 255.0]),
    ("lightblue", [173.0, 216.0, 230.0, 255.0]),
    ("blue", [0.0, 0.0, 255.0, 255.0]),
    ("grey", [128.0, 128.0, 128.0, 255.0]),
    ("black", [0.0, 0.0, 0.0, 255.0]),
    ("green", [0.0, 255.0, 0.0, 255.0]),
    ("white", [255.0, 255.0, 255.0, 255.0]),
    ("orange", [255.0, 128.0, 0.0, 255.0]),
    ("purple", [160.0, 32.0, 240.0, 255.0]),
    ("yellow", [255.0, 235.0, 4.0, 255.0]),
];

/// TMP_Text.HexToInt of one UTF-16 unit (not a hex digit: 15).
fn hex(c: u16) -> f64 {
    char::from_u32(c as u32).and_then(|c| c.to_digit(16)).map_or(15.0, |d| d as f64)
}

/// TMP_Text.HexCharsToColor of a "#..." value (3, 4, 6 or 8 digits): [r, g, b, a] 0..255.
fn hex_color(s: &[u16]) -> Option<[f64; 4]> {
    let d = s.get(1..).unwrap_or(&[]);
    match d.len() {
        3 | 4 => {
            let c: Vec<f64> = d.iter().map(|&x| hex(x) * 16.0 + hex(x)).collect();
            Some([c[0], c[1], c[2], if d.len() == 3 { 255.0 } else { c[3] }])
        }
        6 | 8 => {
            let c: Vec<f64> = d.chunks(2).map(|p| hex(p[0]) * 16.0 + hex(p[1])).collect();
            Some([c[0], c[1], c[2], if d.len() == 6 { 255.0 } else { c[3] }])
        }
        _ => None,
    }
}

/// TMP_Text.ConvertToFloat: sign, digits and one decimal point; other characters skipped; 32767+ fails (None).
fn to_float(s: Option<&[u16]>) -> Option<f64> {
    let s = s.filter(|s| !s.is_empty())?;
    let mut i = 0;
    let mut sign = 1.0;
    if s[0] == b'+' as u16 {
        i = 1;
    } else if s[0] == b'-' as u16 {
        sign = -1.0;
        i = 1;
    }
    let mut v = 0.0;
    let mut frac = 0.0;
    let mut whole = true;
    while i < s.len() {
        let c = s[i];
        i += 1;
        if c == 46 {
            whole = false;
            frac = 0.1;
            continue;
        }
        if c == 44 {
            break;
        }
        if !(48..=57).contains(&c) {
            continue;
        }
        let d = (c - 48) as f64;
        if whole {
            v = v * 10.0 + d * sign;
        } else {
            v += d * frac * sign;
            frac *= 0.1;
        }
    }
    (v <= 32767.0).then_some(v)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AttrType {
    Num,
    Color,
    Str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unit {
    Px,
    Em,
    Percent,
}

#[derive(Clone, Debug)]
struct Attr {
    name: String,
    value: Option<Vec<u16>>,
    typ: Option<AttrType>,
    unit: Unit,
}

struct Tag {
    attrs: Vec<Attr>,
    end: usize,
}

fn lower(units: &[u16]) -> String {
    String::from_utf16_lossy(units).to_lowercase()
}

/// ValidateHtmlTag's tokenizer over the text's code points from `start`; None when not a tag.
fn parse_tag(cps: &[u32], start: usize) -> Option<Tag> {
    let mut end = None;
    let mut i = start;
    while i < cps.len() && i - start < 128 {
        if cps[i] == u32::from(b'<') {
            return None;
        }
        if cps[i] == u32::from(b'>') {
            end = Some(i);
            break;
        }
        i += 1;
    }
    let end = end?;
    // TMP copies each code point into its tag buffer as a (char)
    let units: Vec<u16> = cps[start..end].iter().map(|&c| c as u16).collect();
    let body = &units[..];
    let at = |k: usize| body.get(k).copied();
    let is = |k: usize, c: u8| at(k) == Some(c as u16);
    let parse_value = |attr: &mut Attr, i: &mut usize| {
        let c = at(*i);
        if c == Some(b'"' as u16) {
            let close = body[*i + 1..].iter().position(|&x| x == b'"' as u16).map(|p| p + *i + 1);
            attr.value = Some(body[*i + 1..close.unwrap_or(body.len())].to_vec());
            attr.typ = Some(AttrType::Str);
            *i = close.map_or(body.len(), |c| c + 1);
        } else if c == Some(b'#' as u16) {
            let mut j = *i;
            while j < body.len() && body[j] != b' ' as u16 {
                j += 1;
            }
            attr.value = Some(body[*i..j].to_vec());
            attr.typ = Some(AttrType::Color);
            *i = j;
        } else if c.is_some_and(|c| (48..=57).contains(&c) || c == b'+' as u16 || c == b'-' as u16 || c == b'.' as u16) {
            let mut j = *i;
            while j < body.len() && ![b'p', b'e', b'%', b' '].iter().any(|&x| body[j] == x as u16) {
                j += 1;
            }
            attr.value = Some(body[*i..j].to_vec());
            attr.typ = Some(AttrType::Num);
            attr.unit = if at(j) == Some(b'e' as u16) {
                Unit::Em
            } else if at(j) == Some(b'%' as u16) {
                Unit::Percent
            } else {
                Unit::Px
            };
            while j < body.len() && body[j] != b' ' as u16 {
                j += 1;
            }
            *i = j;
        } else {
            let mut j = *i;
            while j < body.len() && body[j] != b' ' as u16 {
                j += 1;
            }
            attr.value = Some(body[*i..j].to_vec());
            attr.typ = Some(AttrType::Str);
            *i = j;
        }
    };
    let mut attrs = Vec::new();
    let mut j = 0;
    while j < body.len() && !is(j, b'=') && !is(j, b' ') {
        j += 1;
    }
    let mut first = Attr { name: lower(&body[..j]), value: None, typ: None, unit: Unit::Px };
    let mut i = j;
    if is(i, b'=') {
        i += 1;
        parse_value(&mut first, &mut i);
    }
    let first_has_value = first.value.is_some();
    attrs.push(first);
    while i < body.len() {
        while is(i, b' ') {
            i += 1;
        }
        if i >= body.len() {
            break;
        }
        let mut k = i;
        while k < body.len() && !is(k, b'=') && !is(k, b' ') {
            k += 1;
        }
        let mut attr = Attr { name: lower(&body[i..k]), value: None, typ: None, unit: Unit::Px };
        i = k;
        if is(i, b'=') {
            i += 1;
            parse_value(&mut attr, &mut i);
            attrs.push(attr);
        } else {
            attrs.push(attr);
            if attrs.len() == 2 && !first_has_value {
                return None;
            }
        }
    }
    Some(Tag { attrs, end })
}

/// TMP_FontAsset's face info.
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

/// Atlas rect (texels, top-left origin), bearings, advance, scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub bx: f64,
    pub by: f64,
    pub adv: f64,
    pub scale: f64,
}

/// A web/assets/hitscores font JSON, placed at (atlas_x, atlas_y) in the overlay's atlas.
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
}

impl TmpFont {
    pub fn from_json(text: &str) -> Result<TmpFont, String> {
        let j = bsr_shell_core::json::parse(text)?;
        let n = |v: Option<&Json>| v.and_then(Json::as_f64).unwrap_or(f64::NAN);
        let face = j.get("face").ok_or("tmp font: no face")?;
        let f = |k: &str| n(face.get(k));
        let face = Face {
            point_size: f("pointSize"),
            scale: f("scale"),
            line_height: f("lineHeight"),
            ascent_line: f("ascentLine"),
            cap_line: f("capLine"),
            mean_line: f("meanLine"),
            baseline: f("baseline"),
            descent_line: f("descentLine"),
            superscript_offset: f("superscriptOffset"),
            superscript_size: f("superscriptSize"),
            subscript_offset: f("subscriptOffset"),
            subscript_size: f("subscriptSize"),
            underline_offset: f("underlineOffset"),
            underline_thickness: f("underlineThickness"),
            strikethrough_offset: f("strikethroughOffset"),
            strikethrough_thickness: f("strikethroughThickness"),
            tab_width: f("tabWidth"),
        };
        let mut glyphs = HashMap::new();
        for g in j.get("glyphs").and_then(Json::as_array).unwrap_or(&[]) {
            let g: Vec<f64> = g.as_array().unwrap_or(&[]).iter().map(|v| v.as_f64().unwrap_or(f64::NAN)).collect();
            if g.len() >= 9 {
                glyphs.insert(g[0] as u32, Glyph { x: g[1], y: g[2], w: g[3], h: g[4], bx: g[5], by: g[6], adv: g[7], scale: g[8] });
            }
        }
        let atlas = j.get("atlas");
        let m = j.get("material");
        let mf = |k: &str| n(m.and_then(|m| m.get(k)));
        let top = |k: &str| n(j.get(k));
        let underscore = glyphs.get(&95).copied();
        Ok(TmpFont {
            face,
            padding: n(atlas.and_then(|a| a.get("padding"))),
            gradient_scale: mf("_GradientScale"),
            scale_ratio_a: mf("_ScaleRatioA"),
            weight_normal: (mf("_WeightNormal") / 4.0 + mf("_FaceDilate")) * mf("_ScaleRatioA") * 0.5,
            weight_bold: (mf("_WeightBold") / 4.0 + mf("_FaceDilate")) * mf("_ScaleRatioA") * 0.5,
            softness: mf("_OutlineSoftness") * mf("_ScaleRatioA"),
            bold_padding: (top("boldStyle") / 4.0) * mf("_GradientScale") * mf("_ScaleRatioA"),
            atlas_x: 0.0,
            atlas_y: 0.0,
            atlas_w: n(atlas.and_then(|a| a.get("width"))),
            atlas_h: n(atlas.and_then(|a| a.get("height"))),
            italic_style: top("italicStyle"),
            normal_style: top("normalStyle"),
            normal_spacing_offset: top("normalSpacingOffset"),
            bold_spacing: top("boldSpacing"),
            tab_size: top("tabSize"),
            underscore,
            glyphs,
        })
    }

    pub fn glyph(&self, code: u32) -> Option<Glyph> {
        self.glyphs.get(&code).copied()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
    Justified,
    Flush,
}

impl Align {
    fn parse(s: &str) -> Option<Align> {
        Some(match s {
            "left" => Align::Left,
            "center" => Align::Center,
            "right" => Align::Right,
            "justified" => Align::Justified,
            "flush" => Align::Flush,
            _ => return None,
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

/// A TextMeshPro component's options.
#[derive(Clone, Debug)]
pub struct TextOpts {
    pub font_size: f64,
    /// FontStyles bits: bold 1, italic 2.
    pub style: u32,
    pub character_spacing: f64,
    pub line_spacing: f64,
    pub align: Align,
    pub v_align: VAlign,
    /// [width, height] (pivot centered).
    pub rect: [f64; 2],
    /// anchoredPosition.
    pub offset: [f64; 2],
    pub rich_text: bool,
    /// \n escapes.
    pub parse_ctrl: bool,
}

/// A run decoration's color as a tag set it. `id`: the tag's identity (the JS compares the color arrays by reference);
/// `color` None: the component's.
#[derive(Clone, Debug, PartialEq)]
struct Deco {
    id: u32,
    color: Option<[f64; 3]>,
    alpha: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
struct Mark {
    id: u32,
    color: [f64; 4],
    padding: [f64; 4],
}

#[derive(Clone, Debug)]
struct Ch {
    code: u32,
    visible: bool,
    pts: [[f64; 2]; 4],
    g: Glyph,
    bold: bool,
    scale: f64,
    point_size: f64,
    color: Option<[f64; 3]>,
    alpha: Option<f64>,
    underline: Option<Deco>,
    strike: Option<Deco>,
    highlight: Option<Mark>,
    base_line: f64,
    alignment: Align,
    x_advance: f64,
    ascender: f64,
    descender: f64,
    adjusted_ascender: f64,
}

#[derive(Clone, Debug)]
struct Line {
    first: usize,
    last: usize,
    max_advance: f64,
    ascender: f64,
    descender: f64,
    alignment: Align,
    width: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TmpQuad {
    /// [TL, BL, TR, BR].
    pub pts: [[f64; 2]; 4],
    /// [u0, v0, u1, v1] in atlas texels (top-left origin).
    pub uv: [f64; 4],
    pub bold: bool,
    /// 0..255; None: the component's.
    pub color: Option<[f64; 3]>,
    pub alpha: Option<f64>,
    /// A highlight: no texture.
    pub solid: bool,
}

fn is_white(c: u32) -> bool {
    matches!(c, 32 | 9 | 10 | 11 | 12 | 13 | 160 | 0x2028 | 0x2029 | 0x1680 | 0x202f | 0x205f | 0x3000) || (0x2000..=0x200a).contains(&c)
}

fn upper(code: u32) -> u32 {
    char::from_u32(code).map_or(code, |c| c.to_uppercase().next().map_or(code, |u| u as u32))
}

fn lower_cp(code: u32) -> u32 {
    char::from_u32(code).map_or(code, |c| c.to_lowercase().next().map_or(code, |u| u as u32))
}

/// `ch !== ch.toUpperCase()` for one code point.
fn has_upper(code: u32) -> bool {
    char::from_u32(code).is_some_and(|c| {
        let u: String = c.to_uppercase().collect();
        u != c.to_string()
    })
}

/// Decorations first: highlights under the text.
pub fn text_quads(text: &str, font: &TmpFont, o: &TextOpts) -> Vec<TmpQuad> {
    Layout::run(text, font, o).map_or_else(Vec::new, |l| l.quads(font))
}

struct Layout {
    out: Vec<Ch>,
    lines: Vec<Line>,
}

struct State<'a> {
    font: &'a TmpFont,
    o: &'a TextOpts,
    style: u32,
    style_stack: Vec<u32>,
    size_stack: Vec<f64>,
    current_size: f64,
    font_scale_mul: f64,
    baseline_offset: f64,
    baseline_stack: Vec<f64>,
    color_stack: Vec<(Option<[f64; 3]>, Option<f64>)>,
    html_color: Option<[f64; 3]>,
    html_alpha: Option<f64>,
    underline_stack: Vec<Option<Deco>>,
    underline_color: Option<Deco>,
    strike_stack: Vec<Option<Deco>>,
    strike_color: Option<Deco>,
    highlight_stack: Vec<Mark>,
    highlight: Option<Mark>,
    italic_angle: f64,
    italic_stack: Vec<f64>,
    c_spacing: f64,
    mono_spacing: f64,
    duo_space: bool,
    line_height: f64,
    line_just: Align,
    just_stack: Vec<Align>,
    width: f64,
    tag_indent: f64,
    indent_stack: Vec<f64>,
    tag_line_indent: f64,
    fx_scale: f64,
    fx_rotation: f64,
    no_parse: bool,
    x_advance: f64,
    ids: u32,
    out_len: usize,
    last_x_advance: Option<f64>,
}

impl State<'_> {
    fn remove_style(&mut self, bit: u32) -> usize {
        if let Some(i) = self.style_stack.iter().rposition(|&b| b == bit) {
            self.style_stack.remove(i);
        }
        self.style_stack.iter().filter(|&&b| b == bit).count()
    }

    fn id(&mut self) -> u32 {
        self.ids += 1;
        self.ids
    }

    /// True: accepted, its text skipped.
    fn tag(&mut self, t: &Tag) -> bool {
        let o = self.o;
        let face = &self.font.face;
        let a = &t.attrs[0];
        let name = a.name.as_str();
        let value = a.value.as_deref();
        let num = || to_float(value);
        let rect_w = o.rect[0];
        let base = o.style;
        if self.no_parse {
            if name == "/noparse" {
                self.no_parse = false;
                return true;
            }
            return false;
        }
        if name.starts_with('#') {
            let units: Vec<u16> = name.encode_utf16().collect();
            let c = hex_color(&units);
            let Some(c) = c.filter(|_| [4, 5, 7, 9].contains(&units.len())) else { return false };
            self.html_color = Some([c[0], c[1], c[2]]);
            self.html_alpha = Some(c[3]);
            self.color_stack.push((self.html_color, self.html_alpha));
            return true;
        }
        let attr1 = t.attrs.get(1);
        match name {
            "b" => {
                self.style |= BOLD;
                self.style_stack.push(BOLD);
            }
            "/b" => {
                if base & BOLD == 0 && self.remove_style(BOLD) == 0 {
                    self.style &= !BOLD;
                }
            }
            "i" => {
                self.style |= ITALIC;
                self.style_stack.push(ITALIC);
                // Math.trunc(toFloat(null)) = 0.
                let angle = attr1.filter(|x| x.name == "angle").map(|x| to_float(x.value.as_deref()).unwrap_or(0.0).trunc());
                if angle.is_some_and(|a| !(-180.0..=180.0).contains(&a)) {
                    return false;
                }
                self.italic_angle = angle.unwrap_or(self.font.italic_style);
                self.italic_stack.push(self.italic_angle);
            }
            "/i" => {
                if base & ITALIC == 0 {
                    if self.italic_stack.len() > 1 {
                        self.italic_stack.pop();
                    }
                    self.italic_angle = *self.italic_stack.last().unwrap();
                    if self.remove_style(ITALIC) == 0 {
                        self.style &= !ITALIC;
                    }
                }
            }
            "s" | "u" => {
                let bit = if name == "s" { STRIKETHROUGH } else { UNDERLINE };
                self.style |= bit;
                self.style_stack.push(bit);
                let ca = attr1.filter(|x| x.name == "color").and_then(|x| hex_color(x.value.as_deref().unwrap_or(&[])));
                let id = self.id();
                let c = match ca {
                    Some(ca) => Deco { id, color: Some([ca[0], ca[1], ca[2]]), alpha: Some(self.html_alpha.unwrap_or(255.0).min(ca[3])) },
                    None => Deco { id, color: self.html_color, alpha: self.html_alpha },
                };
                if name == "s" {
                    self.strike_color = Some(c.clone());
                    self.strike_stack.push(Some(c));
                } else {
                    self.underline_color = Some(c.clone());
                    self.underline_stack.push(Some(c));
                }
            }
            "/s" | "/u" => {
                let bit = if name == "/s" { STRIKETHROUGH } else { UNDERLINE };
                if base & bit == 0 && self.remove_style(bit) == 0 {
                    self.style &= !bit;
                }
                let stack = if name == "/s" { &mut self.strike_stack } else { &mut self.underline_stack };
                if stack.len() > 1 {
                    stack.pop();
                }
                let top = stack.last().unwrap().clone();
                if name == "/s" {
                    self.strike_color = top;
                } else {
                    self.underline_color = top;
                }
            }
            "mark" => {
                self.style |= HIGHLIGHT;
                self.style_stack.push(HIGHLIGHT);
                let mut color = [255.0, 255.0, 0.0, 64.0];
                let mut padding = [0.0; 4];
                for at in &t.attrs {
                    if at.name == "mark" && at.typ == Some(AttrType::Color) {
                        color = hex_color(at.value.as_deref().unwrap_or(&[])).unwrap_or(color);
                    } else if at.name == "color" {
                        color = hex_color(at.value.as_deref().unwrap_or(&[])).unwrap_or([255.0; 4]);
                    } else if at.name == "padding" {
                        let v = at.value.clone().unwrap_or_default();
                        let parts: Vec<Option<f64>> = v.split(|&c| c == b',' as u16).map(|p| to_float(Some(trim16(p)))).collect();
                        if parts.len() != 4 || parts.iter().any(Option::is_none) {
                            return false;
                        }
                        for (k, p) in parts.iter().enumerate() {
                            padding[k] = p.unwrap() * o.font_size * 0.01 * ORTHO;
                        }
                    }
                }
                let color = [color[0], color[1], color[2], self.html_alpha.unwrap_or(255.0).min(color[3])];
                let id = self.id();
                let m = Mark { id, color, padding };
                self.highlight = Some(m.clone());
                self.highlight_stack.push(m);
            }
            "/mark" => {
                if base & HIGHLIGHT == 0 {
                    self.highlight_stack.pop();
                    self.highlight = self.highlight_stack.last().cloned();
                    if self.remove_style(HIGHLIGHT) == 0 {
                        self.style &= !HIGHLIGHT;
                    }
                }
            }
            "sub" | "sup" => {
                let (size, off, bit) = if name == "sub" { (face.subscript_size, face.subscript_offset, SUBSCRIPT) } else { (face.superscript_size, face.superscript_offset, SUPERSCRIPT) };
                self.font_scale_mul *= if size > 0.0 { size } else { 1.0 };
                self.baseline_stack.push(self.baseline_offset);
                let s4 = (self.current_size / face.point_size) * face.scale * ORTHO;
                self.baseline_offset += off * s4 * self.font_scale_mul;
                self.style_stack.push(bit);
                self.style |= bit;
            }
            "/sub" | "/sup" => {
                let (size, bit) = if name == "/sub" { (face.subscript_size, SUBSCRIPT) } else { (face.superscript_size, SUPERSCRIPT) };
                if self.style & bit != 0 {
                    if self.font_scale_mul < 1.0 {
                        // baselineStack.pop() || 0
                        self.baseline_offset = self.baseline_stack.pop().filter(|v| *v != 0.0 && !v.is_nan()).unwrap_or(0.0);
                        self.font_scale_mul /= if size > 0.0 { size } else { 1.0 };
                    }
                    if self.remove_style(bit) == 0 {
                        self.style &= !bit;
                    }
                }
            }
            "font-weight" => return num().is_some(),
            "/font-weight" | "/pos" | "page" | "nobr" | "/nobr" | "a" | "/a" | "link" | "/link" | "action" | "/action" => {}
            "pos" => {
                let Some(v) = num() else { return false };
                self.x_advance = match a.unit {
                    Unit::Px => v * ORTHO,
                    Unit::Em => v * self.current_size * ORTHO,
                    Unit::Percent => (rect_w * v) / 100.0,
                };
            }
            "voffset" => {
                let Some(v) = num().filter(|_| a.unit != Unit::Percent) else { return false };
                self.baseline_offset = if a.unit == Unit::Em { v * ORTHO * self.current_size } else { v * ORTHO };
            }
            "/voffset" => self.baseline_offset = 0.0,
            "size" => {
                let Some(v) = num() else { return false };
                let signed = value.and_then(|s| s.first()).is_some_and(|&c| c == b'+' as u16 || c == b'-' as u16);
                self.current_size = match a.unit {
                    Unit::Px if signed => o.font_size + v,
                    Unit::Px => v,
                    Unit::Em => o.font_size * v,
                    Unit::Percent => (o.font_size * v) / 100.0,
                };
                self.size_stack.push(self.current_size);
            }
            "/size" => {
                if self.size_stack.len() > 1 {
                    self.size_stack.pop();
                }
                self.current_size = *self.size_stack.last().unwrap();
            }
            "space" => {
                let Some(v) = num().filter(|_| a.unit != Unit::Percent) else { return false };
                self.x_advance += if a.unit == Unit::Em { v * ORTHO * self.current_size } else { v * ORTHO };
            }
            "alpha" => {
                let Some(v) = value.filter(|v| v.len() == 3) else { return false };
                self.html_alpha = Some(hex(v[1]) * 16.0 + hex(v[2]));
            }
            "align" => {
                let Some(v) = Align::parse(&lower(value.unwrap_or(&[]))) else { return false };
                self.line_just = v;
                self.just_stack.push(v);
            }
            "/align" => {
                if self.just_stack.len() > 1 {
                    self.just_stack.pop();
                }
                self.line_just = *self.just_stack.last().unwrap();
            }
            "width" => {
                let Some(v) = num().filter(|_| a.unit != Unit::Em) else { return false };
                self.width = if a.unit == Unit::Px { v * ORTHO } else { (rect_w * v) / 100.0 };
            }
            "/width" => self.width = -1.0,
            "color" => {
                let c = if a.typ == Some(AttrType::Color) {
                    let v = value.unwrap_or(&[]);
                    match hex_color(v) {
                        Some(c) if [4, 5, 7, 9].contains(&v.len()) => c,
                        _ => return false,
                    }
                } else {
                    let key = lower(value.unwrap_or(&[]));
                    match NAMED_COLORS.iter().find(|(k, _)| *k == key) {
                        Some((_, c)) => *c,
                        None => return false,
                    }
                };
                self.html_color = Some([c[0], c[1], c[2]]);
                self.html_alpha = Some(c[3]);
                self.color_stack.push((self.html_color, self.html_alpha));
            }
            "/color" => {
                if self.color_stack.len() > 1 {
                    self.color_stack.pop();
                }
                (self.html_color, self.html_alpha) = *self.color_stack.last().unwrap();
            }
            "cspace" => {
                let Some(v) = num().filter(|_| a.unit != Unit::Percent) else { return false };
                self.c_spacing = if a.unit == Unit::Em { v * ORTHO * self.current_size } else { v * ORTHO };
            }
            "/cspace" => {
                if self.out_len > 0 {
                    self.x_advance -= self.c_spacing;
                    self.last_x_advance = Some(self.x_advance);
                }
                self.c_spacing = 0.0;
            }
            "mspace" => {
                let Some(v) = num().filter(|_| a.unit != Unit::Percent) else { return false };
                self.mono_spacing = if a.unit == Unit::Em { v * ORTHO * self.current_size } else { v * ORTHO };
                if let Some(d) = attr1.filter(|x| x.name == "duospace") {
                    // toFloat(null) !== 0
                    self.duo_space = to_float(d.value.as_deref()) != Some(0.0);
                }
            }
            "/mspace" => {
                self.mono_spacing = 0.0;
                self.duo_space = false;
            }
            "indent" => {
                let Some(v) = num() else { return false };
                self.tag_indent = match a.unit {
                    Unit::Px => v * ORTHO,
                    Unit::Em => v * ORTHO * self.current_size,
                    Unit::Percent => (rect_w * v) / 100.0,
                };
                self.indent_stack.push(self.tag_indent);
                self.x_advance = self.tag_indent;
            }
            "/indent" => {
                if self.indent_stack.len() > 1 {
                    self.indent_stack.pop();
                }
                self.tag_indent = *self.indent_stack.last().unwrap();
            }
            "line-indent" => {
                let Some(v) = num() else { return false };
                self.tag_line_indent = match a.unit {
                    Unit::Px => v * ORTHO,
                    Unit::Em => v * ORTHO * self.current_size,
                    Unit::Percent => (rect_w * v) / 100.0,
                };
                self.x_advance += self.tag_line_indent;
            }
            "/line-indent" => self.tag_line_indent = 0.0,
            "lowercase" | "uppercase" | "allcaps" | "smallcaps" => {
                let bit = match name {
                    "lowercase" => LOWERCASE,
                    "smallcaps" => SMALLCAPS,
                    _ => UPPERCASE,
                };
                self.style |= bit;
                self.style_stack.push(bit);
            }
            "/lowercase" | "/uppercase" | "/allcaps" | "/smallcaps" => {
                let bit = match name {
                    "/lowercase" => LOWERCASE,
                    "/smallcaps" => SMALLCAPS,
                    _ => UPPERCASE,
                };
                if base & bit == 0 && self.remove_style(bit) == 0 {
                    self.style &= !bit;
                }
            }
            "line-height" => {
                let Some(v) = num() else { return false };
                self.line_height = match a.unit {
                    Unit::Px => v * ORTHO,
                    Unit::Em => v * ORTHO * self.current_size,
                    Unit::Percent => (face.line_height * v) / 100.0 * ((self.current_size / face.point_size) * face.scale * ORTHO),
                };
            }
            "/line-height" => self.line_height = -32767.0,
            "noparse" => self.no_parse = true,
            "scale" => {
                let Some(v) = num() else { return false };
                self.fx_scale = v;
            }
            "/scale" => self.fx_scale = 1.0,
            "rotate" => {
                let Some(v) = num() else { return false };
                self.fx_rotation = v;
            }
            "/rotate" => self.fx_rotation = 0.0,
            "margin" | "margin-left" | "margin-right" => return a.typ.is_some(),
            "/margin" => {}
            _ => return false,
        }
        true
    }
}

fn trim16(s: &[u16]) -> &[u16] {
    let ws = |c: u16| char::from_u32(c as u32).is_some_and(char::is_whitespace) || c == 0xfeff;
    let start = s.iter().position(|&c| !ws(c)).unwrap_or(s.len());
    let end = s.iter().rposition(|&c| !ws(c)).map_or(start, |e| e + 1);
    &s[start..end.max(start)]
}

impl Layout {
    fn run(text: &str, font: &TmpFont, o: &TextOpts) -> Option<Layout> {
        let font_size = o.font_size;
        let face = &font.face;
        let base_scale = (font_size / face.point_size) * face.scale * ORTHO;
        let num3 = font_size * 0.01 * ORTHO;
        let num7 = face.line_height - (face.ascent_line - face.descent_line);
        let src = if o.parse_ctrl { text.replace("\\n", "\n").replace("\\r", "\r").replace("\\t", "\t") } else { text.to_owned() };
        let chars: Vec<u32> = src.chars().map(|c| c as u32).collect();
        let mut st = State {
            font,
            o,
            style: o.style,
            style_stack: Vec::new(),
            size_stack: vec![font_size],
            current_size: font_size,
            font_scale_mul: 1.0,
            baseline_offset: 0.0,
            baseline_stack: Vec::new(),
            color_stack: vec![(None, None)],
            html_color: None,
            html_alpha: None,
            underline_stack: vec![None],
            underline_color: None,
            strike_stack: vec![None],
            strike_color: None,
            highlight_stack: Vec::new(),
            highlight: None,
            italic_angle: font.italic_style,
            italic_stack: vec![font.italic_style],
            c_spacing: 0.0,
            mono_spacing: 0.0,
            duo_space: false,
            line_height: -32767.0,
            line_just: o.align,
            just_stack: vec![o.align],
            width: -1.0,
            tag_indent: 0.0,
            indent_stack: vec![0.0],
            tag_line_indent: 0.0,
            fx_scale: 1.0,
            fx_rotation: 0.0,
            no_parse: false,
            x_advance: 0.0,
            ids: 0,
            out_len: 0,
            last_x_advance: None,
        };
        let mut line_offset = 0.0;
        let mut max_line_ascender = -32767.0f64;
        let mut max_line_descender = 32767.0f64;
        let mut start_of_line_ascender = 0.0;
        let mut max_cap_height = 0.0f64;
        let mut first_of_line = 0usize;
        let mut out: Vec<Ch> = Vec::new();
        let mut lines: Vec<Line> = Vec::new();
        let mut last_num70 = 0.0;
        let pad = font.padding;

        // Records the line (AdjustLineOffset when it got taller than its start) and advances past a line break.
        let mut line_number = 0u32;
        #[allow(clippy::too_many_arguments)]
        let line_end = |ci: usize, is_break: bool, out: &mut Vec<Ch>, lines: &mut Vec<Line>, line_number: &mut u32, st: &mut State, line_offset: &mut f64, max_asc: &mut f64, max_desc: &mut f64, start_asc: &mut f64, first: &mut usize, last_num70: f64| {
            let delta = *max_asc - *start_asc;
            if *line_offset > 0.0 && delta.abs() > 0.01 && st.line_height == -32767.0 {
                for c in out.iter_mut().take(ci + 1).skip(*first) {
                    for p in c.pts.iter_mut() {
                        p[1] -= delta;
                    }
                    c.base_line -= delta;
                    c.ascender -= delta;
                    c.descender -= delta;
                }
                *line_offset += delta;
            }
            let asc = *max_asc - *line_offset;
            let desc = *max_desc - *line_offset;
            let last_visible = (*first..=ci).rev().find(|&k| out.get(k).is_some_and(|c| c.visible));
            let last_char = out.get(last_visible.unwrap_or(ci));
            let rect_w = o.rect[0];
            lines.push(Line {
                first: *first,
                last: ci,
                max_advance: last_char.map_or(0.0, |c| c.x_advance - last_num70),
                ascender: asc,
                descender: desc,
                alignment: out.get(*first).map_or(st.line_just, |c| c.alignment),
                width: if st.width != -1.0 { (rect_w + 0.0001).min(st.width) } else { rect_w + 0.0001 },
            });
            if is_break {
                *line_number += 1;
                *first = ci + 1;
                let adjusted = out.get(ci).map_or(*max_asc, |c| c.adjusted_ascender);
                if st.line_height == -32767.0 {
                    *line_offset += -*max_desc + adjusted + num7 * base_scale + o.line_spacing * num3;
                } else {
                    *line_offset += st.line_height + o.line_spacing * num3;
                }
                *max_asc = -32767.0;
                *max_desc = 32767.0;
                *start_asc = adjusted;
                st.x_advance = st.tag_line_indent + st.tag_indent;
            }
        };

        let mut i = 0usize;
        while i < chars.len() {
            let mut code = chars[i];
            if code == 26 {
                i += 1;
                continue;
            }
            if o.rich_text && code == 60 {
                if let Some(t) = parse_tag(&chars, i + 1) {
                    if t.attrs[0].name == "br" && !st.no_parse {
                        code = 10;
                        i = t.end;
                    } else {
                        st.out_len = out.len();
                        st.last_x_advance = None;
                        let ok = st.tag(&t);
                        if let Some(x) = st.last_x_advance.take() {
                            out.last_mut().unwrap().x_advance = x;
                        }
                        if ok {
                            i = t.end + 1;
                            continue;
                        }
                    }
                }
            }
            let mut small = 1.0;
            if st.style & UPPERCASE != 0 {
                code = upper(code);
            } else if st.style & LOWERCASE != 0 {
                code = lower_cp(code);
            } else if st.style & SMALLCAPS != 0 && has_upper(code) {
                small = 0.8;
                code = upper(code);
            }
            // TMP's missing-character chain ends at a space.
            let mut g = if code == 10 || code == 13 { font.glyph(32) } else { font.glyph(code) };
            let mut shown = code;
            if g.is_none() {
                g = font.glyph(32);
                shown = 32;
            }
            let Some(g) = g else { return None };
            let elem_scale = (st.current_size * small) / face.point_size * face.scale * ORTHO;
            let scale = elem_scale * st.font_scale_mul * g.scale;
            let asc = face.ascent_line;
            let desc = face.descent_line;
            let white = is_white(shown);
            let bold = st.style & BOLD != 0;
            let num24 = o.character_spacing;
            let mut num31 = 0.0;
            let duo = st.duo_space && (shown == 46 || shown == 58 || shown == 44);
            if st.mono_spacing != 0.0 {
                num31 = (if duo { st.mono_spacing / 4.0 } else { st.mono_spacing / 2.0 }) - (g.w / 2.0 + g.bx) * scale;
                st.x_advance += num31;
            }
            let num33 = if bold { font.bold_padding } else { (font.normal_style / 4.0) * font.gradient_scale * font.scale_ratio_a };
            let num34 = if bold { font.bold_spacing } else { 0.0 };
            let num15 = face.baseline * elem_scale * st.font_scale_mul * face.scale;
            let tlx = st.x_advance + (g.bx * st.fx_scale - pad - num33) * scale;
            let tly = num15 + (g.by + pad) * scale - line_offset + st.baseline_offset;
            let bly = tly - (g.h + pad * 2.0) * scale;
            let trx = tlx + (g.w * st.fx_scale + pad * 2.0 + num33 * 2.0) * scale;
            let mut pts = [[tlx, tly], [tlx, bly], [trx, tly], [trx, bly]];
            if st.style & ITALIC != 0 {
                let shear = st.italic_angle * 0.01;
                let num37 = ((face.cap_line - (face.baseline + st.baseline_offset)) / 2.0) * st.font_scale_mul * face.scale;
                let top = shear * ((g.by + pad + num33 - num37) * scale);
                let bottom = shear * ((g.by - g.h - pad - num33 - num37) * scale);
                pts[0][0] += top;
                pts[2][0] += top;
                pts[1][0] += bottom;
                pts[3][0] += bottom;
            }
            if st.fx_rotation != 0.0 {
                let cx = (pts[2][0] + pts[1][0]) / 2.0;
                let cy = (pts[2][1] + pts[1][1]) / 2.0;
                let r = (st.fx_rotation * std::f64::consts::PI) / 180.0;
                // V8's Math.cos / sin are fdlibm's.
                let (cs, sn) = (libm::cos(r), libm::sin(r));
                for p in pts.iter_mut() {
                    let x = p[0] - cx;
                    let y = p[1] - cy;
                    p[0] = cx + x * cs - y * sn;
                    p[1] = cy + x * sn + y * cs;
                }
            }
            let num38 = (asc * scale) / small + st.baseline_offset;
            let num39 = (desc * scale) / small + st.baseline_offset;
            let mut num40 = num38;
            let mut num41 = num39;
            let first_in_line = out.len() == first_of_line;
            let mut c = Ch {
                code: shown,
                visible: !white && shown != 173 && shown != 3,
                pts,
                g,
                bold,
                scale,
                point_size: st.current_size,
                color: st.html_color,
                alpha: st.html_alpha,
                underline: if st.style & UNDERLINE != 0 { st.underline_color.clone() } else { None },
                strike: if st.style & STRIKETHROUGH != 0 { st.strike_color.clone() } else { None },
                highlight: if st.style & HIGHLIGHT != 0 { st.highlight.clone() } else { None },
                base_line: num15 - line_offset + st.baseline_offset,
                alignment: st.line_just,
                x_advance: 0.0,
                ascender: 0.0,
                descender: 0.0,
                adjusted_ascender: 0.0,
            };
            if first_in_line || !white {
                if st.baseline_offset != 0.0 {
                    num40 = ((num38 - st.baseline_offset) / st.font_scale_mul).max(num40);
                    num41 = ((num39 - st.baseline_offset) / st.font_scale_mul).min(num41);
                }
                max_line_ascender = num40.max(max_line_ascender);
                max_line_descender = num41.min(max_line_descender);
                c.adjusted_ascender = num40;
                c.ascender = num38 - line_offset;
                c.descender = num39 - line_offset;
            } else {
                c.adjusted_ascender = max_line_ascender;
                c.ascender = max_line_ascender - line_offset;
                c.descender = max_line_descender - line_offset;
            }
            if line_number == 0 && (first_in_line || !white) {
                max_cap_height = max_cap_height.max((face.cap_line * scale) / small);
            }
            if code == 9 {
                let tab = face.tab_width * font.tab_size * scale;
                let next = (st.x_advance / tab).ceil() * tab;
                st.x_advance = if next > st.x_advance { next } else { st.x_advance + tab };
            } else if st.mono_spacing != 0.0 {
                let num66 = if duo { st.mono_spacing / 2.0 - num31 } else { st.mono_spacing - num31 };
                st.x_advance += num66 + (font.normal_spacing_offset + num24) * num3 + st.c_spacing;
            } else {
                st.x_advance += g.adv * st.fx_scale * scale + (font.normal_spacing_offset + num24 + num34) * num3 + st.c_spacing;
            }
            c.x_advance = st.x_advance;
            last_num70 = (font.normal_spacing_offset + num24 + num34) * num3 + st.c_spacing;
            if code == 13 {
                st.x_advance = st.tag_indent;
            }
            out.push(c);
            let ci = out.len() - 1;
            if code == 10 || code == 11 || code == 0x2028 || code == 0x2029 {
                line_end(ci, true, &mut out, &mut lines, &mut line_number, &mut st, &mut line_offset, &mut max_line_ascender, &mut max_line_descender, &mut start_of_line_ascender, &mut first_of_line, last_num70);
            } else if i == chars.len() - 1 {
                line_end(ci, false, &mut out, &mut lines, &mut line_number, &mut st, &mut line_offset, &mut max_line_ascender, &mut max_line_descender, &mut start_of_line_ascender, &mut first_of_line, last_num70);
            }
            i += 1;
        }
        if out.is_empty() {
            return None;
        }
        if lines.last().is_none_or(|l| l.last != out.len() - 1) {
            let ci = out.len() - 1;
            line_end(ci, false, &mut out, &mut lines, &mut line_number, &mut st, &mut line_offset, &mut max_line_ascender, &mut max_line_descender, &mut start_of_line_ascender, &mut first_of_line, last_num70);
        }
        // The vertical anchor and each line's horizontal offset within the rect (pivot centered).
        let [rw, rh] = o.rect;
        let left = -rw / 2.0 + o.offset[0];
        let cy = o.offset[1];
        let vy = match o.v_align {
            VAlign::Top => cy + rh / 2.0 - lines[0].ascender,
            VAlign::Bottom => cy - rh / 2.0 - lines[lines.len() - 1].descender,
            VAlign::Middle => cy - (lines[0].ascender + lines[lines.len() - 1].descender) / 2.0,
            VAlign::Baseline => cy,
            VAlign::Capline => cy - max_cap_height / 2.0,
        };
        for line in &lines {
            let mut x = left;
            let w = line.width;
            match line.alignment {
                Align::Center => x += w / 2.0 - line.max_advance / 2.0,
                Align::Right => x += w - line.max_advance,
                _ => {}
            }
            for c in out.iter_mut().take(line.last + 1).skip(line.first) {
                for p in c.pts.iter_mut() {
                    p[0] += x;
                    p[1] += vy;
                }
                c.base_line += vy;
                c.ascender += vy;
                c.descender += vy;
            }
        }
        Some(Layout { out, lines })
    }

    /// Underlines and strikethroughs (DrawUnderlineMesh with the underscore glyph) and highlights per run of
    /// characters; highlights first, the other decorations, then the visible glyphs.
    fn quads(&self, font: &TmpFont) -> Vec<TmpQuad> {
        enum Kind {
            Underline,
            Strike,
            Highlight,
        }
        let out = &self.out;
        let mut res: Vec<(Kind, Vec<usize>)> = Vec::new();
        let mut runs = |kind: fn() -> Kind, on_of: &dyn Fn(&Ch) -> bool, same: &dyn Fn(&Ch, &Ch) -> bool| {
            for line in &self.lines {
                let mut run: Option<Vec<usize>> = None;
                for k in line.first..=line.last {
                    let c = &out[k];
                    let on = on_of(c) && !(c.code == 10 || c.code == 11 || c.code == 13);
                    if on && run.as_ref().is_some_and(|r| !same(&out[r[0]], c)) {
                        res.push((kind(), run.take().unwrap()));
                    }
                    if on {
                        run.get_or_insert_with(Vec::new).push(k);
                    } else if let Some(r) = run.take() {
                        res.push((kind(), r));
                    }
                }
                if let Some(r) = run {
                    res.push((kind(), r));
                }
            }
        };
        let id = |d: &Option<Deco>| d.as_ref().map(|d| d.id);
        runs(|| Kind::Underline, &|c| c.underline.is_some(), &|a, c| id(&a.underline) == id(&c.underline));
        runs(|| Kind::Strike, &|c| c.strike.is_some(), &|a, c| id(&a.strike) == id(&c.strike) && a.point_size == c.point_size && (a.base_line - c.base_line).abs() < 1e-6);
        runs(|| Kind::Highlight, &|c| c.highlight.is_some(), &|a, c| a.highlight.as_ref().map(|h| h.id) == c.highlight.as_ref().map(|h| h.id));
        let face = &font.face;
        let mut solids: Vec<TmpQuad> = Vec::new();
        let mut decos: Vec<TmpQuad> = Vec::new();
        let max = |v: &mut dyn Iterator<Item = f64>| v.fold(f64::NEG_INFINITY, f64::max);
        let min = |v: &mut dyn Iterator<Item = f64>| v.fold(f64::INFINITY, f64::min);
        for (kind, run) in &res {
            let vis: Vec<&Ch> = run.iter().map(|&k| &out[k]).filter(|c| c.visible).collect();
            let (Some(first), Some(last)) = (vis.first(), vis.last()) else { continue };
            let x0 = first.pts[0][0].min(first.pts[1][0]) + 0.0;
            let x1 = last.pts[2][0].max(last.pts[3][0]);
            if let Kind::Highlight = kind {
                let h = first.highlight.as_ref().unwrap();
                let top = max(&mut vis.iter().map(|c| c.ascender)) + h.padding[2];
                let bottom = min(&mut vis.iter().map(|c| c.descender)) - h.padding[3];
                let (qx0, qx1) = (x0 - h.padding[0], x1 + h.padding[1]);
                solids.insert(0, TmpQuad { pts: [[qx0, top], [qx0, bottom], [qx1, top], [qx1, bottom]], uv: [0.0; 4], bold: false, color: Some([h.color[0], h.color[1], h.color[2]]), alpha: Some(h.color[3]), solid: true });
                continue;
            }
            let Some(u) = font.underscore else { continue };
            let underline = matches!(kind, Kind::Underline);
            let max_scale = max(&mut vis.iter().map(|c| c.scale));
            let y = if underline { min(&mut vis.iter().map(|c| c.base_line + face.underline_offset * max_scale)) } else { first.base_line + face.strikethrough_offset * first.scale };
            let s = if underline { max_scale } else { first.scale };
            let thick = face.underline_thickness;
            let pad = font.padding;
            let color = if underline { first.underline.as_ref() } else { first.strike.as_ref() };
            let half = ((u.w / 2.0) * s).min((x1 - x0) / 2.0);
            let yb = y - (thick + pad) * s;
            let yt = y + pad * s;
            let ps = pad * if underline { first.scale / s } else { 1.0 };
            let pe = pad * if underline { last.scale / s } else { 1.0 };
            let vt = u.y - pad;
            let vb = u.y + u.h + pad;
            let mid = u.x + u.w / 2.0;
            let (rgb, alpha) = (color.and_then(|c| c.color), color.and_then(|c| c.alpha));
            let q = |qx0: f64, qx1: f64, u0: f64, u1: f64| TmpQuad { pts: [[qx0, yt], [qx0, yb], [qx1, yt], [qx1, yb]], uv: [u0, vt, u1, vb], bold: false, color: rgb, alpha, solid: false };
            decos.push(q(x0, x0 + half, u.x - ps, mid));
            decos.push(q(x0 + half, x1 - half, mid - mid * 0.001, mid + mid * 0.001));
            decos.push(q(x1 - half, x1, mid, u.x + u.w + pe));
        }
        let mut quads = solids;
        quads.extend(decos);
        for c in out.iter().filter(|c| c.visible) {
            let g = c.g;
            let extra = font.padding + if c.bold { font.bold_padding } else { 0.0 };
            quads.push(TmpQuad { pts: c.pts, uv: [g.x - extra, g.y - extra, g.x + g.w + extra, g.y + g.h + extra], bold: c.bold, color: c.color, alpha: c.alpha, solid: false });
        }
        quads
    }
}
