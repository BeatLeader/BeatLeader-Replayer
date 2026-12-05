//! The live view's UI: the LIVE pill after the song's time, the chat button, the channel's card, the chat panel and
//! the Up next card.

mod about;
mod chat;
mod composer;
mod drawer;
mod dropdown;
mod emote_tools;
mod kit;
mod menu;
mod messages;
mod pictures;
mod poll;
mod queue;
mod queue_item;
mod state;
mod tools;
mod upnext;

use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind};

pub(crate) use pictures::Pictures;
pub(crate) use state::{ChatUi, LiveScript};

use crate::app::live::{ChatPanel, ChatTab, LiveAction, LiveUi, PillState};
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, ellipsize, glass, text_width};
use crate::ui::{Action, Ui};

const LIVE_RED: Color32 = Color32::from_rgb(0xff, 0x3b, 0x4e);
const WAIT_AMBER: Color32 = Color32::from_rgb(0xff, 0xcf, 0x66);
const PILL_MAX_W: f32 = 360.0;
const PILL_NARROW_MAX_W: f32 = 180.0;
const PULSE_SECONDS: f64 = 1.6;
const CARD_W: f32 = 420.0;

impl Ui {
    /// The --ui-script's chat steps, run with the panel at hand.
    fn live_run_script(&mut self, panel: &ChatPanel, actions: &mut Vec<Action>) {
        for step in std::mem::take(&mut self.live_chat.script) {
            let message = |k: usize| panel.messages.get(k);
            match step {
                LiveScript::Type(text) => {
                    let chat = &mut self.live_chat;
                    chat.caret = text.chars().count();
                    chat.caret_to = Some(chat.caret);
                    chat.text = text;
                    chat.focus = true;
                }
                LiveScript::Send => self.live_send(panel, actions),
                LiveScript::Tab(tab) => {
                    let tab = match tab.as_str() {
                        "queue" => ChatTab::Queue,
                        "about" => ChatTab::About,
                        _ => ChatTab::Chat,
                    };
                    actions.push(Action::Live(LiveAction::Tab(tab)));
                }
                LiveScript::Drawer => actions.push(Action::Live(LiveAction::ModDrawer)),
                LiveScript::Picker => self.live_chat.picker_open = !self.live_chat.picker_open,
                LiveScript::Vote(k) => {
                    if let Some(o) = panel.poll.as_ref().and_then(|p| p.options.get(k)) {
                        actions.push(Action::Live(LiveAction::Vote(o.id.clone())));
                    }
                }
                LiveScript::Actions(k) => self.live_chat.actions_for = Some(k),
                LiveScript::User(k) => {
                    if let Some(m) = message(k) {
                        let effect = messages::MessageEffect::UserMenu(
                            pos2(0.0, 0.0),
                            m.user.clone(),
                            state::ReplyTarget {
                                id: m.id.clone(),
                                name: m.user.name.clone(),
                                text: m.text.clone(),
                            },
                        );
                        self.live_message_effect(effect);
                        if let Some(menu) = &mut self.live_chat.menu {
                            menu.at = self.ctx.content_rect().center();
                        }
                    }
                }
                LiveScript::CloseMenu => self.live_chat.menu = None,
                LiveScript::Reply(k) => {
                    if let Some(m) = message(k) {
                        self.live_chat.reply_to = Some(state::ReplyTarget {
                            id: m.id.clone(),
                            name: m.user.name.clone(),
                            text: m.text.clone(),
                        });
                    }
                }
                LiveScript::Pick(k) => self.pick_drop(k, panel, actions),
                LiveScript::PollForm => self.live_chat.poll_form = Some(Default::default()),
                LiveScript::CommandForm => {
                    self.live_chat.command_form = Some(state::CommandEditor {
                        form: bsr_shell_live::chat::tools::CommandForm {
                            kind: "text".into(),
                            min_role: "viewer".into(),
                            cooldown: "10".into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    });
                }
                LiveScript::AboutForm => {
                    let about = panel.about.as_ref();
                    self.live_chat.about_form = Some(state::AboutEditor {
                        description: about.map(|a| a.text.clone()).unwrap_or_default(),
                        links: about.map(|a| a.links.clone()).unwrap_or_default(),
                        error: None,
                    });
                }
                LiveScript::Board => actions.push(Action::Live(LiveAction::Board)),
                LiveScript::ScrollUp => self.live_chat.list.to_top = true,
            }
        }
    }

    /// A script's step, kept for the panel's next frame.
    pub(crate) fn live_script(&mut self, step: LiveScript) {
        self.live_chat.script.push(step);
    }

    /// The pill's width at `cy` in the bar (0 without a live view).
    pub(super) fn live_pill_width(&self, ui: &egui::Ui, live: &LiveUi, narrow: bool) -> f32 {
        let pill = &live.pill;
        let bold = font(13.0, Weight::Semibold);
        let regular = font(13.0, Weight::Regular);
        let mut w = 10.0 + 8.0 + 6.0 + text_width(ui, &pill.text, &bold) + 10.0;
        if let Some(status) = pill.status.as_ref().filter(|_| !narrow) {
            w += 6.0 + text_width(ui, status, &regular);
        }
        if let Some(viewers) = &pill.viewers {
            w += 6.0 + 7.0 + 12.0 + text_width(ui, viewers, &regular);
        }
        w.clamp(
            48.0,
            if narrow {
                PILL_NARROW_MAX_W
            } else {
                PILL_MAX_W
            },
        )
    }

    /// The LIVE pill from `at` (its left edge, the row's centre); its right edge. Its click goes live.
    pub(super) fn live_pill(
        &mut self,
        ui: &egui::Ui,
        at: egui::Pos2,
        height: f32,
        narrow: bool,
        live: &LiveUi,
        actions: &mut Vec<Action>,
    ) -> f32 {
        let pill = &live.pill;
        let cy = at.y;
        let w = self.live_pill_width(ui, live, narrow);
        let rect = Rect::from_min_size(pos2(at.x, cy - height / 2.0), vec2(w, height));
        let resp = ui
            .interact(rect, Id::unique("live-pill"), Sense::CLICK)
            .on_hover_text(&pill.title);
        widgets::probe(ui, || format!("button:live:{}", pill.text), rect, None);
        ui.painter().rect_filled(
            rect,
            style::RADIUS_S,
            if resp.hovered() {
                style::HOVER
            } else {
                Color32::TRANSPARENT
            },
        );
        if resp.clicked() {
            actions.push(Action::LiveGo);
        }
        let dot = pos2(rect.left() + 10.0 + 4.0, cy);
        let (dot_color, text_color) = match pill.state {
            PillState::On => (LIVE_RED, style::TEXT),
            PillState::Wait => (WAIT_AMBER, style::TEXT),
            PillState::Behind => (
                style::FAINT,
                if resp.hovered() {
                    style::TEXT
                } else {
                    style::DIM
                },
            ),
        };
        if pill.state == PillState::On && widgets::motion() == widgets::Motion::Full {
            let phase = (ui.input(|i| i.time) % PULSE_SECONDS / PULSE_SECONDS) as f32;
            let ring = (phase / 0.7).min(1.0);
            let alpha = 0.55 * (1.0 - ring);
            ui.painter()
                .circle_filled(dot, 4.0 + 6.0 * ring, rgba(255, 59, 78, alpha));
            ui.ctx().request_repaint();
        }
        ui.painter().circle_filled(dot, 4.0, dot_color);
        let bold = font(13.0, Weight::Semibold);
        let regular = font(13.0, Weight::Regular);
        let right = rect.right() - 10.0;
        let mut tx = dot.x + 4.0 + 6.0;
        let text = ellipsize(ui, &pill.text, &bold, right - tx);
        tx = ui
            .painter()
            .text(pos2(tx, cy), Align2::LEFT_CENTER, text, bold, text_color)
            .right();
        let viewers_w = pill
            .viewers
            .as_ref()
            .map_or(0.0, |v| 6.0 + 7.0 + 12.0 + text_width(ui, v, &regular));
        if let Some(status) = pill.status.as_ref().filter(|_| !narrow) {
            let room = right - viewers_w - tx - 6.0;
            if room > 12.0 {
                let status = ellipsize(ui, status, &regular, room);
                tx = ui
                    .painter()
                    .text(
                        pos2(tx + 6.0, cy),
                        Align2::LEFT_CENTER,
                        status,
                        regular.clone(),
                        style::DIM,
                    )
                    .right();
            }
        }
        if let Some(viewers) = &pill.viewers {
            let x = tx + 6.0;
            ui.painter()
                .vline(x, (cy - 8.0)..=(cy + 8.0), Stroke::new(1.0, style::BORDER));
            ui.painter()
                .circle_filled(pos2(x + 6.0 + 4.0, cy), 3.0, style::FAINT);
            ui.painter().text(
                pos2(x + 6.0 + 12.0, cy),
                Align2::LEFT_CENTER,
                viewers,
                regular,
                style::DIM,
            );
        }
        rect.right()
    }

    /// The bar's chat button with the unread count, at `rect`.
    pub(super) fn live_chat_button(
        &mut self,
        ui: &egui::Ui,
        rect: Rect,
        live: &LiveUi,
        actions: &mut Vec<Action>,
    ) {
        let open = !live.chat_hidden;
        let resp = ui
            .interact(rect, Id::unique("live-chat-button"), Sense::CLICK)
            .on_hover_text("Chat (C)");
        widgets::probe(ui, || "button:liveChat".to_owned(), rect, Some(open));
        ui.painter().rect_filled(
            rect,
            style::RADIUS_S,
            if open {
                rgba(232, 49, 125, 0.35)
            } else if resp.hovered() {
                style::HOVER
            } else {
                Color32::TRANSPARENT
            },
        );
        speech_bubble(
            ui,
            Rect::from_center_size(rect.center(), vec2(20.0, 18.0)),
            Color32::WHITE,
        );
        let unread = if live.chat_hidden { live.unread } else { 0 };
        if unread > 0 {
            let text = if unread > 99 {
                "99+".to_owned()
            } else {
                unread.to_string()
            };
            let f = font(10.0, Weight::Bold);
            let w = (text_width(ui, &text, &f) + 8.0).max(16.0);
            let badge =
                Rect::from_min_size(pos2(rect.right() - w, rect.top() + 2.0), vec2(w, 16.0));
            ui.painter().rect_filled(badge, 8.0, style::ACCENT);
            ui.painter().text(
                badge.center(),
                Align2::CENTER_CENTER,
                text,
                f,
                Color32::WHITE,
            );
        }
        if resp.clicked() {
            actions.push(Action::LiveChat);
        }
    }

    /// The channel's card: connecting, offline, private, friends-only, no such player, refused.
    pub(super) fn live_card(
        &mut self,
        ui: &mut egui::Ui,
        screen: Rect,
        live: &LiveUi,
        actions: &mut Vec<Action>,
    ) {
        let Some(card) = &live.card else { return };
        let w = CARD_W.min(screen.width() - 2.0 * style::GUTTER);
        let inner = w - 48.0;
        let title_font = font(18.0, Weight::Bold);
        let text_font = font(14.0, Weight::Regular);
        let title = ui
            .painter()
            .layout(card.title.clone(), title_font, style::TEXT, inner);
        let text = (!card.text.is_empty()).then(|| {
            ui.painter()
                .layout(card.text.clone(), text_font, style::DIM, inner)
        });
        let avatar = card
            .avatar
            .as_ref()
            .and_then(|url| self.live_texture(url, &live.images));
        let buttons: Vec<(&str, String)> = card
            .login
            .map(|url| ("Log in", url.to_owned()))
            .into_iter()
            .chain(card.profile.clone().map(|url| ("Profile", url)))
            .collect();
        let mut h = 24.0 + title.size().y + 24.0;
        if avatar.is_some() {
            h += 72.0 + 10.0;
        }
        if let Some(t) = &text {
            h += 10.0 + t.size().y;
        }
        if !buttons.is_empty() {
            h += 10.0 + 6.0 + 34.0;
        }
        let center = pos2(screen.center().x, screen.top() + screen.height() * 0.42);
        let rect = Rect::from_center_size(center, vec2(w, h));
        egui::Area::new(Id::unique("live-card"))
            .fixed_pos(rect.min)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
                glass(ui, rect, style::RADIUS, style::PANEL);
                widgets::probe(ui, || format!("live:card:{}", card.title), rect, None);
                let mut y = rect.top() + 24.0;
                if let Some(id) = avatar {
                    let r =
                        Rect::from_center_size(pos2(rect.center().x, y + 36.0), vec2(72.0, 72.0));
                    egui::Image::new((id, r.size()))
                        .corner_radius(36.0)
                        .paint_at(ui, r);
                    y += 72.0 + 10.0;
                }
                let tw = title.size();
                ui.painter()
                    .galley(pos2(rect.center().x - tw.x / 2.0, y), title, style::TEXT);
                y += tw.y;
                if let Some(t) = text {
                    y += 10.0;
                    let size = t.size();
                    ui.painter()
                        .galley(pos2(rect.center().x - size.x / 2.0, y), t, style::DIM);
                    y += size.y;
                }
                if !buttons.is_empty() {
                    y += 16.0;
                    let f = font(14.0, Weight::Semibold);
                    let widths: Vec<f32> = buttons
                        .iter()
                        .map(|(l, _)| text_width(ui, l, &f) + 28.0)
                        .collect();
                    let total: f32 = widths.iter().sum::<f32>() + 8.0 * (widths.len() as f32 - 1.0);
                    let mut x = rect.center().x - total / 2.0;
                    for ((label, url), bw) in buttons.iter().zip(widths) {
                        let r = Rect::from_min_size(pos2(x, y), vec2(bw, 34.0));
                        let resp = ui.interact(
                            r,
                            Id::unique("live-card-button").with(*label),
                            Sense::CLICK,
                        );
                        ui.painter().rect_filled(
                            r,
                            17.0,
                            if resp.hovered() {
                                rgba(255, 255, 255, 0.16)
                            } else {
                                rgba(255, 255, 255, 0.08)
                            },
                        );
                        ui.painter().rect_stroke(
                            r,
                            17.0,
                            Stroke::new(1.0, style::BORDER),
                            StrokeKind::Inside,
                        );
                        ui.painter().text(
                            r.center(),
                            Align2::CENTER_CENTER,
                            *label,
                            f.clone(),
                            style::TEXT,
                        );
                        widgets::probe(ui, || format!("live:card:{label}"), r, None);
                        if resp.clicked() {
                            actions.push(Action::OpenUrl(url.clone()));
                        }
                        x += bw + 8.0;
                    }
                }
            });
    }

    /// The live view's parts over the scene: the card, the Up next card and the chat panel.
    pub(super) fn live_overlays(
        &mut self,
        ui: &mut egui::Ui,
        screen: Rect,
        fade: f32,
        live: &LiveUi,
        actions: &mut Vec<Action>,
    ) {
        self.live_card(ui, screen, live, actions);
        if let Some(card) = &live.up_next {
            self.live_up_next(ui, screen, card, &live.images);
        }
        match live.chat.as_ref().filter(|_| !live.chat_hidden) {
            Some(panel) => self.live_chat_panel(ui, screen, fade, panel, &live.images, actions),
            None => {
                self.live_chat.shown = false;
                self.live_chat.menu = None;
            }
        }
    }
}

