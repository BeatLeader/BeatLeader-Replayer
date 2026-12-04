use bsr_shell_core::json::Json;
use bsr_shell_hud::hsv::{self, Gameplay};
use bsr_shell_hud::hsvedit::{self as e, advanced};
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind};

use super::config_json::{child_mut, css, remove, set, text_of};
use super::controls::{button, field, h4, Flow};
use super::{HsvUi, BAD_TYPES};
use crate::ui::icons::{Icon, Icons};
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, dropdown, hint, switch};
use crate::ui::Action;

impl HsvUi {
    #[allow(clippy::too_many_arguments)]
    fn adv_num(
        &mut self,
        ui: &mut egui::Ui,
        r: Rect,
        key: &str,
        value: f64,
        int: bool,
        def: f64,
        enabled: bool,
    ) -> Option<f64> {
        let id = Id::unique(("hsv-adv-num", key));
        let focused = ui.memory(|m| m.has_focus(id));
        let shown = if value.is_finite() {
            bsr_shell_core::number::js_number(value)
        } else {
            String::new()
        };
        let mut text = if focused {
            self.typed_numbers
                .get(key)
                .cloned()
                .unwrap_or_else(|| shown.clone())
        } else {
            shown
        };
        let resp = field(ui, r, &mut text, id, enabled);
        widgets::probe(ui, || format!("hsv:num:{key}"), r, None);
        self.typed_numbers.insert(key.to_owned(), text.clone());
        if resp.lost_focus() {
            self.typed_numbers.remove(key);
            let v = advanced::number(&text, int, def);
            if v.to_bits() != value.to_bits() {
                return Some(v);
            }
        }
        None
    }

