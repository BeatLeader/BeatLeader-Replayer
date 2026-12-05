//! A chat message's row (the reply's line, its time, badges, the name that opens its menu, the text's pieces) with the
//! actions a hover shows; the pinned message.

use bsr_shell_core::json::Json;
use bsr_shell_live::chat::ChatUser;
use egui::{pos2, vec2, Align2, Color32, Id, Margin, Rect, RichText, Sense, Stroke};

use super::chat::Textures;
use super::kit::{REPLY, WARN};
use super::state::ReplyTarget;
use crate::app::live::{
    ChannelAction, CommandRequest, LiveAction, MessageLine, NameColor, Piece, Pinned, Route,
};
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets;
use crate::ui::Action;

const MESSAGE_SIZE: f32 = 13.5;
const EMOTE_EM: f32 = 1.9;
const EMOTE_MAX_EM: f32 = 5.0;

pub(super) const CASTER: Color32 = Color32::from_rgb(0xff, 0xb5, 0x47);
const MODERATOR: Color32 = Color32::from_rgb(0x3e, 0xc2, 0x7a);
const VIP: Color32 = Color32::from_rgb(0xc5, 0x8b, 0xff);
const VIEWER: Color32 = Color32::from_rgb(0x8f, 0xc2, 0xff);
const BOT_NAME: Color32 = Color32::from_rgb(0xc9, 0xb8, 0xff);
const BOT_BADGE: Color32 = Color32::from_rgb(0xb8, 0xa6, 0xff);
const SUPPORTER: Color32 = Color32::from_rgb(0xff, 0x7a, 0xa8);
const COMMAND: Color32 = Color32::from_rgb(0xff, 0xd2, 0x8a);
const BADGE_TEXT: Color32 = Color32::from_rgb(0x11, 0x11, 0x11);

/// What a message's row asks of the panel.
pub(super) enum MessageEffect {
    UserMenu(egui::Pos2, ChatUser, ReplyTarget),
    TimeoutMenu(egui::Pos2, ChatUser),
    Reply(ReplyTarget),
}

pub(super) fn name_color(color: NameColor) -> Color32 {
    match color {
        NameColor::Viewer => VIEWER,
        NameColor::Caster => CASTER,
        NameColor::Moderator => MODERATOR,
        NameColor::Vip => VIP,
        NameColor::Bot => BOT_NAME,
    }
}

pub(super) fn badge(ui: &mut egui::Ui, text: &str, fill: Color32) {
    egui::Frame::new()
        .fill(fill)
        .corner_radius(4.0)
        .inner_margin(Margin::symmetric(4, 1))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .font(font(9.0, Weight::Bold))
                    .color(BADGE_TEXT),
            );
        });
    ui.add_space(4.0);
}

pub(super) fn pieces(
    ui: &mut egui::Ui,
    pieces: &[Piece],
    size: f32,
    textures: &Textures,
    actions: &mut Vec<Action>,
) {
    for p in pieces {
        match p {
            Piece::Text(t) => {
                ui.label(RichText::new(t).size(size));
            }
            Piece::Link(url) => {
                let r = ui.add(
                    egui::Label::new(RichText::new(url).size(size).underline().color(VIEWER))
                        .sense(Sense::click()),
                );
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    actions.push(Action::OpenChatLink(url.clone()));
                }
            }
            Piece::Mention { name, me } => {
                let mut text = RichText::new(format!("@{name}"))
                    .font(font(size, Weight::Semibold))
                    .color(CASTER);
                if *me {
                    text = text.background_color(rgba(255, 181, 71, 0.2));
                }
                ui.label(text);
            }
            Piece::Emote { code, url } => match textures.get(url) {
                Some((id, natural)) => {
                    let h = size * EMOTE_EM;
                    let w = (h * natural.x / natural.y.max(1.0)).min(size * EMOTE_MAX_EM);
                    ui.add(egui::Image::new((*id, vec2(w, h))))
                        .on_hover_text(code);
                }
                None => {
                    ui.label(RichText::new(code).size(size));
                }
            },
            Piece::Command(word) => {
                ui.label(
                    RichText::new(word)
                        .font(font(size * 0.92, Weight::Regular))
                        .color(COMMAND)
                        .background_color(rgba(255, 255, 255, 0.1)),
                );
            }
        }
    }
}

