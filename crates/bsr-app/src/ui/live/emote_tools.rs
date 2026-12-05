//! The drawer's emotes (PROTOCOL 2.7): the channel's (and for admins the global ones) with rename and delete, and the
//! upload form.

use bsr_shell_core::json::Json;
use bsr_shell_live::chat::tools::emote_code_ok;
use egui::{vec2, Id, RichText, Sense};

use super::kit;
use super::state::Rename;
use crate::app::live::{ChannelAction, CommandRequest, LiveAction, ModDrawer, Route};
use crate::ui::style::{self, font, Weight};
use crate::ui::widgets;
use crate::ui::{Action, Ui};

const BAD_CODE: &str = "Codes are 2 to 25 of A-Z, a-z, 0-9 and _.";

fn tools_command(action: ChannelAction, fields: Vec<(String, Json)>) -> CommandRequest {
    CommandRequest::new(action, fields, Route::Tools)
}

impl Ui {
    pub(super) fn emote_section(
        &mut self,
        ui: &mut egui::Ui,
        drawer: &ModDrawer,
        pictures: &[Option<(egui::TextureId, egui::Vec2)>],
        actions: &mut Vec<Action>,
    ) {
        let Some(tools) = &drawer.emotes else { return };
        kit::section(ui, "Emotes", false);
        if tools.list.is_empty() {
            kit::none(ui, "No emotes yet: upload one below.");
        }
        let chat = &mut self.live_chat;
        let w = ui.available_width();
        let columns = ((w / 90.0).floor() as usize).max(1);
        let cell_w = (w - 6.0 * (columns as f32 - 1.0)) / columns as f32;
        let cells: Vec<_> = tools
            .list
            .iter()
            .zip(pictures.iter().chain(std::iter::repeat(&None)))
            .collect();
        for row in cells.chunks(columns) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for ((e, global), picture) in row {
                    ui.allocate_ui(vec2(cell_w, 84.0), |ui| {
                        ui.set_width(cell_w);
                        ui.vertical_centered(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            let (r, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
                            if let Some((id, size)) = picture {
                                let scale = (32.0 / size.x.max(size.y).max(1.0)).min(1.0);
                                let img = egui::Rect::from_center_size(r.center(), *size * scale);
                                egui::Image::new((*id, img.size())).paint_at(ui, img);
                            }
                            let code =
                                format!("{}{}", e.code, if *global { " · global" } else { "" });
                            ui.label(
                                RichText::new(widgets::ellipsize(
                                    ui,
                                    &code,
                                    &font(11.0, Weight::Regular),
                                    cell_w - 4.0,
                                ))
                                .font(font(11.0, Weight::Regular))
                                .color(style::DIM),
                            );
                            let mut fields = vec![("code".to_owned(), Json::str(&e.code))];
                            if *global {
                                fields.push(("global".into(), Json::Bool(true)));
                            }
                            if kit::link(ui, "Rename", false).clicked() {
                                chat.rename = Some(Rename {
                                    code: e.code.clone(),
                                    new_code: e.code.clone(),
                                    global: *global,
                                });
                            }
                            if kit::confirm(
                                ui,
                                &mut chat.armed,
                                &format!("delete-emote-{}", e.code),
                                "Delete",
                                "Sure?",
                                false,
                            ) {
                                actions.push(Action::Live(LiveAction::Command(tools_command(
                                    ChannelAction::DeleteEmote,
                                    fields,
                                ))));
                            }
                        });
                    });
                }
            });
            ui.add_space(6.0);
        }
        if let Some(rename) = &mut chat.rename {
            ui.label(
                RichText::new(format!(
                    "A new code for {} (2 to 25 of A-Z, a-z, 0-9, _)",
                    rename.code
                ))
                .font(font(12.0, Weight::Regular))
                .color(style::DIM),
            );
            ui.add_space(4.0);
            kit::field(
                ui,
                &mut rename.new_code,
                Id::unique("live-emote-rename"),
                "",
                w,
                32.0,
                25,
            );
            ui.add_space(4.0);
            let mut done = None;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if kit::button(ui, "Rename", false, true).clicked() {
                    done = Some(true);
                }
                if kit::link(ui, "Cancel", false).clicked() {
                    done = Some(false);
                }
            });
            if let Some(go) = done {
                let r = chat.rename.take().unwrap_or_default();
                if go && !r.new_code.is_empty() && r.new_code != r.code {
                    if emote_code_ok(&r.new_code) {
                        let mut fields = vec![
                            ("code".to_owned(), Json::Str(r.code)),
                            ("newCode".to_owned(), Json::Str(r.new_code)),
                        ];
                        if r.global {
                            fields.push(("global".into(), Json::Bool(true)));
                        }
                        actions.push(Action::Live(LiveAction::Command(tools_command(
                            ChannelAction::RenameEmote,
                            fields,
                        ))));
                    } else {
                        actions.push(Action::Live(LiveAction::ToolsNote(BAD_CODE.into())));
                    }
                }
            }
            ui.add_space(6.0);
        }
        ui.spacing_mut().item_spacing.y = 6.0;
        kit::field(
            ui,
            &mut chat.upload_code,
            Id::unique("live-emote-code"),
            "Code, e.g. blHype",
            w,
            32.0,
            25,
        );
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let pick = kit::button(ui, "Choose an image…", false, true);
            widgets::probe(ui, || "live:mod:emote:file".into(), pick.rect, None);
            if pick.clicked() {
                actions.push(Action::Live(LiveAction::PickEmoteFile));
            }
            ui.label(
                RichText::new(tools.file.as_deref().unwrap_or("No file chosen"))
                    .font(font(12.0, Weight::Regular))
                    .color(style::DIM),
            );
        });
        if tools.admin {
            let wheres = vec![
                tools.channel_label.clone(),
                "BeatLeader (global)".to_owned(),
            ];
            let (r, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
            if let Some(k) = widgets::dropdown(
                &mut chat.select_open,
                ui,
                r,
                "live-emote-where",
                &wheres,
                Some(usize::from(chat.upload_global)),
                true,
            ) {
                chat.upload_global = k == 1;
                chat.select_open = None;
            }
        }
        kit::none(
            ui,
            "PNG, GIF or WebP up to 256 KB; square, 112 × 112 looks best.",
        );
        let go = kit::button(
            ui,
            if tools.busy { "Uploading…" } else { "Upload" },
            false,
            !tools.busy,
        );
        widgets::probe(ui, || "live:mod:emote:upload".into(), go.rect, None);
        if go.clicked() && !tools.busy {
            actions.push(Action::Live(LiveAction::UploadEmote {
                code: bsr_shell_core::number::js_trim(&chat.upload_code).to_owned(),
                global: tools.admin && chat.upload_global,
            }));
        }
    }
}
