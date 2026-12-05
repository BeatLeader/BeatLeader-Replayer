//! The live chat panel: docked right on a wide window, a sheet above the bar on a narrow one; its head, its tabs (Chat,
//! Queue, About), and the Chat tab: the chat's modes, the pinned message, the poll, the messages (they sit at the
//! list's bottom, below what is above them) and the "N new messages" bar above the composer.

use std::collections::HashMap;
use std::sync::Arc;

use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind};

use super::state::Reaction;
use crate::app::live::{ChatPanel, ChatTab, LiveAction, Piece};
use crate::ui::bar::popup_bottom;
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, ellipsize, glass, text_width};
use crate::ui::{Action, Ui};

const PANEL_W: f32 = 348.0;
pub(super) const NARROW: f32 = 640.0;
const SHEET_SHARE: f32 = 0.52;
const HEAD_H: f32 = 51.0;
const TABS_H: f32 = 31.0;
const LIST_PAD: f32 = 6.0;
const NEW_BAR_H: f32 = 30.0;
/// px from the end that still counts as the end.
const AT_BOTTOM: f32 = 24.0;
const BOT_LOGO: &[u8] = include_bytes!("../../../../../web/assets/img/favicon-96x96.png");
pub(super) const BOT_LOGO_KEY: &str = "bot-logo";

pub(super) type Textures = HashMap<String, (egui::TextureId, egui::Vec2)>;

/// The panel's rect on `screen`; `fade`: the bar's (the panel takes its place while it hides).
fn panel_rect(screen: Rect, fade: f32) -> Rect {
    if screen.width() <= NARROW {
        let bottom = screen.bottom() - style::BAR_H * fade;
        return Rect::from_min_max(
            pos2(screen.left(), bottom - screen.height() * SHEET_SHARE),
            pos2(screen.right(), bottom),
        );
    }
    let above_bar = popup_bottom(screen);
    let bottom = above_bar + (screen.bottom() - 12.0 - above_bar) * (1.0 - fade);
    Rect::from_min_max(
        pos2(
            screen.right() - style::GUTTER - PANEL_W,
            screen.top() + 12.0,
        ),
        pos2(
            screen.right() - style::GUTTER,
            bottom.max(screen.top() + 200.0),
        ),
    )
}

impl Ui {
    /// The emotes the panel shows, at their frame now.
    fn live_emote_textures(
        &mut self,
        panel: &ChatPanel,
        images: &HashMap<String, Arc<Vec<u8>>>,
    ) -> Textures {
        let mut textures = Textures::new();
        let pieces = panel
            .messages
            .iter()
            .flat_map(|m| m.pieces.iter())
            .chain(panel.pinned.iter().flat_map(|p| p.pieces.iter()));
        let urls: Vec<String> = pieces
            .filter_map(|p| match p {
                Piece::Emote { url, .. } => Some(url.clone()),
                _ => None,
            })
            .collect();
        for url in urls {
            if let Some(t) = self.live_picture(&url, images) {
                textures.insert(url, t);
            }
        }
        textures
    }

    /// The commands answered that this panel awaits: their follow-ups.
    fn live_outcomes(&mut self, panel: &ChatPanel) {
        let chat = &mut self.live_chat;
        for (ticket, result) in &panel.outcomes {
            let Some(k) = chat.awaiting.iter().position(|(t, _)| t == ticket) else {
                continue;
            };
            let (_, reaction) = chat.awaiting.remove(k);
            let error = result
                .as_ref()
                .err()
                .map(|e| bsr_shell_live::chat::texts::error_text(e, "the streamer"));
            match (reaction, error) {
                (Reaction::Sent, None) => chat.sent(),
                (Reaction::CommandSaved, None) => chat.command_form = None,
                (Reaction::CommandSaved, Some(e)) => {
                    if let Some(f) = &mut chat.command_form {
                        f.error = Some(e);
                    }
                }
                (Reaction::PollCreated, None) => chat.poll_form = None,
                (Reaction::AboutSaved, None) => chat.about_form = None,
                (Reaction::AboutSaved, Some(e)) => {
                    if let Some(f) = &mut chat.about_form {
                        f.error = Some(e);
                    }
                }
                (Reaction::Requested, result) => {
                    chat.queue_busy = false;
                    if result.is_none() {
                        chat.queue_key.clear();
                    }
                }
                (_, Some(_)) => {}
            }
        }
    }

