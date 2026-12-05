//! The poll / quiz card above the messages: its head collapses it; its options vote; the moderators end, reveal or
//! cancel it; a quiz's leaderboard opens under it.

use bsr_shell_core::json::Json;
use egui::{pos2, vec2, Align2, CornerRadius, Margin, Rect, RichText, Sense, Stroke, StrokeKind};

use super::kit::{self, REPLY, RIGHT, WRONG};
use super::state::MenuKind;
use crate::app::live::{Board, ChannelAction, CommandRequest, LiveAction, PollCard, Route};
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, ellipsize};
use crate::ui::{Action, Ui};

fn end_poll(id: &Json, cancel: bool) -> Action {
    let mut fields = vec![("pollId".to_owned(), id.clone())];
    if cancel {
        fields.push(("cancel".into(), Json::Bool(true)));
    }
    Action::Live(LiveAction::Command(CommandRequest::new(
        ChannelAction::EndPoll,
        fields,
        Route::Composer,
    )))
}

impl Ui {
    pub(super) fn live_poll(
        &mut self,
        ui: &mut egui::Ui,
        poll: &PollCard,
        actions: &mut Vec<Action>,
    ) {
        let collapsed = self.live_chat.poll_collapsed.unwrap_or(false);
        let (fill, border, bar) = if poll.quiz {
            (
                rgba(62, 160, 255, 0.12),
                rgba(90, 169, 255, 0.4),
                rgba(90, 169, 255, 0.4),
            )
        } else {
            (
                rgba(142, 84, 233, 0.16),
                rgba(142, 84, 233, 0.35),
                rgba(142, 84, 233, 0.45),
            )
        };
        let mut toggle = false;
        let mut reveal_at = None;
        let frame = egui::Frame::new()
            .fill(fill)
            .stroke(Stroke::new(1.0, border))
            .corner_radius(style::RADIUS_S)
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                let w = ui.available_width();
                ui.set_width(w);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                let sub = format!("{}{}", poll.sub, if collapsed { " ▾" } else { " ▴" });
                let sub_font = font(12.0, Weight::Regular);
                let sub_w = widgets::text_width(ui, &sub, &sub_font);
                let (head, resp) = ui.allocate_exact_size(vec2(w, 18.0), Sense::CLICK);
                let mut x = head.left();
                if poll.quiz {
                    let tf = font(10.0, Weight::Bold);
                    let tw = widgets::text_width(ui, "QUIZ", &tf) + 10.0;
                    let tag = Rect::from_min_size(pos2(x, head.center().y - 7.0), vec2(tw, 14.0));
                    ui.painter().rect_filled(tag, 4.0, REPLY);
                    ui.painter().text(
                        tag.center(),
                        Align2::CENTER_CENTER,
                        "QUIZ",
                        tf,
                        egui::Color32::from_rgb(0x0b, 0x12, 0x20),
                    );
                    x = tag.right() + 4.0;
                }
                let qf = font(14.0, Weight::Bold);
                ui.painter().text(
                    pos2(x, head.center().y),
                    Align2::LEFT_CENTER,
                    ellipsize(ui, &poll.question, &qf, head.right() - x - sub_w - 8.0),
                    qf,
                    style::TEXT,
                );
                ui.painter().text(
                    head.right_center(),
                    Align2::RIGHT_CENTER,
                    sub,
                    sub_font,
                    style::DIM,
                );
                widgets::probe(ui, || "live:poll:head".into(), head, Some(!collapsed));
                let tip = if collapsed {
                    "Show the poll"
                } else {
                    "Collapse the poll"
                };
                if resp.on_hover_text(tip).clicked() {
                    toggle = true;
                }
                let foot = |ui: &mut egui::Ui, text: &str| {
                    ui.add_space(if collapsed { 2.0 } else { 6.0 });
                    ui.label(
                        RichText::new(text)
                            .font(font(11.0, Weight::Regular))
                            .color(style::DIM),
                    );
                };
                if collapsed {
                    foot(ui, &poll.line);
                    return;
                }
                for (k, o) in poll.options.iter().enumerate() {
                    ui.add_space(6.0);
                    let (r, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::CLICK);
                    let hover = resp.hovered() && o.enabled;
                    ui.painter().rect_filled(
                        r,
                        8.0,
                        if hover {
                            rgba(255, 255, 255, 0.12)
                        } else {
                            rgba(255, 255, 255, 0.07)
                        },
                    );
                    if o.fill > 0.0 {
                        let fill_rect =
                            Rect::from_min_size(r.min, vec2(r.width() * o.fill, r.height()));
                        let color = if o.win || o.right {
                            rgba(62, 194, 122, 0.5)
                        } else {
                            bar
                        };
                        ui.painter()
                            .rect_filled(fill_rect, CornerRadius::same(8), color);
                    }
                    let outline = if o.right {
                        Some(RIGHT)
                    } else if o.wrong {
                        Some(WRONG)
                    } else if o.mine {
                        Some(rgba(255, 255, 255, 0.75))
                    } else {
                        None
                    };
                    if let Some(c) = outline {
                        ui.painter()
                            .rect_stroke(r, 8.0, Stroke::new(1.0, c), StrokeKind::Inside);
                    }
                    let f = font(
                        13.0,
                        if o.right {
                            Weight::Bold
                        } else {
                            Weight::Regular
                        },
                    );
                    let count_w = widgets::text_width(ui, &o.count, &f);
                    ui.painter().text(
                        pos2(r.left() + 10.0, r.center().y),
                        Align2::LEFT_CENTER,
                        ellipsize(ui, &o.text, &f, r.width() - 30.0 - count_w),
                        f.clone(),
                        if o.right {
                            egui::Color32::from_rgb(0xbf, 0xf2, 0xd4)
                        } else {
                            style::TEXT
                        },
                    );
                    ui.painter().text(
                        pos2(r.right() - 10.0, r.center().y),
                        Align2::RIGHT_CENTER,
                        &o.count,
                        font(13.0, Weight::Regular),
                        style::DIM,
                    );
                    widgets::probe(ui, || format!("live:poll:option:{k}"), r, Some(o.mine));
                    if resp.clicked() && o.enabled {
                        actions.push(Action::Live(LiveAction::Vote(o.id.clone())));
                    }
                }
                if let Some(w) = &poll.winners {
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new("First right: ")
                                .font(font(12.0, Weight::Regular))
                                .color(style::FAINT),
                        );
                        ui.label(
                            RichText::new(w)
                                .font(font(12.0, Weight::Regular))
                                .color(style::DIM),
                        );
                    });
                }
                if let Some((text, right)) = &poll.result {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(text)
                            .font(font(12.5, Weight::Bold))
                            .color(if *right { RIGHT } else { WRONG }),
                    );
                }
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(&poll.foot)
                            .font(font(11.0, Weight::Regular))
                            .color(style::DIM),
                    );
                    if poll.end_now {
                        ui.add_space(4.0);
                        if kit::link(ui, "End now", false).clicked() {
                            actions.push(end_poll(&poll.id, false));
                        }
                    }
                    if poll.cancel && !poll.quiz {
                        ui.add_space(4.0);
                        if kit::link(ui, "Cancel", false).clicked() {
                            actions.push(end_poll(&poll.id, true));
                        }
                    }
                });
                if !poll.quiz {
                    return;
                }
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 2.0);
                    if let Some(label) = poll.board_link {
                        if kit::link(ui, label, false).clicked() {
                            actions.push(Action::Live(LiveAction::Board));
                        }
                    }
                    if poll.close_voting && kit::link(ui, "Close voting", false).clicked() {
                        actions.push(end_poll(&poll.id, false));
                    }
                    if poll.reveal {
                        let r = kit::link(ui, "Reveal…", false);
                        if r.clicked() {
                            reveal_at = Some(r.rect.left_bottom());
                        }
                    }
                    if poll.cancel && kit::link(ui, "Cancel", false).clicked() {
                        actions.push(end_poll(&poll.id, true));
                    }
                });
                if let Some(board) = &poll.board {
                    board_node(ui, board, &mut self.live_chat.armed, actions);
                }
            });
        widgets::probe(ui, || "live:poll".into(), frame.response.rect, None);
        if toggle {
            self.live_chat.poll_collapsed = Some(!collapsed);
        }
        if let Some(at) = reveal_at {
            self.live_open_menu(at, MenuKind::Reveal);
        }
    }
}

