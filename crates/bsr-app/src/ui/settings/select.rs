use bsr_shell_core::json::Json;
use bsr_shell_core::settings::trails::{trail_type_row, TRAIL_TYPE};
use bsr_shell_core::settings::Settings;
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind};

use super::banner;
use super::reset::{row_reset, row_reset_to};
use crate::ui::focus;
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, glass, row, text_width};
use crate::ui::{Action, Ui};

const PRESET_KEY: &str = "colorPreset";
const CUSTOM_PRESET: &str = "custom";
const LIST_ROW_H: f32 = 26.0;
const LIST_MAX_H: f32 = 320.0;
pub(super) const ENVIRONMENT_KEY: &str = "environment";
const MAP_ENVIRONMENT: &str = "map";

/// An option's text: the Environment row's "map" option is named for the loaded map.
pub(super) fn option_text<'a>(
    key: &str,
    (value, text): &(&str, &'a str),
    environment: Option<&'a str>,
) -> &'a str {
    match environment {
        Some(name) if key == ENVIRONMENT_KEY && *value == MAP_ENVIRONMENT => name,
        _ => text,
    }
}

#[allow(clippy::too_many_arguments)]
fn select_row(
    ui: &egui::Ui,
    y: &mut f32,
    left: f32,
    width: f32,
    key: &str,
    label: &str,
    tip: &str,
    options: &[(&str, &str)],
) -> (Rect, Rect) {
    let r = Rect::from_min_size(pos2(left, *y), vec2(width, 36.0));
    *y += 38.0;
    if !tip.is_empty() {
        let _ = ui
            .interact(r, Id::unique("select-row").with(key), Sense::hover())
            .on_hover_text(tip);
    }
    let lr = row(ui, r, label);
    let f = font(12.5, Weight::Regular);
    let w = (options
        .iter()
        .map(|o| text_width(ui, o.1, &f))
        .fold(0.0, f32::max)
        + 8.0
        + 26.0)
        .min(190.0);
    let br = Rect::from_min_size(
        pos2(r.right() - 10.0 - w, r.center().y - 13.0),
        vec2(w, 26.0),
    );
    (lr, br)
}

