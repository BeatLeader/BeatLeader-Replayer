use std::collections::HashMap;
use std::sync::Arc;

use egui::{pos2, vec2, Align2, Color32, CornerRadius, Id, Rect, Sense};

use super::CustomUi;
use crate::app::custom_models::ModelKind;
use crate::ui::icons::{Icon, Icons};
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, hint, pill, text_width};

pub(super) const ERROR: Color32 = Color32::from_rgb(0xff, 0x8a, 0x8a);
pub(super) const BUTTON_H: f32 = 22.0;

impl CustomUi {
    fn sweep(&mut self, pass: u64) {
        if self.swept != pass {
            self.swept = pass;
            self.icons.retain(|_, (_, used)| *used + 1 >= pass);
        }
    }

    fn texture(
        &mut self,
        ctx: &egui::Context,
        url: &str,
        bytes: &[u8],
    ) -> Option<(egui::TextureId, [usize; 2])> {
        let pass = ctx.cumulative_pass_nr();
        self.sweep(pass);
        if let Some((t, used)) = self.icons.get_mut(url) {
            *used = pass;
            return t.as_ref().map(|t| (t.id(), t.size()));
        }
        let tex = image::load_from_memory(bytes).ok().map(|img| {
            let img = img.thumbnail(256, 256).to_rgba8();
            ctx.load_texture(
                format!("custom-icon-{url}"),
                egui::ColorImage::from_rgba_unmultiplied(
                    [img.width() as usize, img.height() as usize],
                    img.as_raw(),
                ),
                egui::TextureOptions::LINEAR,
            )
        });
        let out = tex.as_ref().map(|t| (t.id(), t.size()));
        self.icons.insert(url.to_owned(), (tex, pass));
        out
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_icon(
        &mut self,
        ui: &egui::Ui,
        icons: &mut Icons,
        r: Rect,
        radius: CornerRadius,
        kind: ModelKind,
        url: &str,
        all: &HashMap<String, Arc<Vec<u8>>>,
    ) {
        self.sweep(ui.ctx().cumulative_pass_nr());
        ui.painter()
            .rect_filled(r, radius, rgba(255, 255, 255, 0.06));
        let tex = all
            .get(url)
            .cloned()
            .and_then(|bytes| self.texture(ui.ctx(), url, &bytes));
        match tex {
            Some((t, [w, h])) => {
                let scale = (r.width() / w.max(1) as f32).min(r.height() / h.max(1) as f32);
                let shown =
                    Rect::from_center_size(r.center(), vec2(w as f32 * scale, h as f32 * scale));
                ui.painter().image(
                    t,
                    shown,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            None => {
                let size = (r.height() * 0.45).clamp(10.0, 24.0);
                icons.paint(
                    ui,
                    placeholder(kind),
                    Rect::from_center_size(r.center(), vec2(size, size)),
                    style::FAINT,
                );
            }
        }
    }
}

fn placeholder(kind: ModelKind) -> Icon {
    match kind {
        ModelKind::Saber => Icon::SaberPresets,
        ModelKind::Note => Icon::Note,
        ModelKind::Wall => Icon::Wall,
    }
}

pub(super) fn subhead(ui: &egui::Ui, y: &mut f32, x: f32, text: &str) {
    *y += 10.0;
    ui.painter().text(
        pos2(x, *y),
        Align2::LEFT_TOP,
        text.to_uppercase(),
        font(10.5, Weight::Bold),
        style::FAINT,
    );
    *y += 16.0;
}

pub(super) fn small_button(
    ui: &egui::Ui,
    r: Rect,
    id: &str,
    label: &str,
    on: bool,
    off: bool,
    tip: &str,
) -> bool {
    let resp = pill(ui, r, Id::unique(("custom-button", id)), label, on, 11.5);
    let resp = if tip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tip)
    };
    widgets::probe(ui, || format!("custom:{id}"), r, Some(on && !off));
    if off {
        ui.painter()
            .rect_filled(r, r.height() / 2.0, rgba(16, 16, 24, 0.6));
        return false;
    }
    widgets::activated(&resp)
}

pub(super) fn button_width(ui: &egui::Ui, label: &str) -> f32 {
    text_width(ui, label, &font(11.5, Weight::Regular)) + 16.0
}

pub(super) fn icon_button(
    ui: &egui::Ui,
    icons: &mut Icons,
    r: Rect,
    icon: Icon,
    tip: &str,
    id: &str,
) -> bool {
    let resp = ui
        .interact(r, Id::unique(("custom-icon", id)), Sense::CLICK)
        .on_hover_text(tip);
    if resp.hovered() {
        ui.painter().rect_filled(r, 9.0, rgba(255, 255, 255, 0.1));
    }
    let colour = if resp.hovered() {
        style::TEXT
    } else {
        style::DIM
    };
    icons.paint(
        ui,
        icon,
        Rect::from_center_size(r.center(), vec2(13.0, 13.0)),
        colour,
    );
    widgets::probe(ui, || format!("custom:{id}"), r, None);
    widgets::activated(&resp)
}

pub(super) fn text_button(
    ui: &egui::Ui,
    x: f32,
    y: f32,
    id: &str,
    label: &str,
    enabled: bool,
    tip: &str,
) -> (Rect, bool) {
    let f = font(13.0, Weight::Regular);
    let r = Rect::from_min_size(pos2(x, y), vec2(text_width(ui, label, &f) + 28.0, 30.0));
    let resp = pill(
        ui,
        r,
        Id::unique(("custom-text-button", id)),
        "",
        false,
        13.0,
    );
    let resp = if tip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tip)
    };
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        label,
        f,
        if enabled { style::TEXT } else { style::FAINT },
    );
    widgets::probe(ui, || format!("custom:{id}"), r, Some(enabled));
    (r, enabled && widgets::activated(&resp))
}

