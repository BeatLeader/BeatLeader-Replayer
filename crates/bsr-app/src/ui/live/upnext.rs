//! The Up next card under the top-left corner: the announced map's cover, when it starts, its title, difficulty, mode,
//! author and mapper, who requested it.

use std::collections::HashMap;
use std::sync::Arc;

use egui::{pos2, vec2, Align2, Id, Rect, Sense, Stroke, StrokeKind};

use super::kit::CHIP_DIFF;
use crate::app::live::UpNextCard;
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, ellipsize, glass};
use crate::ui::Ui;

const CARD_W: f32 = 360.0;
const COVER: f32 = 72.0;
const COVER_SMALL: f32 = 56.0;
const SMALL_SCREEN: f32 = 520.0;
/// The Home button's bottom and the card's gap below it.
const TOP: f32 = 12.0 + 32.0 + 8.0;
const LIVE_RED: egui::Color32 = egui::Color32::from_rgb(0xff, 0x3b, 0x4e);

impl Ui {
    pub(super) fn live_up_next(
        &mut self,
        ui: &egui::Ui,
        screen: Rect,
        card: &UpNextCard,
        images: &HashMap<String, Arc<Vec<u8>>>,
    ) {
        let cover_side = if screen.width() <= SMALL_SCREEN {
            COVER_SMALL
        } else {
            COVER
        };
        let w = CARD_W.min(screen.width() - 2.0 * style::GUTTER);
        let h = cover_side + 20.0;
        let rect = Rect::from_min_size(
            pos2(screen.left() + style::GUTTER, screen.top() + TOP),
            vec2(w, h),
        );
        let cover = self.live_texture(&card.cover, images);
        let avatar = card
            .requested_by
            .as_ref()
            .and_then(|(_, url)| self.live_texture(url, images));
        egui::Area::new(Id::unique("live-up-next"))
            .fixed_pos(rect.min)
            .order(egui::Order::Middle)
            .show(ui.ctx(), |ui| {
                let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
                glass(ui, rect, style::RADIUS, style::PANEL);
                widgets::probe(ui, || format!("live:upNext:{}", card.title), rect, None);
                let c =
                    Rect::from_min_size(rect.min + vec2(10.0, 10.0), vec2(cover_side, cover_side));
                ui.painter().rect_filled(c, 10.0, rgba(255, 255, 255, 0.12));
                if let Some(id) = cover {
                    egui::Image::new((id, c.size()))
                        .corner_radius(10.0)
                        .paint_at(ui, c);
                }
                let x = c.right() + 12.0;
                let room = rect.right() - 10.0 - x;
                let mut lines = 3.0;
                if card.requested_by.is_some() {
                    lines += 1.0;
                }
                let mut y = rect.center().y - (lines * 18.0) / 2.0;
                let head = font(11.0, Weight::Bold);
                let label = ui.painter().text(
                    pos2(x, y + 7.0),
                    Align2::LEFT_CENTER,
                    card.label.to_uppercase(),
                    head,
                    LIVE_RED,
                );
                if let Some(when) = &card.when {
                    ui.painter().text(
                        pos2(label.right() + 8.0, y + 7.0),
                        Align2::LEFT_CENTER,
                        when,
                        font(11.0, Weight::Regular),
                        style::DIM,
                    );
                }
                y += 17.0;
                let title_font = font(15.0, Weight::Bold);
                ui.painter().text(
                    pos2(x, y + 9.0),
                    Align2::LEFT_CENTER,
                    ellipsize(ui, &card.title, &title_font, room),
                    title_font,
                    style::TEXT,
                );
                y += 21.0;
                let mut cx = x;
                for chip in &card.chips {
                    let f = font(10.5, Weight::Bold);
                    let galley = ui.painter().layout_no_wrap(chip.clone(), f, CHIP_DIFF);
                    let r = Rect::from_min_size(pos2(cx, y), galley.size() + vec2(12.0, 2.0));
                    ui.painter().rect_stroke(
                        r,
                        r.height() / 2.0,
                        Stroke::new(1.0, CHIP_DIFF.gamma_multiply(0.5)),
                        StrokeKind::Inside,
                    );
                    ui.painter()
                        .galley(r.center() - galley.size() / 2.0, galley, CHIP_DIFF);
                    cx = r.right() + 6.0;
                }
                if !card.by.is_empty() && rect.right() - 10.0 > cx {
                    let f = font(12.0, Weight::Regular);
                    ui.painter().text(
                        pos2(cx, y + 8.0),
                        Align2::LEFT_CENTER,
                        ellipsize(ui, &card.by, &f, rect.right() - 10.0 - cx),
                        f,
                        style::DIM,
                    );
                }
                y += 19.0;
                if let Some((name, _)) = &card.requested_by {
                    let a = Rect::from_min_size(pos2(x, y + 1.0), vec2(16.0, 16.0));
                    ui.painter()
                        .circle_filled(a.center(), 8.0, rgba(255, 255, 255, 0.12));
                    if let Some(id) = avatar {
                        egui::Image::new((id, a.size()))
                            .corner_radius(8.0)
                            .paint_at(ui, a);
                    }
                    let f = font(12.0, Weight::Regular);
                    ui.painter().text(
                        pos2(a.right() + 5.0, a.center().y),
                        Align2::LEFT_CENTER,
                        ellipsize(ui, &format!("Requested by {name}"), &f, room - 21.0),
                        f,
                        style::DIM,
                    );
                }
            });
    }
}
