//! The live panel's small controls: links, buttons, section titles, check rows, text fields, and links that ask
//! "sure?" first.

use std::collections::HashSet;

use egui::{vec2, Align2, Color32, Id, Rect, RichText, Sense, Stroke, StrokeKind};

use crate::ui::style::{self, font, rgba, Weight};

pub(super) const WARN: Color32 = Color32::from_rgb(0xff, 0x8b, 0x8b);
pub(super) const ERROR: Color32 = Color32::from_rgb(0xff, 0xb3, 0x6b);
pub(super) const RIGHT: Color32 = Color32::from_rgb(0x3e, 0xc2, 0x7a);
pub(super) const WRONG: Color32 = Color32::from_rgb(0xff, 0x6b, 0x6b);
pub(super) const REPLY: Color32 = Color32::from_rgb(0x5a, 0xa9, 0xff);
pub(super) const CHIP_DIFF: Color32 = Color32::from_rgb(0xff, 0xd2, 0x8a);
const FIELD_FILL: Color32 = rgba(255, 255, 255, 0.08);

/// A text link (`.lcLink`).
pub(super) fn link(ui: &mut egui::Ui, label: &str, warn: bool) -> egui::Response {
    let color = if warn { WARN } else { style::DIM };
    let f = font(12.0, Weight::Regular);
    let galley = ui.painter().layout_no_wrap(label.to_owned(), f, color);
    let (rect, resp) = ui.allocate_exact_size(galley.size() + vec2(8.0, 0.0), Sense::CLICK);
    let color = if resp.hovered() && !warn {
        style::TEXT
    } else {
        color
    };
    let at = rect.left_top() + vec2(4.0, 0.0);
    let size = galley.size();
    ui.painter().galley(at, galley, color);
    ui.painter().hline(
        at.x..=at.x + size.x,
        at.y + size.y - 1.0,
        Stroke::new(1.0, color),
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A small bordered button (`.lcBtn`).
pub(super) fn button(ui: &mut egui::Ui, label: &str, warn: bool, enabled: bool) -> egui::Response {
    let f = font(12.0, Weight::Regular);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), f, style::TEXT);
    let size = galley.size() + vec2(20.0, 12.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::CLICK);
    let hovered = resp.hovered() && enabled;
    ui.painter().rect_filled(
        rect,
        8.0,
        if hovered {
            rgba(255, 255, 255, 0.14)
        } else {
            FIELD_FILL
        },
    );
    ui.painter().rect_stroke(
        rect,
        8.0,
        Stroke::new(1.0, style::BORDER),
        StrokeKind::Inside,
    );
    let color = match (enabled, warn) {
        (false, _) => style::FAINT,
        (true, true) => WARN,
        (true, false) => style::TEXT,
    };
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, color);
    resp
}

/// An accent button (`.lcSend`).
pub(super) fn accent(
    ui: &egui::Ui,
    rect: Rect,
    id: Id,
    label: &str,
    enabled: bool,
) -> egui::Response {
    let resp = ui.interact(rect, id, Sense::CLICK);
    let fill = if !enabled {
        style::ACCENT.gamma_multiply(0.5)
    } else if resp.hovered() {
        style::ACCENT_HOVER
    } else {
        style::ACCENT
    };
    ui.painter().rect_filled(rect, 10.0, fill);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font(13.0, Weight::Bold),
        if enabled {
            Color32::WHITE
        } else {
            rgba(255, 255, 255, 0.5)
        },
    );
    resp
}

/// A section's title (`.lcSec`).
pub(super) fn section(ui: &mut egui::Ui, title: &str, first: bool) {
    if !first {
        ui.add_space(12.0);
    }
    ui.label(
        RichText::new(title.to_uppercase())
            .font(font(11.0, Weight::Regular))
            .color(style::FAINT)
            .extra_letter_spacing(0.66),
    );
    ui.add_space(6.0);
}

/// A faint line (`.lcNone`).
pub(super) fn none(ui: &mut egui::Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .font(font(12.0, Weight::Regular))
            .color(style::FAINT),
    );
}

/// A coloured 12px line: a refusal, a note.
pub(super) fn line(ui: &mut egui::Ui, text: &str, color: Color32) {
    ui.add(
        egui::Label::new(
            RichText::new(text)
                .font(font(12.0, Weight::Regular))
                .color(color),
        )
        .wrap(),
    );
}

