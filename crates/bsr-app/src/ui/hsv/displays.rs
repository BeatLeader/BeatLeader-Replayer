use bsr_shell_core::json::Json;
use bsr_shell_hud::hsv;
use bsr_shell_hud::hsvedit::{self as e, TokenSet};
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Stroke, StrokeKind};

use super::config_json::{list_mut, opaque, remove, rgb_bytes, set, text_of, write_color};
use super::controls::{button, button_w, h4, Flow};
use super::{HsvUi, BAD_TYPES};
use crate::ui::hsvpreview::{Preview, BG};
use crate::ui::icons::Icons;
use crate::ui::style::{self, font, Weight};
use crate::ui::widgets::{self, dropdown, hint, range, text_width};

impl HsvUi {
    pub(super) fn timing(
        &mut self,
        ui: &egui::Ui,
        y: &mut f32,
        x: f32,
        w: f32,
        changed: &mut bool,
    ) {
        let Some(wk) = &self.work else { return };
        let ro = wk.read_only;
        let json = wk.json.clone();
        *y += h4(ui, pos2(x, *y), "How the time dependency number shows");
        let prec = json
            .get("timeDependenceDecimalPrecision")
            .filter(|v| !matches!(v, Json::Null))
            .map_or(1.0, |v| e::to_number(Some(v)));
        let off = json
            .get("timeDependenceDecimalOffset")
            .filter(|v| !matches!(v, Json::Null))
            .map_or(2.0, |v| e::to_number(Some(v)));
        let mut flow = Flow::new(x, x + w, *y, 16.0, 32.0);
        let at = flow.place(126.0);
        ui.painter().text(
            pos2(at.x, at.y + 13.0),
            Align2::LEFT_CENTER,
            "Scale",
            font(13.0, Weight::Regular),
            style::TEXT,
        );
        let scales: Vec<String> = (0..4).map(|v| format!("×{}", 10u32.pow(v))).collect();
        let r1 = Rect::from_min_size(pos2(at.x + 46.0, at.y), vec2(80.0, 26.0));
        let pick1 = dropdown(
            &mut self.open_select,
            ui,
            r1,
            "tdOffset",
            &scales,
            (0..4).position(|v| f64::from(v) == off),
            !ro,
        );
        let at = flow.place(126.0);
        ui.painter().text(
            pos2(at.x, at.y + 13.0),
            Align2::LEFT_CENTER,
            "Decimals",
            font(13.0, Weight::Regular),
            style::TEXT,
        );
        let decimals: Vec<String> = (0..5).map(|v| v.to_string()).collect();
        let r2 = Rect::from_min_size(pos2(at.x + 66.0, at.y), vec2(60.0, 26.0));
        let pick2 = dropdown(
            &mut self.open_select,
            ui,
            r2,
            "tdPrecision",
            &decimals,
            (0..5).position(|v| f64::from(v) == prec),
            !ro,
        );
        *y = flow.y + 32.0;
        if let Some(wk) = &mut self.work {
            if let Some(k) = pick1 {
                set(
                    &mut wk.json,
                    "timeDependenceDecimalOffset",
                    Json::Num(k as f64),
                );
                *changed = true;
            }
            if let Some(k) = pick2 {
                set(
                    &mut wk.json,
                    "timeDependenceDecimalPrecision",
                    Json::Num(k as f64),
                );
                *changed = true;
            }
            let ex = format!(
                "A time dependency of 0.123 shows as {}",
                e::time_dependence_text(&wk.json, 0.123)
            );
            *y += hint(ui, pos2(x, *y), w, &ex, style::FAINT) + 10.0;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn displays(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        key: &'static str,
        title: &str,
        random_key: &'static str,
        bad: bool,
        stats: Option<&crate::app::hsv::HsvStats>,
        changed: &mut bool,
    ) {
        let Some(wk) = &self.work else { return };
        let ro = wk.read_only;
        let json = wk.json.clone();
        *y += h4(ui, pos2(x, *y), title);
        let list = json.get(key).and_then(Json::as_array).map(<[Json]>::to_vec);
        let count = stats.map(|s| if bad { s.bad + s.bombs } else { s.misses });
        let what = if bad { "X" } else { "MISS" };
        let t = format!(
            "{}{}",
            if list.as_ref().is_some_and(|l| !l.is_empty()) {
                format!("Your texts instead of the game’s {what}.")
            } else {
                format!("None: the game’s {what} shows.")
            },
            count.map_or(String::new(), |c| format!(" This replay has {c}."))
        );
        *y += hint(ui, pos2(x, *y), w, &t, style::FAINT) + 6.0;
        if list.as_ref().is_some_and(|l| l.len() > 1) {
            ui.painter().text(
                pos2(x, *y + 13.0),
                Align2::LEFT_CENTER,
                "Which text shows",
                font(13.0, Weight::Regular),
                style::TEXT,
            );
            let options = vec!["one at random".to_owned(), "each in turn".to_owned()];
            let random = json.get(random_key) != Some(&Json::Bool(false));
            let r = Rect::from_min_size(pos2(x + 130.0, *y), vec2(130.0, 26.0));
            if let Some(k) = dropdown(
                &mut self.open_select,
                ui,
                r,
                &format!("{key}:random"),
                &options,
                Some(usize::from(!random)),
                !ro,
            ) {
                if let Some(wk) = &mut self.work {
                    set(&mut wk.json, random_key, Json::Bool(k == 0));
                    *changed = true;
                }
            }
            *y += 34.0;
        }
        for (i, d) in list.clone().unwrap_or_default().iter().enumerate() {
            let top = *y;
            *y += 6.0;
            let mut rgb = rgb_bytes(hsv::read_color(d.get("color")));
            ui.painter().text(
                pos2(x + 10.0, *y + 14.0),
                Align2::LEFT_CENTER,
                "Color",
                font(13.0, Weight::Regular),
                style::TEXT,
            );
            let cr = Rect::from_min_size(pos2(x + 56.0, *y + 2.0), vec2(40.0, 24.0));
            if !ro && widgets::colour_input(ui, cr, &mut rgb) {
                if let Some(wk) = &mut self.work {
                    if let Some(a) = list_mut(&mut wk.json, key) {
                        write_color(&mut a[i], rgb);
                    }
                    *changed = true;
                }
            }
            let mut flow = Flow::new(x + 10.0, x + w - 10.0, *y, 8.0, 32.0);
            let _ = flow.place(86.0);
            let at = flow.place(152.0 + text_width(ui, "100%", &font(11.0, Weight::Regular)));
            self.opacity(ui, at, key, i, None, &text_of(d), ro, changed);
            if bad {
                let options: Vec<String> = BAD_TYPES.iter().map(|t| t.1.to_owned()).collect();
                let cur = d
                    .get("type")
                    .filter(|t| t.truthy())
                    .map_or_else(|| "All".to_owned(), Json::to_js_string);
                let at = flow.place(124.0);
                let r = Rect::from_min_size(pos2(at.x, at.y + 1.0), vec2(124.0, 26.0));
                if let Some(k) = dropdown(
                    &mut self.open_select,
                    ui,
                    r,
                    &format!("{key}:{i}:type"),
                    &options,
                    BAD_TYPES.iter().position(|t| t.0 == cur),
                    !ro,
                ) {
                    if let Some(wk) = &mut self.work {
                        if let Some(a) = list_mut(&mut wk.json, key) {
                            set(&mut a[i], "type", Json::str(BAD_TYPES[k].0));
                        }
                        *changed = true;
                    }
                }
            }
            let at = if ro {
                pos2(0.0, 0.0)
            } else {
                flow.place(button_w(ui, "Remove", false))
            };
            if !ro
                && button(
                    ui,
                    icons,
                    at.x,
                    at.y,
                    None,
                    "Remove",
                    &format!("removeDisplay:{key}:{i}"),
                    true,
                )
                .1
            {
                if let Some(wk) = &mut self.work {
                    if let Some(a) = list_mut(&mut wk.json, key) {
                        a.remove(i);
                    }
                    *changed = true;
                }
                return;
            }
            *y = flow.y + 34.0;
            let color = opaque(hsv::read_color(d.get("color")));
            let preview = move |p: &Preview, painter: &egui::Painter, r: Rect, text: &str| {
                p.draw_text(
                    painter,
                    r,
                    text,
                    color,
                    &bsr_shell_hud::hit_scores::hsv_text(),
                    140.0,
                    6.0,
                    Some(BG),
                )
            };
            if let Some(t) = self.text_builder(
                ui,
                icons,
                y,
                x + 10.0,
                w - 20.0,
                &format!("{key}:{i}"),
                &text_of(d),
                TokenSet::Plain,
                "Its text",
                ro,
                &preview,
            ) {
                if let Some(wk) = &mut self.work {
                    if let Some(a) = list_mut(&mut wk.json, key) {
                        set(&mut a[i], "text", Json::Str(t));
                    }
                    *changed = true;
                }
            }
            *y += 4.0;
            ui.painter().rect_stroke(
                Rect::from_min_max(pos2(x, top), pos2(x + w, *y)),
                10.0,
                Stroke::new(1.0, style::BORDER),
                StrokeKind::Inside,
            );
            *y += 8.0;
        }
        if !ro
            && button(
                ui,
                icons,
                x,
                *y,
                None,
                if bad {
                    "Add a bad cut text"
                } else {
                    "Add a miss text"
                },
                &format!("addDisplay:{key}"),
                true,
            )
            .1
        {
            if let Some(wk) = &mut self.work {
                let mut l = list.unwrap_or_default();
                l.push(if bad {
                    Json::Obj(vec![
                        ("text".into(), Json::str("Bad cut")),
                        (
                            "color".into(),
                            Json::Arr(vec![
                                Json::Num(1.0),
                                Json::Num(0.3),
                                Json::Num(0.3),
                                Json::Num(1.0),
                            ]),
                        ),
                        ("type".into(), Json::str("All")),
                    ])
                } else {
                    Json::Obj(vec![
                        ("text".into(), Json::str("MISS")),
                        (
                            "color".into(),
                            Json::Arr(vec![
                                Json::Num(1.0),
                                Json::Num(0.3),
                                Json::Num(0.3),
                                Json::Num(1.0),
                            ]),
                        ),
                    ])
                });
                set(&mut wk.json, key, Json::Arr(l));
                *changed = true;
            }
        }
        *y += 44.0;
    }

    pub(super) fn position(
        &mut self,
        ui: &egui::Ui,
        y: &mut f32,
        x: f32,
        w: f32,
        changed: &mut bool,
    ) {
        let Some(wk) = &self.work else { return };
        let ro = wk.read_only;
        let json = wk.json.clone();
        let vec_of = |v: Option<&Json>| -> Option<[f64; 3]> {
            match v? {
                Json::Arr(a) => {
                    Some([0, 1, 2].map(|i| a.get(i).and_then(Json::as_f64).unwrap_or(0.0)))
                }
                o @ Json::Obj(_) => {
                    Some(["x", "y", "z"].map(|k| o.get(k).and_then(Json::as_f64).unwrap_or(0.0)))
                }
                _ => None,
            }
        };
        let mode = if json.get("fixedPosition").is_some_and(Json::truthy) {
            "fixed"
        } else if json.get("targetPositionOffset").is_some_and(Json::truthy) {
            "offset"
        } else {
            "fly"
        };
        *y += h4(ui, pos2(x, *y), "Where the hit scores go");
        let modes = [
            (
                "fly",
                "Fly away",
                "From the cut along its lane, as in the game",
            ),
            (
                "offset",
                "Fly, end moved",
                "As in the game, the end point moved by the amounts below",
            ),
            (
                "fixed",
                "Stay at one point",
                "Every hit score shows and stays at the point below",
            ),
        ];
        let cards: Vec<(String, &str, &str, bool)> = modes
            .iter()
            .map(|(m, name, desc)| (format!("pos:{m}"), *name, *desc, mode == *m))
            .collect();
        let pick = self
            .mode_grid(ui, x, y, w, &cards, false, !ro)
            .0
            .map(|k| modes[k].0);
        *y += 3.0;
        let obj = |v: [f64; 3]| {
            Json::Obj(vec![
                ("x".into(), Json::Num(v[0])),
                ("y".into(), Json::Num(v[1])),
                ("z".into(), Json::Num(v[2])),
            ])
        };
        if let (Some(m), Some(wk)) = (pick, &mut self.work) {
            if m == "fixed" {
                let v = vec_of(wk.json.get("fixedPosition")).unwrap_or([0.0, 1.6, 4.0]);
                set(&mut wk.json, "fixedPosition", obj(v));
            } else {
                remove(&mut wk.json, "fixedPosition");
            }
            if m == "offset" {
                let v = vec_of(wk.json.get("targetPositionOffset")).unwrap_or([0.0, 0.5, 0.0]);
                set(&mut wk.json, "targetPositionOffset", obj(v));
            } else if m == "fly" {
                remove(&mut wk.json, "targetPositionOffset");
            }
            *changed = true;
            return;
        }
        let key = match mode {
            "fixed" => Some("fixedPosition"),
            "offset" => Some("targetPositionOffset"),
            _ => None,
        };
        let v = key.and_then(|k| vec_of(json.get(k)));
        let d = Rect::from_min_size(pos2(x, *y), vec2(w, 130.0));
        let sx = d.width() / 380.0;
        let px = |z: f64| d.left() + ((22.0 + (z + 1.0) * 19.0) as f32) * sx;
        let py = |yy: f64| d.top() + (112.0 - yy * 28.0) as f32;
        let p = ui.painter();
        p.line_segment(
            [pos2(d.left(), py(0.0)), pos2(d.right(), py(0.0))],
            Stroke::new(1.0, Color32::from_gray(0x66)),
        );
        p.text(
            pos2(d.left() + 4.0, py(0.0) + 2.0),
            Align2::LEFT_TOP,
            "floor",
            font(10.0, Weight::Regular),
            Color32::from_gray(0x88),
        );
        p.circle_filled(pos2(px(0.0), py(1.7)), 6.0, Color32::from_gray(0xbb));
        p.line_segment(
            [pos2(px(0.0), py(1.6)), pos2(px(0.0), py(0.0))],
            Stroke::new(2.0, Color32::from_gray(0xbb)),
        );
        p.text(
            pos2(px(0.0) - 16.0, py(1.7) - 10.0),
            Align2::LEFT_BOTTOM,
            "player",
            font(10.0, Weight::Regular),
            Color32::from_gray(0xaa),
        );
        p.rect_filled(
            Rect::from_center_size(pos2(px(0.8), py(1.1)), vec2(8.0, 8.0)),
            0.0,
            Color32::from_rgb(0xe8, 0x31, 0x7d),
        );
        p.text(
            pos2(px(0.8) + 7.0, py(1.1) + 4.0),
            Align2::LEFT_TOP,
            "cut",
            font(10.0, Weight::Regular),
            Color32::from_gray(0xaa),
        );
        let gold = Color32::from_rgb(0xff, 0xd3, 0x4d);
        if let (Some(v), "fixed") = (v, mode) {
            p.circle_filled(pos2(px(v[2]), py(v[1])), 6.0, gold);
            p.text(
                pos2(px(v[2]) + 9.0, py(v[1]) - 6.0),
                Align2::LEFT_BOTTOM,
                "stays here",
                font(10.0, Weight::Regular),
                gold,
            );
        } else {
            let mut to = (0.15, 7.55);
            if let (Some(v), "offset") = (v, mode) {
                to = (to.0 + v[1], to.1 + v[2]);
            }
            p.extend(egui::Shape::dashed_line(
                &[pos2(px(0.8), py(1.1)), pos2(px(to.1), py(to.0))],
                Stroke::new(1.0, gold),
                4.0,
                3.0,
            ));
            p.circle_filled(pos2(px(to.1), py(to.0)), 5.0, gold);
            p.text(
                pos2(px(to.1) - 34.0, py(to.0) - 9.0),
                Align2::LEFT_BOTTOM,
                "ends here",
                font(10.0, Weight::Regular),
                gold,
            );
        }
        widgets::probe(ui, || "hsv:diagram".into(), d, None);
        *y += 136.0;
        if let (Some(k), Some(v)) = (key, v) {
            let ranges = [(-4.0, 4.0), (-1.0, 5.0), (-2.0, 16.0)];
            let labels = ["Left / right (x)", "Down / up (y)", "Near / far (z)"];
            for a in 0..3 {
                let r = Rect::from_min_size(pos2(x, *y), vec2(w, 34.0));
                let (_, sw) = widgets::range_row(ui, r, labels[a], widgets::RANGE_VALUE_W);
                ui.painter().text(
                    pos2(r.right() - 10.0, r.center().y),
                    Align2::RIGHT_CENTER,
                    bsr_shell_core::number::js_to_fixed(v[a], 2),
                    font(12.0, Weight::Regular),
                    style::DIM,
                );
                let sr = Rect::from_min_size(
                    pos2(r.right() - 10.0 - 42.0 - 12.0 - sw, r.center().y - 12.0),
                    vec2(sw, 24.0),
                );
                widgets::probe(ui, || format!("hsv:pos:{}", ["x", "y", "z"][a]), sr, None);
                if let (Some(nv), false) = (
                    range(
                        ui,
                        sr,
                        Id::unique(("hsv-pos", a)),
                        v[a],
                        ranges[a].0,
                        ranges[a].1,
                        0.05,
                    ),
                    ro,
                ) {
                    if let Some(wk) = &mut self.work {
                        let mut nvv = v;
                        nvv[a] = nv;
                        set(&mut wk.json, k, obj(nvv));
                        *changed = true;
                    }
                }
                *y += 36.0;
            }
            *y += hint(
                ui,
                pos2(x, *y),
                w,
                if mode == "fixed" {
                    "In metres from the middle of the play area at the floor: y is the height, z how far ahead."
                } else {
                    "In metres, added to where the game’s scores end."
                },
                style::FAINT,
            ) + 8.0;
        }
    }
}
