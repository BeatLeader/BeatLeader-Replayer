use super::font::{Font, Glyph};
use super::markup::{rich, Style};
use crate::assets::MeshData;
use crate::{ObjRef, Value};

#[derive(Debug, Clone, Copy)]
pub struct Quad {
    pub font: usize,
    /// bottom-left, top-left, top-right, bottom-right
    pub pos: [[f32; 2]; 4],
    pub uv: [[f32; 2]; 4],
    pub color: [f32; 4],
    /// the SDF shader's uv1.y; negative for bold
    pub scale: f32,
}

#[derive(Debug, Clone)]
pub struct TextParams {
    pub text: String,
    pub font_size: f32,
    pub color: [f32; 4],
    /// TextAlignmentOptions: horizontal 1 left, 2 center, 4 right, 8 justified, 16 flush, 32
    /// geometry; vertical 256 top, 512 middle, 1024 bottom, 2048 baseline, 4096 geometry, 8192
    /// capline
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
    pub margin: [f32; 4],
    pub weight: i32,
    pub bold: bool,
    pub italic: bool,
}

impl TextParams {
    pub fn from_value(v: &Value) -> TextParams {
        let ta = v.int("m_textAlignment");
        let (h, va) = if ta == 65535 || ta == 0 {
            (
                v.get("m_HorizontalAlignment").map_or(1, |x| x.as_i64()),
                v.get("m_VerticalAlignment").map_or(256, |x| x.as_i64()),
            )
        } else {
            (ta & 0xff, ta & 0xff00)
        };
        let c = v.get("m_fontColor");
        let ch = |k: &str| c.and_then(|c| c.get(k)).map_or(1.0, |x| x.as_f64() as f32);
        let m = v.get("m_margin");
        let mg = |k: &str| m.map_or(0.0, |m| m.float(k));
        let style = v.int("m_fontStyle");
        TextParams {
            text: v.string("m_text").to_string(),
            font_size: v.float("m_fontSize"),
            color: [ch("r"), ch("g"), ch("b"), ch("a")],
            h_align: h,
            v_align: va,
            char_spacing: v.float("m_characterSpacing"),
            word_spacing: v.float("m_wordSpacing"),
            line_spacing: v.float("m_lineSpacing"),
            paragraph_spacing: v.float("m_paragraphSpacing"),
            wrap: v.int("m_enableWordWrapping") != 0,
            rich: v.int("m_isRichText") != 0,
            kerning: v.int("m_enableKerning") != 0,
            orthographic: v.int("m_isOrthographic") != 0,
            margin: [mg("x"), mg("y"), mg("z"), mg("w")],
            weight: v.get("m_fontWeight").map_or(400, |x| x.as_i64() as i32),
            bold: style & 1 != 0,
            italic: style & 2 != 0,
        }
    }
}

