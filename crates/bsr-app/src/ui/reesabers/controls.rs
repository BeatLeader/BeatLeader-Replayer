use bsr_shell_core::number::js_number;
use egui::{pos2, vec2, Align2, Id, Rect, Sense};

use crate::ui::icons::{Icon, Icons};
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, dropdown, pill, switch, text_width};

/// JS Math.round(v * 100) / 100 as text.
pub(super) fn two_places(v: f64) -> String {
    js_number((v * 100.0 + 0.5).floor() / 100.0)
}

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
    let w = 28.0 + text_width(ui, label, &f) + if icon.is_some() { 21.0 } else { 0.0 };
    let r = Rect::from_min_size(pos2(x, y), vec2(w, 30.0));
    let resp = pill(ui, r, Id::unique(("ree-btn", id)), "", false, 13.0);
    let c = if enabled { style::TEXT } else { style::FAINT };
    let tx = r.left()
        + 14.0
        + if let Some(i) = icon {
            icons.paint(
                ui,
                i,
                Rect::from_min_size(pos2(r.left() + 12.0, r.center().y - 7.0), vec2(14.0, 14.0)),
                c,
            );
            21.0
        } else {
            0.0
        };
    ui.painter()
        .text(pos2(tx, r.center().y), Align2::LEFT_CENTER, label, f, c);
    widgets::probe(ui, || format!("ree:{id}"), r, Some(enabled));
    (r, enabled && widgets::activated(&resp))
}

pub(super) fn icon_button(
    ui: &egui::Ui,
    icons: &mut Icons,
    r: Rect,
    icon: Icon,
    tip: &str,
    id: &str,
    enabled: bool,
) -> bool {
    icon_button_turned(ui, icons, r, icon, tip, id, enabled, 0.0)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn icon_button_turned(
    ui: &egui::Ui,
    icons: &mut Icons,
    r: Rect,
    icon: Icon,
    tip: &str,
    id: &str,
    enabled: bool,
    angle: f32,
) -> bool {
    let resp = ui
        .interact(r, Id::unique(("ree-icon", id)), Sense::CLICK)
        .on_hover_text(tip);
    if resp.hovered() && enabled {
        ui.painter().rect_filled(r, 9.0, rgba(255, 255, 255, 0.1));
    }
    let c = if !enabled {
        style::DIM.gamma_multiply(0.35)
    } else if resp.hovered() {
        style::TEXT
    } else {
        style::DIM
    };
    icons.paint_rotated(
        ui,
        icon,
        Rect::from_center_size(r.center(), vec2(13.0, 13.0)),
        c,
        angle,
    );
    widgets::probe(ui, || format!("ree:{id}"), r, Some(enabled));
    enabled && widgets::activated(&resp)
}

/// A "not drawn" badge at `at` (its left centre), with its tooltip.
pub(super) fn badge(ui: &egui::Ui, at: egui::Pos2, tip: &str, id: &str) {
    let badge_font = font(10.5, Weight::Semibold);
    let width = text_width(ui, "not drawn", &badge_font) + 12.0;
    let r = Rect::from_min_size(pos2(at.x, at.y - 8.0), vec2(width, 16.0));
    ui.painter().rect_filled(r, 8.0, rgba(255, 255, 255, 0.08));
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        "not drawn",
        badge_font,
        style::DIM,
    );
    let _ = ui
        .interact(r, Id::unique(("ree-badge", id)), Sense::hover())
        .on_hover_text(tip);
}

