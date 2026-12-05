use egui::{pos2, vec2, Align2, Id, Rect, Sense};

use super::configs::{config_row, ConfigRow};
use super::controls::{button, field};
use super::HsvUi;
use crate::app::account::AccountAction;
use crate::app::hsv::{ServerAction, ServerConfig, ServerView, SERVER_PREFIX};
use crate::ui::icons::{Icon, Icons};
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, hint, text_width};
use crate::ui::Action;

const MAX_CONFIGS: usize = 20;
const ROW_ACTIONS_W: f32 = 72.0;

fn icon_button(
    ui: &egui::Ui,
    icons: &mut Icons,
    rect: Rect,
    icon: Icon,
    tip: &str,
    probe: String,
    on: bool,
) -> bool {
    let response = ui
        .interact(rect, Id::unique(("hsv-server", &probe)), Sense::CLICK)
        .on_hover_text(tip);
    ui.painter().rect_filled(
        rect,
        8.0,
        if response.hovered() {
            rgba(255, 255, 255, 0.12)
        } else {
            rgba(255, 255, 255, 0.05)
        },
    );
    icons.paint(
        ui,
        icon,
        Rect::from_center_size(rect.center(), vec2(14.0, 14.0)),
        if on { style::ACCENT } else { style::TEXT },
    );
    widgets::probe(ui, || probe, rect, Some(on));
    response.clicked()
}

fn size_text(bytes: f64) -> String {
    format!("{} KB", (bytes / 102.4).round() / 10.0)
}

