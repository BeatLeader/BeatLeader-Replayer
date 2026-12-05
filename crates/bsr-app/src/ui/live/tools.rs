//! The drawer's tools (PROTOCOL 2.5-2.7): the request queue's settings, the channel's commands and their editor, its
//! emotes (rename, delete, upload).

use bsr_shell_core::json::Json;
use bsr_shell_core::number::js_number;
use bsr_shell_live::chat::compose::{Command, CommandKind};
use bsr_shell_live::chat::texts::length_text;
use bsr_shell_live::chat::tools::{command_fields, CommandForm};
use egui::{vec2, Id, RichText, Sense};

use super::kit::{self, ERROR, RIGHT};
use super::state::{CommandEditor, Reaction};
use crate::app::live::{ChannelAction, CommandRequest, LiveAction, ModDrawer, Route};
use crate::ui::style::{self, font, Weight};
use crate::ui::widgets;
use crate::ui::{Action, Ui};

const ROLES: [(&str, &str); 4] = [
    ("viewer", "Everyone"),
    ("vip", "VIPs and up"),
    ("moderator", "Moderators and up"),
    ("broadcaster", "The streamer"),
];
const LENGTHS: [f64; 6] = [0.0, 180.0, 240.0, 300.0, 420.0, 600.0];

fn tools_command(action: ChannelAction, fields: Vec<(String, Json)>) -> CommandRequest {
    CommandRequest::new(action, fields, Route::Tools)
}

fn request_settings(key: &str, value: Json) -> Action {
    Action::Live(LiveAction::Command(tools_command(
        ChannelAction::RequestSettings,
        vec![(key.to_owned(), value)],
    )))
}

fn label_row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(30.0);
        ui.label(RichText::new(label).font(font(13.0, Weight::Regular)));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add);
    });
}

impl Ui {
    pub(super) fn live_tools(
        &mut self,
        ui: &mut egui::Ui,
        drawer: &ModDrawer,
        pictures: &[Option<(egui::TextureId, egui::Vec2)>],
        actions: &mut Vec<Action>,
    ) {
        if let Some(note) = &drawer.note {
            ui.add_space(8.0);
            kit::line(ui, note, RIGHT);
        }
        if let Some(s) = &drawer.requests {
            self.request_section(ui, s, actions);
        }
        if let Some(commands) = &drawer.commands {
            self.command_section(ui, commands, actions);
        }
        if drawer.emotes.is_some() {
            self.emote_section(ui, drawer, pictures, actions);
        }
    }

