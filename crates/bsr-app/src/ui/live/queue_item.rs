//! A request's row in the Queue tab: its cover, position, song (its BeatSaver page), chips, requester and note; a
//! moderator's ⋯ button, the viewer's Remove of their latest request.

use std::collections::HashMap;

use bsr_shell_core::json::Json;
use egui::{pos2, vec2, Align2, Id, Rect, Sense, Stroke, StrokeKind};

use super::kit::{CHIP_DIFF, REPLY};
use crate::app::live::{ChannelAction, CommandRequest, LiveAction, QueueItem, Route};
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, ellipsize};
use crate::ui::Action;

const COVER: f32 = 48.0;

/// A request's row; where its ⋯ menu opens, when clicked.
pub(super) fn item(
    ui: &mut egui::Ui,
    it: &QueueItem,
    covers: &HashMap<String, egui::TextureId>,
    actions: &mut Vec<Action>,
) -> Option<egui::Pos2> {
    let w = ui.available_width();
    let note_h = if it.note.is_some() { 16.0 } else { 0.0 };
    let h: f32 = 12.0 + 17.0 + 18.0 + 16.0 + note_h;
    let (row, _) = ui.allocate_exact_size(vec2(w, h.max(COVER + 12.0)), Sense::hover());
    let p = ui.painter();
    if it.playing {
        p.rect_filled(row, 10.0, rgba(62, 194, 122, 0.1));
        p.rect_stroke(
            row,
            10.0,
            Stroke::new(1.0, rgba(62, 194, 122, 0.6)),
            StrokeKind::Inside,
        );
    } else if it.next {
        p.rect_stroke(row, 10.0, Stroke::new(1.0, REPLY), StrokeKind::Inside);
    } else if ui.rect_contains_pointer(row) {
        p.rect_filled(row, 10.0, rgba(255, 255, 255, 0.05));
    }
    let fade = if it.past { 0.66 } else { 1.0 };
    let cover = Rect::from_min_size(row.min + vec2(6.0, 6.0), vec2(COVER, COVER));
    p.rect_filled(cover, 8.0, rgba(255, 255, 255, 0.12));
    if let Some(id) = covers.get(&it.cover) {
        egui::Image::new((*id, cover.size()))
            .corner_radius(8.0)
            .tint(egui::Color32::WHITE.gamma_multiply(fade))
            .paint_at(ui, cover);
    }
    let x = cover.right() + 10.0;
    let more = (!it.menu.is_empty())
        .then(|| Rect::from_min_size(pos2(row.right() - 30.0, row.top() + 4.0), vec2(26.0, 26.0)));
    let right = more.map_or(row.right() - 6.0, |m| m.left() - 4.0);
    let mut y = row.top() + 6.0;
    let title_font = font(13.0, Weight::Bold);
    let mut tx = x;
    if let Some(n) = it.position {
        tx = p
            .text(
                pos2(tx, y),
                Align2::LEFT_TOP,
                n.to_string(),
                font(13.0, Weight::Semibold),
                style::FAINT.gamma_multiply(fade),
            )
            .right()
            + 6.0;
    }
    let song = ellipsize(ui, &it.song, &title_font, right - tx);
    let song_rect = p.text(
        pos2(tx, y),
        Align2::LEFT_TOP,
        song,
        title_font.clone(),
        style::TEXT.gamma_multiply(fade),
    );
    let link = ui.interact(
        song_rect,
        Id::unique(("live-queue-song", it.link.as_str(), it.position)),
        Sense::CLICK,
    );
    if link
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        actions.push(Action::OpenUrl(it.link.clone()));
    }
    if let Some(sub) = &it.sub {
        let room = right - song_rect.right() - 4.0;
        if room > 20.0 {
            p.text(
                pos2(song_rect.right() + 4.0, y),
                Align2::LEFT_TOP,
                ellipsize(ui, sub, &font(13.0, Weight::Regular), room),
                font(13.0, Weight::Regular),
                style::DIM.gamma_multiply(fade),
            );
        }
    }
    y += 19.0;
    let mut cx = x;
    for (chip, diff) in &it.chips {
        let color = if *diff {
            CHIP_DIFF
        } else if chip == "Up next" {
            REPLY
        } else {
            style::DIM
        }
        .gamma_multiply(fade);
        let f = font(10.5, Weight::Regular);
        let galley = ui.painter().layout_no_wrap(chip.clone(), f, color);
        let r = Rect::from_min_size(pos2(cx, y), galley.size() + vec2(12.0, 2.0));
        p.rect_stroke(
            r,
            r.height() / 2.0,
            Stroke::new(1.0, color.gamma_multiply(0.5)),
            StrokeKind::Inside,
        );
        p.galley(r.center() - galley.size() / 2.0, galley, color);
        cx = r.right() + 4.0;
    }
    if !it.by.is_empty() && right > cx {
        p.text(
            pos2(cx, y + 1.0),
            Align2::LEFT_TOP,
            ellipsize(ui, &it.by, &font(11.5, Weight::Regular), right - cx),
            font(11.5, Weight::Regular),
            style::FAINT.gamma_multiply(fade),
        );
    }
    y += 18.0;
    let by_font = font(11.5, Weight::Regular);
    match &it.requester {
        Some((name, avatar)) => {
            let a = Rect::from_min_size(pos2(x, y + 1.0), vec2(14.0, 14.0));
            p.circle_filled(a.center(), 7.0, rgba(255, 255, 255, 0.12));
            if let Some(id) = covers.get(avatar) {
                egui::Image::new((*id, a.size()))
                    .corner_radius(7.0)
                    .paint_at(ui, a);
            }
            p.text(
                pos2(a.right() + 4.0, y),
                Align2::LEFT_TOP,
                ellipsize(ui, name, &by_font, right - a.right() - 4.0),
                by_font.clone(),
                style::FAINT.gamma_multiply(fade),
            );
        }
        None => {
            p.text(
                pos2(x, y),
                Align2::LEFT_TOP,
                "Added by a moderator",
                by_font.clone(),
                style::FAINT.gamma_multiply(fade),
            );
        }
    }
    y += 16.0;
    if let Some(note) = &it.note {
        p.text(
            pos2(x, y),
            Align2::LEFT_TOP,
            ellipsize(ui, note, &font(12.0, Weight::Regular), right - x),
            font(12.0, Weight::Regular),
            style::DIM.gamma_multiply(fade),
        );
    }
    let key = it
        .position
        .map_or_else(|| it.song.clone(), |n| n.to_string());
    widgets::probe(ui, || format!("live:queue:item:{key}"), row, None);
    let mut opened = None;
    if let Some(m) = more {
        let resp = ui
            .interact(
                m,
                Id::unique(("live-queue-more", key.as_str())),
                Sense::CLICK,
            )
            .on_hover_text("Request actions");
        if resp.hovered() {
            p.rect_filled(m, 8.0, rgba(255, 255, 255, 0.08));
        }
        p.text(
            m.center(),
            Align2::CENTER_CENTER,
            "⋯",
            font(15.0, Weight::Regular),
            style::DIM,
        );
        widgets::probe(ui, || format!("live:queue:more:{key}"), m, None);
        if resp.clicked() {
            opened = Some(m.left_bottom());
        }
    } else if it.oops {
        let f = font(12.0, Weight::Regular);
        let w = widgets::text_width(ui, "Remove", &f) + 8.0;
        let r = Rect::from_min_size(
            pos2(row.right() - 6.0 - w, row.center().y - 8.0),
            vec2(w, 16.0),
        );
        let resp = ui
            .interact(
                r,
                Id::unique(("live-queue-oops", key.as_str())),
                Sense::CLICK,
            )
            .on_hover_text("Remove your latest request (!oops)");
        let color = if resp.hovered() {
            style::TEXT
        } else {
            style::DIM
        };
        let t = p.text(r.center(), Align2::CENTER_CENTER, "Remove", f, color);
        p.hline(t.x_range(), t.bottom() - 1.0, Stroke::new(1.0, color));
        if resp.clicked() {
            actions.push(Action::Live(LiveAction::Command(CommandRequest::new(
                ChannelAction::Chat,
                vec![("text".to_owned(), Json::str("!oops"))],
                Route::Queue,
            ))));
        }
    }
    ui.add_space(4.0);
    opened
}
