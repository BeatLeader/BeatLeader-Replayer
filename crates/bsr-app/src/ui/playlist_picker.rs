use std::path::PathBuf;

use bsr_shell_library::playlist::edit::TITLE_MAX_LENGTH;
use bsr_shell_library::playlist::picker::{
    CLOSE_TITLE, CREATE, EMPTY, NEW_PLAYLIST, NOTE_MAX_LENGTH, TITLE_PLACEHOLDER,
};
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense};

use super::difficulty::difficulty_name;
use super::icons::Icon;
use super::style::{self, font, rgba, Weight};
use super::widgets::{self, ellipsize, glass, hint, pill};
use super::{Action, AddTarget, Ui, View};
use crate::app::playlist_picker::{PickerAction, PickerReplay, PickerRow, PickerView};

const W: f32 = 360.0;
const NOTE_H: f32 = 44.0;
const ROW_H: f32 = 48.0;
const ROWS_SHOWN: usize = 5;
const FIELD_H: f32 = 28.0;
const GAP: f32 = 8.0;
const DIVIDER: f32 = 14.0;
const IN: Color32 = Color32::from_rgb(142, 84, 233);
const PURPLE: Color32 = Color32::from_rgb(155, 109, 255);
const ERROR: Color32 = Color32::from_rgb(0xff, 0x8a, 0x8a);

pub(super) type PickerTarget = (Option<AddTarget>, Option<PathBuf>);

fn picker_replay(target: &PickerTarget) -> PickerReplay {
    match &target.0 {
        Some(AddTarget {
            score: Some(score), ..
        }) => PickerReplay::Score(score.clone()),
        Some(_) => PickerReplay::Playing,
        None => PickerReplay::None,
    }
}

fn text_height(ui: &egui::Ui, text: &str, size: f32, width: f32) -> f32 {
    ui.painter()
        .layout(
            text.to_owned(),
            font(size, Weight::Regular),
            style::TEXT,
            width,
        )
        .size()
        .y
}

fn list_height(rows: Option<&Vec<PickerRow>>) -> f32 {
    match rows {
        None => 0.0,
        Some(rows) if rows.is_empty() => 14.0 + 8.0 + GAP,
        Some(rows) => {
            let shown = rows.len().min(ROWS_SHOWN) as f32;
            shown * ROW_H + (shown - 1.0) * 2.0 + GAP
        }
    }
}

impl Ui {
    /// The scene's "Add to playlist" for the playing load (the ui-script's step).
    pub fn open_add_to_playlist(&mut self, target: Option<AddTarget>) {
        if let Some(target) = target {
            self.playlist_picker = Some((Some(target), None));
        }
    }

    /// The dialog opened, got another target or closed: the app's BeatLeader part follows.
    pub(super) fn playlist_picker_follow(&mut self, actions: &mut Vec<Action>) {
        if self.playlist_picker == self.playlist_picker_opened {
            return;
        }
        actions.push(Action::Picker(match &self.playlist_picker {
            Some(target) => PickerAction::Open(picker_replay(target)),
            None => PickerAction::Close,
        }));
        self.playlist_picker_opened = self.playlist_picker.clone();
    }

    fn picker_section_height(&self, ui: &egui::Ui, bl: &PickerView, width: f32) -> f32 {
        let mut h = NOTE_H + GAP;
        if !bl.hint.is_empty() {
            h += text_height(ui, &bl.hint, 11.0, width) + GAP;
        }
        if !bl.status.is_empty() {
            h += text_height(ui, &bl.status, 12.0, width) + GAP;
        }
        h += list_height(bl.rows.as_ref());
        if bl.create_open {
            h += FIELD_H + GAP;
        }
        h + FIELD_H + DIVIDER
    }