fn checkbox(ui: &egui::Ui, rect: Rect, on: bool, hovered: bool) {
    let r = Rect::from_center_size(rect.center(), vec2(15.0, 15.0));
    let fill = if on {
        style::ACCENT
    } else if hovered {
        rgba(255, 255, 255, 0.16)
    } else {
        FIELD_FILL
    };
    ui.painter().rect_filled(r, 4.0, fill);
    if !on {
        ui.painter()
            .rect_stroke(r, 4.0, Stroke::new(1.0, style::DIM), StrokeKind::Inside);
        return;
    }
    let s = r.width();
    let points = vec![
        r.left_top() + vec2(s * 0.22, s * 0.52),
        r.left_top() + vec2(s * 0.42, s * 0.72),
        r.left_top() + vec2(s * 0.78, s * 0.3),
    ];
    ui.painter()
        .add(egui::Shape::line(points, Stroke::new(2.0, Color32::WHITE)));
}

/// A label with a checkbox at its right (`.lcRow`); the new value when clicked.
pub(super) fn check_row(ui: &mut egui::Ui, label: &str, on: bool) -> Option<bool> {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::CLICK);
    ui.painter().text(
        rect.left_center(),
        Align2::LEFT_CENTER,
        label,
        font(13.0, Weight::Regular),
        style::TEXT,
    );
    let box_rect = Rect::from_center_size(
        egui::pos2(rect.right() - 9.0, rect.center().y),
        vec2(18.0, 18.0),
    );
    checkbox(ui, box_rect, on, resp.hovered());
    resp.clicked().then_some(!on)
}

/// A text field (`.lcInput`), `height` 36 (28 small).
pub(super) fn field(
    ui: &mut egui::Ui,
    text: &mut String,
    id: Id,
    hint: &str,
    width: f32,
    height: f32,
    max: usize,
) -> egui::Response {
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    field_at(ui, rect, text, id, hint, max, true)
}

pub(super) fn field_at(
    ui: &mut egui::Ui,
    rect: Rect,
    text: &mut String,
    id: Id,
    hint: &str,
    max: usize,
    enabled: bool,
) -> egui::Response {
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    ui.painter().rect_filled(rect, 10.0, FIELD_FILL);
    ui.painter().rect_stroke(
        rect,
        10.0,
        if focused {
            Stroke::new(2.0, style::ACCENT)
        } else {
            Stroke::new(1.0, style::BORDER)
        },
        StrokeKind::Inside,
    );
    let te = egui::TextEdit::singleline(text)
        .id(id)
        .font(font(14.0, Weight::Regular))
        .text_color(style::TEXT)
        .hint_text(RichText::new(hint).color(style::FAINT))
        .frame(egui::Frame::NONE)
        .char_limit(max)
        .interactive(enabled)
        .align(egui::Align2::LEFT_CENTER)
        .margin(vec2(10.0, 0.0));
    ui.put(rect, te)
}

/// A multi-line field (`.lcArea`).
pub(super) fn area(
    ui: &mut egui::Ui,
    text: &mut String,
    id: Id,
    hint: &str,
    height: f32,
    max: usize,
) -> egui::Response {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, height), Sense::hover());
    ui.painter().rect_filled(rect, 10.0, FIELD_FILL);
    ui.painter().rect_stroke(
        rect,
        10.0,
        Stroke::new(1.0, style::BORDER),
        StrokeKind::Inside,
    );
    let te = egui::TextEdit::multiline(text)
        .id(id)
        .font(font(14.0, Weight::Regular))
        .text_color(style::TEXT)
        .hint_text(RichText::new(hint).color(style::FAINT))
        .frame(egui::Frame::NONE)
        .char_limit(max)
        .margin(vec2(10.0, 8.0));
    ui.put(rect, te)
}

/// A link that asks `sure` first; true on the second click.
pub(super) fn confirm(
    ui: &mut egui::Ui,
    armed: &mut HashSet<String>,
    key: &str,
    label: &str,
    sure: &str,
    as_button: bool,
) -> bool {
    let is_armed = armed.contains(key);
    let shown = if is_armed { sure } else { label };
    let resp = if as_button {
        button(ui, shown, true, true)
    } else {
        link(ui, shown, true)
    };
    if !resp.clicked() {
        return false;
    }
    if is_armed {
        armed.remove(key);
        true
    } else {
        armed.insert(key.to_owned());
        false
    }
}
