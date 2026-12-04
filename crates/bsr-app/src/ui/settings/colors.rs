use bsr_shell_core::json::Json;
use bsr_shell_play::settings_apply::{profile_unset_shows, PROFILE_KEYS};
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense};

use super::banner;
use super::panes;
use super::rows::{colour_field, hex_rgb, parse_hex_rgb, PaneCtx};
use crate::ui::focus;
use crate::ui::icons::Icon;
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, hint, pill, text_width};
use crate::ui::{Action, Ui};

const CELL_MIN_W: f32 = 96.0;
const CELL_GAP: f32 = 6.0;
const SWATCH_H: f32 = 30.0;
/// The page's 0.4 opacity of a disabled grid: egui's disabled Ui is x0.5.
const DISABLED_EXTRA_OPACITY: f32 = 0.8;

fn cell_grid(n: usize, left: f32, width: f32, y: f32) -> (Rect, impl Fn(usize) -> Rect) {
    let inner = width - 20.0;
    let cols = (((inner + CELL_GAP) / (CELL_MIN_W + CELL_GAP)).floor() as usize).max(1);
    let cw = (inner - CELL_GAP * (cols - 1) as f32) / cols as f32;
    let ch = 8.0 + SWATCH_H + 4.0 + 14.0 + 8.0;
    let rows = n.div_ceil(cols);
    let grid = Rect::from_min_size(
        pos2(left + 10.0, y + 6.0),
        vec2(inner, rows as f32 * (ch + CELL_GAP) - CELL_GAP),
    );
    (grid, move |k: usize| {
        Rect::from_min_size(
            pos2(
                grid.left() + (k % cols) as f32 * (cw + CELL_GAP),
                grid.top() + (k / cols) as f32 * (ch + CELL_GAP),
            ),
            vec2(cw, ch),
        )
    })
}

fn swatch_rect(cell: Rect) -> Rect {
    Rect::from_center_size(
        pos2(cell.center().x, cell.top() + 8.0 + 15.0),
        vec2(44.0, SWATCH_H),
    )
}

fn label_y(cell: Rect) -> f32 {
    cell.top() + 8.0 + 30.0 + 4.0 + 7.0
}

impl Ui {
    pub(super) fn scheme_colours(
        &self,
        ui: &mut egui::Ui,
        y: &mut f32,
        cx: PaneCtx,
        actions: &mut Vec<Action>,
    ) {
        let s = cx.s;
        let cells = panes::scheme_cells();
        let (grid, cell) = cell_grid(cells.len(), cx.left, cx.width, *y);
        let lf = font(11.0, Weight::Regular);
        let on = s.truthy("colorOverride");
        let notes_only = s.is("colorOverrideType", "notes");
        let before = actions.len();
        ui.scope_builder(egui::UiBuilder::new().max_rect(grid.expand(4.0)), |ui| {
            if !on {
                ui.disable();
                ui.multiply_opacity(DISABLED_EXTRA_OPACITY);
            }
            for (k, c) in cells.iter().enumerate() {
                let r = cell(k);
                ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
                    if c.lights && notes_only {
                        ui.multiply_opacity(0.35);
                    }
                    ui.painter().rect_filled(r, 12.0, rgba(255, 255, 255, 0.05));
                    let _ = ui
                        .interact(r, Id::unique("scheme-cell").with(c.key), Sense::hover())
                        .on_hover_text(c.title);
                    widgets::probe(ui, || format!("scheme:{}", c.key), r, Some(on));
                    let hex = s.get(c.key).map(Json::to_js_string).unwrap_or_default();
                    let mut rgb = parse_hex_rgb(&hex);
                    let cr = swatch_rect(r);
                    let locked = banner::row_tag(self.pane_ms.as_deref(), s, c.key, self.pane_tab)
                        .is_some_and(|t| t.2);
                    if colour_field(ui, cr, &mut rgb, locked) {
                        actions.push(Action::Set(c.key.into(), Json::str(&hex_rgb(rgb))));
                    }
                    ui.painter().text(
                        pos2(r.center().x, label_y(r)),
                        Align2::CENTER_CENTER,
                        c.label,
                        lf.clone(),
                        style::DIM,
                    );
                });
            }
        });
        if !on {
            actions.truncate(before);
        }
        *y = grid.bottom() + 6.0;
    }

    pub(super) fn reset_colours_button(
        &mut self,
        ui: &egui::Ui,
        y: &mut f32,
        cx: PaneCtx,
        actions: &mut Vec<Action>,
    ) {
        if !bsr_shell_play::settings_apply::colors_changed(cx.s, &cx.view.profile_colors) {
            return;
        }
        let f = font(12.5, Weight::Regular);
        let label = "Reset colors";
        let bw = 12.0 + 13.0 + 6.0 + text_width(ui, label, &f) + 12.0;
        let br = Rect::from_min_size(pos2(cx.left + 10.0, *y + 10.0), vec2(bw, 29.0));
        let response = pill(ui, br, Id::unique("reset-colors"), "", false, 12.5)
            .on_hover_text("Set every color back to its default.");
        self.icons.paint(
            ui,
            Icon::RotateRight,
            Rect::from_min_size(
                pos2(br.left() + 12.0, br.center().y - 6.5),
                vec2(13.0, 13.0),
            ),
            style::TEXT,
        );
        ui.painter().text(
            pos2(br.left() + 12.0 + 13.0 + 6.0, br.center().y),
            Align2::LEFT_CENTER,
            label,
            f,
            style::TEXT,
        );
        widgets::probe(ui, || "button:resetColors".into(), br, None);
        if widgets::activated(&response) {
            actions.push(Action::ResetColors);
        }
        *y = br.bottom() + 10.0;
    }
}

