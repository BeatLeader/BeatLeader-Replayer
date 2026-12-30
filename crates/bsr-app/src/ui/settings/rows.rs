use bsr_shell_core::json::Json;
use bsr_shell_core::settings::trails::TRAIL_TYPE;
use bsr_shell_core::settings::Settings;
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke};

use super::banner;
use super::panes::{Control, Item};
use super::reset::row_reset;
use super::select::{option_text, ENVIRONMENT_KEY};
use super::Tab;
use crate::ui::focus;
use crate::ui::style::{self, font, Weight};
use crate::ui::widgets::{
    self, range, range_row, row, section, switch, text_width, typed_number, RANGE_VALUE_W,
};
use crate::ui::{Action, NotesChoice, Ui, View};

pub(super) const ROW_H: f32 = if crate::platform::TRAITS.touch_screen {
    44.0
} else {
    36.0
};
const SWITCH_W: f32 = 38.0;
const TYPED_W: f32 = 52.0;
const UNIT_W: f32 = 18.0;
pub(super) const TYPED_VALUE_W: f32 = TYPED_W + 2.0 + UNIT_W;
pub(super) const DISPLAY_HEADING: &str = "Display (this app)";
pub(super) const VSYNC_LABEL: &str = "VSync";
pub(super) const VSYNC_TIP: &str = "On syncs frames to the display; Off draws more frames.";
const JD_MIN: f64 = 5.0;
const JD_MAX: f64 = 50.0;
const VNJS_RED: Color32 = Color32::from_rgb(0xff, 0x6b, 0x6b);

#[derive(Clone, Copy)]
pub(super) struct PaneCtx<'a> {
    pub(super) left: f32,
    pub(super) width: f32,
    pub(super) view: &'a View,
    pub(super) s: &'a Settings,
}

impl PaneCtx<'_> {
    pub(super) fn row_rect(self, y: &mut f32) -> Rect {
        let r = Rect::from_min_size(pos2(self.left, *y), vec2(self.width, ROW_H));
        *y += ROW_H + 2.0;
        r
    }

    pub(super) fn heading(self, ui: &egui::Ui, y: &mut f32, title: &str) {
        *y += 10.0;
        section(ui, pos2(self.left + 10.0, *y), title);
        *y += 22.0;
    }

    pub(super) fn status_hint(self, ui: &egui::Ui, y: &mut f32, text: &str, probe_prefix: &str) {
        *y += widgets::hint(
            ui,
            pos2(self.left + 10.0, *y + 2.0),
            self.width - 20.0,
            text,
            style::FAINT,
        ) + 8.0;
        let st = Rect::from_min_size(
            pos2(self.left + 10.0, *y - 16.0),
            vec2(self.width - 20.0, 14.0),
        );
        widgets::probe(
            ui,
            || {
                format!(
                    "{probe_prefix}:{}",
                    text.chars().take(60).collect::<String>()
                )
            },
            st,
            None,
        );
    }
}

pub(super) fn control_rect(r: Rect, w: f32) -> Rect {
    Rect::from_min_size(
        pos2(r.right() - 10.0 - w, r.center().y - 12.0),
        vec2(w, 24.0),
    )
}

pub(super) fn slider_rect(r: Rect, range_w: f32, value_w: f32) -> Rect {
    Rect::from_min_size(
        pos2(
            r.right() - 10.0 - value_w - 12.0 - range_w,
            r.center().y - 12.0,
        ),
        vec2(range_w, 24.0),
    )
}

pub(super) fn typed_rect(r: Rect) -> Rect {
    Rect::from_min_size(
        pos2(
            r.right() - 10.0 - UNIT_W - 2.0 - TYPED_W,
            r.center().y - 12.0,
        ),
        vec2(TYPED_W, 24.0),
    )
}

pub(super) fn typed_value(
    ui: &mut egui::Ui,
    r: Rect,
    id: Id,
    shown: Option<&str>,
    unit: &str,
    enabled: bool,
) -> Option<f64> {
    let field = typed_rect(r);
    ui.painter().text(
        pos2(field.right() + 2.0, r.center().y),
        Align2::LEFT_CENTER,
        unit,
        font(12.0, Weight::Regular),
        style::DIM,
    );
    typed_number(
        ui,
        field,
        id,
        shown.unwrap_or(""),
        "-",
        enabled && shown.is_some(),
    )
}

pub(super) fn paint_range_value(ui: &egui::Ui, r: Rect, text: impl ToString) {
    ui.painter().text(
        pos2(r.right() - 10.0, r.center().y),
        Align2::RIGHT_CENTER,
        text,
        font(12.0, Weight::Regular),
        style::DIM,
    );
}

