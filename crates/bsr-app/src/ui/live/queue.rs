//! The chat panel's Queue tab: open or closed, what plays, the requests waiting, those played or skipped, the request
//! box; a moderator's ⋯ menu per request.

use std::collections::HashMap;
use std::sync::Arc;

use bsr_shell_core::json::Json;
use bsr_shell_live::chat::texts::{difficulty_label, request_key};
use egui::{pos2, vec2, Id, Rect, RichText, Sense, Stroke, StrokeKind};

use super::kit::{self, ERROR, RIGHT, WRONG};
use super::queue_item::item;
use super::state::{MenuKind, Reaction};
use crate::app::live::{ChannelAction, CommandRequest, LiveAction, QueueBox, QueueTab, Route};
use crate::ui::style::{self, font, Weight};
use crate::ui::widgets;
use crate::ui::{Action, Ui};

const DIFFICULTIES: [&str; 6] = ["", "Easy", "Normal", "Hard", "Expert", "ExpertPlus"];
const BOX_H: f32 = 56.0;
const NOTE_MAX: usize = 200;

fn queue_command(action: ChannelAction, fields: Vec<(String, Json)>) -> Action {
    Action::Live(LiveAction::Command(CommandRequest::new(
        action,
        fields,
        Route::Queue,
    )))
}

