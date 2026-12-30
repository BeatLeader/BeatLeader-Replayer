use egui::{pos2, Align2, Color32, Pos2, Rect, Ui};

use crate::ui::style::{self, font, rgba, Weight};

const ELLIPSIS: &str = "\u{2026}";
const HAIR_SPACE: char = '\u{200a}';
const RANGE_W: f32 = 190.0;
const RANGE_MIN_W: f32 = 90.0;
pub(in crate::ui) const RANGE_VALUE_W: f32 = 42.0;

pub(in crate::ui) fn text_width(ui: &Ui, text: &str, f: &egui::FontId) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), f.clone(), style::TEXT)
        .size()
        .x
}

pub(in crate::ui) fn ellipsize(ui: &Ui, text: &str, f: &egui::FontId, max: f32) -> String {
    if text_width(ui, text, f) <= max {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let s: String = chars[..mid].iter().collect::<String>() + ELLIPSIS;
        if text_width(ui, &s, f) <= max {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>() + ELLIPSIS
}

fn row_hover(ui: &Ui, rect: Rect) {
    if ui.rect_contains_pointer(rect) {
        ui.painter()
            .rect_filled(rect, 10.0, rgba(255, 255, 255, 0.04));
    }
}

pub(in crate::ui) fn row(ui: &Ui, rect: Rect, label: &str) -> Rect {
    row_hover(ui, rect);
    ui.painter().text(
        pos2(rect.left() + 10.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font(13.0, Weight::Regular),
        style::TEXT,
    )
}

pub(in crate::ui) fn range_row(ui: &Ui, rect: Rect, label: &str, value_w: f32) -> (Rect, f32) {
    let room = rect.width() - 10.0 - 12.0 - 12.0 - value_w - 10.0;
    let f = font(13.0, Weight::Regular);
    let label_w = text_width(ui, label, &f);
    let range_w = if label_w + RANGE_W <= room {
        RANGE_W
    } else {
        (RANGE_W - (label_w + RANGE_W - room) * RANGE_W / (label_w + RANGE_W)).max(RANGE_MIN_W)
    };
    if label_w <= room - range_w {
        return (row(ui, rect, label), range_w);
    }
    row_hover(ui, rect);
    let galley = ui
        .painter()
        .layout(label.to_owned(), f, style::TEXT, (room - range_w).max(40.0));
    let pos = pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0);
    let r = Rect::from_min_size(pos, galley.size());
    ui.painter().galley(pos, galley, style::TEXT);
    (r, range_w)
}

pub(in crate::ui) fn section(ui: &Ui, pos: Pos2, title: &str) {
    let spaced: String = title
        .to_uppercase()
        .chars()
        .flat_map(|c| [c, HAIR_SPACE])
        .collect();
    ui.painter().text(
        pos,
        Align2::LEFT_TOP,
        spaced.trim_end(),
        font(11.0, Weight::Bold),
        style::FAINT,
    );
}

pub(in crate::ui) fn hint(ui: &Ui, pos: Pos2, width: f32, text: &str, color: Color32) -> f32 {
    let galley = ui
        .painter()
        .layout(text.to_owned(), font(11.0, Weight::Regular), color, width);
    let h = galley.size().y;
    ui.painter().galley(pos, galley, color);
    h
}