/// A tick above the timeline per chat message of the recording that plays.
pub(super) fn live_marks(ui: &egui::Ui, track: Rect, live: &LiveUi) {
    let bottom = track.center().y - 3.0;
    for f in &live.marks {
        let x = track.left() + track.width() * f;
        let r = Rect::from_min_max(pos2(x - 1.0, bottom - 5.0), pos2(x + 1.0, bottom));
        ui.painter().rect_filled(r, 1.0, rgba(255, 181, 71, 0.75));
    }
}

/// 💬 drawn: a rounded bubble with its tail.
fn speech_bubble(ui: &egui::Ui, rect: Rect, color: Color32) {
    let body = Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() - 4.0));
    ui.painter()
        .rect_stroke(body, 5.0, Stroke::new(1.6, color), StrokeKind::Inside);
    let tail = [
        pos2(body.left() + 5.0, body.bottom() - 0.8),
        pos2(body.left() + 4.0, rect.bottom()),
        pos2(body.left() + 10.0, body.bottom() - 0.8),
    ];
    ui.painter().line(tail.to_vec(), Stroke::new(1.6, color));
    for k in 0..3 {
        ui.painter().circle_filled(
            pos2(body.center().x - 5.0 + 5.0 * k as f32, body.center().y),
            1.4,
            color,
        );
    }
}