    pub(super) fn live_chat_panel(
        &mut self,
        ui: &mut egui::Ui,
        screen: Rect,
        fade: f32,
        panel: &ChatPanel,
        images: &HashMap<String, Arc<Vec<u8>>>,
        actions: &mut Vec<Action>,
    ) {
        let rect = panel_rect(screen, fade);
        self.live_outcomes(panel);
        self.live_run_script(panel, actions);
        if !self.live_chat.shown {
            self.live_chat.shown = true;
            self.live_chat.list.to_bottom = true;
            if self.live_chat.poll_collapsed.is_none() {
                self.live_chat.poll_collapsed = Some(screen.width() <= NARROW);
            }
        }
        if self.live_chat.tab.replace(panel.tab) != Some(panel.tab) && panel.tab == ChatTab::Chat {
            self.live_chat.list.to_bottom = true;
        }
        if !self.live_pictures.contains_key(BOT_LOGO_KEY) {
            let logo = HashMap::from([(BOT_LOGO_KEY.to_owned(), Arc::new(BOT_LOGO.to_vec()))]);
            self.live_picture(BOT_LOGO_KEY, &logo);
        }
        let textures = self.live_emote_textures(panel, images);
        let avatar = self.live_texture(&panel.avatar, images);
        egui::Area::new(Id::unique("live-chat"))
            .fixed_pos(rect.min)
            .constrain(false)
            .order(egui::Order::Middle)
            .show(ui.ctx(), |ui| {
                let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
                glass(ui, rect, style::RADIUS, style::PANEL);
                widgets::probe(ui, || "live:chat".into(), rect, None);
                head(ui, rect, panel, avatar, actions);
                let mut top = rect.top() + HEAD_H;
                if panel.queue_tab.is_some() || panel.about_tab {
                    tabs(ui, rect, top, panel, actions);
                    top += TABS_H;
                }
                let body = Rect::from_min_max(pos2(rect.left(), top), rect.max);
                match panel.tab {
                    ChatTab::Chat => {
                        self.live_chat_tab(ui, body, panel, &textures, images, actions)
                    }
                    ChatTab::Queue => {
                        if let Some(q) = &panel.queue {
                            self.live_queue_tab(ui, body, q, images, actions);
                        }
                    }
                    ChatTab::About => {
                        if let Some(a) = &panel.about {
                            self.live_about_tab(ui, body, a, actions);
                        }
                    }
                }
            });
        if let Some(drawer) = panel.drawer.as_ref().filter(|_| panel.mod_open) {
            self.live_drawer(ui, screen, drawer, panel, images, actions);
        }
        if self.live_chat.menu.is_some() {
            self.live_menu(ui, screen, panel, actions);
        }
    }

    fn live_chat_tab(
        &mut self,
        ui: &mut egui::Ui,
        body: Rect,
        panel: &ChatPanel,
        textures: &Textures,
        images: &HashMap<String, Arc<Vec<u8>>>,
        actions: &mut Vec<Action>,
    ) {
        let composer_h = self.live_composer_height(ui, body.width(), panel);
        let composer = Rect::from_min_max(pos2(body.left(), body.bottom() - composer_h), body.max);
        let mut y = body.top();
        if !panel.modes.is_empty() {
            y = modes(
                ui,
                pos2(body.left() + 12.0, y + 8.0),
                body.width() - 24.0,
                &panel.modes,
            );
        }
        let above = Rect::from_min_max(
            pos2(body.left() + 12.0, y),
            pos2(body.right() - 12.0, composer.top()),
        );
        let mut top = ui.new_child(egui::UiBuilder::new().max_rect(above));
        top.spacing_mut().item_spacing = vec2(0.0, 0.0);
        if let Some(pinned) = &panel.pinned {
            top.add_space(8.0);
            super::messages::pinned(&mut top, pinned, textures, actions);
        }
        if let Some(poll) = &panel.poll {
            top.add_space(8.0);
            self.live_poll(&mut top, poll, actions);
        }
        let list_top = if panel.pinned.is_some() || panel.poll.is_some() {
            top.min_rect().bottom()
        } else {
            y
        };
        let bar_h = if panel.new_bar.is_some() {
            NEW_BAR_H
        } else {
            0.0
        };
        let list = Rect::from_min_max(
            pos2(body.left() + 12.0, list_top),
            pos2(
                body.right() - 4.0,
                (composer.top() - bar_h).max(list_top + 40.0),
            ),
        );
        self.live_list(ui, list, panel, textures, actions);
        if let Some(text) = &panel.new_bar {
            let f = font(12.0, Weight::Regular);
            let galley = ui.painter().layout_no_wrap(text.clone(), f, Color32::WHITE);
            let r = Rect::from_center_size(
                pos2(body.center().x, list.bottom() + NEW_BAR_H / 2.0),
                galley.size() + vec2(24.0, 8.0),
            );
            let resp = ui.interact(r, Id::unique("live-chat-new"), Sense::CLICK);
            ui.painter().rect_filled(r, r.height() / 2.0, style::ACCENT);
            ui.painter()
                .galley(r.center() - galley.size() / 2.0, galley, Color32::WHITE);
            widgets::probe(ui, || "live:chat:new".into(), r, None);
            if resp.clicked() {
                if panel.following {
                    self.live_chat.list.to_bottom = true;
                } else {
                    actions.push(Action::LiveGo);
                }
            }
        }
        self.live_composer(ui, composer, panel, images, actions);
    }

