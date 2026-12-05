//! The composer: the reply it answers, the refusal under it, the input with the emote button and Send, the count near
//! the limit, the guests' login line; above it the `!` command and `@` name dropdown and the emote picker.

use std::collections::HashMap;
use std::sync::Arc;

use bsr_shell_live::chat::compose::{
    char_of_utf16, command_matches, compose_context, count_text, insert_at, send_fields,
    utf16_of_char, CommandKind, ComposeKind, Picked,
};
use bsr_shell_live::chat::MAX_TEXT;
use egui::text::{CCursor, CCursorRange};
use egui::{pos2, vec2, Align2, Id, Key, Modifiers, Rect, Sense, Stroke};

use super::kit::{self, ERROR};
use crate::app::account::AccountAction;
use crate::app::live::{ChatPanel, LiveAction};
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, ellipsize};
use crate::ui::{Action, Ui};

const PAD_TOP: f32 = 8.0;
const PAD_BOTTOM: f32 = 10.0;
const ROW_H: f32 = 36.0;
const LINE_H: f32 = 21.0;
const COUNT_H: f32 = 14.0;
pub(super) const DROP_MAX_H: f32 = 260.0;
const COMMANDS_SHOWN: usize = 12;
const REPLY_PREVIEW: usize = 80;
const LOGIN: &str = "Log in on BeatLeader";
const LOGIN_REST: &str = " to chat and vote. Guests can watch and read the chat.";

pub(super) enum DropItem {
    Command {
        word: String,
        name: String,
        usage: String,
        description: String,
        kind: Option<CommandKind>,
    },
    Mention(usize),
}

fn input_id() -> Id {
    Id::unique("live-chat-input")
}

fn login_job(width: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        LOGIN,
        0.0,
        egui::TextFormat::simple(font(13.0, Weight::Bold), style::TEXT),
    );
    job.append(
        LOGIN_REST,
        0.0,
        egui::TextFormat::simple(font(13.0, Weight::Regular), style::DIM),
    );
    job.wrap.max_width = width;
    job.halign = egui::Align::Center;
    job
}

impl Ui {
    pub(super) fn live_composer_height(&self, ui: &egui::Ui, width: f32, panel: &ChatPanel) -> f32 {
        let c = &panel.composer;
        let mut h = PAD_TOP + PAD_BOTTOM;
        if self.live_chat.reply_to.is_some() {
            h += LINE_H;
        }
        if let Some(e) = &c.error {
            let galley =
                ui.painter()
                    .layout(e.clone(), font(12.0, Weight::Regular), ERROR, width - 24.0);
            h += galley.size().y + 6.0;
        }
        if c.guest {
            h += ui.painter().layout_job(login_job(width - 28.0)).size().y + 8.0;
        } else {
            h += ROW_H;
            if !count_text(&self.live_chat.text).is_empty() {
                h += COUNT_H;
            }
        }
        h
    }

    pub(super) fn drop_items(&self, panel: &ChatPanel) -> Vec<DropItem> {
        let Some(ctx) = &self.live_chat.drop else {
            return Vec::new();
        };
        match ctx.kind {
            ComposeKind::Command => {
                let Some(commands) = &panel.commands else {
                    return Vec::new();
                };
                command_matches(commands, panel.you.as_ref(), Some(&ctx.query))
                    .into_iter()
                    .take(COMMANDS_SHOWN)
                    .map(|m| {
                        let c = m.command;
                        let usage = if !c.usage.is_empty() && c.usage != c.name {
                            c.usage
                                .split_once(char::is_whitespace)
                                .map_or(String::new(), |(_, rest)| rest.trim_start().to_owned())
                        } else {
                            String::new()
                        };
                        let description =
                            if c.description.is_empty() && c.kind == Some(CommandKind::Streamer) {
                                "The streamer's command".to_owned()
                            } else {
                                c.description.clone()
                            };
                        DropItem::Command {
                            word: m.alias.unwrap_or_else(|| c.name.clone()),
                            name: c.name,
                            usage,
                            description,
                            kind: c.kind,
                        }
                    })
                    .collect()
            }
            ComposeKind::Mention if panel.mentions => {
                (0..panel.chatters.len()).map(DropItem::Mention).collect()
            }
            ComposeKind::Mention => Vec::new(),
        }
    }