pub(super) fn profile_colours(
    ui: &mut egui::Ui,
    y: &mut f32,
    cx: PaneCtx,
    actions: &mut Vec<Action>,
) {
    let view = cx.view;
    let cells = panes::profile_cells();
    let (grid, cell) = cell_grid(cells.len(), cx.left, cx.width, *y);
    let applies = view.profile_applies;
    ui.scope_builder(egui::UiBuilder::new().max_rect(grid.expand(4.0)), |ui| {
        if !applies {
            ui.multiply_opacity(0.55);
        }
        for (k, c) in cells.iter().enumerate() {
            let Some(i) = PROFILE_KEYS.iter().position(|p| *p == c.key) else {
                continue;
            };
            profile_cell(ui, cell(k), c, i, view.profile_colors[i].clone(), actions);
        }
    });
    *y = grid.bottom() + 6.0;
    if !view.profile_note.is_empty() {
        let h = hint(
            ui,
            pos2(cx.left + 10.0, *y + 2.0),
            cx.width - 20.0,
            &view.profile_note,
            style::FAINT,
        );
        widgets::probe(
            ui,
            || format!("profile:note:{}", view.profile_note),
            Rect::from_min_size(pos2(cx.left + 10.0, *y + 2.0), vec2(cx.width - 20.0, h)),
            Some(applies),
        );
        *y += h + 8.0;
    }
}

fn profile_cell(
    ui: &mut egui::Ui,
    r: Rect,
    c: &panes::ColourCell,
    index: usize,
    set: Option<String>,
    actions: &mut Vec<Action>,
) {
    let key = c.key;
    let lf = font(11.0, Weight::Regular);
    ui.painter().rect_filled(r, 12.0, rgba(255, 255, 255, 0.05));
    let _ = ui
        .interact(r, Id::unique("profile-cell").with(key), Sense::hover())
        .on_hover_text(c.title);
    widgets::probe(ui, || format!("profile:{key}"), r, Some(set.is_some()));
    let hex = set
        .clone()
        .unwrap_or_else(|| profile_unset_shows(index).to_owned());
    let byte =
        |j: usize| u8::from_str_radix(hex.get(1 + j..3 + j).unwrap_or("00"), 16).unwrap_or(0);
    let mut rgb = [byte(0), byte(2), byte(4)];
    let cr = swatch_rect(r);
    widgets::probe(ui, || format!("profile:swatch:{key}"), cr, None);
    let changed = ui
        .scope_builder(egui::UiBuilder::new().max_rect(cr), |ui| {
            if set.is_none() {
                ui.multiply_opacity(0.35);
            }
            widgets::colour_button_keyed(ui, &mut rgb)
        })
        .inner;
    if changed {
        actions.push(Action::ProfileColor(index, Some(hex_rgb(rgb))));
    }
    let ly = label_y(r);
    let suffix = if set.is_none() { " (not set)" } else { "" };
    let lw = text_width(ui, c.label, &lf);
    let sw = text_width(ui, suffix, &lf);
    let lx = r.center().x - (lw + sw) / 2.0;
    ui.painter().text(
        pos2(lx, ly),
        Align2::LEFT_CENTER,
        c.label,
        lf.clone(),
        style::DIM,
    );
    if !suffix.is_empty() {
        ui.painter().text(
            pos2(lx + lw, ly),
            Align2::LEFT_CENTER,
            suffix,
            lf,
            style::FAINT,
        );
    }
    if set.is_some() {
        clear_profile_colour(ui, r, key, index, actions);
    }
}

fn clear_profile_colour(
    ui: &egui::Ui,
    cell: Rect,
    key: &str,
    index: usize,
    actions: &mut Vec<Action>,
) {
    let xr = Rect::from_min_size(
        pos2(cell.right() - 4.0 - 18.0, cell.top() + 2.0),
        vec2(18.0, 18.0),
    );
    let response = ui
        .interact(xr, Id::unique("profile-clear").with(key), Sense::CLICK)
        .on_hover_text("Not set");
    ui.painter().circle_filled(
        xr.center(),
        9.0,
        if response.hovered() {
            rgba(255, 255, 255, 0.24)
        } else {
            rgba(255, 255, 255, 0.12)
        },
    );
    ui.painter().text(
        xr.center(),
        Align2::CENTER_CENTER,
        "×",
        font(12.0, Weight::Regular),
        if response.hovered() {
            Color32::WHITE
        } else {
            style::DIM
        },
    );
    widgets::probe(ui, || format!("profile:clear:{key}"), xr, None);
    let keys = focus::item(ui, response.id, xr, 9.0, response.clicked());
    if response.clicked() || keys.activate() {
        actions.push(Action::ProfileColor(index, None));
    }
}
