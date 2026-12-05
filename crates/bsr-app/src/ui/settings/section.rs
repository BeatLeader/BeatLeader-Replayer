use std::time::Instant;

use bsr_shell_core::json::Json;
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense};

use super::banner;
use super::panes::{Control, HintSeg, Item, Only};
use super::reset::{control_keys, reset_changed, reset_value};
use super::rows::{replay_data_missing, PaneCtx};
use super::sub_tabs::{scope_of, SubTab};
use super::{tabs, ResetToast, Tab};
use crate::app::custom_models::ModelKind;
use crate::app::reesabers::Scope;
use crate::ui::focus;
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, text_width};
use crate::ui::{Action, NotesChoice, Ui, View};

const PHONE_MAX_W: f32 = 640.0;

fn linked_tab_shown(tab: Tab, view: &View) -> bool {
    tab.shown_on_map(view) && tabs().iter().any(|(t, _)| *t == tab)
}

/// The keys a section's Reset sets back, selects last: a preset select re-applies what it stands for.
fn section_keys(section: &[&Item]) -> Vec<String> {
    let mut keys: Vec<(bool, String)> = section
        .iter()
        .flat_map(|i| match i {
            Item::Row { controls, .. } => controls
                .iter()
                .flat_map(|c| {
                    control_keys(c)
                        .into_iter()
                        .map(move |k| (matches!(c, Control::Select { .. }), k))
                })
                .collect::<Vec<_>>(),
            Item::Special(special) => special
                .keys()
                .iter()
                .map(|k| (false, (*k).to_owned()))
                .collect(),
            _ => Vec::new(),
        })
        .collect();
    keys.sort_by_key(|(select, _)| *select);
    keys.into_iter().map(|(_, k)| k).collect()
}

impl Ui {
    pub(super) fn markup_tab(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        cx: PaneCtx,
        items: &'static [Item],
        actions: &mut Vec<Action>,
    ) {
        let mut items = items;
        if let Some(scope) = scope_of(self.tab) {
            match self.sub_tab_strip(ui, y, cx, scope) {
                SubTab::Settings => {}
                SubTab::ReeSabers => {
                    if let Some(v) = cx.view.reesabers.clone() {
                        self.reesabers.tab(
                            ui,
                            &mut self.icons,
                            &mut self.hsv.open_select,
                            y,
                            cx.left,
                            cx.width,
                            &v,
                            scope,
                            actions,
                        );
                    }
                    items = &[];
                }
                SubTab::Custom => {
                    let kind = match scope {
                        Scope::Sabers => ModelKind::Saber,
                        Scope::Notes => ModelKind::Note,
                    };
                    self.custom_model(ui, y, cx, kind, actions);
                    items = &[];
                }
            }
        }
        if self.tab == Tab::Walls {
            self.custom_model(ui, y, cx, ModelKind::Wall, actions);
        }
        let mut section_hidden = false;
        for (index, item) in items.iter().enumerate() {
            match item {
                Item::Header(title) => {
                    let section: Vec<&Item> = items[index + 1..]
                        .iter()
                        .take_while(|i| !matches!(i, Item::Header(_)))
                        .collect();
                    section_hidden = !self.section_shown(&section, cx.view);
                    if !section_hidden {
                        self.section_heading(ui, y, cx, title, &section, actions);
                    }
                }
                _ if section_hidden => {}
                Item::Special(special) => self.special(ui, y, *special, cx, actions),
                Item::Hint {
                    segs,
                    mod_tab,
                    only,
                } => self.markup_hint(ui, y, cx, segs, *mod_tab, *only),
                Item::Row { .. } => self.markup_row(ui, y, cx, item, actions),
            }
        }
        if self.tab == Tab::HitScores {
            self.hsv.tab(
                ui,
                &mut self.icons,
                y,
                cx.left,
                cx.width,
                cx.view,
                cx.s,
                actions,
            );
        }
        if self.tab == Tab::Graphics {
            self.app_display_rows(ui, y, cx, actions);
        }
    }

    fn section_shown(&self, section: &[&Item], view: &View) -> bool {
        section.iter().any(|i| match i {
            Item::Row { controls, .. } => !replay_data_missing(controls, view),
            Item::Special(_) => true,
            Item::Hint {
                mod_tab: Some(tab), ..
            } => linked_tab_shown(*tab, view),
            Item::Hint { .. } => self.tab.is_hand_built(),
            _ => false,
        })
    }

