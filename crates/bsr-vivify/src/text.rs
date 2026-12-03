//! A world-space TextMeshPro component baked into a mesh at conversion: one quad per character of the font atlas' SDF
//! glyphs, drawn with the font's material. Modelled from the serialized data and game captures: alignments, spacing,
//! margins, word wrapping, kerning, rich-text `<font-weight>`, `<color>`, `<i>`, `<b>`, `<br>`; not auto-size, other
//! overflow modes, gradients, sprites, fallback fonts or pre-1.4 font assets.
//!
//! Conventions (the node's local space: +x right, +y up, read from -z):
//! - font units -> local units: `fontSize / pointSize * faceScale * glyphScale * 0.1` (orthographic text drops the
//!   0.1); 1 em = `fontSize * 0.1`; spacing fields are hundredths of an em;
//! - a quad and its UVs cover the glyph grown by the atlas padding (the SDF's falloff);
//! - uv1.y: the SDF shader's per-vertex scale (negative = bold).

use std::collections::HashMap;

use crate::assets::MeshData;
use crate::value::Value;
use crate::{AssetBundle, ObjRef};

#[derive(Debug, Clone, Copy)]
struct Glyph {
    bx: f32,
    by: f32,
    w: f32,
    h: f32,
    adv: f32,
    rect: [f32; 4],
    scale: f32,
}

/// A TMP_FontAsset (asset version 1.1.0: m_FaceInfo, m_GlyphTable, m_CharacterTable).
#[derive(Debug, Clone)]
pub struct Font {
    pub r: ObjRef,
    pub name: String,
    pub material: Option<ObjRef>,
    point_size: f32,
    face_scale: f32,
    line_height: f32,
    ascent: f32,
    descent: f32,
    tab_width: f32,
    padding: f32,
    atlas: [f32; 2],
    glyphs: HashMap<u32, Glyph>,
    /// unicode -> (glyph, scale)
    chars: HashMap<u32, (u32, f32)>,
    /// (first, second glyph) -> (first's x placement, x advance; second's x placement, y placement), font units
    kerning: HashMap<(u32, u32), [f32; 4]>,
    /// m_FontWeightTable (weight / 100): the regular typeface's font asset
    weights: Vec<Option<ObjRef>>,
    italic_style: f32,
    bold_spacing: f32,
}

