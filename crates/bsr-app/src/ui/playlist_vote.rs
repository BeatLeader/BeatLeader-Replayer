use std::sync::Arc;

use bsr_shell_library::playlist::vote::{
    PickBox, Tally, VoteControl, END_CONFIRM, END_VOTE, END_VOTE_TITLE, KEEP_IT, TAKE_BACK,
    VOTES_FINAL,
};
use egui::{pos2, vec2, Color32, FontId, Galley, Id, Rect, Sense, Stroke, StrokeKind};

use super::icons::Icon;
use super::style::{self, font, rgba, Weight};
use super::widgets;
use super::{Action, Ui};
use crate::app::playlist_edit::PlaylistEdit;
use crate::app::playlist_vote::VoteUi;

const PURPLE: Color32 = Color32::from_rgb(155, 109, 255);
const DANGER: Color32 = Color32::from_rgb(0xff, 0x8a, 0x8a);
pub(super) const PICK_BOX: f32 = 16.0;
pub(super) const TALLY_H: f32 = 16.0;

/// Places parts left to right, wrapping at `right`.
struct Flow {
    left: f32,
    right: f32,
    x: f32,
    y: f32,
    line: f32,
    started: bool,
}

impl Flow {
    fn new(left: f32, right: f32, y: f32) -> Flow {
        Flow {
            left,
            right,
            x: left,
            y,
            line: 0.0,
            started: false,
        }
    }

    fn place(&mut self, size: egui::Vec2) -> Rect {
        if self.started && self.x + size.x > self.right {
            self.x = self.left;
            self.y += self.line + 4.0;
            self.line = 0.0;
        }
        let r = Rect::from_min_size(pos2(self.x, self.y), size);
        self.x += size.x + 10.0;
        self.line = self.line.max(size.y);
        self.started = true;
        r
    }

    fn bottom(&self) -> f32 {
        self.y + self.line
    }
}

#[derive(Clone, Copy)]
enum Press {
    TakeBack,
    End,
    Confirm,
    Keep,
}

enum Part {
    Text(Arc<Galley>),
    Button(Arc<Galley>, bool),
    Link(Arc<Galley>, Press, bool, bool),
}

fn galley(ui: &egui::Ui, text: &str, f: FontId, color: Color32, width: f32) -> Arc<Galley> {
    ui.painter().layout(text.to_owned(), f, color, width)
}