impl Ui {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn color_preset(
        &mut self,
        ui: &egui::Ui,
        y: &mut f32,
        left: f32,
        width: f32,
        s: &Settings,
        label: &str,
        tip: &str,
        actions: &mut Vec<Action>,
    ) {
        let key = PRESET_KEY;
        let options = crate::app::color_preset_options();
        let r = Rect::from_min_size(pos2(left, *y), vec2(width, 36.0));
        *y += 38.0;
        if !tip.is_empty() {
            let _ = ui
                .interact(r, Id::unique("select-row").with(key), Sense::hover())
                .on_hover_text(tip);
        }
        let lr = row(ui, r, label);
        row_reset(ui, lr, &[key], s, actions);
        let f = font(12.5, Weight::Regular);
        let w = (options
            .iter()
            .map(|o| text_width(ui, o.1, &f))
            .fold(0.0, f32::max)
            + 8.0
            + 26.0)
            .min(170.0);
        let step = vec2(24.0, 26.0);
        let next_r =
            Rect::from_min_size(pos2(r.right() - 10.0 - step.x, r.center().y - 13.0), step);
        let br = Rect::from_min_size(
            pos2(next_r.left() - 4.0 - w, r.center().y - 13.0),
            vec2(w, 26.0),
        );
        let prev_r = Rect::from_min_size(pos2(br.left() - 4.0 - step.x, r.center().y - 13.0), step);
        self.select_box(ui, br, s, key, options, false, actions);
        let current = s.get(key).map(|j| j.to_js_string()).unwrap_or_default();
        let steps: Vec<&str> = options
            .iter()
            .map(|o| o.0)
            .filter(|v| *v != CUSTOM_PRESET)
            .collect();
        for (sr, dir, text, name) in [
            (prev_r, -1i32, "\u{2039}", "prev"),
            (next_r, 1, "\u{203a}", "next"),
        ] {
            let resp = ui
                .interact(sr, Id::unique("preset-step").with(dir), Sense::CLICK)
                .on_hover_text(if dir < 0 {
                    "Previous scheme"
                } else {
                    "Next scheme"
                });
            ui.painter().rect_filled(
                sr,
                8.0,
                if resp.hovered() {
                    rgba(255, 255, 255, 0.1)
                } else {
                    rgba(255, 255, 255, 0.05)
                },
            );
            ui.painter().text(
                sr.center(),
                Align2::CENTER_CENTER,
                text,
                font(15.0, Weight::Semibold),
                if resp.hovered() {
                    Color32::WHITE
                } else {
                    style::DIM
                },
            );
            widgets::probe(ui, || format!("step:{key}:{name}"), sr, None);
            let keys = focus::item(ui, resp.id, sr, 8.0, resp.clicked());
            if (resp.clicked() || keys.activate()) && !steps.is_empty() {
                let n = steps.len() as i32;
                let next = match steps.iter().position(|v| *v == current) {
                    None => {
                        if dir > 0 {
                            0
                        } else {
                            n - 1
                        }
                    }
                    Some(i) => (i as i32 + dir).rem_euclid(n),
                };
                actions.push(Action::Set(key.into(), Json::str(steps[next as usize])));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn select(
        &mut self,
        ui: &egui::Ui,
        y: &mut f32,
        left: f32,
        width: f32,
        s: &Settings,
        key: &'static str,
        label: &str,
        tip: &str,
        options: &[(&str, &str)],
        actions: &mut Vec<Action>,
    ) {
        let (lr, br) = select_row(ui, y, left, width, key, label, tip, options);
        let locked = self.held(ui, s, key, lr) || self.needs_login(key);
        if !locked {
            row_reset(ui, lr, &[key], s, actions);
        }
        self.select_box(ui, br, s, key, options, locked, actions);
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn trail_type_select(
        &mut self,
        ui: &egui::Ui,
        y: &mut f32,
        left: f32,
        width: f32,
        s: &Settings,
        label: &str,
        tip: &str,
        options: &[(&str, &str)],
        actions: &mut Vec<Action>,
    ) {
        let key = TRAIL_TYPE;
        let trail = trail_type_row(&|k| s.get(k).cloned());
        let options: &[(&str, &str)] = if trail.options.is_empty() {
            options
        } else {
            &trail.options
        };
        let (lr, br) = select_row(ui, y, left, width, key, label, tip, options);
        let locked = self.held(ui, s, key, lr);
        if !locked {
            let shown = trail
                .reset
                .and_then(|value| options.iter().find(|o| o.0 == value))
                .map(|o| o.1);
            row_reset_to(ui, lr, trail.keys, shown, s, actions);
        }
        let start = actions.len();
        self.select_list(ui, br, &trail.value, key, options, locked, actions);
        for action in &mut actions[start..] {
            if let Action::Set(k, Json::Str(value)) = action {
                if k == key {
                    *action = Action::TrailType(std::mem::take(value));
                }
            }
        }
    }

    fn needs_login(&self, key: &str) -> bool {
        key == "randomScoreSource" && !self.pane_logged_in
    }

    pub(super) fn held(&self, ui: &egui::Ui, s: &Settings, key: &str, label: Rect) -> bool {
        let tag = banner::row_tag(self.pane_ms.as_deref(), s, key, self.pane_tab);
        if let Some(t) = &tag {
            banner::paint_tag(ui, label, t, Id::unique("map-tag").with(key));
        }
        tag.is_some_and(|t| t.2)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn select_box(
        &mut self,
        ui: &egui::Ui,
        br: Rect,
        s: &Settings,
        key: &'static str,
        options: &[(&str, &str)],
        locked: bool,
        actions: &mut Vec<Action>,
    ) {
        let current = s.get(key).map(|j| j.to_js_string()).unwrap_or_default();
        self.select_list(ui, br, &current, key, options, locked, actions);
    }

    #[allow(clippy::too_many_arguments)]
    fn select_list(
        &mut self,
        ui: &egui::Ui,
        br: Rect,
        current: &str,
        key: &'static str,
        options: &[(&str, &str)],
        locked: bool,
        actions: &mut Vec<Action>,
    ) {
        let current = current.to_owned();
        let shown = options
            .iter()
            .find(|o| o.0 == current)
            .map_or(current.as_str(), |o| o.1);
        let f = font(12.5, Weight::Regular);
        let open = self.select_open == Some(key);
        let resp = ui.interact(br, Id::unique("select").with(key), Sense::CLICK);
        ui.painter().rect_filled(
            br,
            9.0,
            if resp.hovered() || open {
                rgba(255, 255, 255, 0.07)
            } else {
                rgba(0, 0, 0, 0.35)
            },
        );
        ui.painter().rect_stroke(
            br,
            9.0,
            Stroke::new(
                1.0,
                if open {
                    rgba(232, 49, 125, 0.6)
                } else if resp.hovered() {
                    rgba(255, 255, 255, 0.16)
                } else {
                    style::BORDER
                },
            ),
            StrokeKind::Inside,
        );
        ui.painter().text(
            pos2(br.left() + 8.0, br.center().y),
            Align2::LEFT_CENTER,
            shown,
            f.clone(),
            style::TEXT,
        );
        let cx = br.right() - 14.0;
        let cy = br.center().y;
        let chevron = [
            pos2(cx - 3.0, cy - 1.5),
            pos2(cx, cy + 1.5),
            pos2(cx + 3.0, cy - 1.5),
        ];
        ui.painter().line_segment(
            [chevron[0], chevron[1]],
            Stroke::new(1.6, rgba(255, 255, 255, 0.64)),
        );
        ui.painter().line_segment(
            [chevron[1], chevron[2]],
            Stroke::new(1.6, rgba(255, 255, 255, 0.64)),
        );
        widgets::probe(ui, || format!("select:{key}"), br, None);
        let keys = focus::item(ui, resp.id, br, 9.0, resp.clicked());
        if locked {
            banner::dim(ui, br);
            if open {
                self.select_open = None;
            }
            return;
        }
        if resp.clicked() {
            self.select_open = if open { None } else { Some(key) };
        }
        let idx = options.iter().position(|o| o.0 == current);
        let n = options.len();
        let mut moved = false;
        if n > 0 && !keys.0.is_empty() {
            use focus::Key as K;
            if !open {
                for k in &keys.0 {
                    match k {
                        K::Space | K::Enter | K::Open => {
                            self.select_open = Some(key);
                            focus::set_active(Some(idx.unwrap_or(0)));
                        }
                        K::Down | K::Up => {
                            let i = match idx {
                                None => 0,
                                Some(i) if *k == K::Down => (i + 1).min(n - 1),
                                Some(i) => i.saturating_sub(1),
                            };
                            if Some(i) != idx {
                                actions.push(Action::Set(key.into(), Json::str(options[i].0)));
                            }
                        }
                        _ => {}
                    }
                }
            } else {
                let texts: Vec<&str> = options.iter().map(|o| o.1).collect();
                let mut active = focus::active().or(idx).unwrap_or(0).min(n - 1);
                for k in &keys.0 {
                    match k {
                        K::Up | K::Down | K::PageUp | K::PageDown | K::Home | K::End => {
                            active = focus::list_move(active, n, k);
                            moved = true;
                        }
                        K::Enter | K::Space => {
                            self.select_open = None;
                            focus::set_active(None);
                            if options[active].0 != current {
                                actions.push(Action::Set(key.into(), Json::str(options[active].0)));
                            }
                            return;
                        }
                        K::Char(c) => {
                            let typed = focus::type_ahead(*c);
                            if let Some(i) = focus::find_typed(&texts, active, &typed) {
                                active = i;
                                moved = true;
                            }
                        }
                        _ => {}
                    }
                }
                focus::set_active(Some(active));
            }
        }
        let open = self.select_open == Some(key);
        let active = if open && focus::focused() == Some(resp.id) {
            focus::active()
        } else {
            None
        };
        if open {
            let lh = LIST_ROW_H;
            let full = lh * options.len() as f32;
            let list = Rect::from_min_size(
                pos2(br.left(), br.bottom() + 4.0),
                vec2(br.width().max(140.0), full.min(LIST_MAX_H) + 8.0),
            );
            self.places.select.extend([br, list]);
            self.places.panels.extend([br, list]);
            egui::Area::new(Id::unique("select-list").with(key))
                .fixed_pos(list.min)
                .order(egui::Order::Tooltip)
                .interactable(true)
                .show(ui.ctx(), |ui| {
                    let (list, _) = ui.allocate_exact_size(list.size(), Sense::CLICK);
                    glass(ui, list, 9.0, Color32::from_rgb(0x1b, 0x1b, 0x22));
                    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(list.shrink(4.0)));
                    let chosen = options.iter().position(|o| o.0 == current);
                    let mut scroll = egui::ScrollArea::vertical()
                        .id_salt(("select-scroll", key))
                        .max_height(list.height() - 8.0)
                        .auto_shrink([false, false]);
                    if full > LIST_MAX_H
                        && ui.ctx().memory(|m| {
                            m.data
                                .get_temp::<bool>(Id::unique("select-scrolled").with(key))
                                .is_none()
                        })
                    {
                        ui.ctx().memory_mut(|m| {
                            m.data
                                .insert_temp(Id::unique("select-scrolled").with(key), true)
                        });
                        scroll = scroll.vertical_scroll_offset(
                            (chosen.unwrap_or(0) as f32 * lh - 140.0).max(0.0),
                        );
                    }
                    scroll.show(&mut inner, |ui| {
                        let (list, _) =
                            ui.allocate_exact_size(vec2(list.width() - 8.0, full), Sense::hover());
                        let list = list.expand2(vec2(4.0, 0.0)).translate(vec2(0.0, -4.0));
                        for (i, (value, text)) in options.iter().enumerate() {
                            let or = Rect::from_min_size(
                                pos2(list.left() + 4.0, list.top() + 4.0 + i as f32 * lh),
                                vec2(list.width() - 8.0, lh),
                            );
                            let o = ui.interact(
                                or,
                                Id::unique("option").with(key).with(i),
                                Sense::CLICK,
                            );
                            let on = *value == current;
                            let keyed = active == Some(i);
                            if keyed && moved {
                                ui.scroll_to_rect(or, None);
                            }
                            ui.painter().rect_filled(
                                or,
                                6.0,
                                if o.hovered() || keyed {
                                    rgba(255, 255, 255, 0.1)
                                } else if on {
                                    style::ACCENT_SOFT
                                } else {
                                    Color32::TRANSPARENT
                                },
                            );
                            if keyed {
                                widgets::probe(
                                    ui,
                                    || format!("optionActive:{key}:{value}"),
                                    or,
                                    Some(on),
                                );
                            }
                            ui.painter().text(
                                pos2(or.left() + 8.0, or.center().y),
                                Align2::LEFT_CENTER,
                                *text,
                                f.clone(),
                                Color32::WHITE,
                            );
                            widgets::probe(ui, || format!("option:{key}:{value}"), or, Some(on));
                            if o.clicked() {
                                self.select_open = None;
                                if !on {
                                    actions.push(Action::Set(key.into(), Json::str(value)));
                                }
                            }
                        }
                    });
                });
        } else {
            ui.ctx().memory_mut(|m| {
                m.data
                    .remove::<bool>(Id::unique("select-scrolled").with(key))
            });
        }
    }
}