impl HsvUi {
    /// The BeatLeader configs in the configs list.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn server_rows(
        &mut self,
        ui: &egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        selected: &str,
        server: &ServerView,
        actions: &mut Vec<Action>,
    ) {
        for config in server.list.iter().flatten() {
            let id = format!("{SERVER_PREFIX}{}", config.id);
            let note = format!(
                "BeatLeader config {}{}",
                config.id,
                if config.is_public { ", public" } else { "" }
            );
            let row_y = *y;
            let row = ConfigRow {
                id: &id,
                name: &config.name,
                tag: if config.selected {
                    "BeatLeader ★"
                } else {
                    "BeatLeader"
                },
                note: &note,
            };
            if config_row(ui, y, x, w, selected, row, ROW_ACTIONS_W) {
                actions.push(Action::HsvSelect(id.clone()));
            }
            let edit = Rect::from_min_size(pos2(x + w - 68.0, row_y), vec2(30.0, 30.0));
            let tip = format!("Edit \"{}\"", config.name);
            if icon_button(
                ui,
                icons,
                edit,
                Icon::Pen,
                &tip,
                format!("hsv:edit:{id}"),
                false,
            ) {
                actions.push(Action::HsvSelect(id.clone()));
            }
            let delete = Rect::from_min_size(pos2(x + w - 32.0, row_y), vec2(30.0, 30.0));
            let tip = format!("Delete \"{}\" from your BeatLeader configs", config.name);
            if icon_button(
                ui,
                icons,
                delete,
                Icon::TrashCan,
                &tip,
                format!("hsv:delete:{id}"),
                false,
            ) {
                self.server_delete = Some((config.id.clone(), true));
            }
            if self.server_delete == Some((config.id.clone(), true)) {
                self.delete_confirm(ui, icons, y, x, w, config, actions);
            }
        }
    }

    /// The page's BeatLeader section.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn server_box(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        server: &ServerView,
        selected: (&str, &str),
        actions: &mut Vec<Action>,
    ) {
        if !server.user {
            *y += hint(
                ui,
                pos2(x, *y),
                w,
                "Log in on BeatLeader to keep your configs in your profile.",
                style::FAINT,
            ) + 6.0;
            if button(
                ui,
                icons,
                x,
                *y,
                Some(Icon::User),
                "Log in with BeatLeader",
                "serverLogin",
                true,
            )
            .1
            {
                actions.push(Action::Account(AccountAction::LogIn));
            }
            *y += 38.0;
            return;
        }
        let Some(list) = &server.list else {
            let text = server
                .error
                .as_deref()
                .unwrap_or("Your BeatLeader configs could not be loaded.");
            *y += hint(ui, pos2(x, *y), w, text, style::FAINT) + 8.0;
            return;
        };
        let text = format!(
            "{} of {MAX_CONFIGS} configs. {}",
            list.len(),
            if server.supporter {
                "The one marked ★ shows on your replays for everyone (with Apply player's settings)."
            } else {
                "Viewers see your picked config once your profile has a supporter role."
            }
        );
        *y += hint(ui, pos2(x, *y), w, &text, style::FAINT) + 8.0;
        for config in list {
            self.server_row(ui, icons, y, x, w, config, actions);
        }
        let (selected_id, selected_name) = selected;
        if selected_id.starts_with("local:") {
            let label = format!("Save \"{selected_name}\" to BeatLeader");
            if button(
                ui,
                icons,
                x,
                *y,
                Some(Icon::FileExport),
                &label,
                "serverSave",
                true,
            )
            .1
            {
                actions.push(Action::HsvServer(ServerAction::Save(
                    selected_id.to_owned(),
                )));
            }
            *y += 38.0;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn server_row(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        config: &ServerConfig,
        actions: &mut Vec<Action>,
    ) {
        let id = &config.id;
        let r = Rect::from_min_size(pos2(x, *y), vec2(w, 30.0));
        ui.painter().rect_filled(r, 8.0, rgba(255, 255, 255, 0.03));
        let buttons_w = 5.0 * 34.0;
        let tag = size_text(config.size);
        let tf = font(10.5, Weight::Semibold);
        let tw = text_width(ui, &tag, &tf) + 12.0;
        let f = font(13.0, Weight::Regular);
        ui.painter().text(
            pos2(r.left() + 10.0, r.center().y),
            Align2::LEFT_CENTER,
            widgets::ellipsize(ui, &config.name, &f, r.width() - buttons_w - tw - 30.0),
            f,
            style::TEXT,
        );
        let tr = Rect::from_min_size(
            pos2(r.right() - buttons_w - tw - 8.0, r.center().y - 9.0),
            vec2(tw, 18.0),
        );
        ui.painter().rect_filled(tr, 9.0, rgba(255, 255, 255, 0.08));
        ui.painter()
            .text(tr.center(), Align2::CENTER_CENTER, &tag, tf, style::DIM);
        widgets::probe(ui, || format!("hsv:server:{id}"), r, Some(config.selected));
        let buttons: [(Icon, &str, &str, bool); 5] = [
            (
                Icon::Star,
                if config.selected {
                    "Shows on your replays (click to stop)"
                } else {
                    "Show on your replays"
                },
                "pick",
                config.selected,
            ),
            (
                if config.is_public {
                    Icon::Globe
                } else {
                    Icon::Lock
                },
                if config.is_public {
                    "Public: anyone can open it by its link (click to make it private)"
                } else {
                    "Private (click to make it public)"
                },
                "public",
                false,
            ),
            (Icon::Link, "Copy its link", "link", false),
            (Icon::Pen, "Rename", "rename", false),
            (Icon::TrashCan, "Delete", "delete", false),
        ];
        for (k, (icon, tip, name, on)) in buttons.into_iter().enumerate() {
            let br = Rect::from_min_size(
                pos2(r.right() - buttons_w + k as f32 * 34.0, *y),
                vec2(30.0, 30.0),
            );
            if !icon_button(
                ui,
                icons,
                br,
                icon,
                tip,
                format!("hsv:server:{name}:{id}"),
                on,
            ) {
                continue;
            }
            match name {
                "pick" => actions.push(Action::HsvServer(ServerAction::Pick(id.clone()))),
                "public" => actions.push(Action::HsvServer(ServerAction::TogglePublic(id.clone()))),
                "link" => actions.push(Action::HsvServer(ServerAction::CopyLink(id.clone()))),
                "rename" => self.server_rename = Some((id.clone(), config.name.clone())),
                _ => self.server_delete = Some((id.clone(), false)),
            }
        }
        *y += 34.0;
        if self.server_rename.as_ref().is_some_and(|(i, _)| i == id) {
            self.rename_field(ui, icons, y, x, w, id, actions);
        }
        if self.server_delete == Some((id.clone(), false)) {
            self.delete_confirm(ui, icons, y, x, w, config, actions);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn rename_field(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        id: &str,
        actions: &mut Vec<Action>,
    ) {
        let Some((_, text)) = self.server_rename.as_mut() else {
            return;
        };
        let fr = Rect::from_min_size(pos2(x, *y), vec2(w - 190.0, 28.0));
        let response = field(ui, fr, text, Id::unique("hsv-server-rename"), true);
        widgets::probe(ui, || "hsv:server:name".into(), fr, None);
        let entered = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let save = button(
            ui,
            icons,
            x + w - 182.0,
            *y,
            None,
            "Rename",
            "serverRename",
            true,
        )
        .1;
        let cancel = button(
            ui,
            icons,
            x + w - 88.0,
            *y,
            None,
            "Cancel",
            "serverRenameCancel",
            true,
        )
        .1;
        if entered || save {
            let name = text.clone();
            actions.push(Action::HsvServer(ServerAction::Rename(id.to_owned(), name)));
            self.server_rename = None;
        } else if cancel {
            self.server_rename = None;
        }
        *y += 36.0;
    }

    #[allow(clippy::too_many_arguments)]
    fn delete_confirm(
        &mut self,
        ui: &egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        config: &ServerConfig,
        actions: &mut Vec<Action>,
    ) {
        let question = format!("Delete \"{}\" from your BeatLeader configs?", config.name);
        *y += hint(ui, pos2(x, *y), w, &question, style::DIM) + 6.0;
        let (r, delete) = button(
            ui,
            icons,
            x,
            *y,
            Some(Icon::TrashCan),
            "Delete",
            "serverDelete",
            true,
        );
        let keep = button(
            ui,
            icons,
            r.right() + 8.0,
            *y,
            None,
            "Keep",
            "serverKeep",
            true,
        )
        .1;
        if delete {
            actions.push(Action::HsvServer(ServerAction::Delete(config.id.clone())));
        }
        if delete || keep {
            self.server_delete = None;
        }
        *y += 38.0;
    }
}
