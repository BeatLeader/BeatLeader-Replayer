use bsr_shell_core::json::Json;
use bsr_shell_core::number::js_number;
use bsr_shell_reesabers::{self as rs, Group, Input, Visibility, VisibilityMode};
use egui::{pos2, vec2, Align2, Id, Rect, Sense};

use super::controls::{button, select_row, toggle, two_places, SelectRow};
use super::ReeUi;
use crate::app::reesabers::{FileView, ReeAction, ReeView};
use crate::ui::icons::{Icon, Icons};
use crate::ui::style::{self, font, Weight};
use crate::ui::widgets::{self, range};
use crate::ui::Action;

type VisibilityWrite<'a> = &'a dyn Fn(&dyn Fn(&mut Visibility)) -> Action;

pub(super) struct VisibilityRows<'a> {
    pub visibility: &'a Visibility,
    /// What the mode does.
    pub what: &'a str,
    pub id: &'a dyn Fn(&str) -> String,
    /// An edit of the visibility as the action that saves it.
    pub write: VisibilityWrite<'a>,
}

pub(super) fn visibility_rows(
    ui: &egui::Ui,
    open: &mut Option<String>,
    y: &mut f32,
    x: f32,
    w: f32,
    rows: VisibilityRows,
    actions: &mut Vec<Action>,
) {
    let VisibilityRows {
        visibility,
        what,
        id,
        write,
    } = rows;
    let modes: Vec<String> = VisibilityMode::ALL
        .iter()
        .map(|mode| mode.name().to_owned())
        .collect();
    let picked = select_row(
        ui,
        open,
        y,
        x,
        w,
        SelectRow {
            label: "Mode",
            tip: what,
            id: &id("mode"),
            options: &modes,
            current: visibility.mode as usize,
        },
    );
    if let Some(mode) = picked.and_then(VisibilityMode::from_index) {
        actions.push(write(&|visibility| visibility.mode = mode));
    }
    if visibility.mode == VisibilityMode::Advanced {
        let layers: Vec<String> = std::iter::once("Saber (default)".to_owned())
            .chain(
                rs::VISIBILITY_LAYERS
                    .iter()
                    .enumerate()
                    .map(|(n, layer)| format!("{n} {layer}")),
            )
            .collect();
        let current = visibility
            .layer_override
            .map_or(0, |layer| layer as usize + 1);
        let picked = select_row(
            ui,
            open,
            y,
            x,
            w,
            SelectRow {
                label: "Layer",
                tip: "The layer it is drawn on.",
                id: &id("layer"),
                options: &layers,
                current,
            },
        );
        if let Some(k) = picked {
            actions.push(write(&|visibility| {
                visibility.layer_override = if k == 0 { None } else { Some((k - 1) as u8) }
            }));
        }
    }
    for flag in visibility.shown_flags() {
        let on = visibility.flag(flag);
        if toggle(ui, y, x, w, flag.label(), on, &id(flag.key()), "") {
            actions.push(write(&|visibility| *visibility.flag_mut(flag) = !on));
        }
    }
}