pub fn layout(
    p: &TextParams,
    rect: [f32; 4],
    fonts: &mut Vec<Font>,
    load: &mut dyn FnMut(ObjRef) -> Option<Font>,
    missing: &mut Vec<char>,
) -> Vec<Quad> {
    let k = if p.orthographic { 1.0 } else { 0.1 };
    let em = p.font_size * k;
    let base = Style {
        weight: p.weight,
        italic: p.italic,
        bold: p.bold,
        color: p.color,
    };
    let chars = rich(&p.text, base, p.rich);
    let font_for = |w: i32,
                    fonts: &mut Vec<Font>,
                    load: &mut dyn FnMut(ObjRef) -> Option<Font>|
     -> (usize, bool) {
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
        let glyph = f
            .chars
            .get(&(c as u32))
            .and_then(|&(gi, cs)| f.glyphs.get(&gi).map(|g| (gi, *g, cs)));
        if glyph.is_none() && !matches!(c, '\n' | '\r' | '\t' | ' ') && !missing.contains(&c) {
            missing.push(c);
        }
        items.push(Item {
            c,
            font: fi,
            glyph,
            st,
            bold,
        });
    }
    let unit = |it: &Item, fonts: &Vec<Font>| -> f32 {
        let f = &fonts[it.font];
        let gs = it.glyph.map_or(1.0, |(_, g, cs)| g.scale * cs);
        p.font_size / f.point_size * f.face_scale * k * gs
    };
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
        let ext = items[i]
            .glyph
            .map_or(adv[i], |(_, g, _)| (g.bx + g.w) * unit(&items[i], fonts));
        if p.wrap
            && width > 0.0
            && i > start
            && items[i].c != ' '
            && x + ext.max(0.0) > width + 1e-4
        {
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
        _ => (top + bottom) * 0.5 + block * 0.5 - asc,
    };
    let mut quads = Vec::new();
    for (li, &(a, b)) in lines.iter().enumerate() {
        let mut end = b;
        while end > a && items[end - 1].c == ' ' {
            end -= 1;
        }
        let lw: f32 = (a..end).map(|j| adv[j]).sum::<f32>()
            - if end > a {
                p.char_spacing * 0.01 * em
            } else {
                0.0
            };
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
                    let shear = if it.st.italic {
                        f.italic_style * 0.01
                    } else {
                        0.0
                    };
                    let (sx_t, sx_b) = (shear * (t - gy), shear * (bt - gy));
                    let [ax, ay] = f.atlas;
                    let (u0, v0) = ((g.rect[0] - pad) / ax, (g.rect[1] - pad) / ay);
                    let (u1, v1) = (
                        (g.rect[0] + g.rect[2] + pad) / ax,
                        (g.rect[1] + g.rect[3] + pad) / ay,
                    );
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

pub fn mesh(quads: &[Quad], fonts: usize, name: &str) -> MeshData {
    let mut m = MeshData {
        name: name.to_string(),
        uvs: vec![Vec::new(); 8],
        ..Default::default()
    };
    let q8 = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() / 255.0;
    for f in 0..fonts {
        let first = m.indices.len() as u32;
        for q in quads.iter().filter(|q| q.font == f) {
            let base = m.positions.len() as u32;
            for k in 0..4 {
                m.positions.push([q.pos[k][0], q.pos[k][1], 0.0]);
                m.normals.push([0.0, 0.0, -1.0]);
                m.tangents.push([-1.0, 0.0, 0.0, 1.0]);
                m.colors.push([
                    q8(q.color[0]),
                    q8(q.color[1]),
                    q8(q.color[2]),
                    q8(q.color[3]),
                ]);
                m.uvs[0].push([q.uv[k][0], q.uv[k][1], 0.0, 0.0]);
                m.uvs[1].push([0.0, q.scale, 0.0, 0.0]);
            }
            // clockwise seen from -z (Unity's front faces)
            m.indices
                .extend_from_slice(&[base, base + 1, base + 2, base + 2, base + 3, base]);
        }
        m.submeshes.push(crate::assets::SubMesh {
            first_index: first,
            index_count: m.indices.len() as u32 - first,
            topology: 0,
            base_vertex: 0,
        });
    }
    m.vertex_count = m.positions.len();
    m
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn font() -> Font {
        let mut glyphs = HashMap::new();
        glyphs.insert(
            1,
            Glyph {
                bx: 2.0,
                by: 60.0,
                w: 50.0,
                h: 60.0,
                adv: 54.0,
                rect: [10.0, 20.0, 50.0, 60.0],
                scale: 1.0,
            },
        );
        glyphs.insert(
            2,
            Glyph {
                bx: 0.0,
                by: 0.0,
                w: 0.0,
                h: 0.0,
                adv: 20.0,
                rect: [0.0; 4],
                scale: 1.0,
            },
        );
        let chars = [(65u32, (1u32, 1.0f32)), (32, (2, 1.0))]
            .into_iter()
            .collect();
        Font {
            r: (0, 1),
            name: "t".into(),
            material: None,
            atlas_textures: Vec::new(),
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
        let mut fonts = vec![font()];
        let mut missing = Vec::new();
        let q = layout(
            &params("AA"),
            [-5.0, -1.0, 10.0, 2.0],
            &mut fonts,
            &mut |_| None,
            &mut missing,
        );
        assert_eq!(q.len(), 2);
        let s = 0.01;
        let base = 1.0 - 80.0 * s;
        assert!(
            (q[0].pos[0][0] - (-5.0 - 3.0 * s)).abs() < 1e-6
                && (q[0].pos[1][1] - (base + 65.0 * s)).abs() < 1e-6
        );
        assert!((q[1].pos[0][0] - q[0].pos[0][0] - 50.0 * s).abs() < 1e-6);
        assert_eq!(q[0].uv[0], [5.0 / 256.0, 15.0 / 256.0]);
        assert_eq!(q[0].uv[2], [65.0 / 256.0, 85.0 / 256.0]);
        assert!((q[0].scale - s).abs() < 1e-9);
    }

    #[test]
    fn wrapping_alignment_and_tags() {
        let mut fonts = vec![font()];
        let mut missing = Vec::new();
        let mut p = params("AA AA");
        p.h_align = 2;
        let q = layout(
            &p,
            [-0.6, -1.0, 1.2, 2.0],
            &mut fonts,
            &mut |_| None,
            &mut missing,
        );
        assert_eq!(q.len(), 4);
        assert!(
            q[2].pos[0][1] < q[0].pos[0][1] - 1.0,
            "the second line is lower"
        );
        let left = q[0].pos[0][0] + 3.0 * 0.01;
        assert!((left + 0.52).abs() < 1e-5, "{left}");
        let q = layout(
            &params("<color=#FF0000>A</color>A"),
            [-5.0, -1.0, 10.0, 2.0],
            &mut fonts,
            &mut |_| None,
            &mut missing,
        );
        assert_eq!((q[0].color, q[1].color), ([1.0, 0.0, 0.0, 1.0], [1.0; 4]));
        let lit = rich(
            "< A >",
            Style {
                weight: 400,
                italic: false,
                bold: false,
                color: [1.0; 4],
            },
            true,
        );
        assert_eq!(lit.iter().map(|x| x.0).collect::<String>(), "< A >");
        assert!(missing.is_empty() || missing == vec!['<', '>']);
    }
}