impl Font {
    pub fn load(ab: &AssetBundle, r: ObjRef) -> Result<Font, String> {
        let v = ab.read(r).map_err(|e| e.to_string())?;
        let fi = v.get("m_FaceInfo").ok_or("TMP font asset without m_FaceInfo (a pre-1.4 font asset)")?;
        if v.arr("m_GlyphTable").is_empty() {
            return Err(format!("{}: no glyph table (a pre-1.4 font asset)", v.s("m_Name")));
        }
        let mut glyphs = HashMap::new();
        for g in v.arr("m_GlyphTable") {
            let m = g.get("m_Metrics").ok_or("glyph without metrics")?;
            let rc = g.get("m_GlyphRect").ok_or("glyph without rect")?;
            glyphs.insert(
                g.i("m_Index") as u32,
                Glyph {
                    bx: m.f("m_HorizontalBearingX"),
                    by: m.f("m_HorizontalBearingY"),
                    w: m.f("m_Width"),
                    h: m.f("m_Height"),
                    adv: m.f("m_HorizontalAdvance"),
                    rect: [rc.i("m_X") as f32, rc.i("m_Y") as f32, rc.i("m_Width") as f32, rc.i("m_Height") as f32],
                    scale: g.get("m_Scale").map_or(1.0, |s| s.as_f64() as f32),
                },
            );
        }
        let chars = v.arr("m_CharacterTable").iter().map(|c| (c.i("m_Unicode") as u32, (c.i("m_GlyphIndex") as u32, c.get("m_Scale").map_or(1.0, |s| s.as_f64() as f32)))).collect();
        let mut kerning = HashMap::new();
        if let Some(t) = v.get("m_FontFeatureTable") {
            for p in t.arr("m_GlyphPairAdjustmentRecords") {
                let (Some(a), Some(b)) = (p.get("m_FirstAdjustmentRecord"), p.get("m_SecondAdjustmentRecord")) else { continue };
                let rec = |x: &Value, k: &str| x.get("m_GlyphValueRecord").map_or(0.0, |r| r.f(k));
                kerning.insert((a.i("m_GlyphIndex") as u32, b.i("m_GlyphIndex") as u32), [rec(a, "m_XPlacement"), rec(a, "m_XAdvance"), rec(b, "m_XPlacement"), rec(b, "m_YPlacement")]);
            }
        }
        let weights = v.arr("m_FontWeightTable").iter().map(|w| w.get("regularTypeface").and_then(|p| ab.resolve(r.0, p))).collect();
        let atlas = [v.i("m_AtlasWidth").max(1) as f32, v.i("m_AtlasHeight").max(1) as f32];
        Ok(Font {
            r,
            name: v.s("m_Name").to_string(),
            material: v.get("material").and_then(|p| ab.resolve(r.0, p)),
            point_size: fi.f("m_PointSize").max(1e-3),
            face_scale: fi.get("m_Scale").map_or(1.0, |s| s.as_f64() as f32),
            line_height: fi.f("m_LineHeight"),
            ascent: fi.f("m_AscentLine"),
            descent: fi.f("m_DescentLine"),
            tab_width: fi.f("m_TabWidth"),
            padding: v.i("m_AtlasPadding") as f32,
            atlas,
            glyphs,
            chars,
            kerning,
            weights,
            italic_style: v.f("italicStyle"),
            bold_spacing: v.f("boldSpacing"),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Style {
    weight: i32,
    italic: bool,
    bold: bool,
    color: [f32; 4],
}

fn named_color(s: &str) -> Option<[f32; 4]> {
    Some(match s {
        "red" => [1.0, 0.0, 0.0, 1.0],
        "white" => [1.0, 1.0, 1.0, 1.0],
        "black" => [0.0, 0.0, 0.0, 1.0],
        "green" => [0.0, 1.0, 0.0, 1.0],
        "blue" => [0.0, 0.0, 1.0, 1.0],
        "yellow" => [1.0, 0.92, 0.016, 1.0],
        "orange" => [1.0, 0.5, 0.0, 1.0],
        "purple" => [0.63, 0.13, 0.94, 1.0],
        _ => {
            let h = s.strip_prefix('#')?;
            let p = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok().map(|x| x as f32 / 255.0);
            match h.len() {
                6 => [p(0)?, p(2)?, p(4)?, 1.0],
                8 => [p(0)?, p(2)?, p(4)?, p(6)?],
                _ => return None,
            }
        }
    })
}

/// The characters with their styles (`\n` for line breaks); an unknown or malformed tag ("< AETHER >") stays text.
fn rich(text: &str, base: Style, enabled: bool) -> Vec<(char, Style)> {
    let mut out = Vec::new();
    let mut stack: Vec<(String, Style)> = Vec::new();
    let mut st = base;
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if enabled && c == '<' {
            if let Some(len) = chars[i + 1..].iter().position(|&x| x == '>') {
                let tag: String = chars[i + 1..i + 1 + len].iter().collect();
                let t = tag.trim();
                let (name, value) = match t.find('=') {
                    Some(k) => (t[..k].trim().to_ascii_lowercase(), Some(t[k + 1..].trim().trim_matches('"').to_string())),
                    None => (t.to_ascii_lowercase(), None),
                };
                // a tag's name follows '<' without a space
                let applied = !tag.starts_with(' ')
                    && match (name.as_str(), value) {
                        ("font-weight", Some(v)) => v.parse::<i32>().map(|w| {
                            stack.push(("font-weight".into(), st));
                            st.weight = w;
                        }).is_ok(),
                        ("color", Some(v)) => named_color(&v.to_ascii_lowercase()).map(|c| {
                            stack.push(("color".into(), st));
                            st.color = c;
                        }).is_some(),
                        ("i", None) => {
                            stack.push(("i".into(), st));
                            st.italic = true;
                            true
                        }
                        ("b", None) => {
                            stack.push(("b".into(), st));
                            st.bold = true;
                            true
                        }
                        ("br", None) => {
                            out.push(('\n', st));
                            true
                        }
                        (n, None) if n.starts_with('/') => {
                            let n = &n[1..];
                            match stack.iter().rposition(|(k, _)| k == n) {
                                Some(p) => {
                                    st = stack[p].1;
                                    stack.truncate(p);
                                    true
                                }
                                None => false,
                            }
                        }
                        _ => false,
                    };
                if applied {
                    i += len + 2;
                    continue;
                }
            }
        }
        out.push((c, st));
        i += 1;
    }
    out
}

/// One laid-out character quad.
#[derive(Debug, Clone, Copy)]
pub struct Quad {
    /// index into the fonts used (0 = the component's font asset)
    pub font: usize,
    /// bottom-left, top-left, top-right, bottom-right
    pub pos: [[f32; 2]; 4],
    pub uv: [[f32; 2]; 4],
    pub color: [f32; 4],
    /// units per font unit, the SDF shader's uv1.y; negative for bold
    pub scale: f32,
}

/// A TextMeshPro component's layout fields.
#[derive(Debug, Clone)]
pub struct TextParams {
    pub text: String,
    pub font_size: f32,
    pub color: [f32; 4],
    /// TextAlignmentOptions: horizontal (1 left, 2 center, 4 right, 8 justified, 16 flush, 32 geometry), vertical (256
    /// top, 512 middle, 1024 bottom, 2048 baseline, 4096 geometry, 8192 capline)
    pub h_align: i64,
    pub v_align: i64,
    pub char_spacing: f32,
    pub word_spacing: f32,
    pub line_spacing: f32,
    pub paragraph_spacing: f32,
    pub wrap: bool,
    pub rich: bool,
    pub kerning: bool,
    pub orthographic: bool,
    /// left, top, right, bottom
    pub margin: [f32; 4],
    pub weight: i32,
    pub bold: bool,
    pub italic: bool,
}

impl TextParams {
    pub fn from_value(v: &Value) -> TextParams {
        let ta = v.i("m_textAlignment");
        let (h, va) = if ta == 65535 || ta == 0 {
            (v.get("m_HorizontalAlignment").map_or(1, |x| x.as_i64()), v.get("m_VerticalAlignment").map_or(256, |x| x.as_i64()))
        } else {
            (ta & 0xff, ta & 0xff00)
        };
        let c = v.get("m_fontColor");
        let ch = |k: &str| c.and_then(|c| c.get(k)).map_or(1.0, |x| x.as_f64() as f32);
        let m = v.get("m_margin");
        let mg = |k: &str| m.map_or(0.0, |m| m.f(k));
        let style = v.i("m_fontStyle");
        TextParams {
            text: v.s("m_text").to_string(),
            font_size: v.f("m_fontSize"),
            color: [ch("r"), ch("g"), ch("b"), ch("a")],
            h_align: h,
            v_align: va,
            char_spacing: v.f("m_characterSpacing"),
            word_spacing: v.f("m_wordSpacing"),
            line_spacing: v.f("m_lineSpacing"),
            paragraph_spacing: v.f("m_paragraphSpacing"),
            wrap: v.i("m_enableWordWrapping") != 0,
            rich: v.i("m_isRichText") != 0,
            kerning: v.i("m_enableKerning") != 0,
            orthographic: v.i("m_isOrthographic") != 0,
            margin: [mg("x"), mg("y"), mg("z"), mg("w")],
            weight: v.get("m_fontWeight").map_or(400, |x| x.as_i64() as i32),
            bold: style & 1 != 0,
            italic: style & 2 != 0,
        }
    }
}

/// The text's quads; `rect` = the RectTransform's (x min, y min, width, height); `fonts[0]` = the component's font
/// asset, the weight table's typefaces are loaded on demand and appended.
pub fn layout(p: &TextParams, rect: [f32; 4], fonts: &mut Vec<Font>, load: &mut dyn FnMut(ObjRef) -> Option<Font>, missing: &mut Vec<char>) -> Vec<Quad> {
    let k = if p.orthographic { 1.0 } else { 0.1 };
    let em = p.font_size * k;
    let base = Style { weight: p.weight, italic: p.italic, bold: p.bold, color: p.color };
    let chars = rich(&p.text, base, p.rich);
    // a weight's typeface: (font index, synthesized bold)
    let font_for = |w: i32, fonts: &mut Vec<Font>, load: &mut dyn FnMut(ObjRef) -> Option<Font>| -> (usize, bool) {
        let slot = (w / 100).clamp(1, 9) as usize;
        let tf = fonts[0].weights.get(slot).copied().flatten();
        match tf {
            Some(r) if w != 400 => {
                if let Some(i) = fonts.iter().position(|f| f.r == r) {
                    return (i, false);
                }
                match load(r) {
                    Some(f) => {
                        fonts.push(f);
                        (fonts.len() - 1, false)
                    }
                    None => (0, w >= 700),
                }
            }
            // no typeface for the weight: the regular font, bold synthesized from 700 on
            _ => (0, w >= 700),
        }
    };
    struct Item {
        c: char,
        font: usize,
        glyph: Option<(u32, Glyph, f32)>,
        st: Style,
        bold: bool,
    }
    let mut items = Vec::new();
    for (c, st) in chars {
        let (fi, synth) = font_for(st.weight, fonts, load);
        let bold = synth || st.bold;
        let f = &fonts[fi];
        let glyph = f.chars.get(&(c as u32)).and_then(|&(gi, cs)| f.glyphs.get(&gi).map(|g| (gi, *g, cs)));
        if glyph.is_none() && !matches!(c, '\n' | '\r' | '\t' | ' ') && !missing.contains(&c) {
            missing.push(c);
        }
        items.push(Item { c, font: fi, glyph, st, bold });
    }
    let unit = |it: &Item, fonts: &Vec<Font>| -> f32 {
        let f = &fonts[it.font];
        let gs = it.glyph.map_or(1.0, |(_, g, cs)| g.scale * cs);
        p.font_size / f.point_size * f.face_scale * k * gs
    };
    // advances (kerning between consecutive glyphs of one font)
    let n = items.len();
    let mut adv = vec![0f32; n];
    let mut place = vec![[0f32; 2]; n];
    for i in 0..n {
        let s = unit(&items[i], fonts);
        let f = &fonts[items[i].font];
        let mut a = match (items[i].c, items[i].glyph) {
            ('\t', _) => f.tab_width * s,
            (_, Some((_, g, _))) => g.adv * s,
            _ => 0.0,
        };
        if items[i].bold {
            a += f.bold_spacing * 0.01 * em;
        }
        a += p.char_spacing * 0.01 * em;
        if items[i].c == ' ' {
            a += p.word_spacing * 0.01 * em;
        }
        if p.kerning && i + 1 < n && items[i + 1].font == items[i].font {
            if let (Some((g0, _, _)), Some((g1, _, _))) = (items[i].glyph, items[i + 1].glyph) {
                if let Some(kp) = f.kerning.get(&(g0, g1)) {
                    a += kp[1] * s;
                    place[i][0] += kp[0] * s;
                    place[i + 1][0] += kp[2] * s;
                    place[i + 1][1] += kp[3] * s;
                }
            }
        }
        adv[i] = a;
    }
    // lines: explicit breaks, then word wrapping at the last space inside the width
    let [rx, ry, rw, rh] = rect;
    let (left, right) = (rx + p.margin[0], rx + rw - p.margin[2]);
    let (top, bottom) = (ry + rh - p.margin[1], ry + p.margin[3]);
    let width = right - left;
    let mut lines: Vec<(usize, usize)> = Vec::new();
    let mut start = 0;
    let mut x = 0.0;
    let mut last_space: Option<usize> = None;
    let mut i = 0;
    while i < n {
        if items[i].c == '\n' {
            lines.push((start, i));
            start = i + 1;
            x = 0.0;
            last_space = None;
            i += 1;
            continue;
        }
        if items[i].c == ' ' {
            last_space = Some(i);
        }
        let ext = items[i].glyph.map_or(adv[i], |(_, g, _)| (g.bx + g.w) * unit(&items[i], fonts));
        if p.wrap && width > 0.0 && i > start && items[i].c != ' ' && x + ext.max(0.0) > width + 1e-4 {
            match last_space {
                Some(sp) if sp > start => {
                    lines.push((start, sp));
                    start = sp + 1;
                }
                _ => {
                    lines.push((start, i));
                    start = i;
                }
            }
            x = (start..i).map(|j| adv[j]).sum();
            last_space = None;
            continue;
        }
        x += adv[i];
        i += 1;
    }
    lines.push((start, n));
    // vertical placement from the component's font
    let f0 = &fonts[0];
    let s0 = p.font_size / f0.point_size * f0.face_scale * k;
    let line_adv = f0.line_height * s0 + p.line_spacing * 0.01 * em;
    let (asc, desc) = (f0.ascent * s0, f0.descent * s0);
    let nl = lines.len() as f32;
    let block = asc - desc + (nl - 1.0) * line_adv;
    let first_base = match p.v_align {
        256 => top - asc,
        1024 => bottom - desc + (nl - 1.0) * line_adv,
        2048 => (top + bottom) * 0.5 + (nl - 1.0) * line_adv * 0.5,
        // middle (and geometry / capline: centered the same way)
        _ => (top + bottom) * 0.5 + block * 0.5 - asc,
    };
    let mut quads = Vec::new();
    for (li, &(a, b)) in lines.iter().enumerate() {
        // the line's width without trailing spaces
        let mut end = b;
        while end > a && items[end - 1].c == ' ' {
            end -= 1;
        }
        let lw: f32 = (a..end).map(|j| adv[j]).sum::<f32>() - if end > a { p.char_spacing * 0.01 * em } else { 0.0 };
        let x0 = match p.h_align {
            2 => (left + right) * 0.5 - lw * 0.5,
            4 => right - lw,
            _ => left,
        };
        let baseline = first_base - li as f32 * line_adv;
        let mut pen = x0;
        for j in a..b {
            let it = &items[j];
            if let Some((_, g, _)) = it.glyph {
                if it.c != ' ' && g.w > 0.0 && g.h > 0.0 {
                    let f = &fonts[it.font];
                    let s = unit(it, fonts);
                    let pad = f.padding;
                    let (gx, gy) = (pen + place[j][0], baseline + place[j][1]);
                    let (l, r) = (gx + (g.bx - pad) * s, gx + (g.bx + g.w + pad) * s);
                    let (t, bt) = (gy + (g.by + pad) * s, gy + (g.by - g.h - pad) * s);
                    let shear = if it.st.italic { f.italic_style * 0.01 } else { 0.0 };
                    let (sx_t, sx_b) = (shear * (t - gy), shear * (bt - gy));
                    let [ax, ay] = f.atlas;
                    let (u0, v0) = ((g.rect[0] - pad) / ax, (g.rect[1] - pad) / ay);
                    let (u1, v1) = ((g.rect[0] + g.rect[2] + pad) / ax, (g.rect[1] + g.rect[3] + pad) / ay);
                    quads.push(Quad {
                        font: it.font,
                        pos: [[l + sx_b, bt], [l + sx_t, t], [r + sx_t, t], [r + sx_b, bt]],
                        uv: [[u0, v0], [u0, v1], [u1, v1], [u1, v0]],
                        color: it.st.color,
                        scale: if it.bold { -s } else { s },
                    });
                }
            }
            pen += adv[j];
        }
    }
    quads
}

/// The quads as a mesh: a submesh per font, Color32-quantized colors, normals / tangents facing the reader, uv0 the
/// atlas UVs, uv1 (0, scale).
pub fn mesh(quads: &[Quad], fonts: usize, name: &str) -> MeshData {
    let mut m = MeshData { name: name.to_string(), uvs: vec![Vec::new(); 8], ..Default::default() };
    let q8 = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() / 255.0;
    for f in 0..fonts {
        let first = m.indices.len() as u32;
        for q in quads.iter().filter(|q| q.font == f) {
            let base = m.positions.len() as u32;
            for k in 0..4 {
                m.positions.push([q.pos[k][0], q.pos[k][1], 0.0]);
                m.normals.push([0.0, 0.0, -1.0]);
                m.tangents.push([-1.0, 0.0, 0.0, 1.0]);
                m.colors.push([q8(q.color[0]), q8(q.color[1]), q8(q.color[2]), q8(q.color[3])]);
                m.uvs[0].push([q.uv[k][0], q.uv[k][1], 0.0, 0.0]);
                m.uvs[1].push([0.0, q.scale, 0.0, 0.0]);
            }
            // clockwise seen from -z (Unity's front faces)
            m.indices.extend_from_slice(&[base, base + 1, base + 2, base + 2, base + 3, base]);
        }
        m.submeshes.push(crate::assets::SubMesh { first_index: first, index_count: m.indices.len() as u32 - first, topology: 0, base_vertex: 0 });
    }
    m.vertex_count = m.positions.len();
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn font() -> Font {
        let mut glyphs = HashMap::new();
        // 'A' glyph 1: 50 x 60 at bearing (2, 60), advance 54, atlas rect (10, 20, 50, 60)
        glyphs.insert(1, Glyph { bx: 2.0, by: 60.0, w: 50.0, h: 60.0, adv: 54.0, rect: [10.0, 20.0, 50.0, 60.0], scale: 1.0 });
        // space glyph 2: advance 20, empty
        glyphs.insert(2, Glyph { bx: 0.0, by: 0.0, w: 0.0, h: 0.0, adv: 20.0, rect: [0.0; 4], scale: 1.0 });
        let chars = [(65u32, (1u32, 1.0f32)), (32, (2, 1.0))].into_iter().collect();
        Font {
            r: (0, 1),
            name: "t".into(),
            material: None,
            point_size: 100.0,
            face_scale: 1.0,
            line_height: 120.0,
            ascent: 80.0,
            descent: -20.0,
            tab_width: 40.0,
            padding: 5.0,
            atlas: [256.0, 256.0],
            glyphs,
            chars,
            kerning: [((1, 1), [0.0, -4.0, 0.0, 0.0])].into_iter().collect(),
            weights: vec![None; 10],
            italic_style: 35.0,
            bold_spacing: 7.0,
        }
    }

    fn params(text: &str) -> TextParams {
        TextParams {
            text: text.into(),
            font_size: 10.0,
            color: [1.0; 4],
            h_align: 1,
            v_align: 256,
            char_spacing: 0.0,
            word_spacing: 0.0,
            line_spacing: 0.0,
            paragraph_spacing: 0.0,
            wrap: true,
            rich: true,
            kerning: true,
            orthographic: false,
            margin: [0.0; 4],
            weight: 400,
            bold: false,
            italic: false,
        }
    }

    #[test]
    fn quads_metrics_and_kerning() {
        // font size 10, point size 100: 0.01 units per font unit; rect 10 x 2 at (-5, -1), top left
        let mut fonts = vec![font()];
        let mut missing = Vec::new();
        let q = layout(&params("AA"), [-5.0, -1.0, 10.0, 2.0], &mut fonts, &mut |_| None, &mut missing);
        assert_eq!(q.len(), 2);
        let s = 0.01;
        let base = 1.0 - 80.0 * s;
        // first quad: x from -5 + (2 - 5) s, top at base + 65 s
        assert!((q[0].pos[0][0] - (-5.0 - 3.0 * s)).abs() < 1e-6 && (q[0].pos[1][1] - (base + 65.0 * s)).abs() < 1e-6);
        // the second advanced by (54 - 4) s (the kerning pair)
        assert!((q[1].pos[0][0] - q[0].pos[0][0] - 50.0 * s).abs() < 1e-6);
        // UVs: the rect grown by the padding over the atlas
        assert_eq!(q[0].uv[0], [5.0 / 256.0, 15.0 / 256.0]);
        assert_eq!(q[0].uv[2], [65.0 / 256.0, 85.0 / 256.0]);
        assert!((q[0].scale - s).abs() < 1e-9);
    }

    #[test]
    fn wrapping_alignment_and_tags() {
        let mut fonts = vec![font()];
        let mut missing = Vec::new();
        // width 1.2: "AA AA" breaks after the space; centered lines
        let mut p = params("AA AA");
        p.h_align = 2;
        let q = layout(&p, [-0.6, -1.0, 1.2, 2.0], &mut fonts, &mut |_| None, &mut missing);
        assert_eq!(q.len(), 4);
        assert!(q[2].pos[0][1] < q[0].pos[0][1] - 1.0, "the second line is lower");
        // centered: the line [first quad's left, last advance] is symmetric about 0 (width 2 x 54 - 4 = 104 font units)
        let left = q[0].pos[0][0] + 3.0 * 0.01;
        assert!((left + 0.52).abs() < 1e-5, "{left}");
        // a color tag and a literal "< A >"
        let q = layout(&params("<color=#FF0000>A</color>A"), [-5.0, -1.0, 10.0, 2.0], &mut fonts, &mut |_| None, &mut missing);
        assert_eq!((q[0].color, q[1].color), ([1.0, 0.0, 0.0, 1.0], [1.0; 4]));
        let lit = rich("< A >", Style { weight: 400, italic: false, bold: false, color: [1.0; 4] }, true);
        assert_eq!(lit.iter().map(|x| x.0).collect::<String>(), "< A >");
        assert!(missing.is_empty() || missing == vec!['<', '>']);
    }
}