    fn advanced_form(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        changed: &mut bool,
    ) {
        use advanced::{FormList, RowKind};
        let Some(wk) = &self.work else { return };
        let ro = wk.read_only;
        let mut json = wk.json.clone();
        let before = json.clone();
        let lf = font(13.0, Weight::Regular);
        let cx = x + 150.0;
        let row = |ui: &egui::Ui, y: &mut f32, label: &str, tip: &str| -> Rect {
            let r = Rect::from_min_size(pos2(x, *y), vec2(w, 32.0));
            ui.painter().text(
                pos2(x, r.center().y),
                Align2::LEFT_CENTER,
                label,
                lf.clone(),
                style::TEXT,
            );
            if !tip.is_empty() {
                let _ = ui
                    .interact(
                        Rect::from_min_size(r.min, vec2(140.0, 32.0)),
                        Id::unique(("hsv-adv-tip", label)),
                        Sense::hover(),
                    )
                    .on_hover_text(tip);
            }
            *y += 34.0;
            r
        };
        let r = row(ui, y, "Display mode", "Format: the judgment text with its tokens (%b %c %a %t %B %C %A %T %d %s %p %% %n); TextOnly: the text as is; Numeric: the score; ScoreOnTop / None: the score above / below the text; Directions: the text and the off-center arrow");
        let modes: Vec<String> = advanced::DISPLAY_MODES
            .iter()
            .map(|m| (*m).to_owned())
            .collect();
        if let Some(i) = dropdown(
            &mut self.open_select,
            ui,
            Rect::from_min_size(pos2(cx, r.center().y - 13.0), vec2(150.0, 26.0)),
            "adv-displayMode",
            &modes,
            advanced::display_mode(&json),
            !ro,
        ) {
            set(
                &mut json,
                "displayMode",
                Json::str(advanced::DISPLAY_MODES[i]),
            );
        }
        for (key, label, def, tip) in [
            (
                "doIntermediateUpdates",
                "Intermediate updates",
                true,
                "Update the text while the after-cut swing is rated",
            ),
            (
                "assumeMaxPostSwing",
                "Assume max post swing",
                false,
                "The first text counts the after-cut part as its maximum",
            ),
        ] {
            let r = row(ui, y, label, tip);
            let on = json.get(key).and_then(Json::as_bool).unwrap_or(def);
            let sr = Rect::from_min_size(pos2(cx, r.center().y - 11.0), vec2(38.0, 22.0));
            let sw = switch(ui, sr, Id::unique(("hsv-adv-switch", key)), on);
            widgets::probe(ui, || format!("hsv:adv:{key}"), sr, Some(on));
            let keys = crate::ui::focus::item(ui, sw.id, sr.expand(1.0), 12.0, sw.clicked());
            if !ro && (sw.clicked() || keys.space()) {
                set(&mut json, key, Json::Bool(!on));
            }
        }
        for (key, label, tip) in [
            (
                "fixedPosition",
                "Fixed position",
                "The texts appear and stay here (x, y, z)",
            ),
            (
                "targetPositionOffset",
                "Target offset",
                "Added to where the texts fly (ignored with a fixed position)",
            ),
        ] {
            let r = row(ui, y, label, tip);
            let v = advanced::vector(&json, key);
            let sr = Rect::from_min_size(pos2(cx, r.center().y - 11.0), vec2(38.0, 22.0));
            let sw = switch(ui, sr, Id::unique(("hsv-adv-vec", key)), v.is_some());
            widgets::probe(ui, || format!("hsv:adv:{key}"), sr, Some(v.is_some()));
            let keys = crate::ui::focus::item(ui, sw.id, sr.expand(1.0), 12.0, sw.clicked());
            if !ro && (sw.clicked() || keys.space()) {
                advanced::vector_toggle(&mut json, key, v.is_none());
            }
            if let Some(v) = v {
                for (i, axis) in ["x", "y", "z"].iter().enumerate() {
                    let nr = Rect::from_min_size(
                        pos2(cx + 48.0 + i as f32 * 62.0, r.center().y - 13.0),
                        vec2(56.0, 26.0),
                    );
                    if let Some(n) =
                        self.adv_num(ui, nr, &format!("{key}.{axis}"), v[i], false, 0.0, !ro)
                    {
                        advanced::vector_set(&mut json, key, i, if n.is_nan() { 0.0 } else { n });
                    }
                }
            }
        }
        for (key, label, def, tip) in [
            (
                "timeDependenceDecimalPrecision",
                "Time dependence decimals",
                1.0,
                "%t: digits after the point (0 to 99)",
            ),
            (
                "timeDependenceDecimalOffset",
                "Time dependence ×10^",
                2.0,
                "%t: the power of 10 it is multiplied by (0 to 38)",
            ),
        ] {
            let r = row(ui, y, label, tip);
            let cur = json.get(key).map_or(def, |v| e::to_number(Some(v)));
            if let Some(n) = self.adv_num(
                ui,
                Rect::from_min_size(pos2(cx, r.center().y - 13.0), vec2(64.0, 26.0)),
                key,
                cur,
                true,
                def,
                !ro,
            ) {
                set(&mut json, key, Json::Num(n));
            }
        }
        for FormList {
            key,
            label,
            kind,
            nullable,
        } in advanced::LISTS
        {
            if key == "beforeCutAngleJudgments" {
                self.adv_chain_link(ui, y, x, w, &mut json, ro);
            }
            if let Some((rk, rl)) = match key {
                "badCutDisplays" => Some(("randomizeBadCutDisplays", "Random bad cut texts")),
                "missDisplays" => Some(("randomizeMissDisplays", "Random miss texts")),
                _ => None,
            } {
                let r = row(ui, y, rl, "Pick at random (else in turn)");
                let on = json.get(rk).and_then(Json::as_bool).unwrap_or(true);
                let sr = Rect::from_min_size(pos2(cx, r.center().y - 11.0), vec2(38.0, 22.0));
                let sw = switch(ui, sr, Id::unique(("hsv-adv-switch", rk)), on);
                widgets::probe(ui, || format!("hsv:adv:{rk}"), sr, Some(on));
                let keys = crate::ui::focus::item(ui, sw.id, sr.expand(1.0), 12.0, sw.clicked());
                if !ro && (sw.clicked() || keys.space()) {
                    set(&mut json, rk, Json::Bool(!on));
                }
            }
            let top = *y;
            *y += 6.0;
            ui.painter().text(
                pos2(x + 10.0, *y + 11.0),
                Align2::LEFT_CENTER,
                label,
                font(12.5, Weight::Semibold),
                style::TEXT,
            );
            let on = json.get(key).is_some_and(|v| matches!(v, Json::Arr(_)));
            if nullable {
                let er = Rect::from_min_size(pos2(x + w - 10.0 - 130.0, *y), vec2(130.0, 22.0));
                let sr = Rect::from_min_size(pos2(er.left(), er.top()), vec2(38.0, 22.0));
                let sw = switch(ui, sr, Id::unique(("hsv-adv-enable", key)), on)
                    .on_hover_text("Leave out of the config");
                ui.painter().text(
                    pos2(sr.right() + 6.0, sr.center().y),
                    Align2::LEFT_CENTER,
                    "in the config",
                    font(12.0, Weight::Regular),
                    style::DIM,
                );
                widgets::probe(ui, || format!("hsv:adv:enable:{key}"), sr, Some(on));
                let keys = crate::ui::focus::item(ui, sw.id, sr.expand(1.0), 12.0, sw.clicked());
                if !ro && (sw.clicked() || keys.space()) {
                    advanced::list_enable(&mut json, key, !on);
                }
            }
            *y += 28.0;
            if on {
                let items = json
                    .get(key)
                    .and_then(Json::as_array)
                    .map(<[Json]>::to_vec)
                    .unwrap_or_default();
                for (i, item) in items.iter().enumerate() {
                    let mut it = item.clone();
                    let mut flow = Flow::new(x + 10.0, x + w - 10.0, *y, 6.0, 32.0);
                    let id = format!("{key}.{i}");
                    if matches!(kind, RowKind::Judgment | RowKind::Segment { .. }) {
                        let at = flow.place(36.0 + 64.0);
                        ui.painter().text(
                            pos2(at.x, at.y + 13.0),
                            Align2::LEFT_CENTER,
                            "from",
                            font(12.0, Weight::Regular),
                            style::DIM,
                        );
                        let cur = it.get("threshold").map_or(0.0, |v| e::to_number(Some(v)));
                        let float = matches!(kind, RowKind::Segment { fractional: true });
                        if let Some(n) = self.adv_num(
                            ui,
                            Rect::from_min_size(pos2(at.x + 36.0, at.y), vec2(64.0, 26.0)),
                            &format!("{id}.threshold"),
                            cur,
                            !float,
                            0.0,
                            !ro,
                        ) {
                            set(&mut it, "threshold", Json::Num(n));
                        }
                    }
                    let at = flow.place(180.0);
                    let mut text = text_of(&it);
                    let tr = Rect::from_min_size(at, vec2(180.0, 26.0));
                    if field(
                        ui,
                        tr,
                        &mut text,
                        Id::unique(("hsv-adv-text", id.as_str())),
                        !ro,
                    )
                    .changed()
                    {
                        set(&mut it, "text", Json::Str(text));
                    }
                    widgets::probe(ui, || format!("hsv:text:{id}"), tr, None);
                    if matches!(kind, RowKind::Judgment | RowKind::Display { .. }) {
                        let at = flow.place(44.0 + 6.0 + 52.0);
                        let c = it
                            .get("color")
                            .and_then(Json::as_array)
                            .map(|a| {
                                a.iter()
                                    .map(|v| e::to_number(Some(v)))
                                    .collect::<Vec<f64>>()
                            })
                            .unwrap_or_else(|| vec![1.0; 4]);
                        let hex = e::to_hex(&c);
                        let byte =
                            |j: usize| u8::from_str_radix(&hex[1 + j..3 + j], 16).unwrap_or(0);
                        let mut rgb = [byte(0), byte(2), byte(4)];
                        let cr = Rect::from_min_size(at, vec2(44.0, 26.0));
                        let picked = if ro {
                            ui.painter().rect_filled(
                                cr.shrink2(vec2(4.0, 2.0)),
                                4.0,
                                Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                            );
                            false
                        } else {
                            widgets::colour_input(ui, cr, &mut rgb)
                        };
                        if picked {
                            advanced::color_rgb(
                                &mut it,
                                &format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]),
                            );
                        }
                        let alpha = c.get(3).copied().unwrap_or(1.0);
                        if let Some(n) = self.adv_num(
                            ui,
                            Rect::from_min_size(pos2(at.x + 50.0, at.y), vec2(52.0, 26.0)),
                            &format!("{id}.alpha"),
                            alpha,
                            false,
                            0.0,
                            !ro,
                        ) {
                            advanced::color_alpha(&mut it, &bsr_shell_core::number::js_number(n));
                        }
                    }
                    if kind == RowKind::Judgment {
                        let at = flow.place(38.0 + 6.0 + 30.0);
                        let on = it.get("fade").is_some_and(Json::truthy);
                        let sr = Rect::from_min_size(pos2(at.x, at.y + 2.0), vec2(38.0, 22.0));
                        let sw = switch(ui, sr, Id::unique(("hsv-adv-fade", id.as_str())), on)
                            .on_hover_text("Fade toward the next higher judgment's color");
                        ui.painter().text(
                            pos2(sr.right() + 6.0, sr.center().y),
                            Align2::LEFT_CENTER,
                            "fade",
                            font(12.0, Weight::Regular),
                            style::DIM,
                        );
                        let keys =
                            crate::ui::focus::item(ui, sw.id, sr.expand(1.0), 12.0, sw.clicked());
                        if !ro && (sw.clicked() || keys.space()) {
                            set(&mut it, "fade", Json::Bool(!on));
                        }
                    }
                    if kind == (RowKind::Display { bad_cut: true }) {
                        let at = flow.place(150.0);
                        let names: Vec<String> = BAD_TYPES.iter().map(|t| t.1.to_owned()).collect();
                        let cur = it
                            .get("type")
                            .map_or_else(|| "All".to_owned(), Json::to_js_string);
                        let ci = BAD_TYPES.iter().position(|t| t.0 == cur);
                        if let Some(k) = dropdown(
                            &mut self.open_select,
                            ui,
                            Rect::from_min_size(at, vec2(150.0, 26.0)),
                            &format!("adv-type-{id}"),
                            &names,
                            ci,
                            !ro,
                        ) {
                            set(&mut it, "type", Json::str(BAD_TYPES[k].0));
                        }
                    }
                    let mut act = None;
                    if !ro {
                        let at = flow.place(28.0 * 2.0 + 4.0);
                        for (k, (icon, tip)) in [(Icon::ArrowUp, "Up"), (Icon::TrashCan, "Remove")]
                            .into_iter()
                            .enumerate()
                        {
                            let br = Rect::from_min_size(
                                pos2(at.x + k as f32 * 32.0, at.y),
                                vec2(28.0, 26.0),
                            );
                            let enabled = !(k == 0 && i == 0);
                            let resp = ui
                                .interact(
                                    br,
                                    Id::unique(("hsv-adv-row", id.as_str(), k)),
                                    Sense::CLICK,
                                )
                                .on_hover_text(tip);
                            ui.painter().rect_filled(
                                br,
                                7.0,
                                if resp.hovered() && enabled {
                                    rgba(255, 255, 255, 0.14)
                                } else {
                                    rgba(255, 255, 255, 0.06)
                                },
                            );
                            icons.paint(
                                ui,
                                icon,
                                Rect::from_center_size(br.center(), vec2(13.0, 13.0)),
                                if enabled { style::TEXT } else { style::FAINT },
                            );
                            widgets::probe(
                                ui,
                                || format!("hsv:adv:{}:{id}", if k == 0 { "up" } else { "remove" }),
                                br,
                                None,
                            );
                            let keys = crate::ui::focus::item(ui, resp.id, br, 7.0, resp.clicked());
                            if enabled && (resp.clicked() || keys.activate()) {
                                act = Some(k);
                            }
                        }
                    }
                    if it != *item {
                        if let Some(a) = child_mut(&mut json, key).and_then(|l| {
                            if let Json::Arr(a) = l {
                                a.get_mut(i)
                            } else {
                                None
                            }
                        }) {
                            *a = it;
                        }
                    }
                    match act {
                        Some(0) => advanced::list_up(&mut json, key, i),
                        Some(_) => advanced::list_remove(&mut json, key, i),
                        None => {}
                    }
                    *y = flow.y + 32.0;
                }
                if !ro {
                    let (_, add) = button(
                        ui,
                        icons,
                        x + 10.0,
                        *y,
                        Some(Icon::Plus),
                        "Add",
                        &format!("adv-add-{key}"),
                        true,
                    );
                    if add {
                        advanced::list_add(&mut json, key, kind);
                    }
                    *y += 36.0;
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
        if json != before {
            if let Some(wk) = &mut self.work {
                wk.json = json;
                *changed = true;
            }
        }
    }

    fn adv_chain_link(
        &mut self,
        ui: &mut egui::Ui,
        y: &mut f32,
        x: f32,
        w: f32,
        json: &mut Json,
        ro: bool,
    ) {
        let top = *y;
        *y += 6.0;
        ui.painter().text(
            pos2(x + 10.0, *y + 11.0),
            Align2::LEFT_CENTER,
            "Chain link display",
            font(12.5, Weight::Semibold),
            style::TEXT,
        );
        let on = json.get("chainLinkDisplay").is_some_and(Json::truthy);
        let sr = Rect::from_min_size(pos2(x + w - 10.0 - 130.0, *y), vec2(38.0, 22.0));
        let sw = switch(ui, sr, Id::unique("hsv-adv-enable-link"), on);
        ui.painter().text(
            pos2(sr.right() + 6.0, sr.center().y),
            Align2::LEFT_CENTER,
            "in the config",
            font(12.0, Weight::Regular),
            style::DIM,
        );
        widgets::probe(
            ui,
            || "hsv:adv:enable:chainLinkDisplay".into(),
            sr,
            Some(on),
        );
        let keys = crate::ui::focus::item(ui, sw.id, sr.expand(1.0), 12.0, sw.clicked());
        if !ro && (sw.clicked() || keys.space()) {
            if on {
                remove(json, "chainLinkDisplay");
            } else {
                set(json, "chainLinkDisplay", advanced::new_chain_link());
            }
        }
        *y += 28.0;
        if on {
            if let Some(link) = child_mut(json, "chainLinkDisplay") {
                let mut text = text_of(link);
                let tr = Rect::from_min_size(pos2(x + 10.0, *y), vec2(180.0, 26.0));
                if field(ui, tr, &mut text, Id::unique("hsv-adv-link-text"), !ro).changed() {
                    set(link, "text", Json::Str(text));
                }
                let c = link
                    .get("color")
                    .and_then(Json::as_array)
                    .map(|a| {
                        a.iter()
                            .map(|v| e::to_number(Some(v)))
                            .collect::<Vec<f64>>()
                    })
                    .unwrap_or_else(|| vec![1.0; 4]);
                let hex = e::to_hex(&c);
                let byte = |j: usize| u8::from_str_radix(&hex[1 + j..3 + j], 16).unwrap_or(0);
                let mut rgb = [byte(0), byte(2), byte(4)];
                let cr = Rect::from_min_size(pos2(tr.right() + 6.0, *y), vec2(44.0, 26.0));
                if !ro && widgets::colour_input(ui, cr, &mut rgb) {
                    advanced::color_rgb(
                        link,
                        &format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]),
                    );
                }
                let alpha = c.get(3).copied().unwrap_or(1.0);
                if let Some(n) = self.adv_num(
                    ui,
                    Rect::from_min_size(pos2(cr.right() + 6.0, *y), vec2(52.0, 26.0)),
                    "chainLinkDisplay.alpha",
                    alpha,
                    false,
                    0.0,
                    !ro,
                ) {
                    if let Some(link) = child_mut(json, "chainLinkDisplay") {
                        advanced::color_alpha(link, &bsr_shell_core::number::js_number(n));
                    }
                }
                *y += 34.0;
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

    #[allow(clippy::too_many_arguments)]
    pub(super) fn advanced(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        changed: &mut bool,
        actions: &mut Vec<Action>,
    ) {
        let Some(wk) = &self.work else { return };
        let ro = wk.read_only;
        let json = wk.json.clone();
        *y += hint(ui, pos2(x, *y), w, "HitScoreVisualizer's version and own checks, sample judgments, and the JSON itself (every field, and anything the tabs do not show).", style::FAINT) + 8.0;
        ui.painter().text(
            pos2(x, *y + 14.0),
            Align2::LEFT_CENTER,
            "Version",
            font(13.0, Weight::Regular),
            style::TEXT,
        );
        let mut vx = x + 70.0;
        for k in ["majorVersion", "minorVersion", "patchVersion"] {
            let r = Rect::from_min_size(pos2(vx, *y), vec2(46.0, 28.0));
            let cur = json.get(k).and_then(Json::as_f64).unwrap_or(0.0);
            if let Some(v) = self.number(ui, r, &format!("version:{k}"), cur, !ro) {
                if let Some(wk) = &mut self.work {
                    set(&mut wk.json, k, Json::Num(v.trunc()));
                    *changed = true;
                }
            }
            widgets::probe(ui, || format!("hsv:version:{k}"), r, None);
            vx += 52.0;
        }
        *y += 36.0;
        let r = hsv::load_config(&json);
        let state = if r.config.is_some() {
            hsv::state_description(r.state, r.config.as_ref())
        } else {
            format!(
                "{} {}",
                hsv::state_description(r.state, None),
                r.error.clone().unwrap_or_default()
            )
        };
        let c = if r.usable {
            style::DIM
        } else {
            Color32::from_rgb(0xff, 0x9a, 0x9a)
        };
        *y += hint(ui, pos2(x, *y), w, &state, c) + 2.0;
        for warn in &r.warnings {
            *y += hint(ui, pos2(x, *y), w, warn, c) + 2.0;
        }
        *y += 8.0;
        self.advanced_form(ui, icons, y, x, w, changed);
        *y += 8.0;
        if let Some(cfg) = &r.config {
            *y += h4(ui, pos2(x, *y), "Preview");
            for (g, b, c2, a, max, label) in [
                (Gameplay::Normal, 70.0, 15.0, 30.0, 115.0, "115"),
                (Gameplay::Normal, 70.0, 12.0, 28.0, 115.0, "110"),
                (Gameplay::Normal, 64.0, 10.0, 30.0, 115.0, "104"),
                (Gameplay::Normal, 50.0, 8.0, 20.0, 115.0, "78"),
                (Gameplay::ChainHead, 70.0, 15.0, 0.0, 85.0, "chain head 85"),
                (Gameplay::ChainLink, 0.0, 0.0, 0.0, 20.0, "chain link"),
            ] {
                let total = b + c2 + a + if g == Gameplay::ChainLink { 20.0 } else { 0.0 };
                let d = hsv::Details {
                    gameplay: Some(g),
                    before: b,
                    center: c2,
                    after: a,
                    total,
                    max,
                    cut_normal: [0.6, 0.6, 0.53],
                    note_position: [0.0, 1.0, 0.2],
                    cut_point: [0.05, 1.02, 0.2],
                };
                let (text, color) = hsv::judge(cfg, &d);
                ui.painter().rect_filled(
                    Rect::from_min_size(pos2(x, *y + 3.0), vec2(14.0, 14.0)),
                    3.0,
                    css(&color),
                );
                ui.painter().text(
                    pos2(x + 20.0, *y + 10.0),
                    Align2::LEFT_CENTER,
                    label,
                    font(12.0, Weight::Regular),
                    style::TEXT,
                );
                let mono = egui::FontId::monospace(11.0);
                let shown = widgets::ellipsize(
                    ui,
                    &Json::Str(text).stringify(),
                    &mono,
                    (w - 130.0).max(30.0),
                );
                ui.painter().text(
                    pos2(x + 120.0, *y + 10.0),
                    Align2::LEFT_CENTER,
                    shown,
                    mono,
                    style::DIM,
                );
                *y += 22.0;
            }
            *y += 8.0;
        }
        let hr = Rect::from_min_size(pos2(x, *y), vec2(w, 20.0));
        let resp = ui.interact(hr, Id::unique("hsv-raw-toggle"), Sense::CLICK);
        ui.painter().text(
            hr.left_center(),
            Align2::LEFT_CENTER,
            format!("{} JSON", if self.raw_open { "▾" } else { "▸" }),
            font(12.5, Weight::Semibold),
            style::TEXT,
        );
        widgets::probe(ui, || "hsv:jsonToggle".into(), hr, Some(self.raw_open));
        if resp.clicked() {
            self.raw_open = !self.raw_open;
        }
        *y += 24.0;
        if self.raw_open {
            if self.raw_json.as_ref().is_none_or(|(j, _)| *j != json) {
                self.raw_json = Some((json.clone(), json.stringify_pretty()));
            }
            let rr = Rect::from_min_size(pos2(x, *y), vec2(w, 220.0));
            let (_, text) = self.raw_json.as_mut().unwrap();
            let te = egui::TextEdit::multiline(text)
                .id(Id::unique("hsv-raw"))
                .font(egui::FontId::monospace(11.5))
                .interactive(!ro)
                .desired_rows(12);
            ui.put(rr, te);
            widgets::probe(ui, || "hsv:json".into(), rr, None);
            *y += 226.0;
            if !ro && button(ui, icons, x, *y, None, "Apply JSON", "applyJson", true).1 {
                let text = self
                    .raw_json
                    .as_ref()
                    .map(|r| r.1.clone())
                    .unwrap_or_default();
                let r = hsv::load_config(&Json::Str(text.clone()));
                if r.config.is_none() && r.state == hsv::ConfigState::Broken {
                    actions.push(Action::HsvMessage {
                        text: format!("Not applied: {}", r.error.clone().unwrap_or_default()),
                        error: true,
                    });
                } else if let Some(wk) = &mut self.work {
                    let parsed = bsr_shell_core::json::parse(&text)
                        .ok()
                        .or_else(|| r.config.as_ref().map(hsv::write_config));
                    if let Some(p) = parsed {
                        wk.json = p;
                        *changed = true;
                    }
                }
            }
            *y += 40.0;
        }
    }
}
