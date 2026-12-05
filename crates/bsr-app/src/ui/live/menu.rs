//! The chat's pop-up menus: a name's (mention, reply, profile, time outs, a ban, roles), a time out's lengths, a quiz's
//! answer to reveal, a request's actions.

use bsr_shell_core::json::Json;
use bsr_shell_live::chat::{ChatUser, Role};
use egui::{pos2, vec2, Id, Rect, Sense};

use super::kit::WARN;
use super::messages::MessageEffect;
use super::state::{MenuKind, OpenMenu, QueueNotePrompt};
use crate::app::live::{ChannelAction, ChatPanel, CommandRequest, LiveAction, QueueMenu, Route};
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, glass};
use crate::ui::{Action, Ui};

const MENU_W: f32 = 200.0;
const TIMEOUTS: [(f64, &str); 5] = [
    (60.0, "1 minute"),
    (600.0, "10 minutes"),
    (3600.0, "1 hour"),
    (86400.0, "1 day"),
    (604800.0, "1 week"),
];
/// The name menu's time outs.
const QUICK_TIMEOUTS: usize = 3;

enum Effect {
    Command(CommandRequest),
    Mention(ChatUser),
    Reply(super::state::ReplyTarget),
    Url(String),
    QueueNote,
}

struct Item {
    label: String,
    warn: bool,
    effect: Effect,
}

fn command(action: ChannelAction, fields: Vec<(&str, Json)>) -> Effect {
    Effect::Command(CommandRequest::new(
        action,
        fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
        Route::Composer,
    ))
}

fn item(label: impl Into<String>, warn: bool, effect: Effect) -> Item {
    Item {
        label: label.into(),
        warn,
        effect,
    }
}

impl Ui {
    pub(super) fn live_message_effect(&mut self, effect: MessageEffect) {
        let pass = self.ctx.cumulative_pass_nr();
        let chat = &mut self.live_chat;
        match effect {
            MessageEffect::Reply(target) => {
                chat.reply_to = Some(target);
                chat.focus = true;
            }
            MessageEffect::UserMenu(at, user, reply) => {
                chat.menu = Some(OpenMenu {
                    at,
                    kind: MenuKind::User { user, reply },
                    pass,
                });
            }
            MessageEffect::TimeoutMenu(at, user) => {
                chat.menu = Some(OpenMenu {
                    at,
                    kind: MenuKind::Timeout(user),
                    pass,
                });
            }
        }
    }

    pub(super) fn live_open_menu(&mut self, at: egui::Pos2, kind: MenuKind) {
        let pass = self.ctx.cumulative_pass_nr();
        self.live_chat.menu = Some(OpenMenu { at, kind, pass });
    }