    fn number_row(
        &mut self,
        ui: &mut egui::Ui,
        s: &Json,
        (label, key, min, max, unit): (&str, &'static str, f64, f64, &str),
        actions: &mut Vec<Action>,
    ) {
        let saved = s.get(key).and_then(Json::as_f64).unwrap_or(0.0);
        let chat = &mut self.live_chat;
        label_row(ui, label, |ui| {
            if !unit.is_empty() {
                ui.label(
                    RichText::new(unit)
                        .font(font(11.0, Weight::Regular))
                        .color(style::FAINT),
                );
            }
            let text = chat.numbers.entry(key).or_insert_with(|| js_number(saved));
            let resp = kit::field(
                ui,
                text,
                Id::unique(("live-number", key)),
                "",
                64.0,
                28.0,
                6,
            );
            if resp.lost_focus() {
                let v = bsr_shell_core::number::js_string_to_number(text).floor();
                if v >= min && v <= max && v != saved {
                    actions.push(request_settings(key, Json::Num(v)));
                }
                chat.numbers.remove(key);
            } else if !resp.has_focus() {
                *text = js_number(saved);
            }
        });
    }

    fn request_section(&mut self, ui: &mut egui::Ui, s: &Json, actions: &mut Vec<Action>) {
        let on = |k: &str| s.get(k).is_some_and(Json::truthy);
        kit::section(ui, "Song requests", false);
        if let Some(v) = kit::check_row(ui, "Requests on (!bsr)", on("enabled")) {
            actions.push(request_settings("enabled", Json::Bool(v)));
        }
        if !on("enabled") {
            return;
        }
        for (label, key) in [
            ("Queue open", "open"),
            ("The bot answers in chat", "announce"),
        ] {
            if let Some(v) = kit::check_row(ui, label, on(key)) {
                actions.push(request_settings(key, Json::Bool(v)));
            }
        }
        for spec in [
            ("Queue size", "maxQueue", 1.0, 100.0, ""),
            ("Per viewer", "maxPerUser", 1.0, 20.0, ""),
            ("Per VIP", "maxPerVip", 1.0, 20.0, ""),
            ("Cooldown", "cooldown", 0.0, 3600.0, "s"),
        ] {
            self.number_row(ui, s, spec, actions);
        }
        let longest = s.get("maxDuration").and_then(Json::as_f64).unwrap_or(0.0);
        let mut values: Vec<f64> = LENGTHS.to_vec();
        if longest != 0.0 && !values.contains(&longest) {
            values.push(longest);
        }
        let labels: Vec<String> = values
            .iter()
            .map(|v| {
                if *v == 0.0 {
                    "Any".into()
                } else {
                    length_text(&Json::Num(*v))
                }
            })
            .collect();
        let current = values.iter().position(|v| *v == longest).unwrap_or(0);
        let chat = &mut self.live_chat;
        label_row(ui, "Longest song", |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(96.0, 28.0), Sense::hover());
            if let Some(k) = widgets::dropdown(
                &mut chat.select_open,
                ui,
                r,
                "live-longest",
                &labels,
                Some(current),
                true,
            ) {
                chat.select_open = None;
                actions.push(request_settings("maxDuration", Json::Num(values[k])));
            }
        });
        self.number_row(
            ui,
            s,
            ("No repeats for", "noRepeatMinutes", 0.0, 1440.0, "min"),
            actions,
        );
        let modes = s.get("modes").and_then(Json::as_array).unwrap_or(&[]);
        let standard = modes.len() == 1 && modes[0].as_str() == Some("Standard");
        if let Some(v) = kit::check_row(ui, "Standard maps only", standard) {
            let modes = if v {
                vec![Json::str("Standard")]
            } else {
                Vec::new()
            };
            actions.push(request_settings("modes", Json::Arr(modes)));
        }
        let role = s.get("minRole").and_then(Json::as_str).unwrap_or("viewer");
        let labels: Vec<String> = ROLES[..3].iter().map(|(_, l)| (*l).to_owned()).collect();
        let current = ROLES[..3].iter().position(|(r, _)| *r == role);
        let chat = &mut self.live_chat;
        label_row(ui, "Who may request", |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(150.0, 28.0), Sense::hover());
            if let Some(k) = widgets::dropdown(
                &mut chat.select_open,
                ui,
                r,
                "live-who",
                &labels,
                current,
                true,
            ) {
                chat.select_open = None;
                actions.push(request_settings("minRole", Json::str(ROLES[k].0)));
            }
        });
    }

    fn command_section(
        &mut self,
        ui: &mut egui::Ui,
        commands: &[Command],
        actions: &mut Vec<Action>,
    ) {
        kit::section(ui, "Commands", false);
        if commands.is_empty() {
            kit::none(ui, "No commands of this channel yet.");
        }
        let chat = &mut self.live_chat;
        for c in commands {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.label(
                    RichText::new(&c.name)
                        .font(font(12.0, Weight::Regular))
                        .color(egui::Color32::from_rgb(0xff, 0xd2, 0x8a))
                        .background_color(style::rgba(255, 255, 255, 0.1)),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if kit::confirm(
                        ui,
                        &mut chat.armed,
                        &format!("delete-command-{}", c.name),
                        "Delete",
                        "Sure?",
                        false,
                    ) {
                        actions.push(Action::Live(LiveAction::Command(tools_command(
                            ChannelAction::DeleteCommand,
                            vec![("name".to_owned(), Json::str(&c.name))],
                        ))));
                    }
                    if kit::link(ui, "Edit", false).clicked() {
                        chat.command_form = Some(CommandEditor {
                            existing: true,
                            form: CommandForm {
                                name: c.name.clone(),
                                kind: if c.kind == Some(CommandKind::Streamer) {
                                    "streamer"
                                } else {
                                    "text"
                                }
                                .into(),
                                response: c.response.clone(),
                                description: c.description.clone(),
                                usage: c.usage.clone(),
                                min_role: c.min_role.clone().unwrap_or_else(|| "viewer".into()),
                                cooldown: js_number(c.cooldown),
                                aliases: c.aliases.join(" "),
                            },
                            error: None,
                        });
                    }
                    let what = format!(
                        "{}{}",
                        if c.kind == Some(CommandKind::Streamer) {
                            "streamer"
                        } else {
                            "text"
                        },
                        if c.aliases.is_empty() {
                            String::new()
                        } else {
                            format!(" · {}", c.aliases.join(" "))
                        }
                    );
                    ui.label(
                        RichText::new(what)
                            .font(font(12.0, Weight::Regular))
                            .color(style::DIM),
                    );
                });
            });
            ui.add_space(4.0);
        }
        if chat.command_form.is_none() {
            let add = kit::button(ui, "New command", false, true);
            widgets::probe(ui, || "live:mod:command:new".into(), add.rect, None);
            if add.clicked() {
                chat.command_form = Some(CommandEditor {
                    form: CommandForm {
                        kind: "text".into(),
                        min_role: "viewer".into(),
                        cooldown: "10".into(),
                        ..CommandForm::default()
                    },
                    ..CommandEditor::default()
                });
            }
            return;
        }
        self.command_editor(ui, actions);
    }

    fn command_editor(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let chat = &mut self.live_chat;
        let Some(editor) = &mut chat.command_form else {
            return;
        };
        let w = ui.available_width();
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.add_space(6.0);
        let f = &mut editor.form;
        ui.add_enabled_ui(!editor.existing, |ui| {
            kit::field(
                ui,
                &mut f.name,
                Id::unique("live-command-name"),
                "!name",
                w,
                32.0,
                25,
            );
        });
        let kinds = vec![
            "Text: the bot replies".to_owned(),
            "Streamer's: my software answers".to_owned(),
        ];
        let (r, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
        let kind = usize::from(f.kind == "streamer");
        if let Some(k) = widgets::dropdown(
            &mut chat.select_open,
            ui,
            r,
            "live-command-kind",
            &kinds,
            Some(kind),
            true,
        ) {
            f.kind = if k == 1 { "streamer" } else { "text" }.into();
            chat.select_open = None;
        }
        if f.kind != "streamer" {
            kit::area(
                ui,
                &mut f.response,
                Id::unique("live-command-response"),
                "The reply: {user} the one who asked, {args}, {song}, {link}",
                64.0,
                400,
            );
        }
        kit::field(
            ui,
            &mut f.description,
            Id::unique("live-command-description"),
            "What it does (the dropdown shows it)",
            w,
            32.0,
            100,
        );
        kit::field(
            ui,
            &mut f.usage,
            Id::unique("live-command-usage"),
            "Usage, e.g. !beast [on|off]",
            w,
            32.0,
            100,
        );
        kit::field(
            ui,
            &mut f.aliases,
            Id::unique("live-command-aliases"),
            "Aliases, e.g. !dc !disc",
            w,
            32.0,
            140,
        );
        let roles: Vec<String> = ROLES.iter().map(|(_, l)| (*l).to_owned()).collect();
        let role = ROLES
            .iter()
            .position(|(r, _)| *r == f.min_role)
            .unwrap_or(0);
        let (r, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
        if let Some(k) = widgets::dropdown(
            &mut chat.select_open,
            ui,
            r,
            "live-command-role",
            &roles,
            Some(role),
            true,
        ) {
            f.min_role = ROLES[k].0.into();
            chat.select_open = None;
        }
        kit::field(
            ui,
            &mut f.cooldown,
            Id::unique("live-command-cooldown"),
            "Cooldown (s)",
            w,
            32.0,
            4,
        );
        if let Some(e) = &editor.error {
            kit::line(ui, e, ERROR);
        }
        let mut save = false;
        let mut cancel = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            save = kit::button(ui, "Save", false, true).clicked();
            cancel = kit::link(ui, "Cancel", false).clicked();
        });
        if cancel {
            chat.command_form = None;
            return;
        }
        if !save {
            return;
        }
        match command_fields(&editor.form) {
            Err(e) => editor.error = Some(e.into()),
            Ok(fields) => {
                editor.error = None;
                let name = fields
                    .first()
                    .map_or(String::new(), |(_, v)| v.to_js_string());
                let ticket = chat.ticket(Reaction::CommandSaved);
                actions.push(Action::Live(LiveAction::Command(
                    tools_command(ChannelAction::SetCommand, fields)
                        .ticket(ticket)
                        .done(format!("{name} saved.")),
                )));
            }
        }
    }
}