pub(super) fn row_tip(ui: &egui::Ui, r: Rect, id: Id, tip: &str) {
    if !tip.is_empty() {
        let _ = ui.interact(r, id, Sense::hover()).on_hover_text(tip);
    }
}

pub(super) fn parse_hex_rgb(hex: &str) -> [u8; 3] {
    let h = hex.trim_start_matches('#');
    let byte = |i: usize| {
        h.get(i..i + 2)
            .and_then(|b| u8::from_str_radix(b, 16).ok())
            .unwrap_or(0)
    };
    [byte(0), byte(2), byte(4)]
}

pub(super) fn hex_rgb(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

pub(super) fn colour_field(ui: &mut egui::Ui, cr: Rect, rgb: &mut [u8; 3], locked: bool) -> bool {
    if locked {
        ui.painter().rect_filled(
            cr.shrink2(vec2(4.0, 2.0)),
            4.0,
            Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
        );
        banner::dim(ui, cr);
        false
    } else {
        widgets::colour_input(ui, cr, rgb)
    }
}

pub(super) fn row_switch(
    ui: &egui::Ui,
    r: Rect,
    label: Rect,
    key: &str,
    on: bool,
    tip: &str,
) -> bool {
    let response = ui
        .interact(r, Id::unique("row").with(key), Sense::CLICK)
        .on_hover_text(tip);
    let control = control_rect(r, SWITCH_W);
    let sw = switch(ui, control, Id::unique("switch").with(key), on).on_hover_text(tip);
    widgets::probe(ui, || format!("switch:{key}"), control, Some(on));
    widgets::probe(ui, || format!("label:{key}"), label, Some(on));
    let keys = focus::item(
        ui,
        sw.id,
        Rect::from_center_size(control.center(), vec2(SWITCH_W, 22.0)).expand(1.0),
        12.0,
        response.clicked() || sw.clicked(),
    );
    response.clicked() || sw.clicked() || keys.space()
}

pub(super) fn replay_data_missing(controls: &[Control], view: &View) -> bool {
    controls.iter().any(|c| match c {
        Control::Check("showEyeTracking")
        | Control::Range {
            key: "eyeTrackingSmoothing",
            ..
        } => !view.eye_tracking,
        Control::Check("showTreecks") => !view.tricks,
        _ => false,
    })
}

fn is_colour_override_detail(controls: &[Control]) -> bool {
    controls.iter().any(|c| {
        matches!(
            c,
            Control::Select {
                key: "colorOverrideType" | "colorPreset",
                ..
            }
        )
    })
}

impl Ui {
    pub(super) fn markup_row(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        cx: PaneCtx,
        item: &'static Item,
        actions: &mut Vec<Action>,
    ) {
        let Item::Row {
            label,
            tip,
            jump,
            when,
            only,
            controls,
        } = item
        else {
            return;
        };
        let (view, s) = (cx.view, cx.s);
        if jump.is_some_and(|j| {
            !(s.is("noteJumpType", j) || (j == "distance" && s.is("noteJumpType", "replay")))
        }) {
            return;
        }
        if only.is_some_and(|o| !o.shows(view.preview, view.notes == NotesChoice::Zen)) {
            return;
        }
        if when.is_some_and(|w| !w.shows(&|k| s.get(k).cloned()))
            || replay_data_missing(controls, view)
        {
            return;
        }
        let details_off = !s.truthy("colorOverride") && is_colour_override_detail(controls);
        let opacity_before = ui.opacity();
        let actions_before = actions.len();
        if details_off {
            ui.set_opacity(opacity_before * 0.4);
        }
        for (k, c) in controls.iter().enumerate() {
            let label: &str = if k == 0 { label } else { "  Colour" };
            self.control_row(ui, y, cx, c, label, tip, actions);
        }
        if details_off {
            ui.set_opacity(opacity_before);
            actions.truncate(actions_before);
            if self
                .select_open
                .is_some_and(|k| k == "colorOverrideType" || k == "colorPreset")
            {
                self.select_open = None;
            }
        }
        if self.tab == Tab::Cinema
            && controls
                .iter()
                .any(|c| matches!(c, Control::Check("cinemaVideos")))
        {
            self.cinema_status(ui, y, cx);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn control_row(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        cx: PaneCtx,
        control: &'static Control,
        label: &str,
        tip: &str,
        actions: &mut Vec<Action>,
    ) {
        let (left, width, s) = (cx.left, cx.width, cx.s);
        match control {
            Control::Check(key) => self.switch_row(ui, y, cx, key, label, tip, actions),
            Control::Range {
                key,
                min,
                max,
                step,
            } => self.range_setting_row(ui, y, cx, key, label, tip, [*min, *max, *step], actions),
            Control::Select {
                key: "colorPreset", ..
            } => self.color_preset(ui, y, left, width, s, label, tip, actions),
            Control::Select {
                key: TRAIL_TYPE,
                options,
            } => self.trail_type_select(ui, y, left, width, s, label, tip, options, actions),
            Control::Select { key, options } => match &cx.view.environment {
                Some(named) if *key == ENVIRONMENT_KEY => {
                    let environment = Some(named.option.as_str());
                    let options: Vec<(&str, &str)> = options
                        .iter()
                        .map(|o| (o.0, option_text(key, o, environment)))
                        .collect();
                    let tip = named.title.as_str();
                    self.select(ui, y, left, width, s, key, label, tip, &options, actions)
                }
                _ => self.select(ui, y, left, width, s, key, label, tip, options, actions),
            },
            Control::JumpDistance => self.jump_distance_row(ui, y, cx, label, tip, actions),
            Control::Color(key) => self.colour_row(ui, y, cx, key, label, tip, actions),
            Control::HighlightPaint { key, options } => {
                self.hl_paint(ui, y, left, width, s, key, label, tip, options, actions)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn switch_row(
        &self,
        ui: &egui::Ui,
        y: &mut f32,
        cx: PaneCtx,
        key: &str,
        label: &str,
        tip: &str,
        actions: &mut Vec<Action>,
    ) {
        let s = cx.s;
        let r = cx.row_rect(y);
        let lr = row(ui, r, label);
        let locked = self.held(ui, s, key, lr);
        if !locked {
            row_reset(ui, lr, &[key], s, actions);
        }
        let on = s.truthy(key);
        let toggled = row_switch(ui, r, lr, key, on, tip);
        if locked {
            banner::dim(ui, control_rect(r, SWITCH_W));
        } else if toggled {
            actions.push(Action::Set(key.into(), Json::Bool(!on)));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn range_setting_row(
        &self,
        ui: &mut egui::Ui,
        y: &mut f32,
        cx: PaneCtx,
        key: &str,
        label: &str,
        tip: &str,
        [min, max, step]: [f64; 3],
        actions: &mut Vec<Action>,
    ) {
        let s = cx.s;
        let r = cx.row_rect(y);
        row_tip(ui, r, Id::unique("range-row").with(key), tip);
        let (lr, sw) = range_row(ui, r, label, TYPED_VALUE_W);
        let locked = self.held(ui, s, key, lr);
        if !locked {
            row_reset(ui, lr, &[key], s, actions);
        }
        let v = s.num(key);
        let shown = s.get(key).map_or_else(String::new, |j| j.to_js_string());
        let typed = typed_value(
            ui,
            r,
            Id::unique("typed").with(key),
            Some(&shown),
            bsr_shell_core::settings::unit(key),
            !locked,
        );
        widgets::probe(ui, || format!("typed:{key}"), typed_rect(r), None);
        let sr = slider_rect(r, sw, TYPED_VALUE_W);
        widgets::probe(ui, || format!("range:{key}"), sr, None);
        let moved = range(
            ui,
            sr,
            Id::unique("range").with(key),
            if v.is_finite() { v } else { min },
            min,
            max,
            step,
        );
        if locked {
            banner::dim(ui, sr);
            banner::dim(ui, typed_rect(r));
        } else if let Some(nv) = moved.or(typed.map(|v| v.clamp(min, max))) {
            actions.push(Action::Set(key.into(), Json::str(&format!("{nv}"))));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn colour_row(
        &self,
        ui: &mut egui::Ui,
        y: &mut f32,
        cx: PaneCtx,
        key: &str,
        label: &str,
        tip: &str,
        actions: &mut Vec<Action>,
    ) {
        let s = cx.s;
        let r = cx.row_rect(y);
        let lr = row(ui, r, label);
        let locked = self.held(ui, s, key, lr);
        if !locked {
            row_reset(ui, lr, &[key], s, actions);
        }
        let hex = s.get(key).map(Json::to_js_string).unwrap_or_default();
        let mut rgb = parse_hex_rgb(&hex);
        let cr = control_rect(r, 44.0);
        widgets::probe(ui, || format!("color:{key}"), cr, None);
        if colour_field(ui, cr, &mut rgb, locked) {
            actions.push(Action::Set(key.into(), Json::str(&hex_rgb(rgb))));
        }
        row_tip(ui, r, Id::unique("color-row").with(key), tip);
    }

    fn jump_distance_row(
        &self,
        ui: &mut egui::Ui,
        y: &mut f32,
        cx: PaneCtx,
        label: &str,
        tip: &str,
        actions: &mut Vec<Action>,
    ) {
        let view = cx.view;
        let r = cx.row_rect(y);
        row_tip(ui, r, Id::unique("range-row").with("jd"), tip);
        let (_, sw) = range_row(ui, r, label, TYPED_VALUE_W);
        let jd = view.jump_distance.clone().unwrap_or_default();
        let known = view.jump_distance.is_some();
        if let Some(v) = typed_value(
            ui,
            r,
            Id::unique("jd-typed"),
            known.then_some(jd.label.as_str()),
            "",
            true,
        ) {
            actions.push(Action::JumpDistanceInput(v.clamp(JD_MIN, JD_MAX)));
        }
        widgets::probe(ui, || "typed:jd".to_owned(), typed_rect(r), None);
        let sr = Rect::from_min_size(
            pos2(
                r.right() - 10.0 - TYPED_VALUE_W - 12.0 - sw,
                r.center().y - 15.0,
            ),
            vec2(sw, 22.0),
        );
        widgets::probe(ui, || "range:jd".to_owned(), sr, None);
        if let Some(v) = range(
            ui,
            sr,
            Id::unique("jd"),
            jd.value.clamp(JD_MIN, JD_MAX),
            JD_MIN,
            JD_MAX,
            0.2,
        ) {
            if view.jump_distance.is_some() {
                actions.push(Action::JumpDistanceInput(v));
            }
        }
        let mark_x = |v: f64| {
            sr.left()
                + 8.0
                + (sr.width() - 16.0) * ((v - JD_MIN) / (JD_MAX - JD_MIN)).clamp(0.0, 1.0) as f32
        };
        let my = sr.bottom() - 2.0;
        if let Some(d) = jd.default {
            let x = mark_x(d);
            ui.painter().line_segment(
                [pos2(x, my), pos2(x, my + 5.0)],
                Stroke::new(1.0, style::FAINT),
            );
            let pf = font(10.0, Weight::Regular);
            let text = bsr_shell_core::number::js_to_fixed(d, 2);
            let tw = text_width(ui, &text, &pf);
            let pr = Rect::from_min_size(pos2(x - tw / 2.0, my + 4.0), vec2(tw, 12.0));
            let pr_response = ui
                .interact(pr, Id::unique("jd-default"), Sense::CLICK)
                .on_hover_text("The map's default jump distance (click to use it)");
            ui.painter().text(
                pr.center(),
                Align2::CENTER_CENTER,
                &text,
                pf,
                if pr_response.hovered() {
                    style::ACCENT
                } else {
                    style::DIM
                },
            );
            widgets::probe(ui, || "jd:default".to_owned(), pr, None);
            if pr_response.clicked() {
                actions.push(Action::JumpDistanceDefault);
            }
        }
        if let Some(v) = jd.varying_njs {
            let x = mark_x(v);
            ui.painter()
                .line_segment([pos2(x, my), pos2(x, my + 5.0)], Stroke::new(1.0, VNJS_RED));
            ui.painter().text(
                pos2(x, sr.top() - 2.0),
                Align2::CENTER_BOTTOM,
                bsr_shell_core::number::js_to_fixed(v, 2),
                font(10.0, Weight::Regular),
                VNJS_RED,
            );
        }
    }

    pub(super) fn phone_speed_row(
        &self,
        ui: &egui::Ui,
        y: &mut f32,
        cx: PaneCtx,
        actions: &mut Vec<Action>,
    ) {
        let view = cx.view;
        let r = cx.row_rect(y);
        let (_, sw) = range_row(ui, r, "Speed", RANGE_VALUE_W);
        paint_range_value(ui, r, view.speed_texts.label.clone());
        let sr = slider_rect(r, sw, RANGE_VALUE_W);
        widgets::probe(ui, || "range:phoneSpeed".to_owned(), sr, None);
        if let Some(nv) = range(
            ui,
            sr,
            Id::unique("range-phone-speed"),
            view.speed,
            0.0,
            2.0,
            0.01,
        ) {
            actions.push(Action::Speed(nv));
        }
    }

    pub(super) fn app_display_rows(
        &self,
        ui: &egui::Ui,
        y: &mut f32,
        cx: PaneCtx,
        actions: &mut Vec<Action>,
    ) {
        let view = cx.view;
        cx.heading(ui, y, DISPLAY_HEADING);
        let r = cx.row_rect(y);
        let lr = row(ui, r, VSYNC_LABEL);
        if row_switch(ui, r, lr, "appVsync", view.vsync, VSYNC_TIP) {
            actions.push(Action::Vsync(!view.vsync));
        }
        if !view.present.is_empty() {
            *y += widgets::hint(
                ui,
                pos2(cx.left + 10.0, *y),
                cx.width - 20.0,
                &view.present,
                style::FAINT,
            ) + 6.0;
        }
    }
}
