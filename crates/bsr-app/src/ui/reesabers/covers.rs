use egui::{pos2, vec2, Color32, Rect};

use super::ReeUi;
use crate::ui::icons::{Icon, Icons};
use crate::ui::style::{self, rgba};

fn cover_uv(size: [usize; 2], r: Rect) -> Rect {
    let (iw, ih) = (size[0].max(1) as f32, size[1].max(1) as f32);
    let (rw, rh) = (r.width().max(1.0), r.height().max(1.0));
    if iw / ih > rw / rh {
        let u = (rw / rh) * ih / iw;
        Rect::from_min_max(pos2((1.0 - u) / 2.0, 0.0), pos2((1.0 + u) / 2.0, 1.0))
    } else {
        let v = (rh / rw) * iw / ih;
        Rect::from_min_max(pos2(0.0, (1.0 - v) / 2.0), pos2(1.0, (1.0 + v) / 2.0))
    }
}

impl ReeUi {
    fn cover(
        &mut self,
        ctx: &egui::Context,
        url: &str,
        bytes: &[u8],
    ) -> Option<(egui::TextureId, [usize; 2])> {
        if let Some(t) = self.covers.get(url) {
            return t.as_ref().map(|t| (t.id(), t.size()));
        }
        let tex = image::load_from_memory(bytes).ok().map(|img| {
            let img = img.thumbnail(512, 512).to_rgba8();
            ctx.load_texture(
                format!("ree-cover-{url}"),
                egui::ColorImage::from_rgba_unmultiplied(
                    [img.width() as usize, img.height() as usize],
                    img.as_raw(),
                ),
                egui::TextureOptions::LINEAR,
            )
        });
        let out = tex.as_ref().map(|t| (t.id(), t.size()));
        self.covers.insert(url.to_owned(), tex);
        out
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_cover(
        &mut self,
        ui: &egui::Ui,
        icons: &mut Icons,
        r: Rect,
        corners: egui::CornerRadius,
        (placeholder, size): (Icon, f32),
        cover: Option<&(String, Option<std::sync::Arc<Vec<u8>>>)>,
    ) {
        let tex = cover
            .and_then(|(u, b)| b.as_ref().map(|b| (u.clone(), b.clone())))
            .and_then(|(u, b)| self.cover(ui.ctx(), &u, &b));
        match tex {
            Some((t, size)) => {
                ui.painter().add(
                    egui::epaint::RectShape::filled(r, corners, Color32::WHITE)
                        .with_texture(t, cover_uv(size, r)),
                );
            }
            None => {
                ui.painter()
                    .rect_filled(r, corners, rgba(255, 255, 255, 0.06));
                icons.paint(
                    ui,
                    placeholder,
                    Rect::from_center_size(r.center(), vec2(size, size)),
                    style::FAINT,
                );
            }
        }
    }
}