    /// The dropdown follows the caret: a changed text or caret opens, moves or closes it.
    fn follow_caret(&mut self, panel: &ChatPanel, actions: &mut Vec<Action>) {
        let chat = &mut self.live_chat;
        let seen = (chat.text.clone(), chat.caret);
        if seen == chat.drop_seen {
            return;
        }
        chat.drop_seen = seen;
        let caret = utf16_of_char(&chat.text, chat.caret);
        let ctx = compose_context(&chat.text, caret).filter(|c| match c.kind {
            ComposeKind::Command => panel.commands.is_some(),
            ComposeKind::Mention => panel.mentions,
        });
        let mention = ctx
            .as_ref()
            .filter(|c| c.kind == ComposeKind::Mention)
            .map(|c| c.query.clone());
        if chat.drop.as_ref().map(|c| c.kind) != ctx.as_ref().map(|c| c.kind)
            || ctx.as_ref().is_some_and(|c| c.kind == ComposeKind::Command)
        {
            chat.drop_at = 0;
        }
        chat.drop = ctx;
        if mention != chat.asked {
            chat.asked = mention.clone();
            actions.push(Action::Live(LiveAction::Chatters(mention)));
        }
    }

    fn close_drop(&mut self, actions: &mut Vec<Action>) {
        let chat = &mut self.live_chat;
        chat.drop = None;
        chat.drop_seen = (chat.text.clone(), chat.caret);
        if chat.asked.take().is_some() {
            actions.push(Action::Live(LiveAction::Chatters(None)));
        }
    }

    pub(super) fn pick_drop(&mut self, k: usize, panel: &ChatPanel, actions: &mut Vec<Action>) {
        let items = self.drop_items(panel);
        let (Some(item), Some(ctx)) = (items.get(k), self.live_chat.drop.clone()) else {
            return;
        };
        let insert = match item {
            DropItem::Command { name, .. } => name.clone(),
            DropItem::Mention(i) => {
                let u = &panel.chatters[*i];
                self.live_chat.picked.push(Picked {
                    id: u.id.clone(),
                    name: u.name.clone(),
                });
                format!("@{}", u.name)
            }
        };
        let chat = &mut self.live_chat;
        let (text, caret) = insert_at(&chat.text, ctx.start, ctx.end, &insert);
        chat.caret = char_of_utf16(&text, caret);
        chat.caret_to = Some(chat.caret);
        chat.text = text;
        chat.focus = true;
        self.close_drop(actions);
    }

    pub(super) fn live_send(&mut self, panel: &ChatPanel, actions: &mut Vec<Action>) {
        if panel.composer.sending || panel.composer.blocked.is_some() {
            return;
        }
        let chat = &self.live_chat;
        let reply = chat.reply_to.as_ref().map(|r| r.id.clone());
        let Some(fields) = send_fields(&chat.text, reply.as_ref(), &chat.picked) else {
            return;
        };
        let ticket = self.live_chat.ticket(super::state::Reaction::Sent);
        self.close_drop(actions);
        actions.push(Action::Live(LiveAction::Send { ticket, fields }));
    }

    pub(super) fn insert_emote(&mut self, code: &str) {
        let chat = &mut self.live_chat;
        let at = utf16_of_char(&chat.text, chat.caret);
        let before: String = chat.text.chars().take(chat.caret).collect();
        let lead = if !before.is_empty() && !before.ends_with(char::is_whitespace) {
            " "
        } else {
            ""
        };
        let (text, caret) = insert_at(&chat.text, at, at, &format!("{lead}{code}"));
        chat.caret = char_of_utf16(&text, caret);
        chat.caret_to = Some(chat.caret);
        chat.text = text;
        chat.focus = true;
    }