/// A list head's accent button (icon and label) in `r`; clicked.
#[allow(clippy::too_many_arguments)]
pub(super) fn head_button(
    ui: &egui::Ui,
    icons: &mut Icons,
    r: Rect,
    icon: Icon,
    label: &str,
    tip: &str,
    id: &str,
    enabled: bool,
) -> bool {
    let resp = ui
        .interact(r, Id::unique(("ree-head", id)), Sense::CLICK)
        .on_hover_text(tip);
    let color = if !enabled {
        style::FAINT
    } else if resp.hovered() {
        style::ACCENT_HOVER
    } else {
        style::ACCENT
    };
    icons.paint(
        ui,
        icon,
        Rect::from_min_size(pos2(r.left(), r.center().y - 6.0), vec2(12.0, 12.0)),
        color,
    );
    ui.painter().text(
        pos2(r.left() + 16.0, r.center().y),
        Align2::LEFT_CENTER,
        label,
        font(12.0, Weight::Semibold),
        color,
    );
    widgets::probe(ui, || format!("ree:{id}"), r, Some(enabled));
    enabled && resp.clicked()
}

pub(super) fn link(ui: &egui::Ui, at: egui::Pos2, label: &str, id: &str) -> (f32, bool) {
    link_unless(ui, at, label, id, None)
}

pub(super) fn link_unless(
    ui: &egui::Ui,
    at: egui::Pos2,
    label: &str,
    id: &str,
    off: Option<&str>,
) -> (f32, bool) {
    let f = font(12.0, Weight::Semibold);
    let w = text_width(ui, label, &f);
    let r = Rect::from_min_size(at, vec2(w, 16.0));
    let sense = if off.is_some() {
        Sense::hover()
    } else {
        Sense::CLICK
    };
    let resp = ui.interact(r, Id::unique(("ree-link", id)), sense);
    ui.painter().text(
        r.left_center(),
        Align2::LEFT_CENTER,
        label,
        f,
        match off {
            Some(_) => style::FAINT,
            None if resp.hovered() => style::ACCENT_HOVER,
            None => style::ACCENT,
        },
    );
    widgets::probe(ui, || format!("ree:{id}"), r, off.map(|_| false));
    if let Some(tip) = off {
        let _ = resp.on_hover_text(tip);
        return (w, false);
    }
    (w, resp.clicked())
}

pub(super) struct SelectRow<'a> {
    pub label: &'a str,
    pub tip: &'a str,
    pub id: &'a str,
    pub options: &'a [String],
    pub current: usize,
}

pub(super) fn select_row(
    ui: &egui::Ui,
    open: &mut Option<String>,
    y: &mut f32,
    x: f32,
    w: f32,
    row: SelectRow,
) -> Option<usize> {
    let select_width = (w * 0.5).min(220.0);
    let r = Rect::from_min_size(pos2(x, *y), vec2(w, 32.0));
    widgets::row(ui, r, row.label);
    if !row.tip.is_empty() {
        let _ = ui
            .interact(
                Rect::from_min_size(r.min, vec2(w - select_width - 14.0, 32.0)),
                Id::unique(("ree-row-tip", row.id)),
                Sense::hover(),
            )
            .on_hover_text(row.tip);
    }
    let select = Rect::from_min_size(
        pos2(r.right() - 10.0 - select_width, r.center().y - 13.0),
        vec2(select_width, 26.0),
    );
    *y += 34.0;
    dropdown(
        open,
        ui,
        select,
        &format!("ree:{}", row.id),
        row.options,
        Some(row.current),
        true,
    )
}

pub(super) fn toggle(
    ui: &egui::Ui,
    y: &mut f32,
    x: f32,
    w: f32,
    label: &str,
    on: bool,
    id: &str,
    tip: &str,
) -> bool {
    let r = Rect::from_min_size(pos2(x, *y), vec2(w, 32.0));
    widgets::row(ui, r, label);
    let sr = Rect::from_min_size(
        pos2(r.right() - 48.0, r.center().y - 12.0),
        vec2(38.0, 24.0),
    );
    let resp = ui.interact(r, Id::unique(("ree-toggle-row", id)), Sense::CLICK);
    let resp = if tip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tip)
    };
    let sw = switch(ui, sr, Id::unique(("ree-toggle", id)), on);
    widgets::probe(ui, || format!("ree:switch:{id}"), sr, Some(on));
    *y += 34.0;
    resp.clicked() || sw.clicked()
}