    fn live_list(
        &mut self,
        ui: &mut egui::Ui,
        list: Rect,
        panel: &ChatPanel,
        textures: &Textures,
        actions: &mut Vec<Action>,
    ) {
        let bot_logo = self
            .live_picture(BOT_LOGO_KEY, &HashMap::new())
            .map(|(id, _)| id);
        let scroll = &mut self.live_chat.list;
        let spacer = (list.height() - scroll.content_h - 2.0 * LIST_PAD).max(0.0);
        let mut area = egui::ScrollArea::vertical()
            .id_salt("live-chat-list")
            .auto_shrink([false, false])
            .stick_to_bottom(true);
        if std::mem::take(&mut scroll.to_bottom) {
            let end = scroll.content_h + 2.0 * LIST_PAD + spacer - list.height();
            area = area.vertical_scroll_offset(end.max(0.0));
        }
        if std::mem::take(&mut scroll.to_top) {
            area = area.vertical_scroll_offset(0.0);
        }
        let mut list_ui = ui.new_child(egui::UiBuilder::new().max_rect(list));
        list_ui.set_clip_rect(list.intersect(ui.clip_rect()));
        let width = list.width() - 8.0;
        let forced = self.live_chat.actions_for;
        let mut effect = None;
        let out = area.show(&mut list_ui, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            ui.add_space(LIST_PAD + spacer);
            let start = ui.cursor().top();
            if panel.messages.is_empty() {
                ui.add_space(12.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(panel.empty)
                            .font(font(13.0, Weight::Regular))
                            .color(style::FAINT),
                    );
                });
                ui.add_space(12.0);
            }
            for (k, m) in panel.messages.iter().enumerate() {
                let menu = super::messages::message(
                    ui,
                    k,
                    m,
                    width,
                    bot_logo,
                    textures,
                    forced == Some(k),
                    actions,
                );
                if menu.is_some() {
                    effect = menu;
                }
                ui.add_space(2.0);
            }
            let content = ui.cursor().top() - start;
            ui.add_space(LIST_PAD);
            content
        });
        if let Some(effect) = effect {
            self.live_message_effect(effect);
        }
        let scroll = &mut self.live_chat.list;
        scroll.content_h = out.inner;
        let left = out.content_size.y - out.state.clamped_offset().y - out.inner_rect.height();
        let at_bottom = left < AT_BOTTOM;
        if at_bottom != scroll.at_bottom {
            scroll.at_bottom = at_bottom;
            actions.push(Action::Live(LiveAction::AtBottom(at_bottom)));
        }
    }
}

fn icon_button(
    ui: &egui::Ui,
    rect: Rect,
    id: &str,
    label: &str,
    tip: &str,
    on: bool,
) -> egui::Response {
    let resp = ui
        .interact(rect, Id::unique(id), Sense::CLICK)
        .on_hover_text(tip);
    let fill = if on {
        rgba(232, 49, 125, 0.35)
    } else if resp.hovered() {
        rgba(255, 255, 255, 0.08)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 8.0, fill);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font(15.0, Weight::Regular),
        if resp.hovered() || on {
            style::TEXT
        } else {
            style::DIM
        },
    );
    widgets::probe(ui, || id.to_owned(), rect, Some(on));
    resp
}