impl Ui {
    /// The vote box under the map options; returns its height with its margin.
    pub(super) fn playlist_vote_box(
        &mut self,
        ui: &egui::Ui,
        panel: Rect,
        top: f32,
        vote: &VoteUi,
        actions: &mut Vec<Action>,
    ) -> f32 {
        let outer = (panel.left() + 8.0, panel.right() - 8.0);
        let (left, right) = (outer.0 + 11.0, outer.1 - 11.0);
        let inner = right - left;
        let mut y = top + 6.0 + 9.0;
        let question = galley(
            ui,
            &vote.vote_box.question,
            font(13.0, Weight::Semibold),
            style::TEXT,
            inner - 19.0,
        );
        let head = (y, question.size().y.max(13.0));
        y += head.1 + 4.0;
        let small = font(11.0, Weight::Regular);
        let mut meta_texts = vec![
            vote.time.clone(),
            vote.vote_box.picks.clone(),
            vote.vote_box.voters.clone(),
        ];
        if vote.vote_box.votes_final {
            meta_texts.push(VOTES_FINAL.into());
        }
        let mut flow = Flow::new(left, right, y);
        let meta: Vec<(Rect, Arc<Galley>)> = meta_texts
            .iter()
            .map(|t| {
                let g = galley(ui, t, small.clone(), style::DIM, f32::INFINITY);
                (flow.place(g.size()), g)
            })
            .collect();
        y = flow.bottom();
        let mut parts: Vec<Part> = Vec::new();
        for control in &vote.vote_box.controls {
            let link = |text: &str, press, danger, enabled| {
                let color = if danger { DANGER } else { style::DIM };
                Part::Link(
                    galley(ui, text, small.clone(), color, f32::INFINITY),
                    press,
                    danger,
                    enabled,
                )
            };
            match control {
                VoteControl::Text(text) => parts.push(Part::Text(galley(
                    ui,
                    text,
                    font(12.0, Weight::Regular),
                    style::TEXT,
                    inner,
                ))),
                VoteControl::Submit { label, enabled } => {
                    let color = if *enabled {
                        Color32::WHITE
                    } else {
                        rgba(255, 255, 255, 0.5)
                    };
                    let g = galley(ui, label, font(12.0, Weight::Regular), color, f32::INFINITY);
                    parts.push(Part::Button(g, *enabled));
                }
                VoteControl::TakeBack { enabled } => {
                    parts.push(link(TAKE_BACK, Press::TakeBack, false, *enabled))
                }
                VoteControl::End if self.playlist_vote_confirm => {
                    parts.push(Part::Text(galley(
                        ui,
                        END_CONFIRM,
                        font(12.0, Weight::Regular),
                        style::TEXT,
                        inner,
                    )));
                    parts.push(link(END_VOTE, Press::Confirm, true, true));
                    parts.push(link(KEEP_IT, Press::Keep, false, true));
                }
                VoteControl::End => parts.push(link(END_VOTE, Press::End, true, true)),
            }
        }
        let mut placed = Vec::new();
        if !parts.is_empty() {
            y += 4.0;
            let mut flow = Flow::new(left, right, y);
            for part in parts {
                let size = match &part {
                    Part::Text(g) | Part::Link(g, ..) => g.size(),
                    Part::Button(g, _) => g.size() + vec2(20.0, 6.0),
                };
                placed.push((flow.place(size), part));
            }
            y = flow.bottom();
        }
        let note = vote.vote_box.note.as_ref().map(|n| {
            let g = galley(ui, n, small.clone(), style::DIM, inner);
            let at = y + 4.0;
            y = at + g.size().y;
            (at, g)
        });
        let bottom = y + 9.0;
        let frame = Rect::from_min_max(pos2(outer.0, top + 6.0), pos2(outer.1, bottom));
        ui.painter()
            .rect_filled(frame, 10.0, rgba(155, 109, 255, 0.08));
        ui.painter().rect_stroke(
            frame,
            10.0,
            Stroke::new(1.0, rgba(155, 109, 255, 0.4)),
            StrokeKind::Inside,
        );
        widgets::probe(ui, || "playlist:vote".into(), frame, None);
        self.icons.paint(
            ui,
            Icon::SquarePollVertical,
            Rect::from_min_size(pos2(left, head.0 + (head.1 - 13.0) / 2.0), vec2(13.0, 13.0)),
            PURPLE,
        );
        ui.painter()
            .galley(pos2(left + 19.0, head.0), question, style::TEXT);
        for (r, g) in meta {
            ui.painter().galley(r.min, g, style::DIM);
        }
        for (k, (r, part)) in placed.into_iter().enumerate() {
            match part {
                Part::Text(g) => ui.painter().galley(r.min, g, style::TEXT),
                Part::Button(g, enabled) => {
                    let sense = if enabled {
                        Sense::CLICK
                    } else {
                        Sense::hover()
                    };
                    let resp = ui.interact(r, Id::unique("playlist-vote-submit"), sense);
                    let fill = match (enabled, resp.hovered()) {
                        (false, _) => rgba(255, 255, 255, 0.1),
                        (true, true) => Color32::from_rgb(171, 131, 255),
                        (true, false) => PURPLE,
                    };
                    ui.painter().rect_filled(r, 7.0, fill);
                    let label = Rect::from_center_size(r.center(), g.size());
                    ui.painter().galley(label.min, g, Color32::WHITE);
                    widgets::probe(ui, || "playlist:voteSubmit".into(), r, Some(enabled));
                    if enabled && resp.clicked() {
                        actions.push(Action::PlaylistEdit(PlaylistEdit::VoteSubmit));
                    }
                }
                Part::Link(g, press, danger, enabled) => {
                    let sense = if enabled {
                        Sense::CLICK
                    } else {
                        Sense::hover()
                    };
                    let mut resp = ui.interact(r, Id::unique("playlist-vote-link").with(k), sense);
                    if matches!(press, Press::End) {
                        resp = resp.on_hover_text(END_VOTE_TITLE);
                    }
                    let color = match (danger, enabled) {
                        (_, false) => rgba(255, 255, 255, 0.3),
                        (true, true) => DANGER,
                        (false, true) => style::DIM,
                    };
                    ui.painter().galley(r.min, g, color);
                    ui.painter().line_segment(
                        [
                            pos2(r.left(), r.bottom() - 1.0),
                            pos2(r.right(), r.bottom() - 1.0),
                        ],
                        Stroke::new(1.0, color),
                    );
                    let name = match press {
                        Press::TakeBack => "takeBack",
                        Press::End => "end",
                        Press::Confirm => "endConfirm",
                        Press::Keep => "keep",
                    };
                    widgets::probe(ui, || format!("playlist:vote:{name}"), r, Some(enabled));
                    if !(enabled && resp.clicked()) {
                        continue;
                    }
                    match press {
                        Press::TakeBack => {
                            actions.push(Action::PlaylistEdit(PlaylistEdit::VoteTakeBack))
                        }
                        Press::End => self.playlist_vote_confirm = true,
                        Press::Confirm => {
                            self.playlist_vote_confirm = false;
                            actions.push(Action::PlaylistEdit(PlaylistEdit::VoteEnd));
                        }
                        Press::Keep => self.playlist_vote_confirm = false,
                    }
                }
            }
        }
        if let Some((at, g)) = note {
            ui.painter().galley(pos2(left, at), g, style::DIM);
        }
        bottom - top
    }

