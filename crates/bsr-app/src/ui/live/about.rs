//! The chat panel's About tab (PROTOCOL 2.9): the streamer's description with its URLs linked and their links; the
//! streamer's and admins' editor.

use bsr_shell_core::json::Json;
use bsr_shell_live::chat::tools::about_links;
use egui::{vec2, Id, Rect, RichText, Sense, Stroke, StrokeKind};

use super::kit::{self, ERROR};
use super::state::{AboutEditor, Reaction};
use crate::app::live::{AboutTab, ChannelAction, CommandRequest, LiveAction, Piece, Route};
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets;
use crate::ui::{Action, Ui};

const MAX_DESCRIPTION: usize = 2000;
const MAX_LINKS: usize = 10;
const MAX_TITLE: usize = 50;

impl Ui {
    pub(super) fn live_about_tab(
        &mut self,
        ui: &mut egui::Ui,
        body: Rect,
        about: &AboutTab,
        actions: &mut Vec<Action>,
    ) {
        let inner = body.shrink(12.0);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
        let chat = &mut self.live_chat;
        egui::ScrollArea::vertical()
            .id_salt("live-about")
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                ui.set_width(inner.width());
                ui.spacing_mut().item_spacing = vec2(0.0, 10.0);
                if let Some(form) = &mut chat.about_form {
                    if let Some(save) = about_form(ui, form) {
                        if save {
                            if let Some(links) = about_links(&form.links) {
                                let links = links
                                    .into_iter()
                                    .map(|(t, u)| {
                                        Json::Obj(vec![
                                            ("title".into(), Json::Str(t)),
                                            ("url".into(), Json::Str(u)),
                                        ])
                                    })
                                    .collect();
                                let fields = vec![
                                    ("description".to_owned(), Json::str(&form.description)),
                                    ("links".to_owned(), Json::Arr(links)),
                                ];
                                form.error = None;
                                let ticket = {
                                    let t = chat.next_ticket;
                                    chat.next_ticket += 1;
                                    chat.awaiting.push((t, Reaction::AboutSaved));
                                    t
                                };
                                actions.push(Action::Live(LiveAction::Command(
                                    CommandRequest::new(
                                        ChannelAction::SetAbout,
                                        fields,
                                        Route::Form,
                                    )
                                    .ticket(ticket),
                                )));
                            } else {
                                form.error =
                                    Some("Each link needs a title and an http(s) address.".into());
                            }
                        } else {
                            chat.about_form = None;
                        }
                    }
                    return;
                }
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    for p in &about.description {
                        match p {
                            Piece::Link(url) => {
                                let r = ui.add(
                                    egui::Label::new(
                                        RichText::new(url)
                                            .size(13.5)
                                            .color(egui::Color32::from_rgb(0x8f, 0xc2, 0xff)),
                                    )
                                    .sense(Sense::click()),
                                );
                                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                    actions.push(Action::OpenChatLink(url.clone()));
                                }
                            }
                            Piece::Text(t) => {
                                ui.label(RichText::new(t).size(13.5).color(style::TEXT));
                            }
                            _ => {}
                        }
                    }
                    if about.text.is_empty() {
                        kit::none(ui, "No description yet.");
                    }
                });
                if !about.links.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        for (title, url) in &about.links {
                            let f = font(12.5, Weight::Semibold);
                            let galley = ui.painter().layout_no_wrap(title.clone(), f, style::TEXT);
                            let (r, resp) = ui.allocate_exact_size(
                                galley.size() + vec2(24.0, 10.0),
                                Sense::CLICK,
                            );
                            let hovered = resp.hovered();
                            ui.painter().rect_filled(
                                r,
                                r.height() / 2.0,
                                if hovered {
                                    style::ACCENT_SOFT
                                } else {
                                    rgba(255, 255, 255, 0.06)
                                },
                            );
                            ui.painter().rect_stroke(
                                r,
                                r.height() / 2.0,
                                Stroke::new(
                                    1.0,
                                    if hovered {
                                        style::ACCENT
                                    } else {
                                        style::BORDER
                                    },
                                ),
                                StrokeKind::Inside,
                            );
                            ui.painter().galley(
                                r.center() - galley.size() / 2.0,
                                galley,
                                style::TEXT,
                            );
                            widgets::probe(ui, || format!("live:about:link:{title}"), r, None);
                            if resp.on_hover_text(url).clicked() {
                                actions.push(Action::OpenChatLink(url.clone()));
                            }
                        }
                    });
                }
                if about.can_edit && kit::button(ui, "Edit", false, true).clicked() {
                    chat.about_form = Some(AboutEditor {
                        description: about.text.clone(),
                        links: about.links.clone(),
                        error: None,
                    });
                }
            });
    }
}

/// The editor; Some(true): Save, Some(false): Cancel.
fn about_form(ui: &mut egui::Ui, form: &mut AboutEditor) -> Option<bool> {
    let mut done = None;
    kit::area(
        ui,
        &mut form.description,
        Id::unique("live-about-text"),
        "About this stream: what you play, when, the rules… (links work)",
        120.0,
        MAX_DESCRIPTION,
    );
    kit::section(ui, "Links", true);
    let mut remove = None;
    let w = ui.available_width();
    for (k, (title, url)) in form.links.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let half = (w - 30.0) / 2.0;
            kit::field(
                ui,
                title,
                Id::unique(("live-about-title", k)),
                "Title",
                half,
                32.0,
                MAX_TITLE,
            );
            kit::field(
                ui,
                url,
                Id::unique(("live-about-url", k)),
                "https://…",
                half,
                32.0,
                2000,
            );
            if kit::link(ui, "✕", false)
                .on_hover_text("Remove the link")
                .clicked()
            {
                remove = Some(k);
            }
        });
    }
    if let Some(k) = remove {
        form.links.remove(k);
    }
    if kit::link(ui, "Add a link", false).clicked() && form.links.len() < MAX_LINKS {
        form.links.push((String::new(), String::new()));
    }
    if let Some(e) = &form.error {
        kit::line(ui, e, ERROR);
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if kit::button(ui, "Save", false, true).clicked() {
            done = Some(true);
        }
        if kit::link(ui, "Cancel", false).clicked() {
            done = Some(false);
        }
    });
    done
}
