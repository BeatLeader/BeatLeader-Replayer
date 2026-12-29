use bsr_shell_play::custom_models::use_buttons;
use egui::{pos2, vec2, Align2, CornerRadius, Id, Rect, Sense};

use super::widgets::{button_width, icon_button, small_button, status_line, text_button};
use super::widgets::{BUTTON_H, ERROR};
use crate::app::custom_models::{AppModelKind, CustomAction, CustomModelsView, KindView};
use crate::ui::icons::Icon;
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, ellipsize, text_width};
use crate::ui::{Action, Ui};

impl Ui {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn custom_mine(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        x: f32,
        w: f32,
        kind_view: &KindView,
        view: &CustomModelsView,
        actions: &mut Vec<Action>,
    ) {
        let kind = kind_view.kind;
        let (r, add) = text_button(
            ui,
            x,
            *y,
            &format!("addFile:{}", kind.id()),
            "Add file",
            true,
            "A file from this device; it is kept beside the settings.",
        );
        if add {
            actions.push(Action::FileDialog(kind.dialog()));
        }
        let add_w = text_width(ui, "Add", &font(13.0, Weight::Regular)) + 28.0;
        let field = Rect::from_min_size(
            pos2(r.right() + 8.0, *y + 1.0),
            vec2((x + w - r.right() - 16.0 - add_w).max(80.0), 28.0),
        );
        let url = &mut self.custom.url[kind as usize];
        let edit = egui::TextEdit::singleline(url)
            .id(Id::unique(("custom-url", kind.id())))
            .font(font(13.0, Weight::Regular))
            .hint_text("Or a file's URL")
            .margin(vec2(6.0, 4.0));
        let resp = ui.put(field, edit);
        widgets::probe(ui, || format!("custom:url:{}", kind.id()), field, None);
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let ready = !self.custom.url[kind as usize].trim().is_empty();
        let (_, add_url) = text_button(
            ui,
            field.right() + 8.0,
            *y,
            &format!("addUrl:{}", kind.id()),
            "Add",
            ready,
            "",
        );
        if ready && (add_url || enter) {
            let url = std::mem::take(&mut self.custom.url[kind as usize]);
            actions.push(Action::Custom(CustomAction::AddUrl(kind, url)));
        }
        *y += 38.0;
        if let Some((line, error)) = &kind_view.adding {
            status_line(
                ui,
                y,
                x,
                w,
                line,
                *error,
                format!("custom:adding:{}:{line}", kind.id()),
            );
        }
        status_line(
            ui,
            y,
            x,
            w,
            &kind_view.line,
            false,
            format!("custom:library:{}:{}", kind.id(), kind_view.line),
        );
        let buttons = use_buttons(kind);
        for entry in &kind_view.entries {
            let widths: Vec<f32> = buttons.iter().map(|b| button_width(ui, b.label)).collect();
            let link_w = if entry.page.is_some() { 28.0 } else { 0.0 };
            let group_w = widths.iter().sum::<f32>() + 3.0 * widths.len() as f32 + 32.0 + link_w;
            let text_w = w - 12.0 - 36.0 - 8.0;
            let wrap = text_w - group_w < 140.0;
            let error_h = if entry.error.is_empty() { 0.0 } else { 14.0 };
            let h = 46.0 + error_h + if wrap { BUTTON_H + 6.0 } else { 0.0 };
            let entry_r = Rect::from_min_size(pos2(x, *y), vec2(w, h));
            ui.painter()
                .rect_filled(entry_r, 10.0, rgba(255, 255, 255, 0.04));
            widgets::probe(
                ui,
                || format!("custom:entry:{}", entry.md5),
                entry_r,
                Some(!entry.uses.is_empty()),
            );
            let icon_r = Rect::from_min_size(pos2(x + 6.0, *y + 5.0), vec2(36.0, 36.0));
            self.custom.paint_icon(
                ui,
                &mut self.icons,
                icon_r,
                CornerRadius::same(7),
                kind,
                &entry.icon,
                &view.icons,
            );
            let text_x = icon_r.right() + 8.0;
            let name_w = if wrap {
                x + w - 6.0 - text_x
            } else {
                text_w - group_w
            };
            let name_font = font(12.5, Weight::Semibold);
            ui.painter().text(
                pos2(text_x, *y + 15.0),
                Align2::LEFT_CENTER,
                ellipsize(ui, &entry.name, &name_font, name_w),
                name_font,
                style::TEXT,
            );
            let sub_font = font(11.0, Weight::Regular);
            let sub = if entry.uses.is_empty() {
                entry.sub.clone()
            } else {
                format!("In use: {}", entry.uses)
            };
            let sub_r = Rect::from_min_size(pos2(text_x, *y + 24.0), vec2(name_w, 14.0));
            ui.painter().text(
                sub_r.left_center(),
                Align2::LEFT_CENTER,
                ellipsize(ui, &sub, &sub_font, name_w),
                sub_font.clone(),
                style::FAINT,
            );
            let _ = ui
                .interact(
                    sub_r,
                    Id::unique(("custom-entry-sub", &entry.md5)),
                    Sense::hover(),
                )
                .on_hover_text(entry.sub.as_str());
            if !entry.error.is_empty() {
                ui.painter().text(
                    pos2(text_x, *y + 45.0),
                    Align2::LEFT_CENTER,
                    ellipsize(ui, &entry.error, &sub_font, x + w - 6.0 - text_x),
                    sub_font,
                    ERROR,
                );
            }
            let by = if wrap {
                *y + 46.0 + error_h
            } else {
                *y + (46.0 - BUTTON_H) / 2.0
            };
            let mut bx = x + w - 6.0 - 28.0;
            if icon_button(
                ui,
                &mut self.icons,
                Rect::from_min_size(pos2(bx, by - 3.0), vec2(28.0, 28.0)),
                Icon::TrashCan,
                "Remove from My models",
                &format!("remove:{}", entry.md5),
            ) {
                actions.push(Action::Custom(CustomAction::Remove(entry.md5.clone())));
            }
            if let Some(page) = &entry.page {
                bx -= 28.0;
                if icon_button(
                    ui,
                    &mut self.icons,
                    Rect::from_min_size(pos2(bx, by - 3.0), vec2(28.0, 28.0)),
                    Icon::UpRightFromSquare,
                    "Open on BeatMods",
                    &format!("page:entry:{}", entry.md5),
                ) {
                    actions.push(Action::OpenUrl(page.clone()));
                }
            }
            for (index, button) in buttons.iter().enumerate().rev() {
                bx -= widths[index] + 3.0;
                let button_r = Rect::from_min_size(pos2(bx, by), vec2(widths[index], BUTTON_H));
                let on = entry.active.get(index).copied().unwrap_or(false);
                let id = format!("use:{}:{}", entry.md5, button.label);
                if small_button(ui, button_r, &id, button.label, on, false, button.title) {
                    actions.push(Action::Custom(CustomAction::Use {
                        kind,
                        button: index,
                        source: entry.source.text(),
                    }));
                }
            }
            *y += h + 4.0;
        }
    }
}