pub(super) fn pinned(
    ui: &mut egui::Ui,
    pinned: &Pinned,
    textures: &Textures,
    actions: &mut Vec<Action>,
) {
    let frame = egui::Frame::new()
        .fill(rgba(255, 255, 255, 0.06))
        .stroke(Stroke::new(1.0, CASTER))
        .corner_radius(style::RADIUS_S)
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new("\u{1F4CC} Pinned")
                    .font(font(11.0, Weight::Regular))
                    .color(style::DIM),
            );
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.label(RichText::new(&pinned.user).font(font(13.0, Weight::Bold)));
                pieces(ui, &pinned.pieces, 13.0, textures, actions);
                if pinned.unpin && super::kit::link(ui, "Unpin", false).clicked() {
                    actions.push(Action::Live(LiveAction::Command(CommandRequest::new(
                        ChannelAction::Unpin,
                        Vec::new(),
                        Route::Composer,
                    ))));
                }
            });
        });
    widgets::probe(ui, || "live:chat:pinned".into(), frame.response.rect, None);
}

fn command(action: ChannelAction, fields: Vec<(&str, Json)>) -> Action {
    Action::Live(LiveAction::Command(CommandRequest::new(
        action,
        fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
        Route::Composer,
    )))
}

fn reply_target(m: &MessageLine) -> ReplyTarget {
    ReplyTarget {
        id: m.id.clone(),
        name: m.user.name.clone(),
        text: m.text.clone(),
    }
}

/// The hover's action bar above the row's right end; its effect.
fn action_bar(
    ui: &egui::Ui,
    k: usize,
    row: Rect,
    m: &MessageLine,
    forced: bool,
    actions: &mut Vec<Action>,
) -> Option<MessageEffect> {
    let a = m.actions;
    let mut items: Vec<(&str, bool)> = Vec::new();
    if a.reply {
        items.push(("Reply", false));
    }
    if a.pin {
        items.push(("Pin", false));
    }
    if a.delete {
        items.push(("Delete", true));
    }
    if a.punish {
        items.push(("Timeout ▾", true));
        items.push(("Ban", true));
    }
    let f = font(11.0, Weight::Regular);
    let widths: Vec<f32> = items
        .iter()
        .map(|(l, _)| widgets::text_width(ui, l, &f) + 14.0)
        .collect();
    let w: f32 = widths.iter().sum::<f32>() + 2.0 * (items.len() as f32 - 1.0) + 4.0;
    let bar = Rect::from_min_size(pos2(row.right() - 6.0 - w, row.top() - 14.0), vec2(w, 24.0));
    let hovered = ui.rect_contains_pointer(row) || ui.rect_contains_pointer(bar);
    if !(hovered || forced) {
        return None;
    }
    ui.painter().rect_filled(bar, 8.0, style::PANEL);
    ui.painter().rect_stroke(
        bar,
        8.0,
        Stroke::new(1.0, style::BORDER),
        egui::StrokeKind::Inside,
    );
    let mut x = bar.left() + 2.0;
    let mut effect = None;
    for ((label, warn), w) in items.iter().zip(widths) {
        let r = Rect::from_min_size(pos2(x, bar.top() + 2.0), vec2(w, 20.0));
        let resp = ui.interact(r, Id::unique(("live-act", k, *label)), Sense::CLICK);
        if resp.hovered() {
            ui.painter().rect_filled(r, 6.0, rgba(255, 255, 255, 0.1));
        }
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            *label,
            f.clone(),
            if *warn { WARN } else { style::TEXT },
        );
        widgets::probe(ui, || format!("live:chat:act:{k}:{label}"), r, None);
        if resp.clicked() {
            let user_id = Json::str(&m.user.id);
            match *label {
                "Reply" => effect = Some(MessageEffect::Reply(reply_target(m))),
                "Pin" => actions.push(command(
                    ChannelAction::Pin,
                    vec![("messageId", m.id.clone())],
                )),
                "Delete" => actions.push(command(
                    ChannelAction::DeleteMessage,
                    vec![("messageId", m.id.clone())],
                )),
                "Ban" => actions.push(command(ChannelAction::Ban, vec![("userId", user_id)])),
                _ => effect = Some(MessageEffect::TimeoutMenu(r.left_bottom(), m.user.clone())),
            }
        }
        x += w + 2.0;
    }
    effect
}