impl Ui {
    pub(super) fn live_queue_tab(
        &mut self,
        ui: &mut egui::Ui,
        body: Rect,
        q: &QueueTab,
        images: &HashMap<String, Arc<Vec<u8>>>,
        actions: &mut Vec<Action>,
    ) {
        let note_h = if q.note.is_some() { 20.0 } else { 0.0 };
        let box_h = note_h
            + match q.request_box {
                QueueBox::Request => BOX_H,
                _ => 40.0,
            };
        let list = Rect::from_min_max(
            body.min + vec2(12.0, 8.0),
            pos2(body.right() - 12.0, body.bottom() - box_h),
        );
        let mut list_ui = ui.new_child(egui::UiBuilder::new().max_rect(list));
        let mut menu_at = None;
        let mut covers = HashMap::new();
        for it in q.playing.iter().flatten().chain(&q.items).chain(&q.history) {
            for url in [Some(&it.cover), it.requester.as_ref().map(|r| &r.1)]
                .into_iter()
                .flatten()
            {
                if let Some(t) = self.live_texture(url, images) {
                    covers.insert(url.clone(), t);
                }
            }
        }
        let armed = &mut self.live_chat.armed;
        let history_open = &mut self.live_chat.history_open;
        egui::ScrollArea::vertical()
            .id_salt("live-queue")
            .auto_shrink([false, false])
            .show(&mut list_ui, |ui| {
                ui.set_width(list.width());
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                head(ui, q, armed, actions);
                if !q.rules.is_empty() {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(&q.rules)
                            .font(font(11.5, Weight::Regular))
                            .color(style::FAINT),
                    );
                }
                let Some(playing) = &q.playing else {
                    ui.add_space(8.0);
                    kit::none(ui, "Loading the queue…");
                    return;
                };
                if let Some(it) = playing {
                    kit::section(ui, "Playing now", false);
                    if let Some(at) = item(ui, it, &covers, actions) {
                        menu_at = Some((at, it.id.clone()));
                    }
                }
                kit::section(ui, "Waiting", false);
                if let Some(empty) = q.empty {
                    kit::none(ui, empty);
                }
                for it in &q.items {
                    if let Some(at) = item(ui, it, &covers, actions) {
                        menu_at = Some((at, it.id.clone()));
                    }
                }
                if !q.history.is_empty() {
                    ui.add_space(12.0);
                    let label = format!(
                        "{} PLAYED AND SKIPPED ({})",
                        if *history_open { "▾" } else { "▸" },
                        q.history.len()
                    );
                    let r = ui.add(
                        egui::Label::new(
                            RichText::new(label)
                                .font(font(11.0, Weight::Regular))
                                .color(style::FAINT)
                                .extra_letter_spacing(0.66),
                        )
                        .sense(Sense::click()),
                    );
                    widgets::probe(
                        ui,
                        || "live:queue:history".into(),
                        r.rect,
                        Some(*history_open),
                    );
                    if r.clicked() {
                        *history_open = !*history_open;
                    }
                    ui.add_space(6.0);
                    if *history_open {
                        for it in &q.history {
                            item(ui, it, &covers, actions);
                        }
                    }
                }
            });
        if let Some((at, id)) = menu_at {
            self.live_open_menu(at, MenuKind::Queue(id));
        }
        let boxed = Rect::from_min_max(pos2(body.left(), body.bottom() - box_h), body.max);
        self.live_queue_box(ui, boxed, q, actions);
        if self.live_chat.queue_note.is_some() {
            self.live_queue_note(ui, body, actions);
        }
    }

    fn live_queue_box(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        q: &QueueTab,
        actions: &mut Vec<Action>,
    ) {
        ui.painter().hline(
            rect.x_range(),
            rect.top() + 0.5,
            Stroke::new(1.0, style::BORDER),
        );
        let inner = rect.shrink2(vec2(10.0, 8.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
        child.spacing_mut().item_spacing = vec2(6.0, 0.0);
        if let Some((text, bad)) = &q.note {
            kit::line(&mut child, text, if *bad { ERROR } else { RIGHT });
            child.add_space(6.0);
        }
        match &q.request_box {
            QueueBox::Login => {
                child.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("Log in on BeatLeader to request maps.")
                            .font(font(13.0, Weight::Regular))
                            .color(style::DIM),
                    );
                });
            }
            QueueBox::Closed(text) => {
                child.vertical_centered(|ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(text)
                                .font(font(13.0, Weight::Regular))
                                .color(style::DIM),
                        )
                        .wrap(),
                    );
                });
            }
            QueueBox::Request => {
                let chat = &mut self.live_chat;
                let row = child.available_rect_before_wrap();
                let row = Rect::from_min_size(row.min, vec2(row.width(), 36.0));
                let send_w =
                    widgets::text_width(&child, "Request", &font(13.0, Weight::Bold)) + 28.0;
                let send = Rect::from_min_max(pos2(row.right() - send_w, row.top()), row.max);
                let diff = Rect::from_min_size(
                    pos2(send.left() - 6.0 - 92.0, row.top()),
                    vec2(92.0, 36.0),
                );
                let field = Rect::from_min_max(row.min, pos2(diff.left() - 6.0, row.bottom()));
                let id = Id::unique("live-queue-key");
                let resp = kit::field_at(
                    &mut child,
                    field,
                    &mut chat.queue_key,
                    id,
                    "BeatSaver key or link",
                    200,
                    true,
                );
                let enter = resp.lost_focus() && child.input(|i| i.key_pressed(egui::Key::Enter));
                let labels: Vec<String> = DIFFICULTIES
                    .iter()
                    .map(|d| difficulty_label((!d.is_empty()).then_some(*d)))
                    .collect();
                if let Some(k) = widgets::dropdown(
                    &mut chat.select_open,
                    &child,
                    diff,
                    "live-queue-diff",
                    &labels,
                    Some(chat.queue_difficulty),
                    true,
                ) {
                    chat.queue_difficulty = k;
                    chat.select_open = None;
                }
                let enabled = !chat.queue_busy;
                let clicked = kit::accent(
                    &child,
                    send,
                    Id::unique("live-queue-send"),
                    "Request",
                    enabled,
                )
                .clicked();
                widgets::probe(&child, || "live:queue:request".into(), send, None);
                if (clicked || enter) && enabled {
                    self.live_request(actions);
                }
            }
        }
    }

    fn live_request(&mut self, actions: &mut Vec<Action>) {
        let chat = &mut self.live_chat;
        let Some(key) = request_key(&chat.queue_key) else {
            actions.push(Action::Live(LiveAction::QueueNote(
                "Paste a BeatSaver key (like 25f) or a beatsaver.com link.".into(),
            )));
            return;
        };
        let mut fields = vec![("key".to_owned(), Json::Str(key))];
        let difficulty = DIFFICULTIES[chat.queue_difficulty.min(DIFFICULTIES.len() - 1)];
        if !difficulty.is_empty() {
            fields.push(("difficulty".into(), Json::str(difficulty)));
        }
        chat.queue_busy = true;
        let ticket = chat.ticket(Reaction::Requested);
        actions.push(Action::Live(LiveAction::Command(
            CommandRequest::new(ChannelAction::Request, fields, Route::Queue)
                .ticket(ticket)
                .done("Requested: it joins the queue.".into()),
        )));
    }

    /// A request's note, typed in.
    fn live_queue_note(&mut self, ui: &egui::Ui, body: Rect, actions: &mut Vec<Action>) {
        let rect = Rect::from_center_size(body.center(), vec2(body.width() - 24.0, 120.0));
        let mut done = None;
        egui::Area::new(Id::unique("live-queue-note"))
            .fixed_pos(rect.min)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
                widgets::glass(ui, rect, 12.0, style::PANEL);
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(12.0)));
                let Some(prompt) = &mut self.live_chat.queue_note else {
                    return;
                };
                child.label(
                    RichText::new(format!("A note on {} (empty: none)", prompt.song))
                        .font(font(12.0, Weight::Regular))
                        .color(style::DIM),
                );
                child.add_space(6.0);
                let w = child.available_width();
                kit::field(
                    &mut child,
                    &mut prompt.text,
                    Id::unique("live-queue-note-text"),
                    "",
                    w,
                    32.0,
                    NOTE_MAX,
                );
                child.add_space(8.0);
                child.horizontal(|ui| {
                    if kit::button(ui, "Save", false, true).clicked() {
                        done = Some(true);
                    }
                    if kit::link(ui, "Cancel", false).clicked() {
                        done = Some(false);
                    }
                });
            });
        let Some(save) = done else { return };
        let Some(prompt) = self.live_chat.queue_note.take() else {
            return;
        };
        if save {
            let text: String = prompt.text.chars().take(NOTE_MAX).collect();
            actions.push(queue_command(
                ChannelAction::SongMessage,
                vec![
                    ("id".to_owned(), prompt.id),
                    ("text".to_owned(), Json::Str(text)),
                ],
            ));
        }
    }
}

