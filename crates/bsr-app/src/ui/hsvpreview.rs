//! The Hit scores editor's previews (web/hsv-render2d.js): text laid out by bsr-shell tmp_text (TextMesh Pro's layout)
//! drawn from the game's Teko-Medium SDF atlas. The SDF becomes coverage as the page makes it (TMP's edge at
//! 0.5 - weight, saturate((a - edge) * 3 + 0.5)), one texture per weight with HSV's %d arrows in a band above the atlas.
//! The characters the font lacks have their own pair.

use std::cell::RefCell;

use bsr_shell_hud::hit_scores::{self, ARROW_BAND};
use bsr_shell_hud::tmp_text::{text_quads, Fallback, SdfPatch, TextOptions, TmpFont};
use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{pos2, Color32, Painter, Pos2, Rect, TextureHandle, TextureOptions};

use crate::overlay::{SystemGlyphs, SPRITES, TMP_FONT_JSON, TMP_FONT_PNG};
const MISSED_PNG: &[u8] = SPRITES[0];
const BAD_PNG: &[u8] = SPRITES[1];

pub const BG: Color32 = Color32::from_rgb(0x0b, 0x0b, 0x12);

const FALLBACK_SIZE: [usize; 2] = [1024, 512];

fn coverage(a: f64, weight: f64) -> u8 {
    (((a - (0.5 - weight)) * 3.0 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8
}

struct Text {
    font: TmpFont,
    fallback: Fallback,
    /// Normal and bold, once a character needs them.
    fallback_textures: Option<[TextureHandle; 2]>,
}

impl Text {
    fn put(&mut self, ctx: &egui::Context, patches: Vec<SdfPatch>) {
        let face = self.font.face_font(1);
        let weights = [face.weight_normal, face.weight_bold];
        let textures = self.fallback_textures.get_or_insert_with(|| {
            let blank = || {
                egui::ColorImage::new(
                    FALLBACK_SIZE,
                    vec![Color32::TRANSPARENT; FALLBACK_SIZE[0] * FALLBACK_SIZE[1]],
                )
            };
            [
                ctx.load_texture("hsv-fallback-normal", blank(), TextureOptions::LINEAR),
                ctx.load_texture("hsv-fallback-bold", blank(), TextureOptions::LINEAR),
            ]
        });
        for patch in patches {
            for (texture, weight) in textures.iter_mut().zip(weights) {
                let px = patch
                    .sdf
                    .iter()
                    .map(|&a| {
                        let c = coverage(f64::from(a) / 255.0, weight);
                        Color32::from_rgba_premultiplied(c, c, c, c)
                    })
                    .collect();
                let image = egui::ColorImage::new([patch.width, patch.height], px);
                texture.set_partial([patch.x, patch.y], image, TextureOptions::LINEAR);
            }
        }
    }
}

pub struct Preview {
    text: RefCell<Text>,
    ctx: egui::Context,
    v_offset: f64,
    size: [f32; 2],
    normal: TextureHandle,
    bold: TextureHandle,
    sprites: [(TextureHandle, [f32; 2]); 2],
}

pub fn score_opts(italics: bool) -> TextOptions {
    let mut o = hit_scores::score_text();
    o.rich_text = true;
    o.style = if italics { 2 } else { 0 };
    o
}

impl Preview {
    pub fn new(ctx: &egui::Context) -> Result<Preview, String> {
        let mut font = TmpFont::from_json(TMP_FONT_JSON)?;
        let arrows = hit_scores::add_arrow_glyphs(&mut font);
        let img = image::load_from_memory(TMP_FONT_PNG)
            .map_err(|e| e.to_string())?
            .to_rgba8();
        let (w, h) = (img.width() as usize, img.height() as usize);
        let sdf = img.into_raw();
        let (ax, ay, aw, ah) = ARROW_BAND;
        let v_offset = (-ay).max(0.0);
        let rows = h + v_offset as usize;
        let atlas = |weight: f64| -> egui::ColorImage {
            let mut px = vec![Color32::TRANSPARENT; w * rows];
            let cov = |a: f64| coverage(a, weight);
            for i in 0..w * h {
                let c = cov(f64::from(sdf[i * 4 + 3]) / 255.0);
                px[i + v_offset as usize * w] = Color32::from_rgba_premultiplied(c, c, c, c);
            }
            for y in 0..ah {
                for x in 0..aw {
                    let at = (y as isize + ay as isize + v_offset as isize) * w as isize
                        + ax as isize
                        + x as isize;
                    if at >= 0 && (at as usize) < px.len() {
                        let c = cov(f64::from(arrows[y * aw + x]) / 255.0);
                        px[at as usize] = Color32::from_rgba_premultiplied(c, c, c, c);
                    }
                }
            }
            egui::ColorImage::new([w, rows], px)
        };
        let normal = ctx.load_texture(
            "hsv-sdf-normal",
            atlas(font.weight_normal),
            TextureOptions::LINEAR,
        );
        let bold = ctx.load_texture(
            "hsv-sdf-bold",
            atlas(font.weight_bold),
            TextureOptions::LINEAR,
        );
        let sprite = |name: &str, png: &[u8]| -> Result<(TextureHandle, [f32; 2]), String> {
            let i = image::load_from_memory(png)
                .map_err(|e| e.to_string())?
                .to_rgba8();
            let size = [i.width() as usize, i.height() as usize];
            let img = egui::ColorImage::from_rgba_unmultiplied(size, i.as_raw());
            Ok((
                ctx.load_texture(name, img, TextureOptions::LINEAR),
                [size[0] as f32, size[1] as f32],
            ))
        };
        let sprites = [
            sprite("hsv-missed", MISSED_PNG)?,
            sprite("hsv-bad", BAD_PNG)?,
        ];
        let fallback = Fallback::new(SystemGlyphs::shared(), [0.0, 0.0], FALLBACK_SIZE);
        Ok(Preview {
            text: RefCell::new(Text {
                font,
                fallback,
                fallback_textures: None,
            }),
            ctx: ctx.clone(),
            v_offset,
            size: [w as f32, rows as f32],
            normal,
            bold,
            sprites,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_text(
        &self,
        painter: &Painter,
        rect: Rect,
        text: &str,
        rgb: [f64; 4],
        opts: &TextOptions,
        max_scale: f32,
        pad: f32,
        background: Option<Color32>,
    ) {
        let painter = painter.with_clip_rect(rect);
        if let Some(bg) = background {
            painter.rect_filled(rect, 0.0, bg);
        }
        let quads = {
            let mut state = self.text.borrow_mut();
            let state = &mut *state;
            state.fallback.ensure(&mut state.font, text);
            let patches = state.fallback.take_patches();
            if !patches.is_empty() {
                state.put(&self.ctx, patches);
            }
            text_quads(text, &state.font, opts)
        };
        let fallback_ids = self
            .text
            .borrow()
            .fallback_textures
            .as_ref()
            .map(|textures| textures.each_ref().map(TextureHandle::id));
        if quads.is_empty() {
            return;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        );
        for q in &quads {
            for p in &q.corners {
                x0 = x0.min(p[0]);
                x1 = x1.max(p[0]);
                y0 = y0.min(p[1]);
                y1 = y1.max(p[1]);
            }
        }
        let (w, h) = (f64::from(rect.width()), f64::from(rect.height()));
        let pad = f64::from(pad);
        let scale = f64::from(max_scale)
            .min((w - pad * 2.0) / (x1 - x0).max(1e-6))
            .min((h - pad * 2.0) / (y1 - y0).max(1e-6));
        let cx = f64::from(rect.left()) + w / 2.0 - (x0 + x1) / 2.0 * scale;
        let cy = f64::from(rect.top()) + h / 2.0 + (y0 + y1) / 2.0 * scale;
        let at = |p: [f64; 2]| pos2((cx + p[0] * scale) as f32, (cy - p[1] * scale) as f32);
        let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round();
        let base = [byte(rgb[0]), byte(rgb[1]), byte(rgb[2])];
        let fa = byte(rgb[3]);
        let fallback_mesh =
            |k: usize| fallback_ids.map_or_else(Mesh::default, |ids| Mesh::with_texture(ids[k]));
        let mut meshes = [
            Mesh::with_texture(self.normal.id()),
            Mesh::with_texture(self.bold.id()),
            fallback_mesh(0),
            fallback_mesh(1),
            Mesh::default(),
        ];
        for q in &quads {
            let c = q.color.unwrap_or(base);
            let a = fa.min(q.alpha.unwrap_or(255.0)) / 255.0;
            if a <= 0.0 {
                continue;
            }
            let color = Color32::from_rgba_unmultiplied(
                c[0].clamp(0.0, 255.0) as u8,
                c[1].clamp(0.0, 255.0) as u8,
                c[2].clamp(0.0, 255.0) as u8,
                (a * 255.0).round() as u8,
            );
            let (tl, bl, tr) = (at(q.corners[0]), at(q.corners[1]), at(q.corners[2]));
            let br = pos2(tr.x + bl.x - tl.x, tr.y + bl.y - tl.y);
            let (k, uv) = if q.solid {
                (4, [WHITE_UV; 4])
            } else {
                let [u0, v0, u1, v1] = q.uv;
                let fallback = q.font > 0;
                let (su, sv, v_offset) = if fallback {
                    (FALLBACK_SIZE[0] as f64, FALLBACK_SIZE[1] as f64, 0.0)
                } else {
                    (
                        f64::from(self.size[0]),
                        f64::from(self.size[1]),
                        self.v_offset,
                    )
                };
                let uv = |u: f64, v: f64| pos2((u / su) as f32, ((v + v_offset) / sv) as f32);
                (
                    usize::from(q.bold) + if fallback { 2 } else { 0 },
                    [uv(u0, v0), uv(u1, v0), uv(u0, v1), uv(u1, v1)],
                )
            };
            quad(&mut meshes[k], [tl, tr, bl, br], uv, color);
        }
        for m in meshes {
            if !m.is_empty() {
                painter.add(egui::Shape::mesh(m));
            }
        }
    }

    pub fn draw_sprite(
        &self,
        painter: &Painter,
        rect: Rect,
        bad: bool,
        background: Option<Color32>,
    ) {
        if let Some(bg) = background {
            painter.rect_filled(rect, 0.0, bg);
        }
        let (tex, size) = &self.sprites[usize::from(bad)];
        let s = ((rect.width() - 8.0) / size[0]).min((rect.height() - 8.0) / size[1]);
        let r = Rect::from_center_size(rect.center(), egui::vec2(size[0] * s, size[1] * s));
        painter.image(
            tex.id(),
            r,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
}

fn quad(m: &mut Mesh, p: [Pos2; 4], uv: [Pos2; 4], color: Color32) {
    let i = m.vertices.len() as u32;
    for k in 0..4 {
        m.vertices.push(Vertex {
            pos: p[k],
            uv: uv[k],
            color,
        });
    }
    m.indices
        .extend_from_slice(&[i, i + 1, i + 2, i + 2, i + 1, i + 3]);
}
