use std::cell::RefCell;

use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind};

use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets;

thread_local! {
    pub(in crate::ui) static OPEN_DROPDOWN_RECTS: RefCell<Vec<Rect>> = const { RefCell::new(Vec::new()) };
}

pub(in crate::ui) fn dropdown(
    open: &mut Option<String>,
    ui: &egui::Ui,
    rect: Rect,
    key: &str,
    options: &[String],
    current: Option<usize>,
    enabled: bool,
) -> Option<usize> {
    let f = font(12.5, Weight::Regular);
    let is_open = open.as_deref() == Some(key);
    let resp = ui.interact(rect, Id::unique(("hsv-select", key)), Sense::CLICK);
    ui.painter().rect_filled(
        rect,
        9.0,
        if resp.hovered() || is_open {
            rgba(255, 255, 255, 0.07)
        } else {
            rgba(0, 0, 0, 0.35)
        },
    );
    ui.painter().rect_stroke(
        rect,
        9.0,
        Stroke::new(
            1.0,
            if is_open {
                rgba(232, 49, 125, 0.6)
            } else {
                style::BORDER
            },
        ),
        StrokeKind::Inside,
    );
    let shown = current
        .and_then(|i| options.get(i))
        .map_or("", String::as_str);
    ui.painter().text(
        pos2(rect.left() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        shown,
        f.clone(),
        if enabled { style::TEXT } else { style::FAINT },
    );
    let (cx, cy) = (rect.right() - 12.0, rect.center().y);
    ui.painter().line_segment(
        [pos2(cx - 3.0, cy - 1.5), pos2(cx, cy + 1.5)],
        Stroke::new(1.5, style::DIM),
    );
    ui.painter().line_segment(
        [pos2(cx, cy + 1.5), pos2(cx + 3.0, cy - 1.5)],
        Stroke::new(1.5, style::DIM),
    );
    widgets::probe(ui, || format!("hsv:select:{key}"), rect, None);
    if !enabled {
        return None;
    }
    if resp.clicked() {
        *open = if is_open { None } else { Some(key.to_owned()) };
    }
    let mut chosen = None;
    if is_open {
        let lh = 24.0;
        let list = Rect::from_min_size(
            pos2(rect.left(), rect.bottom() + 4.0),
            vec2(rect.width().max(120.0), lh * options.len() as f32 + 8.0),
        );
        OPEN_DROPDOWN_RECTS.with(|p| p.borrow_mut().extend([rect, list]));
        egui::Area::new(Id::unique(("hsv-select-list", key)))
            .fixed_pos(list.min)
            .order(egui::Order::Tooltip)
            .interactable(true)
            .show(ui.ctx(), |ui| {
                let (list, _) = ui.allocate_exact_size(list.size(), Sense::CLICK);
                widgets::glass(ui, list, 9.0, Color32::from_rgb(0x1b, 0x1b, 0x22));
                for (i, text) in options.iter().enumerate() {
                    let or = Rect::from_min_size(
                        pos2(list.left() + 4.0, list.top() + 4.0 + i as f32 * lh),
                        vec2(list.width() - 8.0, lh),
                    );
                    let o = ui.interact(or, Id::unique(("hsv-option", key, i)), Sense::CLICK);
                    ui.painter().rect_filled(
                        or,
                        6.0,
                        if o.hovered() {
                            rgba(255, 255, 255, 0.1)
                        } else if Some(i) == current {
                            style::ACCENT_SOFT
                        } else {
                            Color32::TRANSPARENT
                        },
                    );
                    ui.painter().text(
                        pos2(or.left() + 8.0, or.center().y),
                        Align2::LEFT_CENTER,
                        text,
                        f.clone(),
                        Color32::WHITE,
                    );
                    widgets::probe(ui, || format!("hsv:option:{key}:{i}"), or, None);
                    if o.clicked() {
                        chosen = Some(i);
                    }
                }
            });
        if chosen.is_some() {
            *open = None;
        }
    }
    chosen
}
