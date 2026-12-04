use egui::{pos2, Color32, Rect};

use super::Ui;

struct Item {
    text: String,
    layout: bsr_shell_hud::hud::DomText,
    canvas: Option<(f64, egui::TextureHandle, [usize; 2])>,
}

#[derive(Default)]
pub struct LoadText {
    font: Option<bsr_shell_hud::hud::MsdfFont>,
    alpha: Option<(usize, usize, Vec<u8>)>,
    loading: Option<Item>,
    gesture: Option<Item>,
}

fn rotate(x: f64, y: f64, z: f64, w: f64, v: [f64; 3]) -> [f64; 3] {
    let t = [
        2.0 * (y * v[2] - z * v[1]),
        2.0 * (z * v[0] - x * v[2]),
        2.0 * (x * v[1] - y * v[0]),
    ];
    [
        v[0] + w * t[0] + (y * t[2] - z * t[1]),
        v[1] + w * t[1] + (z * t[0] - x * t[2]),
        v[2] + w * t[2] + (x * t[1] - y * t[0]),
    ]
}

pub fn place(
    cam: &[f32],
    pos: [f64; 3],
    layout: &bsr_shell_hud::hud::DomText,
    w: f64,
    h: f64,
    dpr: f64,
    size: Option<[usize; 2]>,
) -> Option<(f64, [[f64; 2]; 4])> {
    if cam.len() < 8 || w <= 0.0 || h <= 0.0 {
        return None;
    }
    let c: Vec<f64> = cam.iter().map(|v| *v as f64).collect();
    let f = 1.0 / (c[7] * std::f64::consts::PI / 360.0).tan();
    let aspect = w / h;
    let inv = |v: [f64; 3]| rotate(-c[3], -c[4], -c[5], c[6], v);
    let va = inv([pos[0] - c[0], pos[1] - c[1], pos[2] - c[2]]);
    if va[2] < 0.05 {
        return None;
    }
    let ppm = (f * h / 2.0 / va[2]) * dpr;
    let k = 2f64.powf(((ppm * layout.unit).max(1e-4).log2() * 4.0).round() / 4.0);
    let [u0, v0, u1, v1] = layout.bounds;
    let [cw, ch] = size.unwrap_or([
        ((u1 - u0) * k).ceil().max(1.0) as usize,
        ((v1 - v0) * k).ceil().max(1.0) as usize,
    ]);
    let a = layout.unit * dpr / k;
    let o = [pos[0] + u0 * layout.unit, pos[1] + v1 * layout.unit, pos[2]];
    let mut out = [[0.0; 2]; 4];
    let (kx, ky) = (f / aspect * w * 0.5, f * h * 0.5);
    for (i, (px, py)) in [
        (0.0, 0.0),
        (cw as f64 / dpr, 0.0),
        (0.0, ch as f64 / dpr),
        (cw as f64 / dpr, ch as f64 / dpr),
    ]
    .into_iter()
    .enumerate()
    {
        let p = inv([o[0] + a * px - c[0], o[1] - a * py - c[1], o[2] - c[2]]);
        if p[2] < 0.05 {
            return None;
        }
        out[i] = [kx * p[0] / p[2] + w * 0.5, -ky * p[1] / p[2] + h * 0.5];
    }
    Some((k, out))
}

