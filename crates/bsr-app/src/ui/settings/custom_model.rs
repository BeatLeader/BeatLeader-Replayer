use bsr_shell_core::json::Json;
use egui::{pos2, vec2, Color32, Id, Rect};

use super::rows::{row_switch, PaneCtx};
use crate::app::custom_models::{AppModelKind, ModelKind};
use crate::ui::style::{self, font, Weight};
use crate::ui::widgets::{self, hint, pill, row, text_width};
use crate::ui::{Action, Ui};

const ERROR: Color32 = Color32::from_rgb(0xff, 0x8a, 0x8a);

impl Ui {
    /// A kind's upload, its switch, its status and the formats it takes.
    pub(super) fn custom_model(
        &mut self,
        ui: &egui::Ui,
        y: &mut f32,
        cx: PaneCtx,
        kind: ModelKind,
        actions: &mut Vec<Action>,
    ) {
        cx.heading(ui, y, &format!("Custom {}", kind.many()));
        let r = cx.row_rect(y);
        row(ui, r, &format!("Custom {} file", kind.id()));
        let label = format!("Upload {}", kind.id());
        let f = font(13.0, Weight::Regular);
        let bw = text_width(ui, &label, &f) + 28.0;
        let br = Rect::from_min_size(
            pos2(r.right() - 10.0 - bw, r.center().y - 15.0),
            vec2(bw, 30.0),
        );
        let clicked = widgets::activated(&pill(
            ui,
            br,
            Id::unique(("custom-upload", kind.id())),
            &label,
            false,
            13.0,
        ));
        widgets::probe(ui, || format!("button:custom:{}", kind.id()), br, None);
        if clicked {
            actions.push(Action::FileDialog(kind.dialog()));
        }
        let r = cx.row_rect(y);
        let use_label = format!("Use uploaded {}", kind.many());
        let lr = row(ui, r, &use_label);
        let key = kind.enabled_key();
        let on = cx.s.truthy(key);
        if row_switch(ui, r, lr, key, on, "") {
            actions.push(Action::Set(key.into(), Json::Bool(!on)));
        }
        let x = cx.left + 10.0;
        let w = cx.width - 20.0;
        if let Some(m) = cx.view.custom_models.iter().find(|m| m.kind == kind) {
            let colour = if m.error { ERROR } else { style::FAINT };
            let h = hint(ui, pos2(x, *y + 2.0), w, &m.text, colour);
            widgets::probe(
                ui,
                || {
                    format!(
                        "custom:{}:{}:{}",
                        kind.id(),
                        m.status.as_str(),
                        m.text.chars().take(80).collect::<String>()
                    )
                },
                Rect::from_min_size(pos2(x, *y + 2.0), vec2(w, h)),
                Some(m.error),
            );
            *y += h + 8.0;
        }
        *y += hint(ui, pos2(x, *y), w, kind.formats(), style::FAINT) + 8.0;
    }
}
