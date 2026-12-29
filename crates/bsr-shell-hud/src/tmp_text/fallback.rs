//! Characters Teko-Medium SDF lacks. BSML (which every BeatLeader player has) replaces the font's own fallbacks with
//! the system's fonts, made into TMP font assets at run time (SDFAA, 90 pt, padding 9, face scale 0.85). Here they are
//! one face from a [`GlyphSource`]; each glyph becomes an SDF in the face's area when a text first needs it.

use std::collections::HashSet;

use super::layout::{is_whitespace, to_lower, to_upper};
use super::{Face, Glyph, TmpFont};

/// Pixels per em in the area; BSML samples at 90 with a padding of 9.
pub const EM: f64 = 64.0;
const PADDING: usize = 6;
pub const OVERSAMPLE: usize = 4;
const FACE_SCALE: f64 = 0.85;
const GAP: usize = 2;
/// TMP font assets' own values.
const BOLD_STYLE: f64 = 0.75;
const BOLD_SPACING: f64 = 7.0;
const ITALIC_STYLE: f64 = 35.0;
const TAB_SIZE: f64 = 10.0;

/// A glyph's coverage at `EM · OVERSAMPLE` pixels per em.
pub struct GlyphRaster {
    /// `width · height`, rows from the top.
    pub coverage: Vec<u8>,
    pub width: usize,
    pub height: usize,
    /// The bitmap's top-left corner from the pen on the baseline, y up, in pixels.
    pub left: i32,
    pub top: i32,
    pub advance: f64,
}

/// In pixels at the em asked for; the descent below the baseline negative.
#[derive(Clone, Copy, Debug)]
pub struct FaceLines {
    pub ascent: f64,
    pub descent: f64,
    pub cap: f64,
    pub mean: f64,
    pub line_height: f64,
}

pub trait GlyphSource {
    fn lines(&mut self, em: f64) -> Option<FaceLines>;
    /// None: no font has it.
    fn glyph(&mut self, code: u32, em: f64) -> Option<GlyphRaster>;
}

/// TMP's SDF (0.5 at the edge) for the texels at (x, y) of the face's area.
#[derive(Clone, Debug, PartialEq)]
pub struct SdfPatch {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
    pub sdf: Vec<u8>,
}

pub struct Fallback {
    source: Box<dyn GlyphSource>,
    origin: [f64; 2],
    size: [usize; 2],
    missing: HashSet<u32>,
    unavailable: bool,
    /// x, y and height of the shelf being filled.
    shelf: [usize; 3],
    patches: Vec<SdfPatch>,
}

impl Fallback {
    /// `origin`: the area's top-left texel in the font's atlas, `size` its texels. The first patch clears the area.
    pub fn new(source: Box<dyn GlyphSource>, origin: [f64; 2], size: [usize; 2]) -> Fallback {
        let mut fallback = Fallback {
            source,
            origin,
            size,
            missing: HashSet::new(),
            unavailable: false,
            shelf: [0; 3],
            patches: Vec::new(),
        };
        fallback.start_over();
        fallback
    }

    /// Adds the glyphs `text` needs to `font`'s fallback face. True when the area was full and started over: earlier
    /// layouts' fallback glyphs are gone.
    pub fn ensure(&mut self, font: &mut TmpFont, text: &str) -> bool {
        if self.add_all(font, text) {
            return false;
        }
        if let Some(face) = font.fallbacks.first_mut() {
            face.glyphs.clear();
        }
        self.start_over();
        self.add_all(font, text);
        true
    }

    pub fn take_patches(&mut self) -> Vec<SdfPatch> {
        std::mem::take(&mut self.patches)
    }