pub(super) fn status_line(
    ui: &egui::Ui,
    y: &mut f32,
    x: f32,
    w: f32,
    text: &str,
    error: bool,
    probe: String,
) {
    let h = hint(
        ui,
        pos2(x, *y),
        w,
        text,
        if error { ERROR } else { style::FAINT },
    );
    widgets::probe(
        ui,
        || probe.clone(),
        Rect::from_min_size(pos2(x, *y), vec2(w, h)),
        Some(error),
    );
    *y += h + 6.0;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png() -> Vec<u8> {
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image::RgbaImage::new(4, 4))
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        bytes
    }

    #[test]
    fn icon_textures_are_the_shown_ones() {
        let ctx = egui::Context::default();
        let mut custom = CustomUi::default();
        let png = png();
        let textures = |ctx: &egui::Context| ctx.tex_manager().read().num_allocated();
        let pass = |run: &mut dyn FnMut(&egui::Context)| {
            ctx.run_pass(egui::RawInput::default(), |ctx| run(ctx))
                .textures_delta
                .clear();
        };
        pass(&mut |_| {});
        let base = textures(&ctx);
        for page in [0, 1, 2, 3, 4, 5, 6, 7, 0, 1] {
            let urls: Vec<String> = (0..12)
                .map(|k| format!("https://beatmods.com/files/{page}/{k}.png"))
                .collect();
            let mut ids = Vec::new();
            for _ in 0..3 {
                let mut shown = Vec::new();
                pass(&mut |ctx| {
                    for url in &urls {
                        shown.push(custom.texture(ctx, url, &png).unwrap().0);
                    }
                });
                ids.push(shown);
            }
            assert!(ids.iter().all(|shown| *shown == ids[0]), "page {page}");
            assert_eq!(custom.icons.len(), 12, "page {page}");
            assert_eq!(textures(&ctx), base + 12, "page {page}");
        }
    }
}
