use bsr_shell_core::json::Json;
use bsr_shell_core::settings::Settings;
use bsr_shell_play::settings_apply::{
    gradient_css_stops, parse_stops, preset_of, GRADIENT_PRESETS, MAX_GRADIENT_STOPS,
    MIN_GRADIENT_STOPS,
};
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind};

use super::rows::{hex_rgb, parse_hex_rgb};
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, text_width};
use crate::ui::{Action, Ui};

#[derive(Clone, Copy)]
enum StopStep {
    Remove,
    Add,
    Done,
}

impl StopStep {
    fn name(self) -> &'static str {
        match self {
            StopStep::Remove => "remove",
            StopStep::Add => "add",
            StopStep::Done => "done",
        }
    }

    fn symbol(self) -> &'static str {
        match self {
            StopStep::Remove => "−",
            StopStep::Add => "+",
            StopStep::Done => "✓",
        }
    }
}

impl Ui {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn hl_paint(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        left: f32,
        width: f32,
        s: &Settings,
        key: &'static str,
        label: &str,
        tip: &str,
        options: &[(&'static str, &'static str)],
        actions: &mut Vec<Action>,
    ) {
        let r = Rect::from_min_size(pos2(left, *y), vec2(width, 36.0));
        *y += 38.0;
        let cat = key
            .trim_start_matches("hlOutline")
            .trim_start_matches("hlDecal")
            .trim_start_matches("hlTint");
        let marked = if cat == "115" {
            s.truthy("highlight115s")
        } else {
            s.truthy("highlightErrors")
        };
        if ui.rect_contains_pointer(r) {
            ui.painter().rect_filled(r, 10.0, rgba(255, 255, 255, 0.04));
        }
        let lr = ui.painter().text(
            pos2(r.left() + 10.0, r.center().y),
            Align2::LEFT_CENTER,
            label,
            font(13.0, Weight::Regular),
            if marked { style::TEXT } else { style::FAINT },
        );
        let locked = self.held(ui, s, key, lr);
        if !tip.is_empty() {
            let _ = ui
                .interact(r, Id::unique("hl-row").with(key), Sense::hover())
                .on_hover_text(tip);
        }
        let mode = s.get(key).map(Json::to_js_string).unwrap_or_default();
        let cr = Rect::from_min_size(
            pos2(r.right() - 10.0 - 44.0, r.center().y - 12.0),
            vec2(44.0, 24.0),
        );
        let f = font(12.5, Weight::Regular);
        let w = (options
            .iter()
            .map(|o| text_width(ui, o.1, &f))
            .fold(0.0, f32::max)
            + 8.0
            + 26.0)
            .min(112.0);
        let br = Rect::from_min_size(
            pos2(cr.left() - 6.0 - w, r.center().y - 13.0),
            vec2(w, 26.0),
        );
        self.select_box(ui, br, s, key, options, locked, actions);
        let color_key = format!("{key}Color");
        let gradient_key = format!("{key}Gradient");
        let stops = parse_stops(s.get(&gradient_key));
        let paint_gradient = |ui: &egui::Ui, rect: Rect, stops: &[String]| {
            let css = gradient_css_stops(stops);
            let col = |h: &str| {
                let b =
                    |i: usize| u8::from_str_radix(h.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0);
                Color32::from_rgb(b(1), b(3), b(5))
            };
            let mut m = egui::Mesh::default();
            for pair in css.windows(2) {
                let xs = [&pair[0].1, &pair[1].1]
                    .map(|p| rect.left() + rect.width() * p.parse::<f32>().unwrap_or(0.0) / 100.0);
                let (x0, x1) = (xs[0], xs[1]);
                let (c0, c1) = (col(&pair[0].0), col(&pair[1].0));
                let i = m.vertices.len() as u32;
                for (p, c) in [
                    (pos2(x0, rect.top()), c0),
                    (pos2(x1, rect.top()), c1),
                    (pos2(x0, rect.bottom()), c0),
                    (pos2(x1, rect.bottom()), c1),
                ] {
                    m.vertices.push(egui::epaint::Vertex {
                        pos: p,
                        uv: egui::epaint::WHITE_UV,
                        color: c,
                    });
                }
                m.indices
                    .extend_from_slice(&[i, i + 1, i + 2, i + 2, i + 1, i + 3]);
            }
            ui.painter().with_clip_rect(rect).add(egui::Shape::mesh(m));
        };
        match mode.as_str() {
            "color" => {
                let hex = s
                    .get(&color_key)
                    .map(Json::to_js_string)
                    .unwrap_or_default();
                let mut rgb = parse_hex_rgb(&hex);
                widgets::probe(ui, || format!("hl:color:{key}"), cr, None);
                if locked {
                    ui.painter().rect_filled(
                        cr.shrink2(vec2(4.0, 2.0)),
                        4.0,
                        Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                    );
                } else if widgets::colour_input(ui, cr, &mut rgb) {
                    actions.push(Action::Set(color_key, Json::str(&hex_rgb(rgb))));
                }
            }
            "gradient" => {
                let sw = Rect::from_center_size(cr.center(), vec2(34.0, 24.0));
                let resp = ui
                    .interact(sw, Id::unique("hl-swatch").with(key), Sense::CLICK)
                    .on_hover_text(format!(
                        "{} (click to edit)",
                        bsr_shell_play::settings_apply::gradient_name(s.get(&gradient_key))
                    ));
                paint_gradient(ui, sw, &stops);
                ui.painter().rect_stroke(
                    sw,
                    7.0,
                    Stroke::new(1.0, rgba(255, 255, 255, 0.25)),
                    StrokeKind::Inside,
                );
                let open = self.gradient_open == Some(key);
                if open {
                    ui.painter().rect_stroke(
                        sw.expand(2.0),
                        8.0,
                        Stroke::new(2.0, style::ACCENT),
                        StrokeKind::Outside,
                    );
                }
                widgets::probe(ui, || format!("hl:swatch:{key}"), sw, Some(open));
                if resp.clicked() && !locked {
                    self.gradient_open = if open { None } else { Some(key) };
                }
            }
            _ => {}
        }
        if self.gradient_open == Some(key) && mode != "gradient" {
            self.gradient_open = None;
        }
        if self.gradient_open != Some(key) {
            return;
        }
        let ed = Rect::from_min_size(pos2(left + 10.0, *y), vec2(width - 20.0, 112.0));
        ui.painter()
            .rect_filled(ed, 10.0, rgba(255, 255, 255, 0.05));
        widgets::probe(ui, || format!("hl:editor:{key}"), ed, None);
        let set_stops = |actions: &mut Vec<Action>, st: &[String]| {
            actions.push(Action::Set(gradient_key.clone(), Json::Str(st.join(","))))
        };
        let mut names: Vec<String> = GRADIENT_PRESETS.iter().map(|p| p.1.to_owned()).collect();
        names.push("Custom".into());
        let preset = preset_of(&stops);
        let cur = GRADIENT_PRESETS
            .iter()
            .position(|p| p.0 == preset)
            .unwrap_or(GRADIENT_PRESETS.len());
        let pr = Rect::from_min_size(pos2(ed.left() + 10.0, ed.top() + 8.0), vec2(120.0, 26.0));
        if let Some(k) = widgets::dropdown(
            &mut self.hsv.open_select,
            ui,
            pr,
            &format!("hl-preset:{key}"),
            &names,
            Some(cur),
            true,
        ) {
            if let Some(p) = GRADIENT_PRESETS.get(k) {
                set_stops(
                    actions,
                    &p.2.split(',').map(str::to_owned).collect::<Vec<_>>(),
                );
            }
        }
        let mut bx = ed.right() - 10.0 - 3.0 * 30.0 - 8.0;
        for (step, enabled) in [
            (StopStep::Remove, stops.len() > MIN_GRADIENT_STOPS),
            (StopStep::Add, stops.len() < MAX_GRADIENT_STOPS),
            (StopStep::Done, true),
        ] {
            let (sym, what) = (step.symbol(), step.name());
            let b = Rect::from_min_size(pos2(bx, ed.top() + 8.0), vec2(28.0, 26.0));
            let resp = ui.interact(b, Id::unique("hl-step").with(key).with(what), Sense::CLICK);
            ui.painter().rect_filled(
                b,
                8.0,
                if resp.hovered() && enabled {
                    rgba(255, 255, 255, 0.16)
                } else {
                    rgba(255, 255, 255, 0.08)
                },
            );
            ui.painter().text(
                b.center(),
                Align2::CENTER_CENTER,
                sym,
                font(14.0, Weight::Semibold),
                if enabled {
                    style::TEXT
                } else {
                    rgba(255, 255, 255, 0.35)
                },
            );
            widgets::probe(ui, || format!("hl:{what}"), b, None);
            if resp.clicked() && enabled {
                match step {
                    StopStep::Remove => set_stops(actions, &stops[..stops.len() - 1]),
                    StopStep::Add => {
                        let mut n = stops.clone();
                        n.push(stops[stops.len() - 1].clone());
                        set_stops(actions, &n);
                    }
                    StopStep::Done => self.gradient_open = None,
                }
            }
            bx += 32.0;
        }
        let mut sx = ed.left() + 10.0;
        for (k, hex) in stops.iter().enumerate() {
            let c = Rect::from_min_size(pos2(sx, ed.top() + 44.0), vec2(40.0, 26.0));
            let byte =
                |i: usize| u8::from_str_radix(hex.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0);
            let mut rgb = [byte(1), byte(3), byte(5)];
            widgets::probe(ui, || format!("hl:stop:{k}"), c, None);
            if widgets::colour_input(ui, c, &mut rgb) {
                let mut n = stops.clone();
                n[k] = hex_rgb(rgb);
                set_stops(actions, &n);
            }
            sx += 46.0;
        }
        let pv = Rect::from_min_size(
            pos2(ed.left() + 10.0, ed.top() + 82.0),
            vec2(ed.width() - 20.0, 10.0),
        );
        paint_gradient(ui, pv, &stops);
        ui.painter().rect_stroke(
            pv,
            5.0,
            Stroke::new(1.0, rgba(255, 255, 255, 0.15)),
            StrokeKind::Inside,
        );
        *y = ed.bottom() + 8.0;
    }
}
