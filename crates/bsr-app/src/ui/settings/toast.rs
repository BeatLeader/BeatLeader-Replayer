use std::time::Instant;

use bsr_shell_core::json::Json;
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind};

use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, ellipsize, text_width};
use crate::ui::{Action, Ui};

const SHOWN_SECONDS: f32 = 8.0;

#[derive(Clone)]
pub(in crate::ui) struct ResetToast {
    pub(super) text: String,
    pub(super) before: Vec<(String, Json)>,
    pub(super) shown_at: Instant,
}

impl Ui {
    pub(super) fn paint_reset_toast(
        &mut self,
        ui: &egui::Ui,
        panel: Rect,
        actions: &mut Vec<Action>,
    ) {
        if self
            .reset_toast
            .as_ref()
            .is_some_and(|t| t.shown_at.elapsed().as_secs_f32() > SHOWN_SECONDS)
        {
            self.reset_toast = None;
        }
        let Some(ResetToast { text, before, .. }) = self.reset_toast.clone() else {
            return;
        };
        let f = font(12.0, Weight::Regular);
        let tw = text_width(ui, &text, &f).min(panel.width() - 120.0);
        let bw = text_width(ui, "Undo", &f) + 24.0;
        let w = tw + bw + 30.0;
        let tr = Rect::from_min_size(
            pos2(panel.center().x - w / 2.0, panel.bottom() - 14.0 - 40.0),
            vec2(w, 40.0),
        );
        let p = ui.painter().clone().with_layer_id(egui::LayerId::new(
            egui::Order::Tooltip,
            Id::unique("panel-toast"),
        ));
        p.rect_filled(tr, 12.0, Color32::from_rgb(0x22, 0x22, 0x2c));
        p.rect_stroke(
            tr,
            12.0,
            Stroke::new(1.0, style::BORDER),
            StrokeKind::Inside,
        );
        p.text(
            pos2(tr.left() + 12.0, tr.center().y),
            Align2::LEFT_CENTER,
            ellipsize(ui, &text, &f, tw),
            f.clone(),
            style::TEXT,
        );
        let br = Rect::from_min_size(
            pos2(tr.right() - 8.0 - bw, tr.center().y - 14.0),
            vec2(bw, 28.0),
        );
        let response = ui.interact(br, Id::unique("panel-toast-undo"), Sense::CLICK);
        p.rect_filled(
            br,
            14.0,
            if response.hovered() {
                rgba(255, 255, 255, 0.16)
            } else {
                rgba(255, 255, 255, 0.08)
            },
        );
        p.text(br.center(), Align2::CENTER_CENTER, "Undo", f, style::TEXT);
        widgets::probe(ui, || "toast:undo".to_owned(), br, None);
        widgets::probe(
            ui,
            || format!("toast:{}", text.chars().take(60).collect::<String>()),
            tr,
            None,
        );
        if response.clicked() {
            for (k, v) in before {
                actions.push(Action::Set(k, v));
            }
            self.reset_toast = None;
        }
    }
}