    /// False when the area is full.
    fn add_all(&mut self, font: &mut TmpFont, text: &str) -> bool {
        for c in text.chars() {
            let c = c as u32;
            for code in [c, to_upper(c), to_lower(c)] {
                if self.unavailable {
                    return true;
                }
                if code < 32 || is_whitespace(code) || self.missing.contains(&code) {
                    continue;
                }
                if font.glyph(code).is_some()
                    || font
                        .fallbacks
                        .first()
                        .is_some_and(|f| f.glyph(code).is_some())
                {
                    continue;
                }
                if font.fallbacks.is_empty() {
                    let Some(lines) = self.source.lines(EM) else {
                        self.unavailable = true;
                        return true;
                    };
                    let face = face_font(&lines, font, self.origin, self.size);
                    font.fallbacks.push(face);
                }
                let Some(raster) = self.source.glyph(code, EM * OVERSAMPLE as f64) else {
                    self.missing.insert(code);
                    continue;
                };
                if !self.add(&mut font.fallbacks[0], code, &raster) {
                    return false;
                }
            }
        }
        true
    }

    /// An empty area: every texel outside.
    fn start_over(&mut self) {
        self.shelf = [0; 3];
        self.patches.clear();
        self.patches.push(SdfPatch {
            x: 0,
            y: 0,
            width: self.size[0],
            height: self.size[1],
            sdf: vec![0; self.size[0] * self.size[1]],
        });
    }

    fn add(&mut self, face: &mut TmpFont, code: u32, raster: &GlyphRaster) -> bool {
        let advance = raster.advance / OVERSAMPLE as f64;
        if raster.width == 0 || raster.height == 0 {
            face.glyphs.insert(
                code,
                Glyph {
                    x: 0.0,
                    y: 0.0,
                    width: 0.0,
                    height: 0.0,
                    bearing_x: 0.0,
                    bearing_y: 0.0,
                    advance,
                    scale: 1.0,
                },
            );
            return true;
        }
        let cell = Cell::of(raster);
        let (width, height) = (cell.width / OVERSAMPLE, cell.height / OVERSAMPLE);
        if width > self.size[0] || height > self.size[1] {
            self.missing.insert(code);
            return true;
        }
        let Some((x, y)) = self.place(width, height) else {
            return false;
        };
        self.patches.push(SdfPatch {
            x,
            y,
            width,
            height,
            sdf: cell.sdf(raster, face.gradient_scale),
        });
        let k = OVERSAMPLE as i32;
        face.glyphs.insert(
            code,
            Glyph {
                x: (x + PADDING) as f64,
                y: (y + PADDING) as f64,
                width: (width - PADDING * 2) as f64,
                height: (height - PADDING * 2) as f64,
                bearing_x: f64::from(cell.left / k) + PADDING as f64,
                bearing_y: f64::from(cell.top / k) - PADDING as f64,
                advance,
                scale: 1.0,
            },
        );
        true
    }

    /// Shelves left to right, top to bottom.
    fn place(&mut self, width: usize, height: usize) -> Option<(usize, usize)> {
        let [mut x, mut y, mut row] = self.shelf;
        if x + width > self.size[0] {
            (x, y, row) = (0, y + row + GAP, 0);
        }
        if x + width > self.size[0] || y + height > self.size[1] {
            return None;
        }
        self.shelf = [x + width + GAP, y, row.max(height)];
        Some((x, y))
    }
}