    pub(super) fn playlist_picker(
        &mut self,
        ui: &mut egui::Ui,
        screen: Rect,
        view: &View,
        actions: &mut Vec<Action>,
    ) {
        let Some((target, folder)) = self.playlist_picker.clone() else {
            return;
        };
        let own = view
            .own_playlists
            .as_ref()
            .map(|o| o.list.clone())
            .unwrap_or_default();
        let bl = view.playlist_picker.clone();
        if let Some(bl) = &bl {
            if bl.note.0 != self.playlist_picker_note_serial {
                self.playlist_picker_note_serial = bl.note.0;
                self.playlist_picker_note = bl.note.1.clone();
            }
        }
        let section = bl
            .as_ref()
            .map_or(0.0, |bl| self.picker_section_height(ui, bl, W - 32.0));
        let h = 150.0 + own.len().min(8) as f32 * 32.0 + section;
        let rect = Rect::from_center_size(screen.center(), vec2(W, h));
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
                if bl.is_some() {
                    let xr = Rect::from_min_size(
                        pos2(rect.right() - 12.0 - 26.0, rect.top() + 9.0),
                        vec2(26.0, 26.0),
                    );
                    let id = Id::unique("picker-close");
                    if self
                        .playlist_icon_button(ui, xr, id, Icon::Xmark, CLOSE_TITLE)
                        .clicked()
                    {
                        close = true;
                    }
                    widgets::probe(ui, || "picker:close".into(), xr, None);
                }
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
                    ellipsize(ui, &what, &f, W - 32.0),
                    f,
                    style::DIM,
                );
                y += 22.0;
                if let Some(bl) = &bl {
                    y = self.picker_section(ui, x, y, W - 32.0, bl, actions);
                    ui.painter().hline(
                        x..=x + W - 32.0,
                        y + DIVIDER / 2.0 - 4.0,
                        egui::Stroke::new(1.0, style::BORDER),
                    );
                    y += DIVIDER;
                }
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
                    let r = Rect::from_min_size(pos2(x - 4.0, y), vec2(W - 24.0, 30.0));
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
                let fr = Rect::from_min_size(pos2(x, y), vec2(W - 32.0 - 90.0, 28.0));
                let te = egui::TextEdit::singleline(&mut self.playlist_picker_name)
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
                    && !self.playlist_picker_name.trim().is_empty()
                {
                    let n = self.playlist_picker_name.trim().to_owned();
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
            self.playlist_picker = None;
            self.playlist_picker_name.clear();
        }
    }

    /// The BeatLeader playlists: the note, its hint, the status, the playlists, the new playlist's form and button.
    fn picker_section(
        &mut self,
        ui: &mut egui::Ui,
        x: f32,
        mut y: f32,
        w: f32,
        bl: &PickerView,
        actions: &mut Vec<Action>,
    ) -> f32 {
        let nr = Rect::from_min_size(pos2(x, y), vec2(w, NOTE_H));
        let resp = ui.put(
            nr,
            egui::TextEdit::multiline(&mut self.playlist_picker_note)
                .id(Id::unique("picker-note"))
                .font(font(12.5, Weight::Regular))
                .char_limit(NOTE_MAX_LENGTH)
                .desired_rows(2)
                .hint_text(&bl.placeholder),
        );
        widgets::probe(ui, || "picker:note".into(), nr, None);
        if resp.changed() {
            actions.push(Action::Picker(PickerAction::Note(
                self.playlist_picker_note.clone(),
            )));
        }
        if resp.lost_focus() {
            actions.push(Action::Picker(PickerAction::FlushNote));
        }
        y += NOTE_H + GAP;
        if !bl.hint.is_empty() {
            y += hint(ui, pos2(x, y), w, &bl.hint, style::FAINT) + GAP;
        }
        if !bl.status.is_empty() {
            let g = ui
                .painter()
                .layout(bl.status.clone(), font(12.0, Weight::Regular), ERROR, w);
            let h = g.size().y;
            ui.painter().galley(pos2(x, y), g, ERROR);
            widgets::probe(
                ui,
                || "picker:status".into(),
                Rect::from_min_size(pos2(x, y), vec2(w, h)),
                None,
            );
            y += h + GAP;
        }
        if let Some(rows) = &bl.rows {
            if rows.is_empty() {
                ui.painter().text(
                    pos2(x, y + 4.0),
                    Align2::LEFT_TOP,
                    EMPTY,
                    font(11.0, Weight::Regular),
                    style::FAINT,
                );
                widgets::probe(
                    ui,
                    || "picker:empty".into(),
                    Rect::from_min_size(pos2(x, y), vec2(w, 22.0)),
                    None,
                );
            } else {
                self.picker_rows(
                    ui,
                    Rect::from_min_size(pos2(x, y), vec2(w, list_height(Some(rows)) - GAP)),
                    rows,
                    actions,
                );
            }
            y += list_height(Some(rows));
        }
        if bl.create_open {
            let tr = Rect::from_min_size(pos2(x, y), vec2(w - 70.0, FIELD_H));
            let resp = ui.put(
                tr,
                egui::TextEdit::singleline(&mut self.playlist_picker_title)
                    .id(Id::unique("picker-title"))
                    .font(font(12.5, Weight::Regular))
                    .char_limit(TITLE_MAX_LENGTH)
                    .hint_text(TITLE_PLACEHOLDER),
            );
            if std::mem::take(&mut self.playlist_picker_title_focus) {
                resp.request_focus();
            }
            widgets::probe(ui, || "picker:title".into(), tr, None);
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let br = Rect::from_min_size(pos2(tr.right() + 6.0, y), vec2(64.0, FIELD_H));
            let button = ui.interact(br, Id::unique("picker-bl-create"), Sense::CLICK);
            let fill = if button.hovered() {
                Color32::from_rgb(171, 131, 255)
            } else {
                PURPLE
            };
            ui.painter().rect_filled(br, 7.0, fill);
            ui.painter().text(
                br.center(),
                Align2::CENTER_CENTER,
                CREATE,
                font(12.0, Weight::Regular),
                Color32::WHITE,
            );
            widgets::probe(ui, || "picker:blCreate".into(), br, None);
            // the field is `required`: an empty title does not submit
            if (button.clicked() || enter) && !self.playlist_picker_title.is_empty() {
                actions.push(Action::Picker(PickerAction::Create(
                    self.playlist_picker_title.clone(),
                )));
            }
            y += FIELD_H + GAP;
        }
        let nb = Rect::from_min_size(pos2(x, y), vec2(w, FIELD_H));
        let new = ui.interact(nb, Id::unique("picker-new"), Sense::CLICK);
        let fill = if new.hovered() {
            rgba(255, 255, 255, 0.14)
        } else {
            rgba(255, 255, 255, 0.08)
        };
        ui.painter().rect_filled(nb, 8.0, fill);
        let f = font(12.0, Weight::Regular);
        let tw = widgets::text_width(ui, NEW_PLAYLIST, &f);
        let left = nb.center().x - (12.0 + 6.0 + tw) / 2.0;
        self.icons.paint(
            ui,
            Icon::Plus,
            Rect::from_min_size(pos2(left, nb.center().y - 6.0), vec2(12.0, 12.0)),
            Color32::WHITE,
        );
        ui.painter().text(
            pos2(left + 18.0, nb.center().y),
            Align2::LEFT_CENTER,
            NEW_PLAYLIST,
            f,
            Color32::WHITE,
        );
        widgets::probe(ui, || "picker:new".into(), nb, None);
        if new.clicked() {
            self.playlist_picker_title_focus = true;
            actions.push(Action::Picker(PickerAction::New));
        }
        y + FIELD_H
    }

    fn picker_rows(
        &mut self,
        ui: &mut egui::Ui,
        area: Rect,
        rows: &[PickerRow],
        actions: &mut Vec<Action>,
    ) {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
        egui::ScrollArea::vertical()
            .id_salt("picker-rows")
            .max_height(area.height())
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                let total = rows.len() as f32 * (ROW_H + 2.0) - 2.0;
                let (list, _) =
                    ui.allocate_exact_size(vec2(area.width() - 8.0, total), Sense::hover());
                for (k, row) in rows.iter().enumerate() {
                    let r = Rect::from_min_size(
                        pos2(list.left(), list.top() + k as f32 * (ROW_H + 2.0)),
                        vec2(list.width(), ROW_H),
                    );
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    self.picker_row(ui, r, k, row, actions);
                }
            });
    }

    fn picker_row(
        &mut self,
        ui: &egui::Ui,
        r: Rect,
        k: usize,
        row: &PickerRow,
        actions: &mut Vec<Action>,
    ) {
        let sense = if row.busy {
            Sense::hover()
        } else {
            Sense::CLICK
        };
        let resp = ui
            .interact(r, Id::unique("picker-bl-row").with(k), sense)
            .on_hover_text(row.row_title);
        let alpha = if row.busy { 0.5 } else { 1.0 };
        if resp.hovered() && !row.busy {
            ui.painter().rect_filled(r, 8.0, rgba(255, 255, 255, 0.06));
        }
        let cover = Rect::from_min_size(pos2(r.left() + 6.0, r.top() + 6.0), vec2(36.0, 36.0));
        let texture = row
            .cover
            .as_ref()
            .and_then(|bytes| self.start_cover(&row.cover_url, bytes));
        match texture {
            Some(id) => {
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                egui::Image::new((id, cover.size()))
                    .uv(uv)
                    .corner_radius(6)
                    .tint(Color32::WHITE.gamma_multiply(alpha))
                    .paint_at(ui, cover);
            }
            None => {
                ui.painter()
                    .rect_filled(cover, 6.0, rgba(255, 255, 255, 0.08));
                self.icons.paint(
                    ui,
                    Icon::ListUl,
                    Rect::from_center_size(cover.center(), vec2(14.0, 14.0)),
                    style::FAINT,
                );
            }
        }
        let tx = cover.right() + 8.0;
        let icon = Rect::from_min_size(
            pos2(r.right() - 6.0 - 16.0, r.center().y - 8.0),
            vec2(16.0, 16.0),
        );
        let tw = icon.left() - 8.0 - tx;
        let bf = font(12.0, Weight::Bold);
        let sf = font(10.0, Weight::Regular);
        ui.painter().text(
            pos2(tx, r.center().y - 7.0),
            Align2::LEFT_CENTER,
            ellipsize(ui, &row.title, &bf, tw),
            bf,
            Color32::WHITE.gamma_multiply(alpha),
        );
        ui.painter().text(
            pos2(tx, r.center().y + 8.0),
            Align2::LEFT_CENTER,
            ellipsize(ui, &row.details, &sf, tw),
            sf,
            style::DIM.gamma_multiply(alpha),
        );
        let (glyph, color) = if row.is_in {
            (Icon::CircleCheck, IN)
        } else {
            (Icon::Circle, rgba(255, 255, 255, 0.5))
        };
        self.icons
            .paint(ui, glyph, icon, color.gamma_multiply(alpha));
        widgets::probe(ui, || format!("picker:bl:{k}"), r, Some(row.is_in));
        if resp.clicked() {
            actions.push(Action::Picker(PickerAction::Toggle(row.id)));
        }
    }
}
