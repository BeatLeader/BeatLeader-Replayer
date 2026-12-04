use bsr_shell_core::json::Json;
use bsr_shell_core::settings::Settings;
use bsr_shell_hud::hit_scores::HitKind;
use bsr_shell_hud::hsv::{self, Gameplay};
use bsr_shell_hud::hsvedit as e;
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind};

use super::config_json::{opaque, set};
use super::controls::{button, h4};
use super::{EditorTab, HsvUi};
use crate::app::hsv::StatsView;
use crate::ui::hsvpreview::{score_opts, Preview, BG};
use crate::ui::icons::Icons;
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, hint, switch, text_width};
use crate::ui::{Action, View};

impl HsvUi {
    pub(super) fn preview(&mut self, ctx: &egui::Context) -> Option<&Preview> {
        if self.preview.is_none() {
            self.preview = Some(Preview::new(ctx));
            if let Some(Err(e)) = &self.preview {
                eprintln!("hit score previews: {e}");
            }
        }
        self.preview.as_ref().and_then(|p| p.as_ref().ok())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn visual(
        &mut self,
        ui: &mut egui::Ui,
        icons: &mut Icons,
        y: &mut f32,
        x: f32,
        w: f32,
        view: &View,
        s: &Settings,
        changed: &mut bool,
        actions: &mut Vec<Action>,
    ) {
        let italics = s.get("hitScoreItalics") != Some(&Json::Bool(false));
        let Some(wk) = self.work.as_ref() else { return };
        let ro = wk.read_only;
        let json = wk.json.clone();
        let r = hsv::load_config(&json);
        let problems = if r.config.is_some() {
            e::explain(&json)
        } else {
            Vec::new()
        };
        let top = *y;
        *y += 8.0;
        let mut fix = None;
        if r.usable && problems.is_empty() {
            *y += hint(
                ui,
                pos2(x + 10.0, *y),
                w - 20.0,
                "✓ Ready: HitScoreVisualizer takes this config as it is.",
                Color32::from_rgb(0x7d, 0xe0, 0x9a),
            ) + 6.0;
        } else {
            if r.config.is_none() {
                let why = r
                    .error
                    .clone()
                    .unwrap_or_else(|| hsv::state_description(r.state, None));
                *y += hint(
                    ui,
                    pos2(x + 10.0, *y),
                    w - 20.0,
                    &format!(
                        "HitScoreVisualizer can’t read this config: {why}. Fix it under Advanced."
                    ),
                    Color32::from_rgb(0xff, 0x9a, 0x9a),
                ) + 6.0;
            }
            for (k, p) in problems.iter().enumerate() {
                let bw = if ro {
                    0.0
                } else {
                    text_width(ui, p.label, &font(13.0, Weight::Regular)) + 36.0
                };
                let h = hint(
                    ui,
                    pos2(x + 10.0, *y + 4.0),
                    w - 30.0 - bw,
                    &p.message,
                    Color32::from_rgb(0xff, 0xc0, 0x80),
                );
                if !ro
                    && button(
                        ui,
                        icons,
                        x + w - 10.0 - bw,
                        *y,
                        None,
                        p.label,
                        &format!("fix:{k}"),
                        true,
                    )
                    .1
                {
                    fix = Some(p.fix.clone());
                }
                *y += h.max(30.0) + 4.0;
            }
            if r.config.is_some() && problems.is_empty() {
                *y += hint(
                    ui,
                    pos2(x + 10.0, *y),
                    w - 20.0,
                    &hsv::state_description(r.state, r.config.as_ref()),
                    style::DIM,
                ) + 6.0;
            }
            let own: Vec<String> = if r.config.is_some() {
                if r.warnings.is_empty() {
                    vec![hsv::state_description(r.state, r.config.as_ref())]
                } else {
                    r.warnings.clone()
                }
            } else {
                vec![r.error.clone().unwrap_or_default()]
            };
            let hr = Rect::from_min_size(pos2(x + 10.0, *y), vec2(w - 20.0, 18.0));
            let resp = ui.interact(hr, Id::unique("hsv-rules"), Sense::CLICK);
            ui.painter().text(
                hr.left_center(),
                Align2::LEFT_CENTER,
                format!(
                    "{} What HitScoreVisualizer says",
                    if self.rules_open { "▾" } else { "▸" }
                ),
                font(11.5, Weight::Semibold),
                style::DIM,
            );
            if resp.clicked() {
                self.rules_open = !self.rules_open;
            }
            *y += 20.0;
            if self.rules_open {
                for o in own {
                    *y += hint(ui, pos2(x + 22.0, *y), w - 32.0, &o, style::FAINT) + 2.0;
                }
            }
            *y += 4.0;
        }
        let ok = r.usable && problems.is_empty();
        ui.painter().rect_stroke(
            Rect::from_min_max(pos2(x, top), pos2(x + w, *y)),
            10.0,
            Stroke::new(
                1.0,
                if ok {
                    rgba(125, 224, 154, 0.35)
                } else {
                    rgba(255, 192, 128, 0.35)
                },
            ),
            StrokeKind::Inside,
        );
        widgets::probe(
            ui,
            || "hsv:problems".into(),
            Rect::from_min_max(pos2(x, top), pos2(x + w, *y)),
            Some(ok),
        );
        *y += 10.0;
        if let Some(f) = fix {
            if let Some(wk) = &mut self.work {
                e::apply_fix(&mut wk.json, &f);
                *changed = true;
            }
        }
        ui.painter().text(
            pos2(x, *y),
            Align2::LEFT_TOP,
            "Preview",
            font(12.5, Weight::Semibold),
            style::TEXT,
        );
        let cap = ui.painter().layout(
            if ro {
                "sample hit scores"
            } else {
                "sample hit scores (the scene shows your changes too)"
            }
            .to_owned(),
            font(11.0, Weight::Regular),
            style::FAINT,
            (w - 56.0).max(40.0),
        );
        let cap_h = cap.size().y;
        ui.painter()
            .galley(pos2(x + 56.0, *y + 1.0), cap, style::FAINT);
        *y += (cap_h + 6.0).max(20.0);
        let config = r.config.clone();
        let cells: Vec<(String, &str)> = e::SAMPLE_CUTS
            .iter()
            .enumerate()
            .map(|(i, sample)| (i.to_string(), sample.label))
            .chain([
                ("head".to_owned(), "chain head"),
                ("link".to_owned(), "chain link"),
                ("bad".to_owned(), "bad cut"),
                ("miss".to_owned(), "miss"),
            ])
            .collect();
        let (cw, ch) = (88.0, 56.0);
        let per = (((w + 6.0) / (cw + 6.0)).floor() as usize).max(1);
        let strip_top = *y;
        let ctx = ui.ctx().clone();
        if let Some(p) = self.preview(&ctx) {
            for (k, (key, label)) in cells.iter().enumerate() {
                let r = Rect::from_min_size(
                    pos2(
                        x + (k % per) as f32 * (cw + 6.0),
                        *y + (k / per) as f32 * (ch + 20.0),
                    ),
                    vec2(cw, ch),
                );
                let painter = ui.painter();
                match &config {
                    None => p.draw_text(
                        painter,
                        r,
                        "?",
                        [0.5, 0.5, 0.5, 1.0],
                        &score_opts(italics),
                        240.0,
                        4.0,
                        Some(BG),
                    ),
                    Some(c) if key == "bad" || key == "miss" => {
                        let kind = if key == "bad" {
                            HitKind::Bad
                        } else {
                            HitKind::Miss
                        };
                        match hsv::pick_display(c, kind, true, 0.0, 0.0) {
                            Some(d) => p.draw_text(
                                painter,
                                r,
                                d.text.as_deref().unwrap_or(""),
                                opaque(d.color),
                                &bsr_shell_hud::hit_scores::hsv_text(),
                                120.0,
                                4.0,
                                Some(BG),
                            ),
                            None => p.draw_sprite(painter, r, key == "bad", Some(BG)),
                        }
                    }
                    Some(c) => {
                        let d = match key.as_str() {
                            "head" => e::sample_details(70.0, 15.0, 0.0, Gameplay::ChainHead, 0.12),
                            "link" => e::sample_details(0.0, 0.0, 0.0, Gameplay::ChainLink, 0.12),
                            k => {
                                let s = e::SAMPLE_CUTS[k.parse::<usize>().unwrap_or(0)];
                                e::sample_details(
                                    s.before,
                                    s.center,
                                    s.after,
                                    Gameplay::Normal,
                                    0.06 + (115.0 - s.before - s.center - s.after) * 0.008,
                                )
                            }
                        };
                        let (text, color) = hsv::judge(c, &d);
                        p.draw_text(
                            painter,
                            r,
                            &text,
                            opaque(color),
                            &score_opts(italics),
                            240.0,
                            4.0,
                            Some(BG),
                        );
                    }
                }
                ui.painter().rect_stroke(
                    r,
                    6.0,
                    Stroke::new(1.0, style::BORDER),
                    StrokeKind::Inside,
                );
                ui.painter().text(
                    pos2(r.center().x, r.bottom() + 2.0),
                    Align2::CENTER_TOP,
                    *label,
                    font(10.5, Weight::Regular),
                    style::FAINT,
                );
            }
        }
        *y += cells.len().div_ceil(per) as f32 * (ch + 20.0) + 4.0;
        widgets::probe(
            ui,
            || "hsv:strip".into(),
            Rect::from_min_max(pos2(x, strip_top), pos2(x + w, *y)),
            None,
        );
        let labels: Vec<&str> = EditorTab::ALL.iter().map(|t| t.label()).collect();
        let chosen = EditorTab::ALL
            .iter()
            .position(|&t| t == self.editor_tab)
            .unwrap_or(0);
        let (seg, c) = widgets::segmented_wrap(
            ui,
            pos2(x, *y),
            Id::unique("hsv-tabs"),
            &labels,
            chosen,
            false,
            12.0,
            w,
        );
        if let Some(i) = c {
            self.editor_tab = EditorTab::ALL[i];
        }
        *y = seg.bottom() + 12.0;
        let stats = match &view.hsv.stats {
            StatsView::Ready(s) => Some(s.clone()),
            _ => None,
        };
        let pending = matches!(view.hsv.stats, StatsView::Pending);
        match self.editor_tab {
            EditorTab::Scores => {
                self.modes(ui, y, x, w, italics, changed);
                self.list_editor(
                    ui,
                    icons,
                    y,
                    x,
                    w,
                    "judgments",
                    stats.as_deref(),
                    pending,
                    italics,
                    changed,
                );
                *y += h4(ui, pos2(x, *y), "While the after-cut swing is rated");
                self.toggle_row(
                    ui,
                    y,
                    x,
                    w,
                    "doIntermediateUpdates",
                    true,
                    "Update the text as the swing goes on",
                    changed,
                );
                self.toggle_row(
                    ui,
                    y,
                    x,
                    w,
                    "assumeMaxPostSwing",
                    false,
                    "Count the after-cut points as full at first",
                    changed,
                );
            }
            EditorTab::Chains => {
                self.list_editor(
                    ui,
                    icons,
                    y,
                    x,
                    w,
                    "chainHeadJudgments",
                    stats.as_deref(),
                    pending,
                    italics,
                    changed,
                );
                self.chain_link(ui, icons, y, x, w, italics, changed);
            }
            EditorTab::Parts => {
                *y += hint(ui, pos2(x, *y), w, "A score text can show judgments of the score’s parts (the “… judgment” chips, with “Your format”). Each part has its own regions here; leave a part out and it shows nothing.", style::FAINT) + 8.0;
                for key in [
                    "beforeCutAngleJudgments",
                    "accuracyJudgments",
                    "afterCutAngleJudgments",
                    "timeDependenceJudgments",
                ] {
                    self.list_editor(
                        ui,
                        icons,
                        y,
                        x,
                        w,
                        key,
                        stats.as_deref(),
                        pending,
                        italics,
                        changed,
                    );
                }
                self.timing(ui, y, x, w, changed);
            }
            EditorTab::Misses => {
                self.displays(
                    ui,
                    icons,
                    y,
                    x,
                    w,
                    "missDisplays",
                    "Misses",
                    "randomizeMissDisplays",
                    false,
                    stats.as_deref(),
                    changed,
                );
                self.displays(
                    ui,
                    icons,
                    y,
                    x,
                    w,
                    "badCutDisplays",
                    "Bad cuts and bomb hits",
                    "randomizeBadCutDisplays",
                    true,
                    stats.as_deref(),
                    changed,
                );
            }
            EditorTab::Position => self.position(ui, y, x, w, changed),
            EditorTab::Advanced => self.advanced(ui, icons, y, x, w, changed, actions),
        }
    }

    fn toggle_row(
        &mut self,
        ui: &egui::Ui,
        y: &mut f32,
        x: f32,
        w: f32,
        key: &str,
        def: bool,
        label: &str,
        changed: &mut bool,
    ) {
        let Some(wk) = &mut self.work else { return };
        let r = Rect::from_min_size(pos2(x, *y), vec2(w, 34.0));
        widgets::row(ui, r, label);
        let on = wk.json.get(key).and_then(Json::as_bool).unwrap_or(def);
        let sr = Rect::from_min_size(
            pos2(r.right() - 48.0, r.center().y - 12.0),
            vec2(38.0, 24.0),
        );
        let resp = ui.interact(r, Id::unique(("hsv-toggle-row", key)), Sense::CLICK);
        let sw = switch(ui, sr, Id::unique(("hsv-toggle", key)), on);
        widgets::probe(ui, || format!("hsv:switch:{key}"), sr, Some(on));
        if !wk.read_only && (resp.clicked() || sw.clicked()) {
            set(&mut wk.json, key, Json::Bool(!on));
            *changed = true;
        }
        *y += 36.0;
    }

    fn modes(
        &mut self,
        ui: &egui::Ui,
        y: &mut f32,
        x: f32,
        w: f32,
        italics: bool,
        changed: &mut bool,
    ) {
        *y += h4(ui, pos2(x, *y), "What a hit score shows");
        let Some(json) = self.work.as_ref().map(|wk| wk.json.clone()) else {
            return;
        };
        let ro = self.work.as_ref().is_some_and(|wk| wk.read_only);
        let cur = json
            .get("displayMode")
            .filter(|v| v.truthy())
            .map_or_else(|| "none".to_owned(), Json::to_js_string)
            .to_lowercase();
        let ctx = ui.ctx().clone();
        let cards: Vec<(String, &str, &str, bool)> = e::MODES
            .iter()
            .map(|mode| {
                (
                    format!("mode:{}", mode.name),
                    mode.label,
                    mode.description,
                    cur == mode.name.to_lowercase(),
                )
            })
            .collect();
        let (clicked, rects) = self.mode_grid(ui, x, y, w, &cards, true, !ro);
        let pick = clicked.map(|k| e::MODES[k].name);
        for (mode, pr) in e::MODES.iter().zip(rects) {
            if let Some(p) = self.preview(&ctx) {
                let mut j = json.clone();
                set(&mut j, "displayMode", Json::str(mode.name));
                if let Some(c) = hsv::load_config(&j).config {
                    let s = e::SAMPLE_CUTS[2];
                    let (text, color) = hsv::judge(
                        &c,
                        &e::sample_details(s.before, s.center, s.after, Gameplay::Normal, 0.12),
                    );
                    p.draw_text(
                        ui.painter(),
                        pr,
                        &text,
                        opaque(color),
                        &score_opts(italics),
                        200.0,
                        3.0,
                        Some(BG),
                    );
                }
            }
        }
        *y += 1.0;
        if let (Some(m), Some(wk)) = (pick, &mut self.work) {
            set(&mut wk.json, "displayMode", Json::str(m));
            *changed = true;
        }
    }
}