    /// A row's pick box at `rect`.
    pub(super) fn playlist_pick_box(
        &mut self,
        ui: &egui::Ui,
        rect: Rect,
        row: usize,
        option: i64,
        pick: &PickBox,
        actions: &mut Vec<Action>,
    ) {
        let sense = if pick.enabled {
            Sense::CLICK
        } else {
            Sense::hover()
        };
        let mut resp = ui.interact(rect, Id::unique("playlist-vote-pick").with(row), sense);
        if !pick.title.is_empty() {
            resp = resp.on_hover_text(&pick.title);
        }
        let alpha = if pick.ghost { 0.3 } else { 1.0 };
        let radius = if pick.single { PICK_BOX / 2.0 } else { 4.0 };
        let (fill, border) = if pick.on {
            (PURPLE, PURPLE)
        } else {
            (Color32::TRANSPARENT, rgba(255, 255, 255, 0.5))
        };
        ui.painter()
            .rect_filled(rect, radius, fill.gamma_multiply(alpha));
        ui.painter().rect_stroke(
            rect,
            radius,
            Stroke::new(2.0, border.gamma_multiply(alpha)),
            StrokeKind::Inside,
        );
        if pick.on {
            self.icons.paint(
                ui,
                Icon::Check,
                Rect::from_center_size(rect.center(), vec2(10.0, 10.0)),
                Color32::WHITE.gamma_multiply(alpha),
            );
        }
        widgets::probe(
            ui,
            || format!("playlist:votePick:{row}"),
            rect,
            Some(pick.on),
        );
        if pick.enabled && resp.clicked() {
            actions.push(Action::PlaylistEdit(PlaylistEdit::VotePick(option)));
        }
    }

    /// A row's tally line: the bar, the votes, the share of voters.
    pub(super) fn playlist_tally(&self, ui: &egui::Ui, rect: Rect, row: usize, tally: &Tally) {
        let f = font(11.0, Weight::Regular);
        let votes = galley(
            ui,
            &tally.votes.to_string(),
            font(11.0, Weight::Bold),
            Color32::WHITE,
            f32::INFINITY,
        );
        let percent = galley(
            ui,
            &format!("{}%", tally.percent),
            f,
            style::DIM,
            f32::INFINITY,
        );
        let text_w = votes.size().x + 6.0 + percent.size().x;
        let bar = Rect::from_min_max(
            pos2(rect.left(), rect.center().y - 1.5),
            pos2(rect.right() - text_w - 6.0, rect.center().y + 1.5),
        );
        ui.painter().rect_filled(bar, 2.0, rgba(255, 255, 255, 0.1));
        let fill = bar.width() * (tally.percent as f32 / 100.0).clamp(0.0, 1.0);
        ui.painter().rect_filled(
            Rect::from_min_size(bar.min, vec2(fill, bar.height())),
            2.0,
            PURPLE,
        );
        let vx = bar.right() + 6.0;
        ui.painter().galley(
            pos2(vx, rect.center().y - votes.size().y / 2.0),
            votes.clone(),
            Color32::WHITE,
        );
        ui.painter().galley(
            pos2(
                vx + votes.size().x + 6.0,
                rect.center().y - percent.size().y / 2.0,
            ),
            percent,
            style::DIM,
        );
        let _ = ui
            .interact(
                rect,
                Id::unique("playlist-vote-tally").with(row),
                Sense::hover(),
            )
            .on_hover_text(&tally.title);
        widgets::probe(ui, || format!("playlist:tally:{row}"), rect, None);
    }
}