fn board_node(
    ui: &mut egui::Ui,
    board: &Board,
    armed: &mut std::collections::HashSet<String>,
    actions: &mut Vec<Action>,
) {
    ui.add_space(8.0);
    let w = ui.available_width();
    ui.painter().hline(
        ui.cursor().left()..=ui.cursor().left() + w,
        ui.cursor().top(),
        Stroke::new(1.0, style::BORDER),
    );
    ui.add_space(6.0);
    kit::section(ui, "Quiz leaderboard", true);
    let Some(rows) = &board.rows else {
        kit::none(ui, "Loading…");
        return;
    };
    if rows.is_empty() {
        kit::none(ui, "No points yet: the first right guess scores.");
    }
    let row = |ui: &mut egui::Ui, rank: &str, name: &str, what: &str, me: bool| {
        let (r, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
        if me {
            ui.painter().rect_filled(r, 6.0, style::ACCENT_SOFT);
            ui.painter()
                .rect_stroke(r, 6.0, Stroke::new(1.0, style::ACCENT), StrokeKind::Inside);
        }
        let f = font(12.5, Weight::Regular);
        if !rank.is_empty() {
            ui.painter().text(
                pos2(r.left() + 24.0, r.center().y),
                Align2::RIGHT_CENTER,
                rank,
                f.clone(),
                style::FAINT,
            );
        }
        ui.painter().text(
            pos2(r.left() + 32.0, r.center().y),
            Align2::LEFT_CENTER,
            name,
            font(12.5, Weight::Semibold),
            style::TEXT,
        );
        ui.painter().text(
            pos2(r.right() - 4.0, r.center().y),
            Align2::RIGHT_CENTER,
            what,
            font(12.0, Weight::Regular),
            style::DIM,
        );
    };
    for r in rows {
        row(ui, &r.rank, &r.name, &r.what, r.me);
    }
    if let Some(you) = &board.you {
        row(ui, "", you, "", true);
    }
    if board.reset
        && kit::confirm(
            ui,
            armed,
            "reset-board",
            "Reset the leaderboard",
            "Reset everyone’s points?",
            false,
        )
    {
        actions.push(Action::Live(LiveAction::Command(CommandRequest::new(
            ChannelAction::ResetQuizLeaderboard,
            Vec::new(),
            Route::Composer,
        ))));
    }
}
