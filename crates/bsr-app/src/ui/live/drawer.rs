//! The moderation drawer beside the panel (above the bar on a narrow window): the chat's settings, a new poll or quiz,
//! clearing the chat, the tools, the moderators and VIPs, the timeouts and bans, the moderation log.

use std::collections::HashMap;
use std::sync::Arc;

use bsr_shell_core::json::Json;
use bsr_shell_core::number::{js_number, js_round};
use egui::{pos2, vec2, Id, Rect, RichText, Sense, Stroke};

use super::chat::NARROW;
use super::kit;
use super::state::{PollForm, Reaction};
use crate::app::live::{
    ChannelAction, ChatPanel, CommandRequest, LiveAction, ModDrawer, Person, Route,
};
use crate::ui::bar::popup_bottom;
use crate::ui::style::{self, font, Weight};
use crate::ui::widgets::{self, glass};
use crate::ui::{Action, Ui};

const DRAWER_W: f32 = 300.0;
const SLOW_MAX: f64 = 300.0;
const SLOW_STEP: f64 = 5.0;
const DURATIONS: [(f64, &str); 5] = [
    (30.0, "30 s"),
    (60.0, "1 min"),
    (120.0, "2 min"),
    (300.0, "5 min"),
    (600.0, "10 min"),
];
const REVEALS: [(f64, &str); 4] = [
    (-1.0, "Reveal by hand"),
    (0.0, "Reveal when voting closes"),
    (10.0, "Reveal 10 s after voting"),
    (30.0, "Reveal 30 s after voting"),
];
const MAX_QUESTION: usize = 120;
const MAX_OPTION: usize = 50;

fn settings_command(key: &str, value: Json) -> Action {
    Action::Live(LiveAction::Command(CommandRequest::new(
        ChannelAction::ChatSettings,
        vec![(key.to_owned(), value)],
        Route::Composer,
    )))
}