pub fn render(
    alpha: &(usize, usize, Vec<u8>),
    layout: &bsr_shell_hud::hud::DomText,
    k: f64,
) -> (usize, usize, Vec<u8>) {
    let [u0, v0, u1, v1] = layout.bounds;
    let (cw, ch) = (
        ((u1 - u0) * k).ceil().max(1.0) as usize,
        ((v1 - v0) * k).ceil().max(1.0) as usize,
    );
    let mut acc = vec![0f64; cw * ch];
    let (aw, ah, a) = (alpha.0, alpha.1, &alpha.2);
    for ([gx, gy], [u, v, qw, qh]) in &layout.quads {
        let (dx, dy, dw, dh) = ((u - u0) * k, (v1 - v) * k, qw * k, qh * k);
        if dw <= 0.0 || dh <= 0.0 {
            continue;
        }
        let (sx_per, sy_per) = (qw / dw, qh / dh);
        for y in (dy.floor().max(0.0) as usize)..((dy + dh).ceil() as usize).min(ch) {
            for x in (dx.floor().max(0.0) as usize)..((dx + dw).ceil() as usize).min(cw) {
                let (x0, x1) = ((x as f64).max(dx), ((x + 1) as f64).min(dx + dw));
                let (y0, y1) = ((y as f64).max(dy), ((y + 1) as f64).min(dy + dh));
                if x1 <= x0 || y1 <= y0 {
                    continue;
                }
                let (s0, s1) = (gx + (x0 - dx) * sx_per, gx + (x1 - dx) * sx_per);
                let (t0, t1) = (gy + (y0 - dy) * sy_per, gy + (y1 - dy) * sy_per);
                let mut sum = 0.0;
                let mut area = 0.0;
                let mut sy = t0.floor();
                while sy < t1 {
                    let hy = (sy + 1.0).min(t1) - sy.max(t0);
                    let mut sx = s0.floor();
                    while sx < s1 {
                        let wx = (sx + 1.0).min(s1) - sx.max(s0);
                        let (ix, iy) = (
                            (sx as isize).clamp(0, aw as isize - 1) as usize,
                            (sy as isize).clamp(0, ah as isize - 1) as usize,
                        );
                        sum += a[iy * aw + ix] as f64 * wx * hy;
                        area += wx * hy;
                        sx += 1.0;
                    }
                    sy += 1.0;
                }
                if area > 0.0 {
                    let cover = (x1 - x0) * (y1 - y0);
                    let src = sum / area / 255.0 * cover;
                    let d = &mut acc[y * cw + x];
                    *d = src + *d * (1.0 - src);
                }
            }
        }
    }
    let mut rgba = Vec::with_capacity(cw * ch * 4);
    for v in acc {
        rgba.extend_from_slice(&[250, 250, 250, (v.clamp(0.0, 1.0) * 255.0).round() as u8]);
    }
    (cw, ch, rgba)
}

