use bsr_shell_library::playlist::edit::{
    VisibilityBadge, VisibilityIcon, DESCRIPTION_MAX_LENGTH, EDIT_INFO, ROLE_BADGE,
    TITLE_MAX_LENGTH,
};
use bsr_shell_library::playlist::ScorePick;
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Response, Sense};

use super::icons::Icon;
use super::style::{self, font, rgba, Weight};
use super::widgets::{self, ellipsize, hint, text_width};
use super::{Action, Ui};
use crate::app::playlist::PlaylistView;
use crate::app::playlist_edit::PlaylistEdit;

const BADGE_H: f32 = 16.0;
const ICON_BUTTON: f32 = 26.0;
const PUBLIC: Color32 = rgba(46, 125, 50, 0.7);
const ROLE: Color32 = Color32::from_rgb(0x1f, 0x6f, 0xb2);
const DIFFICULTY_MODES: [(&str, &str); 3] = [
    ("top", "Top difficulty"),
    ("playlist", "Playlist difficulties"),
    ("all", "All difficulties"),
];

fn visibility_icon(icon: VisibilityIcon) -> Icon {
    match icon {
        VisibilityIcon::FolderOpen => Icon::FolderOpen,
        VisibilityIcon::Globe => Icon::Globe,
        VisibilityIcon::Lock => Icon::Lock,
    }
}

impl Ui {
    /// The info form opens on the next frame where the viewer may edit the playlist (the ui-script's step).
    pub fn open_playlist_info(&mut self) {
        self.playlist_info_wanted = true;
    }

    pub(super) fn playlist_icon_button(
        &mut self,
        ui: &egui::Ui,
        rect: Rect,
        id: Id,
        icon: Icon,
        title: &str,
    ) -> Response {
        let resp = ui.interact(rect, id, Sense::CLICK).on_hover_text(title);
        if resp.hovered() {
            ui.painter()
                .rect_filled(rect, 7.0, rgba(255, 255, 255, 0.1));
        }
        let color = if resp.hovered() {
            Color32::WHITE
        } else {
            style::DIM
        };
        self.icons.paint(
            ui,
            icon,
            Rect::from_center_size(rect.center(), vec2(13.0, 13.0)),
            color,
        );
        resp
    }

    fn playlist_badge(
        &mut self,
        ui: &egui::Ui,
        at: egui::Pos2,
        icon: Icon,
        label: &str,
        fill: Color32,
    ) -> Rect {
        let f = font(10.0, Weight::Regular);
        let w = 7.0 + 10.0 + 3.0 + text_width(ui, label, &f) + 7.0;
        let r = Rect::from_min_size(at, vec2(w, BADGE_H));
        ui.painter().rect_filled(r, BADGE_H / 2.0, fill);
        self.icons.paint(
            ui,
            icon,
            Rect::from_min_size(pos2(r.left() + 7.0, r.center().y - 5.0), vec2(10.0, 10.0)),
            Color32::WHITE,
        );
        ui.painter().text(
            pos2(r.left() + 20.0, r.center().y),
            Align2::LEFT_CENTER,
            label,
            f,
            Color32::WHITE,
        );
        r
    }

    fn playlist_badges(
        &mut self,
        ui: &egui::Ui,
        at: egui::Pos2,
        badge: &VisibilityBadge,
        role_badge: bool,
        actions: &mut Vec<Action>,
    ) {
        let fill = if badge.public {
            PUBLIC
        } else {
            rgba(255, 255, 255, 0.1)
        };
        let r = self.playlist_badge(ui, at, visibility_icon(badge.icon), badge.label, fill);
        widgets::probe(
            ui,
            || format!("playlist:visibility:{}", badge.label),
            r,
            Some(badge.enabled),
        );
        if badge.enabled {
            let resp = ui
                .interact(r, Id::unique("playlist-visibility"), Sense::CLICK)
                .on_hover_text(badge.title);
            if resp.clicked() {
                actions.push(Action::PlaylistEdit(PlaylistEdit::Visibility));
            }
        }
        if role_badge {
            let role = self.playlist_badge(
                ui,
                pos2(r.right() + 4.0, at.y),
                Icon::UserPen,
                ROLE_BADGE,
                ROLE,
            );
            widgets::probe(ui, || "playlist:role".into(), role, None);
        }
    }