    /// The input's keys while the dropdown is open, Enter and Escape: taken before the field sees them.
    fn composer_keys(&mut self, ui: &egui::Ui, panel: &ChatPanel, actions: &mut Vec<Action>) {
        let focused = ui.ctx().memory(|m| m.has_focus(input_id()));
        if !focused {
            return;
        }
        let n = self.drop_items(panel).len();
        let take = |key: Key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        if n > 0 {
            if take(Key::ArrowDown) {
                self.live_chat.drop_at = (self.live_chat.drop_at + 1) % n;
                return;
            }
            if take(Key::ArrowUp) {
                self.live_chat.drop_at = (self.live_chat.drop_at + n - 1) % n;
                return;
            }
            if take(Key::Enter) || take(Key::Tab) {
                let at = self.live_chat.drop_at.min(n - 1);
                self.pick_drop(at, panel, actions);
                return;
            }
            if take(Key::Escape) {
                self.close_drop(actions);
                return;
            }
        }
        if take(Key::Enter) {
            self.live_send(panel, actions);
        } else if take(Key::Escape) {
            self.live_chat.reply_to = None;
            self.live_chat.picker_open = false;
        }
    }

    pub(super) fn live_composer(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        panel: &ChatPanel,
        images: &HashMap<String, Arc<Vec<u8>>>,
        actions: &mut Vec<Action>,
    ) {
        let c = &panel.composer;
        ui.painter().hline(
            rect.x_range(),
            rect.top() + 0.5,
            Stroke::new(1.0, style::BORDER),
        );
        let inner = Rect::from_min_max(
            rect.min + vec2(10.0, PAD_TOP),
            rect.max - vec2(10.0, PAD_BOTTOM),
        );
        let mut y = inner.top();
        if let Some(reply) = self.live_chat.reply_to.clone() {
            let f = font(12.0, Weight::Regular);
            let x = Rect::from_min_size(pos2(inner.right() - 18.0, y), vec2(18.0, 16.0));
            let preview: String = reply.text.chars().take(REPLY_PREVIEW).collect();
            let line = format!("↳ Replying to {}: {preview}", reply.name);
            let shown = ellipsize(ui, &line, &f, inner.width() - 26.0);
            ui.painter().text(
                pos2(inner.left() + 2.0, y),
                Align2::LEFT_TOP,
                shown,
                f.clone(),
                style::DIM,
            );
            let resp = ui
                .interact(x, Id::unique("live-chat-unreply"), Sense::CLICK)
                .on_hover_text("Not a reply");
            ui.painter()
                .text(x.center(), Align2::CENTER_CENTER, "✕", f, style::DIM);
            if resp.clicked() {
                self.live_chat.reply_to = None;
            }
            y += LINE_H;
        }
        if let Some(e) = &c.error {
            let galley = ui.painter().layout(
                e.clone(),
                font(12.0, Weight::Regular),
                ERROR,
                inner.width() - 4.0,
            );
            let h = galley.size().y;
            let r = Rect::from_min_size(pos2(inner.left() + 2.0, y), galley.size());
            ui.painter().galley(r.min, galley, ERROR);
            widgets::probe(ui, || format!("live:chat:error:{e}"), r, None);
            y += h + 6.0;
        }
        if c.guest {
            let galley = ui.painter().layout_job(login_job(inner.width() - 8.0));
            let at = pos2(inner.center().x, y + 4.0);
            let r = Rect::from_min_size(at - vec2(galley.size().x / 2.0, 0.0), galley.size());
            ui.painter().galley(at, galley, style::TEXT);
            let resp = ui.interact(r, Id::unique("live-chat-login"), Sense::CLICK);
            widgets::probe(ui, || "live:chat:login".into(), r, None);
            if resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                actions.push(Action::Account(AccountAction::LogIn));
            }
            return;
        }
        let row = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), ROW_H));
        self.follow_caret(panel, actions);
        self.composer_keys(ui, panel, actions);
        let mut left = row.left();
        let emote_button = panel.emotes.as_ref().map(|_| {
            let r = Rect::from_min_size(pos2(left, row.top() + 3.0), vec2(30.0, 30.0));
            left += 36.0;
            r
        });
        if let Some(r) = emote_button {
            let resp = ui
                .interact(r, Id::unique("live-chat-emotes"), Sense::CLICK)
                .on_hover_text("Emotes");
            if resp.hovered() || self.live_chat.picker_open {
                ui.painter().rect_filled(r, 8.0, rgba(255, 255, 255, 0.08));
            }
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                "☺",
                font(18.0, Weight::Regular),
                style::TEXT,
            );
            widgets::probe(
                ui,
                || "live:chat:emotes".into(),
                r,
                Some(self.live_chat.picker_open),
            );
            if resp.clicked() {
                self.live_chat.picker_open = !self.live_chat.picker_open;
            }
        }
        let send_w = widgets::text_width(ui, "Send", &font(13.0, Weight::Bold)) + 28.0;
        let send = Rect::from_min_max(pos2(row.right() - send_w, row.top()), row.max);
        let field =
            Rect::from_min_max(pos2(left, row.top()), pos2(send.left() - 6.0, row.bottom()));
        let enabled = c.blocked.is_none() && !c.sending;
        let placeholder = match (&c.blocked, &self.live_chat.reply_to) {
            (Some(blocked), _) => blocked.clone(),
            (None, Some(r)) => format!("Reply to {}", r.name),
            (None, None) => "Send a message".into(),
        };
        let id = input_id();
        if let Some(caret) = self.live_chat.caret_to.take() {
            let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            state
                .cursor
                .set_char_range(Some(CCursorRange::one(CCursor::new(caret))));
            egui::TextEdit::store_state(ui.ctx(), id, state);
        }
        if std::mem::take(&mut self.live_chat.focus) && enabled {
            ui.ctx().memory_mut(|m| m.request_focus(id));
        }
        let mut text = std::mem::take(&mut self.live_chat.text);
        let resp = kit::field_at(ui, field, &mut text, id, &placeholder, MAX_TEXT, enabled);
        self.live_chat.text = text;
        widgets::probe(ui, || "live:chat:input".into(), field, None);
        if let Some(range) =
            egui::TextEdit::load_state(ui.ctx(), id).and_then(|s| s.cursor.char_range())
        {
            self.live_chat.caret = range.primary.index.0;
        }
        if resp.changed() || resp.clicked() {
            self.follow_caret(panel, actions);
        }
        if kit::accent(ui, send, Id::unique("live-chat-send"), "Send", enabled).clicked() && enabled
        {
            self.live_send(panel, actions);
        }
        widgets::probe(ui, || "live:chat:send".into(), send, None);
        let count = count_text(&self.live_chat.text);
        if !count.is_empty() {
            ui.painter().text(
                pos2(inner.right(), row.bottom() + 1.0),
                Align2::RIGHT_TOP,
                count,
                font(11.0, Weight::Regular),
                style::FAINT,
            );
        }
        let overlay = Rect::from_min_max(
            pos2(rect.left() + 8.0, rect.top() - 4.0 - DROP_MAX_H),
            pos2(rect.right() - 8.0, rect.top() - 4.0),
        );
        if !self.drop_items(panel).is_empty() {
            self.live_drop(ui, overlay, panel, images, actions);
        } else if self.live_chat.picker_open {
            if let Some(picker) = &panel.emotes {
                self.live_picker(ui, overlay, picker, emote_button, images);
            }
        }
    }
}
