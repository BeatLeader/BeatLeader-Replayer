use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind};

use super::difficulty::{difficulty_color, difficulty_name};
use super::icons::Icon;
use super::playlist_vote::{PICK_BOX, TALLY_H};
use super::style::{self, font, rgba, Weight};
use super::widgets::{self, ellipsize, glass, hint, pill, text_width};
use super::{Action, AddTarget, Ui, View};
use crate::app::playlist::PlaylistView;
use crate::app::playlist_vote::RowVote;

const PANEL_W: f32 = 340.0;
const ROW_H: f32 = 46.0;

impl Ui {
    pub(super) fn playlist_panel(
        &mut self,
        ui: &egui::Ui,
        screen: Rect,
        p: &PlaylistView,
        collapsed: bool,
        hidden: f32,
        actions: &mut Vec<Action>,
    ) {
        let top = screen.top() + 56.0;
        let bottom = screen.bottom() - style::BAR_H - 24.0;
        let c = widgets::ease(widgets::anim(
            ui.ctx(),
            Id::unique("playlist-collapse"),
            collapsed,
            0.45,
        ));
        let mut dx = (PANEL_W + style::GUTTER) * c;
        dx += (PANEL_W + 60.0 - dx) * hidden.clamp(0.0, 1.0);
        if dx >= PANEL_W + 59.5 {
            return;
        }
        let rect = Rect::from_min_max(
            pos2(screen.right() - style::GUTTER - PANEL_W, top),
            pos2(screen.right() - style::GUTTER, bottom.max(top + 160.0)),
        )
        .translate(vec2(dx, 0.0));
        let tab = Rect::from_min_size(
            pos2(rect.left() - 28.0 + 1.0, rect.center().y - 28.0),
            vec2(28.0, 56.0),
        );
        egui::Area::new(Id::unique("playlist-toggle"))
            .fixed_pos(tab.min)
            .constrain(false)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                let (tab, resp) = ui.allocate_exact_size(tab.size(), Sense::CLICK);
                let resp = resp.on_hover_text(if collapsed {
                    "Show playlist"
                } else {
                    "Hide playlist"
                });
                // box-shadow: -10px 8px 18px -6px (egui's spread is unsigned: none).
                let shadow = egui::epaint::Shadow {
                    offset: [-10, 8],
                    blur: 18,
                    spread: 0,
                    color: rgba(0, 0, 0, 0.3),
                };
                let corners = egui::CornerRadius {
                    nw: style::RADIUS as u8,
                    sw: style::RADIUS as u8,
                    ne: 0,
                    se: 0,
                };
                ui.painter().add(shadow.as_shape(tab, corners));
                super::glass::add(ui, tab, style::RADIUS, style::PANEL);
                ui.painter().rect_filled(tab, corners, style::PANEL);
                ui.painter().rect_stroke(
                    tab,
                    corners,
                    Stroke::new(1.0, style::BORDER),
                    StrokeKind::Inside,
                );
                let color = if resp.hovered() {
                    Color32::WHITE
                } else {
                    style::DIM
                };
                self.icons.paint_rotated(
                    ui,
                    Icon::ChevronRight,
                    Rect::from_center_size(tab.center(), vec2(14.0, 14.0)),
                    color,
                    std::f32::consts::PI * c,
                );
                widgets::probe(ui, || "playlist:toggle".into(), tab, Some(collapsed));
                if resp.clicked() {
                    actions.push(Action::Set(
                        "playlistCollapsed".into(),
                        bsr_shell_core::json::Json::Bool(!collapsed),
                    ));
                }
            });
        egui::Area::new(Id::unique("playlist-panel"))
            .fixed_pos(rect.min)
            .constrain(false)
            .order(egui::Order::Middle)
            .show(ui.ctx(), |ui| {
                let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
                glass(ui, rect, style::RADIUS, style::PANEL);
                widgets::probe(ui, || "playlist:panel".into(), rect, Some(collapsed));
                let x = rect.left() + 14.0;
                let w = rect.width() - 28.0;
                let mut y = self.playlist_head(ui, rect, p, actions);
                if !p.status.is_empty() {
                    y += hint(
                        ui,
                        pos2(x, y),
                        w,
                        &p.status,
                        if p.error {
                            Color32::from_rgb(0xff, 0x8a, 0x8a)
                        } else {
                            style::DIM
                        },
                    ) + 4.0;
                    widgets::probe(
                        ui,
                        || "playlist:status".into(),
                        Rect::from_min_size(pos2(x, y - 14.0), vec2(w, 14.0)),
                        Some(p.error),
                    );
                }
                let f = font(12.5, Weight::Regular);
                let pw = text_width(ui, "Previous", &f) + 24.0;
                let prev = Rect::from_min_size(pos2(x, y + 2.0), vec2(pw, 26.0));
                if pill(
                    ui,
                    prev,
                    Id::unique("playlist-prev"),
                    "Previous",
                    false,
                    12.5,
                )
                .on_hover_text("Previous (Shift+P)")
                .clicked()
                    && p.can_prev
                {
                    actions.push(Action::PlaylistStep(-1));
                }
                widgets::probe(ui, || "playlist:prev".into(), prev, Some(p.can_prev));
                let nw = text_width(ui, "Next", &f) + 24.0;
                let next = Rect::from_min_size(pos2(prev.right() + 6.0, y + 2.0), vec2(nw, 26.0));
                if pill(
                    ui,
                    next,
                    Id::unique("playlist-next"),
                    "Next",
                    p.countdown.is_some(),
                    12.5,
                )
                .on_hover_text("Next (Shift+N)")
                .clicked()
                    && p.can_next
                {
                    actions.push(Action::PlaylistStep(1));
                }
                widgets::probe(ui, || "playlist:next".into(), next, Some(p.can_next));
                if let Some(n) = p.countdown {
                    ui.painter().text(
                        pos2(next.right() + 10.0, next.center().y),
                        Align2::LEFT_CENTER,
                        format!("Next in {n}s"),
                        font(12.0, Weight::Semibold),
                        style::ACCENT,
                    );
                    widgets::probe(
                        ui,
                        || "playlist:countdown".into(),
                        Rect::from_min_size(
                            pos2(next.right() + 10.0, next.top()),
                            vec2(80.0, 26.0),
                        ),
                        None,
                    );
                }
                y += 36.0;
                if p.maps {
                    y = self.playlist_map_options(ui, x, y, w, p, actions);
                }
                if let Some(vote) = &p.vote {
                    y += self.playlist_vote_box(ui, rect, y, vote, actions) + 4.0;
                }
                let row_votes: Vec<Option<RowVote>> = (0..p.items.len())
                    .map(|i| {
                        p.vote
                            .as_ref()
                            .and_then(|v| v.rows.get(i).cloned().flatten())
                    })
                    .collect();
                let heights: Vec<f32> = row_votes
                    .iter()
                    .map(|v| {
                        ROW_H
                            + if v.as_ref().is_some_and(|v| v.tally.is_some()) {
                                TALLY_H
                            } else {
                                0.0
                            }
                    })
                    .collect();
                let list = Rect::from_min_max(
                    pos2(rect.left() + 6.0, y),
                    pos2(rect.right() - 6.0, rect.bottom() - 8.0),
                );
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
                egui::ScrollArea::vertical()
                    .id_salt("playlist-items")
                    .max_height(list.height())
                    .auto_shrink([false, false])
                    .show(&mut child, |ui| {
                        let (area, _) = ui.allocate_exact_size(
                            vec2(list.width() - 8.0, heights.iter().sum()),
                            Sense::hover(),
                        );
                        let mut top = area.top();
                        for (i, it) in p.items.iter().enumerate() {
                            let r = Rect::from_min_size(
                                pos2(area.left(), top),
                                vec2(area.width(), heights[i] - 2.0),
                            );
                            top += heights[i];
                            if !ui.is_rect_visible(r) {
                                continue;
                            }
                            let current = p.current.as_ref().is_some_and(|c| c.0 == i);
                            let resp =
                                ui.interact(r, Id::unique("playlist-row").with(i), Sense::CLICK);
                            ui.painter().rect_filled(
                                r,
                                10.0,
                                if current {
                                    style::ACCENT_SOFT
                                } else if resp.hovered() {
                                    rgba(255, 255, 255, 0.07)
                                } else {
                                    Color32::TRANSPARENT
                                },
                            );
                            widgets::probe(ui, || format!("playlist:item:{i}"), r, Some(current));
                            ui.painter().text(
                                pos2(r.left() + 8.0, r.top() + ROW_H / 2.0 - 1.0),
                                Align2::LEFT_CENTER,
                                (i + 1).to_string(),
                                font(11.0, Weight::Semibold),
                                style::FAINT,
                            );
                            let mut tx = r.left() + 30.0;
                            if let Some(vote) = &row_votes[i] {
                                if let Some(pick) = &vote.pick {
                                    let pr = Rect::from_min_size(
                                        pos2(tx, r.top() + 13.0 - PICK_BOX / 2.0),
                                        vec2(PICK_BOX, PICK_BOX),
                                    );
                                    self.playlist_pick_box(ui, pr, i, vote.option, pick, actions);
                                    tx += PICK_BOX + 8.0;
                                }
                            }
                            let right = r.right() - if p.own { 30.0 } else { 8.0 };
                            let song = if it.hidden {
                                "This replay is private or was deleted".to_owned()
                            } else if it.song.is_empty() {
                                it.hash.clone()
                            } else {
                                it.song.clone()
                            };
                            let sf = font(13.0, Weight::Semibold);
                            ui.painter().text(
                                pos2(tx, r.top() + 13.0),
                                Align2::LEFT_CENTER,
                                ellipsize(ui, &song, &sf, right - tx),
                                sf,
                                if it.hidden { style::FAINT } else { style::TEXT },
                            );
                            let mut cx = tx;
                            let cy = r.top() + 32.0;
                            let chips: Vec<(String, String, Option<String>, bool)> =
                                match &it.entries {
                                    Some(es) => es
                                        .iter()
                                        .map(|e| {
                                            (
                                                e.difficulty.clone(),
                                                e.mode.clone(),
                                                Some(format!("{}/{}", e.difficulty, e.mode)),
                                                e.playable(),
                                            )
                                        })
                                        .collect(),
                                    None => it
                                        .difficulties
                                        .iter()
                                        .map(|(d, m)| (d.clone(), m.clone(), None, true))
                                        .collect(),
                                };
                            let bf = font(10.0, Weight::Bold);
                            for (d, _m, key, playable) in &chips {
                                if d.is_empty() {
                                    continue;
                                }
                                let name = difficulty_name(d);
                                let bw = text_width(ui, &name, &bf) + 10.0;
                                if cx + bw > right {
                                    break;
                                }
                                let br = Rect::from_min_size(pos2(cx, cy - 8.0), vec2(bw, 16.0));
                                let on = current
                                    && key.is_some()
                                    && p.current.as_ref().and_then(|c| c.1.clone()) == *key;
                                let col = if *playable {
                                    difficulty_color(d)
                                } else {
                                    rgba(255, 255, 255, 0.15)
                                };
                                ui.painter().rect_filled(br, 5.0, col);
                                if on {
                                    ui.painter().rect_stroke(
                                        br.expand(1.5),
                                        6.0,
                                        Stroke::new(1.5, Color32::WHITE),
                                        StrokeKind::Outside,
                                    );
                                }
                                ui.painter().text(
                                    br.center(),
                                    Align2::CENTER_CENTER,
                                    &name,
                                    bf.clone(),
                                    Color32::WHITE,
                                );
                                if let Some(k) = key {
                                    let cr = ui
                                        .interact(
                                            br,
                                            Id::unique("playlist-chip").with(i).with(k.as_str()),
                                            Sense::CLICK,
                                        )
                                        .on_hover_text(if *playable {
                                            "Watch this difficulty"
                                        } else {
                                            "No score to watch"
                                        });
                                    widgets::probe(
                                        ui,
                                        || format!("playlist:chip:{i}:{k}"),
                                        br,
                                        Some(on),
                                    );
                                    if cr.clicked() && *playable {
                                        actions.push(Action::PlaylistPlay(i, Some(k.clone())));
                                    }
                                }
                                cx = br.right() + 4.0;
                            }
                            let player = it.entries.as_ref().and_then(|es| {
                                let e = p
                                    .current
                                    .as_ref()
                                    .filter(|c| c.0 == i)
                                    .and_then(|c| c.1.as_ref())
                                    .and_then(|k| {
                                        es.iter()
                                            .find(|e| format!("{}/{}", e.difficulty, e.mode) == *k)
                                    })
                                    .or_else(|| es.iter().find(|e| e.playable()))?;
                                Some(format!(
                                    "{}{}",
                                    e.player,
                                    e.accuracy
                                        .map_or(String::new(), |a| format!(" · {:.2}%", a * 100.0))
                                ))
                            });
                            let tail = player
                                .filter(|s| !s.trim().is_empty())
                                .unwrap_or_else(|| it.sub.clone());
                            if !tail.is_empty() && cx < right - 20.0 {
                                let lf = font(11.0, Weight::Regular);
                                ui.painter().text(
                                    pos2(cx + 4.0, cy),
                                    Align2::LEFT_CENTER,
                                    ellipsize(ui, &tail, &lf, right - cx - 4.0),
                                    lf,
                                    style::DIM,
                                );
                            }
                            if let Some(tally) =
                                row_votes[i].as_ref().and_then(|v| v.tally.as_ref())
                            {
                                let tr = Rect::from_min_max(
                                    pos2(tx, r.top() + ROW_H - 4.0),
                                    pos2(right, r.top() + ROW_H - 4.0 + TALLY_H),
                                );
                                self.playlist_tally(ui, tr, i, tally);
                            }
                            if p.own {
                                let tr = Rect::from_center_size(
                                    pos2(r.right() - 15.0, r.center().y),
                                    vec2(22.0, 22.0),
                                );
                                let t = ui
                                    .interact(
                                        tr,
                                        Id::unique("playlist-remove").with(i),
                                        Sense::CLICK,
                                    )
                                    .on_hover_text("Remove from the playlist");
                                self.icons.paint(
                                    ui,
                                    Icon::TrashCan,
                                    Rect::from_center_size(tr.center(), vec2(12.0, 12.0)),
                                    if t.hovered() {
                                        style::TEXT
                                    } else {
                                        style::FAINT
                                    },
                                );
                                widgets::probe(ui, || format!("playlist:remove:{i}"), tr, None);
                                if t.clicked() {
                                    actions.push(Action::PlaylistRemove(i));
                                    continue;
                                }
                            }
                            if resp.clicked() && !it.hidden {
                                actions.push(Action::PlaylistPlay(i, None));
                            }
                        }
                    });
            });
    }

    pub(super) fn files_playlists(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        left: f32,
        width: f32,
        view: &View,
        actions: &mut Vec<Action>,
    ) {
        let x = left + 10.0;
        let w = width - 20.0;
        let own = view
            .own_playlists
            .as_ref()
            .map(|o| o.list.clone())
            .unwrap_or_default();
        if own.is_empty() {
            *y += hint(ui, pos2(x, *y), w, "Your playlists show here: add a map or a replay with \"Add to playlist\" (a right click on the scene, a leaderboard row or a My maps card).", style::FAINT) + 6.0;
        }
        for (k, (path, title, n)) in own.iter().enumerate() {
            let r = Rect::from_min_size(pos2(x, *y), vec2(w, 30.0));
            let resp = ui.interact(r, Id::unique("files-playlist").with(k), Sense::CLICK);
            ui.painter().rect_filled(
                r,
                8.0,
                if resp.hovered() {
                    rgba(255, 255, 255, 0.08)
                } else {
                    rgba(255, 255, 255, 0.03)
                },
            );
            ui.painter().text(
                pos2(r.left() + 10.0, r.center().y),
                Align2::LEFT_CENTER,
                title,
                font(13.0, Weight::Regular),
                style::TEXT,
            );
            ui.painter().text(
                pos2(r.right() - 10.0, r.center().y),
                Align2::RIGHT_CENTER,
                format!("{n} item{}", if *n == 1 { "" } else { "s" }),
                font(11.0, Weight::Regular),
                style::FAINT,
            );
            widgets::probe(ui, || format!("files:playlist:{k}"), r, None);
            if resp.clicked() {
                actions.push(Action::PlaylistOpenFile {
                    path: path.clone(),
                    own: true,
                });
            }
            *y += 34.0;
        }
        *y += 4.0;
        let fr = Rect::from_min_size(pos2(x, *y), vec2(w - 90.0, 28.0));
        let te = egui::TextEdit::singleline(&mut self.playlist_link)
            .id(Id::unique("files-playlist-link"))
            .font(font(13.0, Weight::Regular))
            .hint_text("A BeatLeader playlist id or link");
        let resp = ui.put(fr, te);
        widgets::probe(ui, || "files:playlistLink".into(), fr, None);
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let ob = Rect::from_min_size(pos2(fr.right() + 8.0, *y), vec2(82.0, 28.0));
        widgets::probe(ui, || "files:playlistOpen".into(), ob, None);
        if (widgets::activated(&pill(
            ui,
            ob,
            Id::unique("files-playlist-open"),
            "Open",
            false,
            12.5,
        )) || enter)
            && !self.playlist_link.trim().is_empty()
        {
            actions.push(Action::PlaylistOpen(self.playlist_link.trim().to_owned()));
        }
        *y += 36.0;
        let f = font(13.0, Weight::Regular);
        let bw = 12.0 + 14.0 + 7.0 + text_width(ui, "Open .bplist file", &f) + 14.0;
        let br = Rect::from_min_size(pos2(x, *y), vec2(bw, 30.0));
        let r = pill(ui, br, Id::unique("files-bplist"), "", false, 13.0).on_hover_text(
            "A .bplist playlist file (a BeatLeader one by its sync URL, else each map's top score)",
        );
        self.icons.paint(
            ui,
            Icon::FolderOpen,
            Rect::from_min_size(
                pos2(br.left() + 12.0, br.center().y - 7.0),
                vec2(14.0, 14.0),
            ),
            style::TEXT,
        );
        ui.painter().text(
            pos2(br.left() + 12.0 + 14.0 + 7.0, br.center().y),
            Align2::LEFT_CENTER,
            "Open .bplist file",
            f,
            style::TEXT,
        );
        widgets::probe(ui, || "files:bplist".into(), br, None);
        if widgets::activated(&r) {
            actions.push(Action::FileDialog(
                crate::platform::FileDialog::OpenPlaylist,
            ));
        }
        *y += 38.0;
    }
}

pub fn row_target(
    base: Option<&AddTarget>,
    difficulty: &str,
    mode: &str,
    score: &str,
) -> Option<AddTarget> {
    base.map(|b| AddTarget {
        difficulty: difficulty.to_owned(),
        mode: mode.to_owned(),
        score: Some(score.to_owned()),
        ..b.clone()
    })
}