    /// The title, the close and edit buttons, the owner line, the badges and the description, or the info form;
    /// returns where the next part starts.
    pub(super) fn playlist_head(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        p: &PlaylistView,
        actions: &mut Vec<Action>,
    ) -> f32 {
        let x = rect.left() + 14.0;
        let w = rect.width() - 28.0;
        let mut y = rect.top() + 12.0;
        if !p.header.can_edit {
            self.playlist_info = None;
        }
        if std::mem::take(&mut self.playlist_info_wanted) && p.header.can_edit {
            self.playlist_info = Some((p.title.clone(), p.description.clone()));
        }
        let editing = self.playlist_info.is_some();
        let tf = font(15.0, Weight::Semibold);
        let title = if p.title.is_empty() {
            "Playlist"
        } else {
            p.title.as_str()
        };
        let pen = p.header.can_edit && !editing;
        let title_w = w - 30.0 - if pen { ICON_BUTTON + 2.0 } else { 0.0 };
        ui.painter().text(
            pos2(x, y),
            Align2::LEFT_TOP,
            ellipsize(ui, title, &tf, title_w),
            tf,
            style::TEXT,
        );
        let close = Rect::from_min_size(
            pos2(rect.right() - 36.0, rect.top() + 8.0),
            vec2(ICON_BUTTON, ICON_BUTTON),
        );
        let cr = ui
            .interact(close, Id::unique("playlist-close"), Sense::CLICK)
            .on_hover_text("Close the playlist");
        let color = if cr.hovered() {
            style::TEXT
        } else {
            style::DIM
        };
        self.icons.paint(
            ui,
            Icon::Xmark,
            Rect::from_center_size(close.center(), vec2(12.0, 12.0)),
            color,
        );
        widgets::probe(ui, || "playlist:close".into(), close, None);
        if cr.clicked() {
            actions.push(Action::PlaylistClose);
        }
        if pen {
            let edit = close.translate(vec2(-(ICON_BUTTON + 2.0), 0.0));
            let resp = self.playlist_icon_button(
                ui,
                edit,
                Id::unique("playlist-edit"),
                Icon::Pen,
                EDIT_INFO,
            );
            widgets::probe(ui, || "playlist:editInfo".into(), edit, None);
            if resp.clicked() {
                self.playlist_info = Some((p.title.clone(), p.description.clone()));
            }
        }
        y += 22.0;
        let items = format!(
            "{} item{}",
            p.items.len(),
            if p.items.len() == 1 { "" } else { "s" }
        );
        let own = if p.own { "yours" } else { "" };
        let sub = [p.author.as_str(), items.as_str(), own]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        ui.painter().text(
            pos2(x, y),
            Align2::LEFT_TOP,
            sub,
            font(12.0, Weight::Regular),
            style::DIM,
        );
        y += 18.0;
        if editing {
            return self.playlist_info_form(ui, x, y, w, actions);
        }
        if let Some(badge) = &p.header.badge {
            self.playlist_badges(ui, pos2(x, y), badge, p.header.role_badge, actions);
            y += BADGE_H + 6.0;
        }
        if !p.description.is_empty() {
            let d: String = p.description.chars().take(160).collect();
            y += hint(ui, pos2(x, y), w, &d, style::FAINT) + 4.0;
        }
        y
    }