/// TMP's face for a font made at run time, its material copied from the text's: the weights and softness scaled to the
/// face's own gradient scale.
fn face_font(lines: &FaceLines, primary: &TmpFont, origin: [f64; 2], size: [usize; 2]) -> TmpFont {
    let gradient_scale = PADDING as f64 + 1.0;
    let ratio = (gradient_scale - 1.0) / gradient_scale;
    let primary_ratio = (primary.gradient_scale - 1.0) / primary.gradient_scale;
    let factor = if primary_ratio.is_finite() && primary_ratio > 0.0 {
        ratio / primary_ratio
    } else {
        1.0
    };
    let scale_ratio_a = if primary.scale_ratio_a.is_finite() {
        primary.scale_ratio_a * factor
    } else {
        ratio
    };
    let rescale = |value: f64| {
        if value.is_finite() {
            value * factor
        } else {
            0.0
        }
    };
    TmpFont {
        face: Face {
            point_size: EM,
            scale: FACE_SCALE,
            line_height: lines.line_height,
            ascent_line: lines.ascent,
            cap_line: lines.cap,
            mean_line: lines.mean,
            baseline: 0.0,
            descent_line: lines.descent,
            superscript_offset: lines.ascent,
            superscript_size: 0.5,
            subscript_offset: lines.descent,
            subscript_size: 0.5,
            underline_offset: -EM * 0.1,
            underline_thickness: EM * 0.05,
            strikethrough_offset: lines.mean / 2.0,
            strikethrough_thickness: EM * 0.05,
            tab_width: EM * 0.25,
        },
        glyphs: Default::default(),
        padding: PADDING as f64,
        gradient_scale,
        scale_ratio_a,
        weight_normal: rescale(primary.weight_normal),
        weight_bold: rescale(primary.weight_bold),
        softness: rescale(primary.softness),
        bold_padding: (BOLD_STYLE / 4.0) * gradient_scale * scale_ratio_a,
        atlas_x: origin[0],
        atlas_y: origin[1],
        atlas_w: size[0] as f64,
        atlas_h: size[1] as f64,
        italic_style: ITALIC_STYLE,
        normal_style: 0.0,
        normal_spacing_offset: 0.0,
        bold_spacing: BOLD_SPACING,
        tab_size: TAB_SIZE,
        underscore: None,
        fallbacks: Vec::new(),
    }
}

/// A glyph's cell at the raster's resolution: the bitmap, padded and aligned to whole texels.
struct Cell {
    /// The cell's top-left corner from the pen, y up.
    left: i32,
    top: i32,
    width: usize,
    height: usize,
    /// The bitmap's place in it.
    offset: [usize; 2],
}

impl Cell {
    fn of(raster: &GlyphRaster) -> Cell {
        let k = OVERSAMPLE as i32;
        let margin = (PADDING * OVERSAMPLE) as i32;
        let left = raster.left.div_euclid(k) * k - margin;
        let top = (raster.top + k - 1).div_euclid(k) * k + margin;
        let offset = [(raster.left - left) as usize, (top - raster.top) as usize];
        let whole = |n: usize| n.div_ceil(OVERSAMPLE) * OVERSAMPLE;
        Cell {
            left,
            top,
            width: whole(offset[0] + raster.width + margin as usize),
            height: whole(offset[1] + raster.height + margin as usize),
            offset,
        }
    }

    /// Each texel's signed distance to the edge (coverage 128), averaged over its pixels; 0.5 + d / (2 · gradient
    /// scale) as the arrows'.
    fn sdf(&self, raster: &GlyphRaster, gradient_scale: f64) -> Vec<u8> {
        let (width, height) = (self.width, self.height);
        let inside = |x: usize, y: usize| {
            let (Some(bx), Some(by)) =
                (x.checked_sub(self.offset[0]), y.checked_sub(self.offset[1]))
            else {
                return false;
            };
            bx < raster.width
                && by < raster.height
                && raster.coverage[by * raster.width + bx] >= 128
        };
        let mut to_inside = vec![FAR; width * height];
        let mut to_outside = vec![FAR; width * height];
        for y in 0..height {
            for x in 0..width {
                if inside(x, y) {
                    to_inside[y * width + x] = 0.0;
                } else {
                    to_outside[y * width + x] = 0.0;
                }
            }
        }
        distance_transform(&mut to_inside, width, height);
        distance_transform(&mut to_outside, width, height);
        let k = OVERSAMPLE;
        let (texels_x, texels_y) = (width / k, height / k);
        let mut out = vec![0u8; texels_x * texels_y];
        for ty in 0..texels_y {
            for tx in 0..texels_x {
                let mut sum = 0.0;
                for y in ty * k..(ty + 1) * k {
                    for x in tx * k..(tx + 1) * k {
                        let i = y * width + x;
                        sum += if to_inside[i] == 0.0 {
                            to_outside[i].sqrt() - 0.5
                        } else {
                            0.5 - to_inside[i].sqrt()
                        };
                    }
                }
                let distance = sum / (k * k) as f64 / k as f64;
                let value = (0.5 + distance / (gradient_scale * 2.0)).clamp(0.0, 1.0);
                out[ty * texels_x + tx] = (value * 255.0 + 0.5).floor() as u8;
            }
        }
        out
    }
}

