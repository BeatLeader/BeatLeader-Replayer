//! The playlist's panel (web/playlist.js) and the "Add to playlist" picker (the app's own playlists and a new one),
//! opened from the context menu, a right click on a leaderboard row or a My maps card.

use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind};

use super::style::{self, font, rgba, Weight};
use super::widgets::{self, ellipsize, glass, hint, pill, text_width};
use super::{difficulty_color, difficulty_name, Action, AddTarget, Ui, View};
use crate::app::playlist_app::PlaylistView;

const PANEL_W: f32 = 340.0;
const ROW_H: f32 = 46.0;

impl Ui {
    /// The playlist's panel at the window's right: collapsed it slides out but its tab, which stays on the window's edge;
    /// with the controls hidden (`hidden`: 1 - their visibility) it goes entirely.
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
        // translateX(100% + gutter) collapsed, (100% + 60px) hidden.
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
        // The collapse tab on the panel's left edge, over the panel's border where they meet.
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
                // Collapsed, the chevron turns to point back in.
                let color = if resp.hovered() {
                    Color32::WHITE
                } else {
                    style::DIM
                };
                self.icons.paint_rotated(
                    ui,
                    "chevron-right",
                    Rect::from_center_size(tab.center(), vec2(14.0, 14.0)),
                    color,
                    std::f32::consts::PI * c,
                );
                widgets::probe(ui, || "playlist:toggle".into(), tab, Some(collapsed));
                if resp.clicked() {
                    actions.push(Action::Set(
                        "playlistCollapsed".into(),
                        bsr_shell::json::Json::Bool(!collapsed),
                    ));
                }
            });
        // Not constrained to the window: it slides out past its right edge.
        egui::Area::new(Id::unique("playlist-panel")).fixed_pos(rect.min).constrain(false).order(egui::Order::Middle).show(ui.ctx(), |ui| {
            let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
            glass(ui, rect, style::RADIUS, style::PANEL);
            widgets::probe(ui, || "playlist:panel".into(), rect, Some(collapsed));
            let x = rect.left() + 14.0;
            let w = rect.width() - 28.0;
            let mut y = rect.top() + 12.0;
            let tf = font(15.0, Weight::Semibold);
            let title = if p.title.is_empty() { "Playlist" } else { p.title.as_str() };
            ui.painter().text(pos2(x, y), Align2::LEFT_TOP, ellipsize(ui, title, &tf, w - 30.0), tf, style::TEXT);
            let close = Rect::from_min_size(pos2(rect.right() - 36.0, rect.top() + 8.0), vec2(26.0, 26.0));
            let cr = ui.interact(close, Id::unique("playlist-close"), Sense::CLICK).on_hover_text("Close the playlist");
            self.icons.paint(ui, "xmark", Rect::from_center_size(close.center(), vec2(12.0, 12.0)), if cr.hovered() { style::TEXT } else { style::DIM });
            widgets::probe(ui, || "playlist:close".into(), close, None);
            if cr.clicked() {
                actions.push(Action::PlaylistClose);
            }
            y += 22.0;
            let sub = [p.author.clone(), format!("{} item{}", p.items.len(), if p.items.len() == 1 { "" } else { "s" }), if p.own { "yours".into() } else { String::new() }].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
            ui.painter().text(pos2(x, y), Align2::LEFT_TOP, sub, font(12.0, Weight::Regular), style::DIM);
            y += 18.0;
            if !p.description.is_empty() {
                let d: String = p.description.chars().take(160).collect();
                y += hint(ui, pos2(x, y), w, &d, style::FAINT) + 4.0;
            }
            if !p.status.is_empty() {
                y += hint(ui, pos2(x, y), w, &p.status, if p.error { Color32::from_rgb(0xff, 0x8a, 0x8a) } else { style::DIM }) + 4.0;
                widgets::probe(ui, || "playlist:status".into(), Rect::from_min_size(pos2(x, y - 14.0), vec2(w, 14.0)), Some(p.error));
            }
            let f = font(12.5, Weight::Regular);
            let pw = text_width(ui, "Previous", &f) + 24.0;
            let prev = Rect::from_min_size(pos2(x, y + 2.0), vec2(pw, 26.0));
            if pill(ui, prev, Id::unique("playlist-prev"), "Previous", false, 12.5).on_hover_text("Previous (Shift+P)").clicked() && p.can_prev {
                actions.push(Action::PlaylistStep(-1));
            }
            widgets::probe(ui, || "playlist:prev".into(), prev, Some(p.can_prev));
            let nw = text_width(ui, "Next", &f) + 24.0;
            let next = Rect::from_min_size(pos2(prev.right() + 6.0, y + 2.0), vec2(nw, 26.0));
            if pill(ui, next, Id::unique("playlist-next"), "Next", p.countdown.is_some(), 12.5).on_hover_text("Next (Shift+N)").clicked() && p.can_next {
                actions.push(Action::PlaylistStep(1));
            }
            widgets::probe(ui, || "playlist:next".into(), next, Some(p.can_next));
            if let Some(n) = p.countdown {
                ui.painter().text(pos2(next.right() + 10.0, next.center().y), Align2::LEFT_CENTER, format!("Next in {n}s"), font(12.0, Weight::Semibold), style::ACCENT);
                widgets::probe(ui, || "playlist:countdown".into(), Rect::from_min_size(pos2(next.right() + 10.0, next.top()), vec2(80.0, 26.0)), None);
            }
            y += 36.0;
            // A map playlist's difficulties (playlist.js DIFFICULTY_MODES).
            if p.maps {
                const MODES: [(&str, &str); 3] = [("top", "Top difficulty"), ("playlist", "Playlist difficulties"), ("all", "All difficulties")];
                let options: Vec<String> = MODES.iter().map(|m| m.1.to_owned()).collect();
                let sr = Rect::from_min_size(pos2(x, y), vec2(w.min(220.0), 26.0));
                let _ = ui.interact(sr, Id::unique("playlist-difficulties-tip"), Sense::hover()).on_hover_text("Which difficulties of each map to watch: its hardest, the ones the playlist picked, or every one");
                widgets::probe(ui, || format!("playlist:difficulties:{}", p.difficulties), sr, None);
                if let Some(i) = super::hsv::dropdown(&mut self.hsv.open_select, ui, sr, "playlistDifficulties", &options, MODES.iter().position(|m| m.0 == p.difficulties), true) {
                    actions.push(Action::Set("playlistDifficulties".into(), bsr_shell::json::Json::str(MODES[i].0)));
                }
                y += 34.0;
            }
            let list = Rect::from_min_max(pos2(rect.left() + 6.0, y), pos2(rect.right() - 6.0, rect.bottom() - 8.0));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
            egui::ScrollArea::vertical().id_salt("playlist-items").max_height(list.height()).auto_shrink([false, false]).show(&mut child, |ui| {
                let (area, _) = ui.allocate_exact_size(vec2(list.width() - 8.0, p.items.len() as f32 * ROW_H), Sense::hover());
                for (i, it) in p.items.iter().enumerate() {
                    let r = Rect::from_min_size(pos2(area.left(), area.top() + i as f32 * ROW_H), vec2(area.width(), ROW_H - 2.0));
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    let current = p.current.as_ref().is_some_and(|c| c.0 == i);
                    let resp = ui.interact(r, Id::unique("playlist-row").with(i), Sense::CLICK);
                    ui.painter().rect_filled(r, 10.0, if current { style::ACCENT_SOFT } else if resp.hovered() { rgba(255, 255, 255, 0.07) } else { Color32::TRANSPARENT });
                    widgets::probe(ui, || format!("playlist:item:{i}"), r, Some(current));
                    ui.painter().text(pos2(r.left() + 8.0, r.center().y), Align2::LEFT_CENTER, (i + 1).to_string(), font(11.0, Weight::Semibold), style::FAINT);
                    let tx = r.left() + 30.0;
                    let right = r.right() - if p.own { 30.0 } else { 8.0 };
                    let song = if it.hidden { "This replay is private or was deleted".to_owned() } else if it.song.is_empty() { it.hash.clone() } else { it.song.clone() };
                    let sf = font(13.0, Weight::Semibold);
                    ui.painter().text(pos2(tx, r.top() + 13.0), Align2::LEFT_CENTER, ellipsize(ui, &song, &sf, right - tx), sf, if it.hidden { style::FAINT } else { style::TEXT });
                    // The difficulty chips (a map item's entries, else its named difficulties), then the player / mapper.
                    let mut cx = tx;
                    let cy = r.top() + 32.0;
                    let chips: Vec<(String, String, Option<String>, bool)> = match &it.entries {
                        Some(es) => es.iter().map(|e| (e.difficulty.clone(), e.mode.clone(), Some(format!("{}/{}", e.difficulty, e.mode)), e.playable())).collect(),
                        None => it.difficulties.iter().map(|(d, m)| (d.clone(), m.clone(), None, true)).collect(),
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
                        let on = current && key.is_some() && p.current.as_ref().and_then(|c| c.1.clone()) == *key;
                        let col = if *playable { difficulty_color(d) } else { rgba(255, 255, 255, 0.15) };
                        ui.painter().rect_filled(br, 5.0, col);
                        if on {
                            ui.painter().rect_stroke(br.expand(1.5), 6.0, Stroke::new(1.5, Color32::WHITE), StrokeKind::Outside);
                        }
                        ui.painter().text(br.center(), Align2::CENTER_CENTER, &name, bf.clone(), Color32::WHITE);
                        if let Some(k) = key {
                            let cr = ui.interact(br, Id::unique("playlist-chip").with(i).with(k.as_str()), Sense::CLICK).on_hover_text(if *playable { "Watch this difficulty" } else { "No score to watch" });
                            widgets::probe(ui, || format!("playlist:chip:{i}:{k}"), br, Some(on));
                            if cr.clicked() && *playable {
                                actions.push(Action::PlaylistPlay(i, Some(k.clone())));
                            }
                        }
                        cx = br.right() + 4.0;
                    }
                    let player = it.entries.as_ref().and_then(|es| {
                        let e = p.current.as_ref().filter(|c| c.0 == i).and_then(|c| c.1.as_ref()).and_then(|k| es.iter().find(|e| format!("{}/{}", e.difficulty, e.mode) == *k)).or_else(|| es.iter().find(|e| e.playable()))?;
                        Some(format!("{}{}", e.player, e.accuracy.map_or(String::new(), |a| format!(" · {:.2}%", a * 100.0))))
                    });
                    let tail = player.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| it.sub.clone());
                    if !tail.is_empty() && cx < right - 20.0 {
                        let lf = font(11.0, Weight::Regular);
                        ui.painter().text(pos2(cx + 4.0, cy), Align2::LEFT_CENTER, ellipsize(ui, &tail, &lf, right - cx - 4.0), lf, style::DIM);
                    }
                    if p.own {
                        let tr = Rect::from_center_size(pos2(r.right() - 15.0, r.center().y), vec2(22.0, 22.0));
                        let t = ui.interact(tr, Id::unique("playlist-remove").with(i), Sense::CLICK).on_hover_text("Remove from the playlist");
                        self.icons.paint(ui, "trash-can", Rect::from_center_size(tr.center(), vec2(12.0, 12.0)), if t.hovered() { style::TEXT } else { style::FAINT });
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

    /// The "Add to playlist" picker: the app's own playlists (a click adds), a new one by its name.
    pub(super) fn playlist_picker(
        &mut self,
        ui: &mut egui::Ui,
        screen: Rect,
        view: &View,
        actions: &mut Vec<Action>,
    ) {
        let Some((target, folder)) = self.picker.clone() else {
            return;
        };
        let own = view
            .own_playlists
            .as_ref()
            .map(|o| o.list.clone())
            .unwrap_or_default();
        let w = 360.0;
        let h = 150.0 + own.len().min(8) as f32 * 32.0;
        let rect = Rect::from_center_size(screen.center(), vec2(w, h));
        let mut close = false;
        egui::Area::new(Id::unique("playlist-picker"))
            .fixed_pos(rect.min)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::CLICK);
                glass(ui, rect, style::RADIUS, style::PANEL);
                widgets::probe(ui, || "picker:panel".into(), rect, None);
                let x = rect.left() + 16.0;
                let mut y = rect.top() + 14.0;
                ui.painter().text(
                    pos2(x, y),
                    Align2::LEFT_TOP,
                    "Add to playlist",
                    font(15.0, Weight::Semibold),
                    style::TEXT,
                );
                y += 22.0;
                let what = match (&target, &folder) {
                    (Some(t), _) => format!(
                        "{}{}{}",
                        if t.song.is_empty() { &t.hash } else { &t.song },
                        if t.difficulty.is_empty() {
                            String::new()
                        } else {
                            format!(" · {}", difficulty_name(&t.difficulty))
                        },
                        if t.score.is_some() {
                            " · this replay"
                        } else {
                            ""
                        }
                    ),
                    (None, Some(d)) => d
                        .file_name()
                        .map(|f| f.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    _ => String::new(),
                };
                let f = font(12.0, Weight::Regular);
                ui.painter().text(
                    pos2(x, y),
                    Align2::LEFT_TOP,
                    ellipsize(ui, &what, &f, w - 32.0),
                    f,
                    style::DIM,
                );
                y += 22.0;
                let mut add = |file: Option<std::path::PathBuf>, new: Option<String>| {
                    match (&target, &folder) {
                        (Some(t), _) => actions.push(Action::PlaylistAdd {
                            file,
                            new,
                            target: t.clone(),
                        }),
                        (None, Some(d)) => actions.push(Action::PlaylistAddFolder {
                            file,
                            new,
                            dir: d.clone(),
                        }),
                        _ => {}
                    }
                    close = true;
                };
                for (k, (path, title, n)) in own.iter().take(8).enumerate() {
                    let r = Rect::from_min_size(pos2(x - 4.0, y), vec2(w - 24.0, 30.0));
                    let resp = ui.interact(r, Id::unique("picker-item").with(k), Sense::CLICK);
                    ui.painter().rect_filled(
                        r,
                        8.0,
                        if resp.hovered() {
                            rgba(255, 255, 255, 0.1)
                        } else {
                            rgba(255, 255, 255, 0.04)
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
                        format!("{n}"),
                        font(11.0, Weight::Regular),
                        style::FAINT,
                    );
                    widgets::probe(ui, || format!("picker:item:{k}"), r, None);
                    if resp.clicked() {
                        add(Some(path.clone()), None);
                    }
                    y += 32.0;
                }
                y += 4.0;
                let fr = Rect::from_min_size(pos2(x, y), vec2(w - 32.0 - 90.0, 28.0));
                let te = egui::TextEdit::singleline(&mut self.picker_name)
                    .id(Id::unique("picker-name"))
                    .font(font(13.0, Weight::Regular))
                    .hint_text("A new playlist's name");
                let resp = ui.put(fr, te);
                widgets::probe(ui, || "picker:name".into(), fr, None);
                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let cb = Rect::from_min_size(pos2(fr.right() + 8.0, y), vec2(82.0, 28.0));
                widgets::probe(ui, || "picker:create".into(), cb, None);
                if (pill(ui, cb, Id::unique("picker-create"), "Create", true, 12.5).clicked()
                    || enter)
                    && !self.picker_name.trim().is_empty()
                {
                    let n = self.picker_name.trim().to_owned();
                    add(None, Some(n));
                }
                y += 38.0;
                let cancel =
                    Rect::from_min_size(pos2(rect.right() - 16.0 - 80.0, y), vec2(80.0, 26.0));
                widgets::probe(ui, || "picker:cancel".into(), cancel, None);
                if pill(
                    ui,
                    cancel,
                    Id::unique("picker-cancel"),
                    "Cancel",
                    false,
                    12.5,
                )
                .clicked()
                {
                    close = true;
                }
            });
        if close {
            self.picker = None;
            self.picker_name.clear();
        }
    }

    /// The Files tab's Playlists section: the app's own (a click opens one), a .bplist file, an id or link.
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
            "folder-open",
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

/// The picker's target for a leaderboard row: the shown map with the row's score.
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