    fn playlist_info_form(
        &mut self,
        ui: &mut egui::Ui,
        x: f32,
        mut y: f32,
        w: f32,
        actions: &mut Vec<Action>,
    ) -> f32 {
        let Some((title, description)) = &mut self.playlist_info else {
            return y;
        };
        let f = font(12.5, Weight::Regular);
        let tr = Rect::from_min_size(pos2(x, y), vec2(w, 26.0));
        let resp = ui.put(
            tr,
            egui::TextEdit::singleline(title)
                .id(Id::unique("playlist-title-input"))
                .font(f.clone())
                .char_limit(TITLE_MAX_LENGTH)
                .hint_text("Title"),
        );
        widgets::probe(ui, || "playlist:titleInput".into(), tr, None);
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        y += 30.0;
        let dr = Rect::from_min_size(pos2(x, y), vec2(w, 58.0));
        ui.put(
            dr,
            egui::TextEdit::multiline(description)
                .id(Id::unique("playlist-description-input"))
                .font(f)
                .char_limit(DESCRIPTION_MAX_LENGTH)
                .desired_rows(3)
                .hint_text("Description"),
        );
        widgets::probe(ui, || "playlist:descriptionInput".into(), dr, None);
        y += 62.0;
        let cancel =
            Rect::from_min_size(pos2(x + w - ICON_BUTTON, y), vec2(ICON_BUTTON, ICON_BUTTON));
        let save = cancel.translate(vec2(-(ICON_BUTTON + 2.0), 0.0));
        let saved = self
            .playlist_icon_button(
                ui,
                save,
                Id::unique("playlist-info-save"),
                Icon::Check,
                "Save",
            )
            .clicked();
        widgets::probe(ui, || "playlist:infoSave".into(), save, None);
        let cancelled = self
            .playlist_icon_button(
                ui,
                cancel,
                Id::unique("playlist-info-cancel"),
                Icon::Xmark,
                "Cancel",
            )
            .clicked();
        widgets::probe(ui, || "playlist:infoCancel".into(), cancel, None);
        if cancelled {
            self.playlist_info = None;
        } else if saved || enter {
            // the field is `required`: an empty title does not submit
            if let Some((title, description)) = self.playlist_info.take_if(|(t, _)| !t.is_empty()) {
                actions.push(Action::PlaylistEdit(PlaylistEdit::Info {
                    title,
                    description,
                }));
            }
        }
        y + ICON_BUTTON + 6.0
    }

    /// A map playlist's score and difficulties choices.
    pub(super) fn playlist_map_options(
        &mut self,
        ui: &egui::Ui,
        x: f32,
        y: f32,
        w: f32,
        p: &PlaylistView,
        actions: &mut Vec<Action>,
    ) -> f32 {
        let half = (w - 6.0) / 2.0;
        let pick_rect = Rect::from_min_size(pos2(x, y), vec2(half, 26.0));
        let _ = ui
            .interact(pick_rect, Id::unique("playlist-pick-tip"), Sense::hover())
            .on_hover_text(ScorePick::TITLE);
        widgets::probe(ui, || format!("playlist:pick:{}", p.pick), pick_rect, None);
        let picks: Vec<String> = ScorePick::ALL
            .iter()
            .map(|k| k.label().to_owned())
            .collect();
        let current = ScorePick::ALL.iter().position(|k| k.as_str() == p.pick);
        if let Some(i) = widgets::dropdown(
            &mut self.hsv.open_select,
            ui,
            pick_rect,
            "playlistPick",
            &picks,
            current,
            true,
        ) {
            actions.push(Action::Set(
                "playlistPick".into(),
                bsr_shell_core::json::Json::str(ScorePick::ALL[i].as_str()),
            ));
        }
        let modes_rect = pick_rect.translate(vec2(half + 6.0, 0.0));
        let _ = ui
            .interact(modes_rect, Id::unique("playlist-difficulties-tip"), Sense::hover())
            .on_hover_text("Which difficulties of each map to watch: its hardest, the ones the playlist picked, or every one");
        widgets::probe(
            ui,
            || format!("playlist:difficulties:{}", p.difficulties),
            modes_rect,
            None,
        );
        let modes: Vec<String> = DIFFICULTY_MODES.iter().map(|m| m.1.to_owned()).collect();
        let current = DIFFICULTY_MODES.iter().position(|m| m.0 == p.difficulties);
        if let Some(i) = widgets::dropdown(
            &mut self.hsv.open_select,
            ui,
            modes_rect,
            "playlistDifficulties",
            &modes,
            current,
            true,
        ) {
            actions.push(Action::Set(
                "playlistDifficulties".into(),
                bsr_shell_core::json::Json::str(DIFFICULTY_MODES[i].0),
            ));
        }
        y + 34.0
    }
}
