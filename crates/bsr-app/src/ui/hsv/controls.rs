use egui::{pos2, vec2, Align2, Id, Rect};

use crate::ui::icons::{Icon, Icons};
use crate::ui::style::{self, font, Weight};
use crate::ui::widgets::{self, pill, text_width};

pub(super) fn button(
    ui: &egui::Ui,
    icons: &mut Icons,
    x: f32,
    y: f32,
    icon: Option<Icon>,
    label: &str,
    id: &str,
    enabled: bool,
) -> (Rect, bool) {
    let f = font(13.0, Weight::Regular);
    let w = button_w(ui, label, icon.is_some());
    let r = Rect::from_min_size(pos2(x, y), vec2(w, 30.0));
    let resp = pill(ui, r, Id::unique(("hsv-btn", id)), "", false, 13.0);
    let tx = r.left()
        + 14.0
        + if let Some(i) = icon {
            icons.paint(
                ui,
                i,
                Rect::from_min_size(pos2(r.left() + 12.0, r.center().y - 7.0), vec2(14.0, 14.0)),
                if enabled { style::TEXT } else { style::FAINT },
            );
            21.0
        } else {
            0.0
        };
    ui.painter().text(
        pos2(tx, r.center().y),
        Align2::LEFT_CENTER,
        label,
        f,
        if enabled { style::TEXT } else { style::FAINT },
    );
    widgets::probe(ui, || format!("hsv:{id}"), r, None);
    (r, enabled && widgets::activated(&resp))
}

pub(super) fn button_w(ui: &egui::Ui, label: &str, icon: bool) -> f32 {
    28.0 + text_width(ui, label, &font(13.0, Weight::Regular)) + if icon { 21.0 } else { 0.0 }
}

pub(super) struct Flow {
    x0: f32,
    right: f32,
    x: f32,
    pub(super) y: f32,
    gap: f32,
    line: f32,
    first: bool,
}

impl Flow {
    pub(super) fn new(x0: f32, right: f32, y: f32, gap: f32, line: f32) -> Flow {
        Flow {
            x0,
            right,
            x: x0,
            y,
            gap,
            line,
            first: true,
        }
    }

    pub(super) fn place(&mut self, w: f32) -> egui::Pos2 {
        if !self.first {
            if self.x + self.gap + w > self.right {
                self.x = self.x0;
                self.y += self.line;
            } else {
                self.x += self.gap;
            }
        }
        self.first = false;
        let at = pos2(self.x, self.y);
        self.x += w;
        at
    }
}

pub(super) fn h4(ui: &egui::Ui, pos: egui::Pos2, text: &str) -> f32 {
    ui.painter().text(
        pos,
        Align2::LEFT_TOP,
        text,
        font(13.0, Weight::Semibold),
        style::TEXT,
    );
    20.0
}

pub(super) fn field(
    ui: &mut egui::Ui,
    rect: Rect,
    text: &mut String,
    id: Id,
    enabled: bool,
) -> egui::Response {
    let te = egui::TextEdit::singleline(text)
        .id(id)
        .font(font(13.0, Weight::Regular))
        .text_color(style::TEXT)
        .interactive(enabled)
        .margin(vec2(6.0, 4.0));
    ui.put(rect, te)
}
