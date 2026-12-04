use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke};

use super::panes::HintSeg;
use super::Tab;
use crate::ui::focus;
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, text_width};
use crate::ui::Ui;

impl Ui {
    pub(super) fn page_hint(
        &mut self,
        ui: &egui::Ui,
        at: egui::Pos2,
        width: f32,
        segs: &[HintSeg],
    ) -> (f32, Option<Tab>) {
        let line = (11.0f32 * 1.35).round();
        let (mut x, mut y) = (at.x, at.y);
        let mut clicked = None;
        let space = text_width(ui, " ", &font(11.0, Weight::Regular));
        for (si, seg) in segs.iter().enumerate() {
            let f = font(
                11.0,
                if seg.bold {
                    Weight::Bold
                } else {
                    Weight::Regular
                },
            );
            let mut words: Vec<&str> = seg.text.split(' ').collect();
            if seg.text.starts_with(' ') {
                x += space;
            }
            words.retain(|w| !w.is_empty());
            for (wi, w) in words.iter().enumerate() {
                let ww = text_width(ui, w, &f);
                if x > at.x && x + ww > at.x + width {
                    x = at.x;
                    y += line;
                }
                let r = Rect::from_min_size(pos2(x, y), vec2(ww, line));
                if let Some(tab) = seg.goto {
                    if link_word(ui, r, w, &f, line, (si, wi), tab) {
                        clicked = Some(tab);
                    }
                } else {
                    ui.painter().text(
                        pos2(x, y + line / 2.0),
                        Align2::LEFT_CENTER,
                        *w,
                        f.clone(),
                        style::FAINT,
                    );
                }
                x += ww;
                if wi + 1 < words.len() || seg.text.ends_with(' ') {
                    x += space;
                }
            }
        }
        (y + line - at.y, clicked)
    }
}

fn link_word(
    ui: &egui::Ui,
    r: Rect,
    word: &str,
    f: &egui::FontId,
    line: f32,
    (si, wi): (usize, usize),
    tab: Tab,
) -> bool {
    let response = ui.interact(
        r.expand(1.0),
        Id::unique(("hint-link", si, wi, tab.id())),
        Sense::CLICK,
    );
    let hover = response.hovered();
    ui.painter().text(
        pos2(r.left(), r.top() + line / 2.0),
        Align2::LEFT_CENTER,
        word,
        f.clone(),
        if hover { Color32::WHITE } else { style::TEXT },
    );
    let uy = r.top() + line / 2.0 + 6.5;
    ui.painter().hline(
        r.left()..=r.right(),
        uy,
        Stroke::new(
            1.0,
            if hover {
                style::ACCENT
            } else {
                rgba(255, 255, 255, 0.35)
            },
        ),
    );
    widgets::probe(ui, || format!("hintlink:{}", tab.id()), r, None);
    let keys = if wi == 0 {
        focus::item(ui, response.id, r.expand(1.0), 3.0, response.clicked())
    } else {
        focus::Keys::default()
    };
    response.clicked() || keys.activate()
}