impl ReeUi {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn settings(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        open: &mut Option<String>,
        y: &mut f32,
        x: f32,
        w: f32,
        v: &ReeView,
        key: &'static str,
        i: usize,
        actions: &mut Vec<Action>,
    ) {
        let group = v.mine.list(key)[i].clone();
        let write = |edit: &dyn Fn(&mut Group)| {
            let mut next = v.mine.clone();
            if let Some(group) = rs::list_index(key).and_then(|list| next.lists[list].get_mut(i)) {
                edit(group);
            }
            Action::Ree(ReeAction::Mine(next))
        };
        let sub = |ui: &egui::Ui, y: &mut f32, title: &str| {
            *y += 4.0;
            ui.painter().text(
                pos2(x + 2.0, *y),
                Align2::LEFT_TOP,
                title,
                font(11.5, Weight::Semibold),
                style::DIM,
            );
            *y += 18.0;
        };
        let id = |name: &str| format!("{key}:{i}:{name}");
        let files: Vec<&FileView> = v
            .record(group.preset_id)
            .map(|record| {
                let category = rs::list_of(key).map(rs::SetupList::category);
                record
                    .files
                    .iter()
                    .filter(|file| {
                        category.is_some_and(|category| {
                            file.root_type
                                .is_some_and(|root| category.roots.contains(&root))
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        if files.len() > 1 {
            let options: Vec<String> = files
                .iter()
                .map(|file| {
                    format!(
                        "{} ({})",
                        file.name,
                        file.root_type
                            .and_then(|root| rs::ROOT_NAMES.get(root as usize))
                            .copied()
                            .unwrap_or("?")
                    )
                })
                .collect();
            let current = files
                .iter()
                .position(|file| file.id == group.file_id)
                .unwrap_or(0);
            let picked = select_row(
                ui,
                open,
                y,
                x,
                w,
                SelectRow {
                    label: "File",
                    tip: "Which of the preset's files this group uses.",
                    id: &id("file"),
                    options: &options,
                    current,
                },
            );
            if let Some(k) = picked {
                let file_id = files[k].id;
                actions.push(write(&|group| group.file_id = file_id));
            }
        }
        sub(ui, y, "Color");
        let types: Vec<String> = rs::COLOR_TYPES
            .iter()
            .map(|name| (*name).to_owned())
            .collect();
        let picked = select_row(
            ui,
            open,
            y,
            x,
            w,
            SelectRow {
                label: "Color mode",
                tip: "Original keeps the preset's colors; Notes color takes the notes' colors.",
                id: &id("type"),
                options: &types,
                current: group.color.kind as usize,
            },
        );
        if let Some(k) = picked {
            actions.push(write(&|group| group.color.kind = k as u8));
        }
        for input in rs::COLOR_INPUTS.iter().filter(|input| {
            input
                .types
                .is_none_or(|types| types.contains(&group.color.kind))
        }) {
            let Some(value) = group.color.input(input.key) else {
                continue;
            };
            if let Some(typed) = self.number(ui, y, x, w, input, value, &id(input.key)) {
                actions.push(write(&|group| {
                    if let Some(slot) = group.color.input_mut(input.key) {
                        *slot = typed;
                    }
                }));
            }
        }
        if group.color.kind == rs::NOTES_COLOR {
            let sources: Vec<String> = rs::COLOR_SOURCES
                .iter()
                .map(|name| (*name).to_owned())
                .collect();
            let picked = select_row(
                ui,
                open,
                y,
                x,
                w,
                SelectRow {
                    label: "Color from",
                    tip: "Which hand's notes color the group takes.",
                    id: &id("source"),
                    options: &sources,
                    current: group.color.color_source as usize,
                },
            );
            if let Some(k) = picked {
                actions.push(write(&|group| group.color.color_source = k as u8));
            }
        }
        sub(ui, y, "Tweaks");
        for (k, input) in rs::TWEAK_INPUTS.iter().enumerate() {
            if let Some(typed) = self.number(ui, y, x, w, input, group.tweaks.0[k], &id(input.key))
            {
                actions.push(write(&|group| group.tweaks.0[k] = typed));
            }
        }
        if toggle(ui, y, x, w, "Ignore smoothing", group.ignore_smoothing, &id("smoothing"), "In the game the group follows the hand without the mod's saber smoothing. The viewer has no smoothing, so it changes nothing here.") {
            let on = !group.ignore_smoothing;
            actions.push(write(&|group| group.ignore_smoothing = on));
        }
        sub(ui, y, "Visibility");
        visibility_rows(
            ui,
            open,
            y,
            x,
            w,
            VisibilityRows {
                visibility: &group.visibility,
                what:
                    "Simple: where the group shows; Advanced: the one Unity layer it is drawn on.",
                id: &id,
                write: &|edit| write(&|group| edit(&mut group.visibility)),
            },
            actions,
        );
        *y += 4.0;
        let (r, reset) = button(
            ui,
            icons,
            x,
            *y,
            Some(Icon::RotateRight),
            "Reset settings",
            &id("reset"),
            true,
        );
        if reset {
            let (preset_id, file_id) = (group.preset_id, group.file_id);
            if let Some(fresh) = Group::new(&Json::Num(preset_id), &Json::Num(file_id)) {
                actions.push(write(&|group| *group = fresh.clone()));
            }
        }
        let mirrored = rs::mirror_group(&v.mine, key, i);
        if !matches!(mirrored, Ok(None)) {
            let (mirror_rect, copy) = button(
                ui,
                icons,
                r.right() + 6.0,
                *y,
                Some(Icon::Copy),
                "Copy to the other hand",
                &id("mirror"),
                mirrored.is_ok(),
            );
            let _ = ui
                .interact(
                    mirror_rect,
                    Id::unique(("ree-mirror-tip", key, i)),
                    Sense::hover(),
                )
                .on_hover_text(match &mirrored {
                    Err(full) => full.clone(),
                    Ok(_) => "Put this group on the other hand too.".to_owned(),
                });
            if let (true, Ok(Some(next))) = (copy, mirrored) {
                actions.push(Action::Ree(ReeAction::Mine(next)));
            }
        }
        *y += 40.0;
    }

    #[allow(clippy::too_many_arguments)]
    fn number(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        x: f32,
        w: f32,
        input: &Input,
        value: f64,
        id: &str,
    ) -> Option<f64> {
        let scale = if input.percent { 100.0 } else { 1.0 };
        let [low, high] = input.field;
        let r = Rect::from_min_size(pos2(x, *y), vec2(w, 32.0));
        widgets::row(ui, r, input.label);
        *y += 34.0;
        let field_width = 58.0;
        let unit = if input.percent { 14.0 } else { 0.0 };
        let field = Rect::from_min_size(
            pos2(r.right() - 10.0 - unit - field_width, r.center().y - 12.0),
            vec2(field_width, 24.0),
        );
        let slider_width = (w * 0.42).min(200.0);
        let slider = Rect::from_min_size(
            pos2(field.left() - 10.0 - slider_width, r.center().y - 12.0),
            vec2(slider_width, 24.0),
        );
        let (slider_min, slider_max) = (
            input.slider[0].min(value) * scale,
            input.slider[1].max(value) * scale,
        );
        let step = if input.percent { 1.0 } else { 0.01 };
        widgets::probe(ui, || format!("ree:range:{id}"), slider, None);
        let mut out = range(
            ui,
            slider,
            Id::unique(("ree-range", id)),
            value * scale,
            slider_min,
            slider_max,
            step,
        )
        .map(|dragged| (dragged / scale).clamp(low, high));
        let field_id = Id::unique(("ree-num", id));
        let shown = if input.percent {
            js_number((value * scale + 0.5).floor())
        } else {
            two_places(value)
        };
        let focused = ui.memory(|memory| memory.has_focus(field_id));
        let mut text = if focused {
            self.typed_numbers
                .get(id)
                .cloned()
                .unwrap_or_else(|| shown.clone())
        } else {
            shown
        };
        let edit = egui::TextEdit::singleline(&mut text)
            .id(field_id)
            .font(font(12.5, Weight::Regular))
            .text_color(style::TEXT)
            .margin(vec2(6.0, 4.0))
            .align(Align2::RIGHT_CENTER);
        let resp = ui.put(field, edit);
        widgets::probe(ui, || format!("ree:number:{id}"), field, None);
        self.typed_numbers.insert(id.to_owned(), text.clone());
        if resp.lost_focus() {
            self.typed_numbers.remove(id);
            let n = bsr_shell_hud::hsvedit::to_number(Some(&Json::Str(text)));
            if n.is_finite() {
                let typed = (n / scale).clamp(low, high);
                if typed != value {
                    out = Some(typed);
                }
            }
        }
        if input.percent {
            ui.painter().text(
                pos2(r.right() - 10.0, r.center().y),
                Align2::RIGHT_CENTER,
                "%",
                font(12.0, Weight::Regular),
                style::DIM,
            );
        }
        out
    }
}