impl Ui {
    pub(super) fn live_drawer(
        &mut self,
        ui: &egui::Ui,
        screen: Rect,
        drawer: &ModDrawer,
        panel: &ChatPanel,
        images: &HashMap<String, Arc<Vec<u8>>>,
        actions: &mut Vec<Action>,
    ) {
        let (x, w, top, max_h) = if screen.width() <= NARROW {
            let bottom = popup_bottom(screen);
            let max_h = screen.height() * 0.6;
            let h = (self.live_chat.drawer_h + 24.0).clamp(80.0, max_h);
            (
                screen.left() + 8.0,
                screen.width() - 16.0,
                bottom - h,
                max_h,
            )
        } else {
            let max_h = screen.height() - style::BAR_H - 24.0;
            (
                screen.right() - style::GUTTER - 360.0 - DRAWER_W,
                DRAWER_W,
                screen.top() + 12.0,
                max_h,
            )
        };
        let h = (self.live_chat.drawer_h + 24.0).clamp(80.0, max_h);
        let rect = Rect::from_min_size(pos2(x, top), vec2(w, h));
        let emote_pictures: Vec<Option<(egui::TextureId, egui::Vec2)>> = drawer
            .emotes
            .as_ref()
            .map(|t| {
                t.list
                    .iter()
                    .map(|(e, _)| self.live_picture(&e.url, images))
                    .collect()
            })
            .unwrap_or_default();
        egui::Area::new(Id::unique("live-mod"))
            .fixed_pos(rect.min)
            .order(egui::Order::Middle)
            .show(ui.ctx(), |ui| {
                let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
                glass(ui, rect, style::RADIUS, style::PANEL);
                widgets::probe(ui, || "live:mod".into(), rect, None);
                let inner = rect.shrink(12.0);
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
                let out = egui::ScrollArea::vertical()
                    .id_salt("live-mod")
                    .max_height(inner.height())
                    .auto_shrink([false, true])
                    .show(&mut child, |ui| {
                        ui.set_width(inner.width());
                        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                        self.drawer_settings(ui, drawer, panel, actions);
                        self.live_tools(ui, drawer, &emote_pictures, actions);
                        people(ui, drawer, actions);
                        kit::section(ui, "Moderation log", false);
                        for line in &drawer.log {
                            ui.add_space(3.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(line)
                                        .font(font(12.0, Weight::Regular))
                                        .color(style::DIM),
                                )
                                .wrap(),
                            );
                            ui.add_space(3.0);
                            let w = ui.available_width();
                            let y = ui.cursor().top();
                            let x0 = ui.cursor().left();
                            ui.painter().hline(
                                x0..=x0 + w,
                                y,
                                Stroke::new(1.0, crate::ui::style::rgba(255, 255, 255, 0.05)),
                            );
                        }
                        if drawer.log.is_empty() {
                            kit::none(ui, "What moderators do from now on shows here.");
                        }
                    });
                self.live_chat.drawer_h = out.content_size.y;
            });
    }

    fn drawer_settings(
        &mut self,
        ui: &mut egui::Ui,
        drawer: &ModDrawer,
        panel: &ChatPanel,
        actions: &mut Vec<Action>,
    ) {
        let s = &drawer.settings;
        let on = |k: &str| s.get(k).is_some_and(Json::truthy);
        kit::section(ui, "Chat settings", true);
        if let Some(v) = kit::check_row(ui, "Chat on", on("enabled")) {
            actions.push(settings_command("enabled", Json::Bool(v)));
        }
        let saved = s.get("slowMode").and_then(Json::as_f64).unwrap_or(0.0);
        let shown = self.live_chat.slow_mode.unwrap_or(saved);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(RichText::new("Slow mode").font(font(13.0, Weight::Regular)));
            let out_w = 40.0;
            let w = ui.available_width() - out_w - 8.0;
            let (r, _) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
            if let Some(v) = widgets::range(
                ui,
                r,
                Id::unique("live-slow"),
                shown,
                0.0,
                SLOW_MAX,
                SLOW_STEP,
            ) {
                self.live_chat.slow_mode = Some(v);
            }
            let label = if js_round(shown) == 0.0 {
                "off".to_owned()
            } else {
                format!("{} s", js_number(shown))
            };
            ui.label(
                RichText::new(label)
                    .font(font(13.0, Weight::Regular))
                    .color(style::DIM),
            );
        });
        let released = !ui.input(|i| i.pointer.any_down());
        if let (Some(v), true) = (self.live_chat.slow_mode, released) {
            self.live_chat.slow_mode = None;
            if v != saved {
                actions.push(settings_command("slowMode", Json::Num(v)));
            }
        }
        for (label, key) in [
            ("Friends only", "friendsOnly"),
            ("Supporters only", "supportersOnly"),
            ("Links allowed", "linksAllowed"),
        ] {
            if let Some(v) = kit::check_row(ui, label, on(key)) {
                actions.push(settings_command(key, Json::Bool(v)));
            }
        }
        if drawer.emote_only {
            if let Some(v) = kit::check_row(ui, "Emotes only", on("emoteOnly")) {
                actions.push(settings_command("emoteOnly", Json::Bool(v)));
            }
        }
        ui.add_space(5.0);
        let chat = &mut self.live_chat;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let poll = kit::button(ui, drawer.poll_label, false, drawer.poll_enabled);
            widgets::probe(ui, || "live:mod:poll".into(), poll.rect, None);
            if poll.clicked() && drawer.poll_enabled {
                chat.poll_form = Some(PollForm::default());
            }
            if kit::confirm(
                ui,
                &mut chat.armed,
                "clear-chat",
                "Clear chat",
                "Clear everyone’s chat?",
                true,
            ) {
                actions.push(Action::Live(LiveAction::Command(CommandRequest::new(
                    ChannelAction::ClearChat,
                    Vec::new(),
                    Route::Composer,
                ))));
            }
        });
        ui.add_space(5.0);
        if chat.poll_form.is_some() {
            self.poll_form(ui, drawer.quiz, panel.server_now, actions);
        }
    }

    fn poll_form(
        &mut self,
        ui: &mut egui::Ui,
        quizzes: bool,
        server_now: f64,
        actions: &mut Vec<Action>,
    ) {
        let chat = &mut self.live_chat;
        let Some(form) = &mut chat.poll_form else {
            return;
        };
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.add_space(6.0);
        if quizzes {
            let (kinds, picked) = widgets::segmented_wrap(
                ui,
                ui.cursor().min,
                Id::unique("live-poll-kind"),
                &["Poll", "Quiz"],
                usize::from(form.quiz),
                false,
                12.0,
                ui.available_width(),
            );
            ui.add_space(kinds.height());
            if let Some(k) = picked {
                form.quiz = k == 1;
            }
        }
        let w = ui.available_width();
        let hint = if form.quiz {
            "Question (e.g. Who is the AI playing as?)"
        } else {
            "Question"
        };
        kit::field(
            ui,
            &mut form.question,
            Id::unique("live-poll-question"),
            hint,
            w,
            32.0,
            MAX_QUESTION,
        );
        for k in 0..form.options.len() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if form.quiz {
                    let mine = form.correct == Some(k);
                    let r = ui
                        .add(egui::RadioButton::new(mine, ""))
                        .on_hover_text("The right answer");
                    if r.clicked() {
                        form.correct = Some(k);
                    }
                }
                let hint = format!("Option {}{}", k + 1, if k > 1 { " (optional)" } else { "" });
                let fw = ui.available_width();
                kit::field(
                    ui,
                    &mut form.options[k],
                    Id::unique(("live-poll-option", k)),
                    &hint,
                    fw,
                    32.0,
                    MAX_OPTION,
                );
            });
        }
        let durations: Vec<String> = DURATIONS.iter().map(|(_, l)| (*l).to_owned()).collect();
        let (r, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
        if let Some(k) = widgets::dropdown(
            &mut chat.select_open,
            ui,
            r,
            "live-poll-duration",
            &durations,
            Some(form.duration),
            true,
        ) {
            form.duration = k;
            chat.select_open = None;
        }
        if form.quiz {
            if let Some(v) = kit::check_row(ui, "Hide the votes while voting", form.hide_votes) {
                form.hide_votes = v;
            }
            let reveals: Vec<String> = REVEALS.iter().map(|(_, l)| (*l).to_owned()).collect();
            let (r, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
            if let Some(k) = widgets::dropdown(
                &mut chat.select_open,
                ui,
                r,
                "live-poll-reveal",
                &reveals,
                Some(form.reveal),
                true,
            ) {
                form.reveal = k;
                chat.select_open = None;
            }
        }
        let go = kit::button(
            ui,
            if form.quiz {
                "Start the quiz"
            } else {
                "Start the poll"
            },
            false,
            true,
        );
        widgets::probe(ui, || "live:mod:poll:start".into(), go.rect, None);
        if !go.clicked() {
            return;
        }
        let filled: Vec<(usize, String)> = form
            .options
            .iter()
            .enumerate()
            .map(|(k, o)| (k, bsr_shell_core::number::js_trim(o).to_owned()))
            .filter(|(_, o)| !o.is_empty())
            .collect();
        let duration = DURATIONS[form.duration].0;
        let mut fields = vec![
            (
                "question".to_owned(),
                Json::str(bsr_shell_core::number::js_trim(&form.question)),
            ),
            (
                "options".to_owned(),
                Json::Arr(filled.iter().map(|(_, o)| Json::str(o)).collect()),
            ),
            ("duration".to_owned(), Json::Num(duration)),
        ];
        if form.quiz {
            let pick = filled.iter().position(|(k, _)| Some(*k) == form.correct);
            fields.push(("kind".into(), Json::str("quiz")));
            fields.push(("hideVotes".into(), Json::Bool(form.hide_votes)));
            if let Some(pick) = pick {
                fields.push(("correct".into(), Json::Num(pick as f64)));
                let after = REVEALS[form.reveal].0;
                if after >= 0.0 {
                    let at = js_round(server_now + (duration + after) * 1000.0);
                    fields.push(("revealAt".into(), Json::Num(at)));
                }
            }
        }
        let ticket = chat.ticket(Reaction::PollCreated);
        actions.push(Action::Live(LiveAction::Command(
            CommandRequest::new(ChannelAction::CreatePoll, fields, Route::Composer).ticket(ticket),
        )));
    }
}

fn person(ui: &mut egui::Ui, p: &Person, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(RichText::new(&p.name).font(font(13.0, Weight::Semibold)));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some((label, request)) = &p.action {
                if kit::link(ui, label, false).clicked() {
                    actions.push(Action::Live(LiveAction::Command(request.clone())));
                }
            }
            ui.label(
                RichText::new(&p.what)
                    .font(font(12.0, Weight::Regular))
                    .color(style::DIM),
            );
        });
    });
    ui.add_space(4.0);
}

fn people(ui: &mut egui::Ui, drawer: &ModDrawer, actions: &mut Vec<Action>) {
    let Some((mods, punished)) = &drawer.people else {
        return;
    };
    kit::section(ui, "Moderators and VIPs", false);
    for p in mods {
        person(ui, p, actions);
    }
    if mods.is_empty() {
        kit::none(ui, "None yet: a name’s menu in the chat makes one.");
    }
    kit::section(ui, "Timeouts and bans", false);
    for p in punished {
        person(ui, p, actions);
    }
    if punished.is_empty() {
        kit::none(ui, "Nobody.");
    }
}