    fn menu_items(panel: &ChatPanel, kind: &MenuKind) -> (String, Vec<Item>) {
        let you = panel.you.as_ref();
        match kind {
            MenuKind::User { user, reply } => {
                let role = user
                    .role
                    .filter(|r| *r != Role::Viewer)
                    .map_or(String::new(), |r| format!(" · {}", r.as_str()));
                let mut items = vec![item("Mention", false, Effect::Mention(user.clone()))];
                if you.is_some_and(|y| y.can_chat) {
                    items.push(item("Reply", false, Effect::Reply(reply.clone())));
                }
                items.push(item(
                    "Profile",
                    false,
                    Effect::Url(format!(
                        "https://beatleader.com/u/{}",
                        bsr_shell_core::sources::encode_component(&user.id)
                    )),
                ));
                let id = || Json::str(&user.id);
                if you.is_some_and(|y| y.can_moderate() && y.outranks(user)) {
                    for (seconds, label) in &TIMEOUTS[..QUICK_TIMEOUTS] {
                        items.push(item(
                            format!("Time out {label}"),
                            true,
                            command(
                                ChannelAction::Timeout,
                                vec![("userId", id()), ("duration", Json::Num(*seconds))],
                            ),
                        ));
                    }
                    items.push(item(
                        "Ban from this chat",
                        true,
                        command(ChannelAction::Ban, vec![("userId", id())]),
                    ));
                }
                if you.is_some_and(|y| y.can_set_roles()) && user.role != Some(Role::Broadcaster) {
                    for (role, label) in [
                        (Role::Moderator, "Make a moderator"),
                        (Role::Vip, "Make a VIP"),
                        (Role::Viewer, "Make a viewer"),
                    ] {
                        if user.role != Some(role) {
                            items.push(item(
                                label,
                                false,
                                command(
                                    ChannelAction::SetRole,
                                    vec![("userId", id()), ("role", Json::str(role.as_str()))],
                                ),
                            ));
                        }
                    }
                }
                (format!("{}{role}", user.name), items)
            }
            MenuKind::Timeout(user) => (
                format!("Time out {}", user.name),
                TIMEOUTS
                    .iter()
                    .map(|(seconds, label)| {
                        item(
                            *label,
                            false,
                            command(
                                ChannelAction::Timeout,
                                vec![
                                    ("userId", Json::str(&user.id)),
                                    ("duration", Json::Num(*seconds)),
                                ],
                            ),
                        )
                    })
                    .collect(),
            ),
            MenuKind::Reveal => {
                let poll = panel.poll.as_ref();
                let items = poll
                    .map(|p| {
                        p.options
                            .iter()
                            .map(|o| {
                                item(
                                    o.label.clone(),
                                    false,
                                    command(
                                        ChannelAction::RevealQuiz,
                                        vec![("pollId", p.id.clone()), ("correct", o.id.clone())],
                                    ),
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                ("Reveal the answer".into(), items)
            }
            MenuKind::Queue(id) => {
                let found = panel.queue.as_ref().and_then(|q| {
                    q.playing
                        .iter()
                        .flatten()
                        .chain(&q.items)
                        .find(|i| i.id == *id)
                });
                let Some(it) = found else {
                    return (String::new(), Vec::new());
                };
                let items = it
                    .menu
                    .iter()
                    .map(|m| match m {
                        QueueMenu::Command {
                            label,
                            warn,
                            request,
                        } => item(label.clone(), *warn, Effect::Command(request.clone())),
                        QueueMenu::Note => item("Note…", false, Effect::QueueNote),
                    })
                    .collect();
                (it.song.clone(), items)
            }
        }
    }

    pub(super) fn live_menu(
        &mut self,
        ui: &egui::Ui,
        screen: Rect,
        panel: &ChatPanel,
        actions: &mut Vec<Action>,
    ) {
        let Some(open) = self.live_chat.menu.clone() else {
            return;
        };
        let (head, items) = Ui::menu_items(panel, &open.kind);
        if items.is_empty() {
            self.live_chat.menu = None;
            return;
        }
        let head_h = 24.0;
        let item_h = 30.0;
        let h = 8.0 + head_h + item_h * items.len() as f32;
        let x = open
            .at
            .x
            .min(screen.right() - MENU_W - 8.0)
            .max(screen.left() + 8.0);
        let y = (open.at.y + 4.0)
            .min(screen.bottom() - 280.0)
            .max(screen.top() + 8.0);
        let rect = Rect::from_min_size(pos2(x, y), vec2(MENU_W, h));
        let mut chosen = None;
        egui::Area::new(Id::unique("live-chat-menu"))
            .fixed_pos(rect.min)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
                glass(ui, rect, 10.0, style::PANEL);
                ui.painter().text(
                    pos2(rect.left() + 12.0, rect.top() + 4.0 + 6.0),
                    egui::Align2::LEFT_TOP,
                    widgets::ellipsize(ui, &head, &font(11.0, Weight::Regular), MENU_W - 24.0),
                    font(11.0, Weight::Regular),
                    style::FAINT,
                );
                let mut top = rect.top() + 4.0 + head_h;
                for (k, it) in items.iter().enumerate() {
                    let r = Rect::from_min_size(
                        pos2(rect.left() + 4.0, top),
                        vec2(MENU_W - 8.0, item_h),
                    );
                    let resp = ui.interact(r, Id::unique(("live-menu-item", k)), Sense::CLICK);
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 6.0, rgba(255, 255, 255, 0.08));
                    }
                    ui.painter().text(
                        pos2(r.left() + 8.0, r.center().y),
                        egui::Align2::LEFT_CENTER,
                        &it.label,
                        font(13.0, Weight::Regular),
                        if it.warn { WARN } else { style::TEXT },
                    );
                    widgets::probe(ui, || format!("live:menu:{}", it.label), r, None);
                    if resp.clicked() {
                        chosen = Some(k);
                    }
                    top += item_h;
                }
            });
        let clicked_outside = ui.input(|i| {
            i.pointer.any_click() && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p))
        });
        if let Some(k) = chosen {
            self.live_chat.menu = None;
            let it = items.into_iter().nth(k).unwrap();
            self.live_menu_effect(it.effect, &open.kind, panel, actions);
        } else if clicked_outside && open.pass != self.ctx.cumulative_pass_nr() {
            self.live_chat.menu = None;
        }
    }

    fn live_menu_effect(
        &mut self,
        effect: Effect,
        kind: &MenuKind,
        panel: &ChatPanel,
        actions: &mut Vec<Action>,
    ) {
        let chat = &mut self.live_chat;
        match effect {
            Effect::Command(request) => actions.push(Action::Live(LiveAction::Command(request))),
            Effect::Mention(user) => {
                let space = if chat.text.is_empty() || chat.text.ends_with(' ') {
                    ""
                } else {
                    " "
                };
                chat.text = format!("{}{space}@{} ", chat.text, user.name);
                chat.caret_to = Some(chat.text.chars().count());
                chat.picked.push(bsr_shell_live::chat::compose::Picked {
                    id: user.id,
                    name: user.name,
                });
                chat.focus = true;
            }
            Effect::Reply(target) => {
                chat.reply_to = Some(target);
                chat.focus = true;
            }
            Effect::Url(url) => actions.push(Action::OpenUrl(url)),
            Effect::QueueNote => {
                if let MenuKind::Queue(id) = kind {
                    let item = panel.queue.as_ref().and_then(|q| {
                        q.playing
                            .iter()
                            .flatten()
                            .chain(&q.items)
                            .find(|i| i.id == *id)
                    });
                    if let Some(it) = item {
                        chat.queue_note = Some(QueueNotePrompt {
                            id: it.id.clone(),
                            song: it.song.clone(),
                            text: it.note.clone().unwrap_or_default(),
                        });
                    }
                }
            }
        }
    }
}