impl Ui {
    pub(super) fn load_texts(
        &mut self,
        painter: &egui::Painter,
        screen: Rect,
        cam: &[f32],
        loading: &str,
        gesture: bool,
    ) {
        if loading.is_empty() && !gesture {
            return;
        }
        let lt = &mut self.load_text;
        if lt.font.is_none() {
            lt.font = bsr_shell_hud::hud::MsdfFont::from_json(crate::overlay::HUD_FONT_JSON).ok();
            lt.alpha = image::load_from_memory(crate::overlay::HUD_FONT_PNG)
                .ok()
                .map(|i| {
                    let i = i.to_rgba8();
                    let (w, h) = (i.width() as usize, i.height() as usize);
                    let mut rgba = i.into_raw();
                    bsr_player::msdf_alpha(&mut rgba);
                    (w, h, rgba.as_chunks::<4>().0.iter().map(|p| p[3]).collect())
                });
        }
        let (Some(font), Some(alpha)) = (&lt.font, &lt.alpha) else {
            return;
        };
        let dpr = painter.ctx().pixels_per_point() as f64;
        let ctx = painter.ctx().clone();
        let specs: [(&str, [f64; 3], f64, f64, bool); 2] = [
            (loading, [0.0, 1.7, 0.999], 0.65, 16.0, true),
            (
                "CLICK ANYWHERE TO PLAY",
                [0.0, 1.68081, 0.99],
                1.0,
                15.0,
                gesture,
            ),
        ];
        for (k_item, (text, pos, width, wrap, on)) in specs.into_iter().enumerate() {
            let slot = if k_item == 0 {
                &mut lt.loading
            } else {
                &mut lt.gesture
            };
            if !on || text.is_empty() {
                continue;
            }
            if slot.as_ref().is_none_or(|i| i.text != text) {
                *slot = Some(Item {
                    text: text.to_owned(),
                    layout: font.dom_text(text, width, wrap, 1.0),
                    canvas: None,
                });
            }
            let item = slot.as_mut().unwrap();
            let Some((k, _)) = place(
                cam,
                pos,
                &item.layout,
                screen.width() as f64,
                screen.height() as f64,
                dpr,
                None,
            ) else {
                continue;
            };
            if item.canvas.as_ref().is_none_or(|c| c.0 != k) {
                let (cw, ch, rgba) = render(alpha, &item.layout, k);
                let tex = ctx.load_texture(
                    format!("loadtext-{k_item}"),
                    egui::ColorImage::from_rgba_unmultiplied([cw, ch], &rgba),
                    egui::TextureOptions::LINEAR,
                );
                item.canvas = Some((k, tex, [cw, ch]));
            }
            let (_, tex, size) = item.canvas.as_ref().unwrap();
            let Some((_, corners)) = place(
                cam,
                pos,
                &item.layout,
                screen.width() as f64,
                screen.height() as f64,
                dpr,
                Some(*size),
            ) else {
                continue;
            };
            let p = |i: usize| {
                pos2(
                    screen.left() + corners[i][0] as f32,
                    screen.top() + corners[i][1] as f32,
                )
            };
            let mut mesh = egui::Mesh::with_texture(tex.id());
            mesh.vertices.push(egui::epaint::Vertex {
                pos: p(0),
                uv: pos2(0.0, 0.0),
                color: Color32::WHITE,
            });
            mesh.vertices.push(egui::epaint::Vertex {
                pos: p(1),
                uv: pos2(1.0, 0.0),
                color: Color32::WHITE,
            });
            mesh.vertices.push(egui::epaint::Vertex {
                pos: p(2),
                uv: pos2(0.0, 1.0),
                color: Color32::WHITE,
            });
            mesh.vertices.push(egui::epaint::Vertex {
                pos: p(3),
                uv: pos2(1.0, 1.0),
                color: Color32::WHITE,
            });
            mesh.indices.extend_from_slice(&[0, 1, 2, 2, 1, 3]);
            painter.add(egui::Shape::mesh(mesh));
            super::envbg::probe_at(
                &ctx,
                &format!("loadText:{text}"),
                Rect::from_two_pos(p(0), p(3)),
                None,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placed_and_drawn_as_the_page() {
        let font = bsr_shell_hud::hud::MsdfFont::from_json(crate::overlay::HUD_FONT_JSON).unwrap();
        let t = font.dom_text("Downloading replay...", 0.65, 16.0, 1.0);
        assert!(t.quads.len() >= 18 && t.unit > 0.0);
        let cam = [0.0, 1.7, -1.0, 0.0, 0.0, 0.0, 1.0, 60.0, 0.0];
        let (k, c) = place(&cam, [0.0, 1.7, 0.999], &t, 1066.0, 666.0, 1.5, None).unwrap();
        assert!(((k.log2() * 4.0).round() - k.log2() * 4.0).abs() < 1e-9);
        let mid = [(c[0][0] + c[3][0]) / 2.0, (c[0][1] + c[3][1]) / 2.0];
        assert!((mid[0] - 533.0).abs() < 30.0, "{mid:?}");
        assert!(place(
            &[0.0, 1.7, 3.0, 0.0, 0.0, 0.0, 1.0, 60.0, 0.0],
            [0.0, 1.7, 0.999],
            &t,
            1066.0,
            666.0,
            1.5,
            None
        )
        .is_none());
        let alpha = (4usize, 4usize, vec![255u8; 16]);
        let one = bsr_shell_hud::hud::DomText {
            quads: vec![([0.0, 0.0], [0.0, 2.0, 2.0, 2.0])],
            bounds: [0.0, 0.0, 2.0, 2.0],
            unit: 1.0,
        };
        let (w, h, px) = render(&alpha, &one, 1.5);
        assert_eq!((w, h), (3, 3));
        assert!(px.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    }
}