const FAR: f64 = 1e20;

/// Squared Euclidean distances to the nearest zero (Felzenszwalb and Huttenlocher), in place.
fn distance_transform(grid: &mut [f64], width: usize, height: usize) {
    let n = width.max(height);
    let (mut f, mut d) = (vec![0.0; n], vec![0.0; n]);
    let (mut v, mut z) = (vec![0usize; n], vec![0.0; n + 1]);
    for x in 0..width {
        for y in 0..height {
            f[y] = grid[y * width + x];
        }
        transform_line(&f[..height], &mut d[..height], &mut v, &mut z);
        for y in 0..height {
            grid[y * width + x] = d[y];
        }
    }
    for y in 0..height {
        f[..width].copy_from_slice(&grid[y * width..(y + 1) * width]);
        transform_line(&f[..width], &mut d[..width], &mut v, &mut z);
        grid[y * width..(y + 1) * width].copy_from_slice(&d[..width]);
    }
}

fn transform_line(f: &[f64], d: &mut [f64], v: &mut [usize], z: &mut [f64]) {
    let n = f.len();
    if n == 0 {
        return;
    }
    let mut k = 0;
    v[0] = 0;
    z[0] = f64::NEG_INFINITY;
    z[1] = f64::INFINITY;
    for q in 1..n {
        let s = loop {
            let p = v[k];
            let s = ((f[q] + (q * q) as f64) - (f[p] + (p * p) as f64)) / (2 * q - 2 * p) as f64;
            if s > z[k] {
                break s;
            }
            k -= 1;
        };
        k += 1;
        v[k] = q;
        z[k] = s;
        z[k + 1] = f64::INFINITY;
    }
    let mut k = 0;
    for (q, out) in d.iter_mut().enumerate() {
        while z[k + 1] < q as f64 {
            k += 1;
        }
        let p = v[k];
        let dq = q as f64 - p as f64;
        *out = dq * dq + f[p];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tmp_text::text_quads;

    const BULLET: u32 = 0x2022;
    const SMILE: u32 = 0x2A4A;

    /// Squares of `side` pixels sitting on the baseline; nothing for other characters.
    struct Squares {
        side: usize,
        codes: Vec<u32>,
    }

    impl GlyphSource for Squares {
        fn lines(&mut self, em: f64) -> Option<FaceLines> {
            Some(FaceLines {
                ascent: em * 0.8,
                descent: -em * 0.2,
                cap: em * 0.7,
                mean: em * 0.5,
                line_height: em * 1.2,
            })
        }

        fn glyph(&mut self, code: u32, em: f64) -> Option<GlyphRaster> {
            self.codes.contains(&code).then(|| GlyphRaster {
                coverage: vec![255; self.side * self.side],
                width: self.side,
                height: self.side,
                left: 3,
                top: self.side as i32,
                advance: em / 2.0,
            })
        }
    }

    fn teko() -> TmpFont {
        TmpFont::from_json(include_str!(
            "../../../../web/assets/hitscores/teko-medium-sdf.json"
        ))
        .unwrap()
    }

    fn fallback(side: usize, size: [usize; 2]) -> Fallback {
        let source = Squares {
            side,
            codes: vec![BULLET, SMILE],
        };
        Fallback::new(Box::new(source), [0.0, 1024.0], size)
    }

    #[test]
    fn characters_teko_lacks_come_from_the_fallback_face() {
        let mut font = teko();
        assert!(font.glyph(BULLET).is_none() && font.glyph(SMILE).is_none());
        let mut fallback = fallback(64, [1024, 512]);
        assert!(!fallback.ensure(&mut font, "\u{2022}\u{2A4A}\u{2022}115"));
        let face = &font.fallbacks[0];
        assert_eq!(face.glyphs.len(), 2);
        assert_eq!((face.atlas_x, face.atlas_y), (0.0, 1024.0));
        let glyph = face.glyph(BULLET).unwrap();
        assert_eq!((glyph.width, glyph.height), (17.0, 16.0));
        assert_eq!((glyph.bearing_x, glyph.bearing_y), (0.0, 16.0));
        assert_eq!(glyph.advance, 32.0);
        let quads = text_quads(
            "\u{2022}\u{2A4A}\u{2022}115",
            &font,
            &crate::hit_scores::hsv_text(),
        );
        let fonts: Vec<usize> = quads.iter().map(|quad| quad.font).collect();
        assert_eq!(fonts, [1, 1, 1, 0, 0, 0]);
    }

    #[test]
    fn the_area_starts_outside_then_each_glyph_is_an_sdf_patch() {
        let mut font = teko();
        let mut fallback = fallback(64, [1024, 512]);
        fallback.ensure(&mut font, "\u{2022}");
        let patches = fallback.take_patches();
        assert_eq!(patches.len(), 2);
        assert_eq!((patches[0].width, patches[0].height), (1024, 512));
        assert!(patches[0].sdf.iter().all(|&v| v == 0));
        let glyph = &patches[1];
        assert_eq!(
            (glyph.x, glyph.y, glyph.width, glyph.height),
            (0, 0, 29, 28)
        );
        let at = |x: usize, y: usize| glyph.sdf[y * glyph.width + x];
        assert!(at(14, 14) > 200);
        assert_eq!(at(0, 0), 0);
        // The square's left edge is a quarter texel left of texel 6's centre.
        let gradient_scale = font.fallbacks[0].gradient_scale;
        let expected =
            |distance: f64| ((0.5 + distance / (gradient_scale * 2.0)) * 255.0 + 0.5).floor() as u8;
        assert_eq!(at(6, 14), expected(-0.25));
        assert_eq!(at(7, 14), expected(0.75));
        assert!(fallback.take_patches().is_empty());
    }

    #[test]
    fn a_full_area_starts_over_with_the_text_being_laid_out() {
        let mut font = teko();
        let mut fallback = fallback(64, [40, 30]);
        assert!(!fallback.ensure(&mut font, "\u{2022}"));
        assert!(fallback.ensure(&mut font, "\u{2A4A}"));
        let face = &font.fallbacks[0];
        assert!(face.glyph(BULLET).is_none());
        assert_eq!(face.glyph(SMILE).unwrap().x, PADDING as f64);
        let patches = fallback.take_patches();
        assert_eq!(patches.len(), 2);
        assert!(patches[0].sdf.iter().all(|&v| v == 0));
    }

    #[test]
    fn characters_no_font_has_stay_spaces() {
        let mut font = teko();
        let mut fallback = fallback(64, [1024, 512]);
        assert!(!fallback.ensure(&mut font, "\u{2603}"));
        assert!(font.fallbacks[0].glyphs.is_empty());
        let quads = text_quads("\u{2603}1", &font, &crate::hit_scores::hsv_text());
        assert_eq!(quads.len(), 1);
    }

    struct NoFonts;

    impl GlyphSource for NoFonts {
        fn lines(&mut self, _: f64) -> Option<FaceLines> {
            None
        }

        fn glyph(&mut self, _: u32, _: f64) -> Option<GlyphRaster> {
            None
        }
    }

    #[test]
    fn without_fonts_nothing_changes() {
        let mut font = teko();
        let mut fallback = Fallback::new(Box::new(NoFonts), [0.0, 0.0], [64, 64]);
        fallback.take_patches();
        assert!(!fallback.ensure(&mut font, "\u{2022}"));
        assert!(font.fallbacks.is_empty());
        assert!(fallback.take_patches().is_empty());
    }
}
