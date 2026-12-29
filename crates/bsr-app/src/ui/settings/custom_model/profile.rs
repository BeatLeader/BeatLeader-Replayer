use bsr_shell_play::custom_models::profiles;
use egui::{pos2, vec2, Align2, Id, Rect, Sense};

use super::widgets::{button_width, status_line, text_button};
use super::{Editing, PaneCtx};
use crate::app::custom_models::{CustomAction, CustomModelsView};
use crate::ui::style::{self, font, Weight};
use crate::ui::widgets::{self, dropdown, row, text_width};
use crate::ui::{Action, Ui};

impl Ui {
    pub(super) fn custom_profile_row(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        cx: PaneCtx,
        view: &CustomModelsView,
        actions: &mut Vec<Action>,
    ) {
        let r = cx.row_rect(y);
        row(ui, r, "Profile");
        let _ = ui
            .interact(
                Rect::from_min_size(r.min, vec2(r.width() * 0.4, r.height())),
                Id::unique("custom-profile-tip"),
                Sense::hover(),
            )
            .on_hover_text("Saved sets of custom models with their switches and tweaks.");
        let names: Vec<String> = view.profiles.iter().map(|(_, l)| l.clone()).collect();
        let current = view.profiles.iter().position(|(v, _)| *v == view.profile);
        let select_w = (cx.width * 0.5).min(220.0);
        let select_r = Rect::from_min_size(
            pos2(r.right() - 10.0 - select_w, r.center().y - 13.0),
            vec2(select_w, 26.0),
        );
        if let Some(i) = dropdown(
            &mut self.hsv.open_select,
            ui,
            select_r,
            "custom:profile",
            &names,
            current,
            true,
        ) {
            self.custom.editing = None;
            actions.push(Action::Custom(CustomAction::ProfileApply(
                view.profiles[i].0.clone(),
            )));
        }
        let x = cx.left + 10.0;
        let w = cx.width - 20.0;
        let chosen = !view.profile.is_empty();
        match self.custom.editing {
            Some(Editing::Delete) => {
                let label = format!("Delete {}?", view.profile);
                let label_font = font(12.0, Weight::Regular);
                ui.painter().text(
                    pos2(x, *y + 15.0),
                    Align2::LEFT_CENTER,
                    &label,
                    label_font.clone(),
                    style::DIM,
                );
                let mut bx = x + text_width(ui, &label, &label_font) + 10.0;
                let (r, delete) = text_button(ui, bx, *y, "profileDeleteYes", "Delete", true, "");
                bx = r.right() + 6.0;
                let (_, cancel) = text_button(ui, bx, *y, "profileCancel", "Cancel", true, "");
                if delete {
                    actions.push(Action::Custom(CustomAction::ProfileDelete(
                        view.profile.clone(),
                    )));
                }
                if delete || cancel {
                    self.custom.editing = None;
                }
                *y += 38.0;
            }
            Some(mode) => self.custom_profile_name(ui, y, x, w, cx, mode, view, actions),
            None => {
                let mut bx = x;
                let mut push = |ui: &egui::Ui, id: &str, label: &str, enabled: bool, tip: &str| {
                    let (r, clicked) = text_button(ui, bx, *y, id, label, enabled, tip);
                    bx = r.right() + 6.0;
                    clicked
                };
                if push(
                    ui,
                    "profileSave",
                    "Save",
                    chosen,
                    "Keep the current choice in this profile",
                ) {
                    actions.push(Action::Custom(CustomAction::ProfileSave(
                        view.profile.clone(),
                    )));
                }
                if push(
                    ui,
                    "profileNew",
                    "Save as\u{2026}",
                    true,
                    "Keep the current choice as a new profile",
                ) {
                    self.custom.editing = Some(Editing::New);
                    self.custom.draft.clear();
                    self.custom.draft_error.clear();
                }
                if push(ui, "profileRename", "Rename\u{2026}", chosen, "") {
                    self.custom.editing = Some(Editing::Rename);
                    self.custom.draft = view.profile.clone();
                    self.custom.draft_error.clear();
                }
                if push(ui, "profileDelete", "Delete", chosen, "") {
                    self.custom.editing = Some(Editing::Delete);
                }
                *y += 38.0;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn custom_profile_name(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        x: f32,
        w: f32,
        cx: PaneCtx,
        mode: Editing,
        view: &CustomModelsView,
        actions: &mut Vec<Action>,
    ) {
        let label = if mode == Editing::Rename {
            "Rename"
        } else {
            "Save"
        };
        let tail = button_width(ui, label) + button_width(ui, "Cancel") + 40.0;
        let field = Rect::from_min_size(pos2(x, *y + 1.0), vec2((w - tail).max(80.0), 28.0));
        let edit = egui::TextEdit::singleline(&mut self.custom.draft)
            .id(Id::unique("custom-profile-name"))
            .font(font(13.0, Weight::Regular))
            .hint_text("Profile name")
            .char_limit(profiles::MAX_NAME)
            .margin(vec2(6.0, 4.0));
        let resp = ui.put(field, edit);
        widgets::probe(ui, || "custom:profileName".into(), field, None);
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let (r, confirm) = text_button(
            ui,
            field.right() + 8.0,
            *y,
            "profileConfirm",
            label,
            true,
            "",
        );
        let (_, cancel) = text_button(ui, r.right() + 6.0, *y, "profileCancel", "Cancel", true, "");
        *y += 38.0;
        if confirm || enter {
            let renaming = (mode == Editing::Rename).then_some(view.profile.as_str());
            let profiles_now = cx.s.get(profiles::PROFILES_KEY);
            match profiles::check_name(profiles_now, &self.custom.draft, renaming) {
                Ok(name) => {
                    actions.push(Action::Custom(match renaming {
                        Some(from) => CustomAction::ProfileRename(from.to_owned(), name),
                        None => CustomAction::ProfileSave(name),
                    }));
                    self.custom.editing = None;
                }
                Err(error) => self.custom.draft_error = error.to_owned(),
            }
        } else if cancel || escape {
            self.custom.editing = None;
        }
        if self.custom.editing.is_some() && !self.custom.draft_error.is_empty() {
            let error = self.custom.draft_error.clone();
            status_line(
                ui,
                y,
                x,
                w,
                &error,
                true,
                format!("custom:profileError:{error}"),
            );
        }
    }
}