fn head(
    ui: &mut egui::Ui,
    q: &QueueTab,
    armed: &mut std::collections::HashSet<String>,
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (label, color) = if q.open {
            ("Open", RIGHT)
        } else {
            ("Closed", WRONG)
        };
        let f = font(11.0, Weight::Bold);
        let galley = ui.painter().layout_no_wrap(label.into(), f, color);
        let (r, _) = ui.allocate_exact_size(galley.size() + vec2(16.0, 4.0), Sense::hover());
        ui.painter().rect_stroke(
            r,
            r.height() / 2.0,
            Stroke::new(1.0, color),
            StrokeKind::Inside,
        );
        ui.painter()
            .galley(r.center() - galley.size() / 2.0, galley, color);
        if let Some(sum) = &q.summary {
            ui.label(
                RichText::new(sum)
                    .font(font(12.5, Weight::Regular))
                    .color(style::DIM),
            );
        }
        if !q.moderator {
            return;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if q.can_clear
                && kit::confirm(ui, armed, "queue-clear", "Clear", "Clear the queue?", false)
            {
                actions.push(queue_command(ChannelAction::QueueClear, Vec::new()));
            }
            if kit::link(ui, if q.open { "Close" } else { "Open" }, false).clicked() {
                actions.push(queue_command(
                    ChannelAction::RequestSettings,
                    vec![("open".to_owned(), Json::Bool(!q.open))],
                ));
            }
        });
    });
}