    fn section_heading(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        cx: PaneCtx,
        title: &'static str,
        section: &[&Item],
        actions: &mut Vec<Action>,
    ) {
        let view = cx.view;
        let heading_top = *y;
        cx.heading(ui, y, title);
        if self.scroll_section.as_deref() == Some(title) {
            self.scroll_section = None;
            ui.scroll_to_rect(
                Rect::from_min_max(pos2(cx.left, heading_top), pos2(cx.left + cx.width, *y)),
                Some(egui::Align::TOP),
            );
        }
        if self.tab == Tab::Playback
            && title == "Playback"
            && ui.ctx().content_rect().width() <= PHONE_MAX_W
        {
            self.phone_speed_row(ui, y, cx, actions);
        }
        if self.tab == Tab::Chroma && title == "Chroma" && !view.chroma_status.is_empty() {
            cx.status_hint(ui, y, &view.chroma_status, "chroma:status");
        }
        self.section_reset(ui, cx, heading_top, title, section, actions);
    }

    fn section_reset(
        &mut self,
        ui: &egui::Ui,
        cx: PaneCtx,
        heading_top: f32,
        title: &'static str,
        section: &[&Item],
        actions: &mut Vec<Action>,
    ) {
        let s = cx.s;
        let todo: Vec<String> = section_keys(section)
            .into_iter()
            .filter(|k| {
                reset_changed(s, k)
                    && !banner::row_tag(self.pane_ms.as_deref(), s, k, self.pane_tab)
                        .is_some_and(|t| t.2)
            })
            .collect();
        if todo.is_empty() {
            return;
        }
        let f = font(10.5, Weight::Regular);
        let w = text_width(ui, "Reset", &f) + 16.0;
        let rr = Rect::from_min_size(
            pos2(cx.left + cx.width - 10.0 - w, heading_top + 10.0),
            vec2(w, 18.0),
        );
        let response = ui
            .interact(rr, Id::unique("section-reset").with(title), Sense::CLICK)
            .on_hover_text(format!("Reset \"{title}\" to its defaults"));
        ui.painter().rect_filled(
            rr,
            6.0,
            if response.hovered() {
                rgba(232, 49, 125, 0.3)
            } else {
                rgba(255, 255, 255, 0.07)
            },
        );
        ui.painter().text(
            rr.center(),
            Align2::CENTER_CENTER,
            "Reset",
            f,
            if response.hovered() {
                Color32::WHITE
            } else {
                style::DIM
            },
        );
        widgets::probe(ui, || format!("sectionReset:{title}"), rr, None);
        let keys = focus::item(ui, response.id, rr, 6.0, response.clicked());
        if response.clicked() || keys.activate() {
            let before: Vec<(String, Json)> = todo
                .iter()
                .map(|k| (k.clone(), s.get(k).cloned().unwrap_or(Json::Null)))
                .collect();
            for k in &todo {
                actions.push(Action::Set(k.clone(), reset_value(k)));
            }
            let n = todo.len();
            self.reset_toast = Some(ResetToast {
                text: format!(
                    "\"{title}\" back to its defaults ({n} setting{}).",
                    if n > 1 { "s" } else { "" }
                ),
                before,
                shown_at: Instant::now(),
            });
        }
    }

    fn markup_hint(
        &mut self,
        ui: &egui::Ui,
        y: &mut f32,
        cx: PaneCtx,
        segs: &[HintSeg],
        mod_tab: Option<Tab>,
        only: Option<Only>,
    ) {
        let view = cx.view;
        if mod_tab.is_some_and(|m| !linked_tab_shown(m, view)) {
            return;
        }
        if only.is_some_and(|o| !o.shows(view.preview, view.notes == NotesChoice::Zen)) {
            return;
        }
        *y += 4.0;
        let (h, goto) = self.page_hint(ui, pos2(cx.left + 10.0, *y), cx.width - 20.0, segs);
        *y += h + 6.0;
        if let Some(tab) = goto.filter(|t| linked_tab_shown(*t, view)) {
            self.tab = tab;
            self.tab_chosen = true;
        }
    }
}