fn head(
    ui: &egui::Ui,
    rect: Rect,
    panel: &ChatPanel,
    avatar: Option<egui::TextureId>,
    actions: &mut Vec<Action>,
) {
    let cy = rect.top() + HEAD_H / 2.0;
    let a = Rect::from_center_size(pos2(rect.left() + 12.0 + 15.0, cy), vec2(30.0, 30.0));
    ui.painter()
        .circle_filled(a.center(), 15.0, rgba(255, 255, 255, 0.12));
    if let Some(id) = avatar {
        egui::Image::new((id, a.size()))
            .corner_radius(15.0)
            .paint_at(ui, a);
    }
    let x = a.right() + 10.0;
    let close = Rect::from_center_size(pos2(rect.right() - 12.0 - 15.0, cy), vec2(30.0, 30.0));
    let gear = panel.moderator.then(|| close.translate(vec2(-36.0, 0.0)));
    let room = gear.unwrap_or(close).left() - 8.0 - x;
    let name_font = font(14.0, Weight::Bold);
    let sub_font = font(12.0, Weight::Regular);
    ui.painter().text(
        pos2(x, cy - 1.0),
        Align2::LEFT_BOTTOM,
        ellipsize(ui, &panel.name, &name_font, room),
        name_font,
        style::TEXT,
    );
    ui.painter().text(
        pos2(x, cy + 1.0),
        Align2::LEFT_TOP,
        ellipsize(ui, &panel.sub, &sub_font, room),
        sub_font,
        style::DIM,
    );
    if let Some(gear) = gear {
        let resp = icon_button(ui, gear, "live:chat:mod", "⚙", "Moderation", panel.mod_open);
        if resp.clicked() {
            actions.push(Action::Live(LiveAction::ModDrawer));
        }
    }
    if icon_button(ui, close, "live:chat:close", "✕", "Hide the chat", false).clicked() {
        actions.push(Action::LiveChat);
    }
    ui.painter().hline(
        rect.x_range(),
        rect.top() + HEAD_H - 0.5,
        Stroke::new(1.0, style::BORDER),
    );
}

fn tabs(ui: &egui::Ui, rect: Rect, top: f32, panel: &ChatPanel, actions: &mut Vec<Action>) {
    let f = font(12.5, Weight::Semibold);
    let mut x = rect.left() + 12.0;
    let y = top + 6.0;
    let mut list = vec![(ChatTab::Chat, "Chat".to_owned())];
    if let Some(label) = &panel.queue_tab {
        list.push((ChatTab::Queue, label.clone()));
    }
    if panel.about_tab {
        list.push((ChatTab::About, "About".into()));
    }
    for (tab, label) in list {
        let w = text_width(ui, &label, &f) + 20.0;
        let r = Rect::from_min_size(pos2(x, y), vec2(w, TABS_H - 6.0));
        let on = panel.tab == tab;
        let resp = ui.interact(r, Id::unique(("live-tab", label.as_str())), Sense::CLICK);
        if on {
            ui.painter().rect_filled(r, 8.0, style::ACCENT_SOFT);
            ui.painter()
                .rect_stroke(r, 8.0, Stroke::new(1.0, style::ACCENT), StrokeKind::Inside);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, 8.0, rgba(255, 255, 255, 0.06));
        }
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            &label,
            f.clone(),
            if on || resp.hovered() {
                style::TEXT
            } else {
                style::DIM
            },
        );
        widgets::probe(ui, || format!("live:tab:{label}"), r, Some(on));
        if resp.clicked() && !on {
            actions.push(Action::Live(LiveAction::Tab(tab)));
        }
        x += w + 4.0;
    }
}

/// The bottom of the modes' row.
fn modes(ui: &egui::Ui, at: egui::Pos2, width: f32, modes: &[String]) -> f32 {
    let f = font(11.0, Weight::Regular);
    let (mut x, mut y) = (at.x, at.y);
    let mut h = 0.0;
    for mode in modes {
        let galley = ui
            .painter()
            .layout_no_wrap(mode.clone(), f.clone(), style::DIM);
        let size = galley.size() + vec2(16.0, 4.0);
        if x + size.x > at.x + width && x > at.x {
            x = at.x;
            y += size.y + 6.0;
        }
        let r = Rect::from_min_size(pos2(x, y), size);
        ui.painter().rect_stroke(
            r,
            r.height() / 2.0,
            Stroke::new(1.0, style::BORDER),
            StrokeKind::Inside,
        );
        ui.painter()
            .galley(r.center() - galley.size() / 2.0, galley, style::DIM);
        x += size.x + 6.0;
        h = size.y;
    }
    y + h
}