#[allow(clippy::too_many_arguments)]
pub(super) fn message(
    ui: &mut egui::Ui,
    k: usize,
    m: &MessageLine,
    width: f32,
    bot: Option<egui::TextureId>,
    textures: &Textures,
    forced: bool,
    actions: &mut Vec<Action>,
) -> Option<MessageEffect> {
    let (fill, stroke) = if m.reply_to_you {
        (rgba(90, 169, 255, 0.13), Stroke::new(1.0, REPLY))
    } else if m.mention {
        (rgba(255, 181, 71, 0.14), Stroke::new(1.0, CASTER))
    } else if m.mine {
        (rgba(255, 255, 255, 0.04), Stroke::NONE)
    } else {
        (Color32::TRANSPARENT, Stroke::NONE)
    };
    let time_font = font(10.5, Weight::Regular);
    let time_w = m
        .time
        .as_ref()
        .map_or(0.0, |t| widgets::text_width(ui, t, &time_font) + 6.0);
    let mut effect = None;
    let hover = ui.painter().add(egui::Shape::Noop);
    let frame = egui::Frame::new()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(8.0)
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.set_width(width - 16.0);
            if let Some((tag, text)) = &m.above {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let f = font(11.5, Weight::Regular);
                    match tag {
                        Some(tag) => {
                            ui.label(
                                RichText::new(format!("{tag} "))
                                    .font(font(11.5, Weight::Bold))
                                    .color(REPLY),
                            );
                        }
                        None if m.mention => {}
                        None => {
                            ui.label(
                                RichText::new("\u{21B3}  ")
                                    .font(f.clone())
                                    .color(style::DIM),
                            );
                        }
                    }
                    let color = if m.reply_to_you {
                        rgba(255, 255, 255, 0.78)
                    } else if m.mention {
                        CASTER
                    } else {
                        style::DIM
                    };
                    let room = ui.available_width();
                    let shown = widgets::ellipsize(ui, text, &f, room);
                    let f = if m.mention && tag.is_none() {
                        font(11.5, Weight::Bold)
                    } else {
                        f
                    };
                    ui.label(RichText::new(shown).font(f).color(color));
                });
            }
            ui.allocate_ui(vec2(width - 16.0 - time_w, 0.0), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    if m.bot {
                        if let Some(id) = bot {
                            ui.add(egui::Image::new((id, vec2(16.0, 16.0))).corner_radius(4.0));
                            ui.add_space(4.0);
                        }
                        badge(ui, "BOT", BOT_BADGE);
                    }
                    if let Some((text, color)) = m.badge {
                        badge(ui, text, name_color(color));
                    }
                    if m.supporter {
                        badge(ui, "\u{2665}", SUPPORTER);
                    }
                    let name = ui.add(
                        egui::Label::new(
                            RichText::new(&m.name)
                                .font(font(MESSAGE_SIZE, Weight::Bold))
                                .color(name_color(m.color)),
                        )
                        .sense(if m.bot {
                            Sense::hover()
                        } else {
                            Sense::click()
                        }),
                    );
                    widgets::probe(ui, || format!("live:chat:user:{k}"), name.rect, None);
                    if name.clicked() && !m.bot {
                        effect = Some(MessageEffect::UserMenu(
                            name.rect.left_bottom(),
                            m.user.clone(),
                            reply_target(m),
                        ));
                    }
                    ui.label(RichText::new(" ").size(MESSAGE_SIZE));
                    let text_color = if m.bot {
                        rgba(255, 255, 255, 0.86)
                    } else {
                        style::TEXT
                    };
                    ui.visuals_mut().override_text_color = Some(text_color);
                    pieces(ui, &m.pieces, MESSAGE_SIZE, textures, actions);
                });
            });
        });
    let r = frame.response.rect;
    if !m.reply_to_you && !m.mention && ui.rect_contains_pointer(r) {
        ui.painter().set(
            hover,
            egui::Shape::rect_filled(r, 8.0, rgba(255, 255, 255, 0.06)),
        );
    }
    if let Some(t) = &m.time {
        ui.painter().text(
            pos2(r.right() - 8.0, r.top() + 5.0),
            Align2::RIGHT_TOP,
            t,
            time_font,
            style::FAINT,
        );
    }
    widgets::probe(ui, || format!("live:chat:message:{k}"), r, None);
    if m.actions.any() {
        if let Some(e) = action_bar(ui, k, r, m, forced, actions) {
            effect = Some(e);
        }
    }
    effect
}
