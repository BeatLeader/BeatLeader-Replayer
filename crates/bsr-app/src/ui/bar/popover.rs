use bsr_shell_core::json::Json;
use bsr_shell_core::settings::Settings;
use egui::{pos2, vec2, Align2, Id, Rect, Sense};

use crate::ui::format::finite;
use crate::ui::style::{self, font, Weight};
use crate::ui::widgets::{self, glass, pill, range, round_to_step, segmented, text_width};
use crate::ui::{Action, Ui, View, VolumeKey};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Popover {
    Speed,
    Volume,
}

const SPEED_PRESETS: [f64; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
const POPUP_GAP: f32 = 10.0;
const BAR_BORDER: f32 = 1.0;

/// The bottom of a popup that stays above where the bar shows.
pub(in crate::ui) fn popup_bottom(screen: Rect) -> f32 {
    screen.bottom() - style::BAR_H - BAR_BORDER - POPUP_GAP
}

/// The bottom of a popup held by `host`, a bar item centred in the bar's row: it goes with the bar.
pub(in crate::ui) fn popup_host_bottom(host: Rect) -> f32 {
    host.center().y
        - style::TIMELINE_H
        - (style::BAR_ROW - super::ROW_LIFT) / 2.0
        - BAR_BORDER
        - POPUP_GAP
}

impl Ui {
    pub(in crate::ui) fn popover_ui(
        &mut self,
        ui: &mut egui::Ui,
        which: Popover,
        anchors: [Rect; 2],
        view: &View,
        s: &Settings,
        actions: &mut Vec<Action>,
    ) {
        let anchor = if which == Popover::Speed {
            anchors[0]
        } else {
            anchors[1]
        };
        if anchor == Rect::NOTHING {
            return;
        }
        let w = if which == Popover::Speed {
            260.0
        } else {
            300.0
        };
        let mixed = s.truthy("volumeMixed");
        let pf = font(12.0, Weight::Regular);
        let mut presets = Vec::new();
        let (mut px, mut py) = (0.0f32, 0.0f32);
        let mut values: Vec<(f64, Option<&'static str>)> =
            SPEED_PRESETS.iter().map(|v| (*v, None)).collect();
        if let Some((m, v)) = view.modifier_speed {
            values.push((v, Some(m)));
        }
        values.sort_by(|a, b| a.0.total_cmp(&b.0));
        let pfb = font(12.0, Weight::Bold);
        for (v, modifier) in values {
            let label = modifier.map_or_else(|| format!("{v}x"), str::to_owned);
            let bw = text_width(ui, &label, if modifier.is_some() { &pfb } else { &pf }) + 18.0;
            if px > 0.0 && px + bw > w - 24.0 {
                px = 0.0;
                py += 26.0;
            }
            presets.push((v, label, px, py, bw, modifier));
            px += bw + 4.0;
        }
        let h = match which {
            Popover::Speed => 12.0 + 20.0 + 8.0 + 24.0 + 8.0 + py + 22.0 + 12.0,
            Popover::Volume => 12.0 + 26.0 + 8.0 + if mixed { 4.0 * 36.0 } else { 36.0 } + 12.0,
        };
        let rect = Rect::from_min_size(
            pos2(anchor.right() + 6.0 - w, popup_host_bottom(anchor) - h),
            vec2(w, h),
        );
        self.places.panels.push(rect.union(anchor));
        egui::Area::new(Id::unique("popover"))
            .fixed_pos(rect.min)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::CLICK);
                glass(ui, rect, style::RADIUS, style::PANEL);
                let inner = rect.shrink(12.0);
                let tf = font(13.0, Weight::Semibold);
                match which {
                    Popover::Speed => {
                        ui.painter().text(
                            pos2(inner.left() + 4.0, inner.top() + 10.0),
                            Align2::LEFT_CENTER,
                            "Speed",
                            tf,
                            style::TEXT,
                        );
                        let m = crate::app::speed::speed_modifier(view.speed)
                            .map_or(String::new(), |m| format!(" ({})", m.0));
                        ui.painter().text(
                            pos2(inner.right() - 4.0, inner.top() + 10.0),
                            Align2::RIGHT_CENTER,
                            format!("{}x{m}", round_to_step(view.speed, 0.0001)),
                            font(13.0, Weight::Regular),
                            style::DIM,
                        );
                        let sr = Rect::from_min_size(
                            pos2(inner.left(), inner.top() + 28.0),
                            vec2(inner.width(), 24.0),
                        );
                        if let Some(v) = range(
                            ui,
                            sr,
                            Id::unique("speed-slider"),
                            view.speed,
                            0.0,
                            2.0,
                            0.01,
                        ) {
                            actions.push(Action::Speed(v));
                        }
                        for (v, label, px, py, bw, modifier) in &presets {
                            let br = Rect::from_min_size(
                                pos2(inner.left() + px, sr.bottom() + 8.0 + py),
                                vec2(*bw, 22.0),
                            );
                            let on = (view.speed - v).abs() < 1e-4;
                            let r = if modifier.is_some() {
                                widgets::pill_bold(
                                    ui,
                                    br,
                                    Id::unique("preset").with(label.as_str()),
                                    label,
                                    on,
                                    12.0,
                                )
                            } else {
                                pill(
                                    ui,
                                    br,
                                    Id::unique("preset").with(label.as_str()),
                                    label,
                                    on,
                                    12.0,
                                )
                            };
                            let r = r.on_hover_text(if modifier.is_some() {
                                format!("The replay's {label} modifier ({v}x)")
                            } else {
                                format!("{v}x")
                            });
                            widgets::probe(ui, || format!("preset:{label}"), br, Some(on));
                            if r.clicked() {
                                actions.push(Action::Speed(*v));
                            }
                        }
                    }
                    Popover::Volume => {
                        ui.painter().text(
                            pos2(inner.left() + 4.0, inner.top() + 13.0),
                            Align2::LEFT_CENTER,
                            "Volume",
                            tf,
                            style::TEXT,
                        );
                        let labels = ["Simple", "Mixer"];
                        let seg_w = labels
                            .iter()
                            .map(|l| text_width(ui, l, &font(12.0, Weight::Semibold)) + 24.0)
                            .sum::<f32>()
                            + 6.0;
                        let (_, c) = segmented(
                            ui,
                            pos2(inner.right() - seg_w, inner.top()),
                            Id::unique("volume-mode"),
                            &labels,
                            mixed as usize,
                            true,
                            12.0,
                        );
                        if let Some(i) = c {
                            actions.push(Action::Set("volumeMixed".into(), Json::Bool(i == 1)));
                        }
                        let mut y = inner.top() + 34.0;
                        let v = bsr_shell_play::settings_apply::volume_levels(s);
                        let mut volume_row = |ui: &mut egui::Ui,
                                              id: &str,
                                              label: &str,
                                              value: f64,
                                              min: f64,
                                              max: f64,
                                              step: f64,
                                              text: String|
                         -> Option<f64> {
                            let rr = Rect::from_min_size(
                                pos2(inner.left(), y),
                                vec2(inner.width(), 36.0),
                            );
                            y += 36.0;
                            ui.painter().text(
                                pos2(rr.left() + 4.0, rr.center().y),
                                Align2::LEFT_CENTER,
                                label,
                                font(13.0, Weight::Regular),
                                style::TEXT,
                            );
                            ui.painter().text(
                                pos2(rr.right() - 4.0, rr.center().y),
                                Align2::RIGHT_CENTER,
                                text,
                                font(12.0, Weight::Regular),
                                style::DIM,
                            );
                            let slider = Rect::from_min_size(
                                pos2(rr.right() - 4.0 - 42.0 - 10.0 - 140.0, rr.center().y - 12.0),
                                vec2(140.0, 24.0),
                            );
                            range(ui, slider, Id::unique(id), value, min, max, step)
                        };
                        let pct = |v: f64| format!("{}%", (v * 100.0).round());
                        if let Some(x) = volume_row(
                            ui,
                            "master",
                            "Master",
                            v.master,
                            0.0,
                            1.0,
                            0.005,
                            pct(v.master),
                        ) {
                            actions.push(Action::Volume(VolumeKey::Master, x));
                        }
                        if mixed {
                            if let Some(x) = volume_row(
                                ui,
                                "music",
                                "Music",
                                v.music,
                                0.0,
                                1.0,
                                0.005,
                                pct(v.music),
                            ) {
                                actions.push(Action::Volume(VolumeKey::Music, x));
                            }
                            let held = s.holder("hitSoundMix")
                                == Some(bsr_shell_core::settings::Holder::Map);
                            if let Some(x) = volume_row(
                                ui,
                                "hits",
                                if held {
                                    "Hit sounds (map)"
                                } else {
                                    "Hit sounds"
                                },
                                v.hits,
                                0.0,
                                1.0,
                                0.005,
                                pct(v.hits),
                            ) {
                                if !held {
                                    actions.push(Action::Volume(VolumeKey::HitSounds, x));
                                }
                            }
                            let delay = finite(s.num("soundDelay"));
                            if let Some(v) = volume_row(
                                ui,
                                "delay",
                                "Sound delay",
                                delay,
                                -1.0,
                                1.0,
                                0.01,
                                format!("{delay:.2}s"),
                            ) {
                                actions.push(Action::Set("soundDelay".into(), Json::Num(v)));
                            }
                        }
                    }
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use egui::{pos2, vec2, Rect};

    use super::{popup_bottom, popup_host_bottom};
    use crate::ui::style;

    #[test]
    fn popups_sit_ten_px_above_the_bar_border() {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0));
        let bar_top = 720.0 - style::BAR_H;
        assert_eq!(popup_bottom(screen), bar_top - 1.0 - 10.0);
        // a bar shown, then one going down
        for (lowered, size) in [(0.0, 40.0), (0.0, 44.0), (30.0, 34.0)] {
            let top = bar_top + lowered;
            let bar = Rect::from_min_size(pos2(0.0, top), vec2(1280.0, style::BAR_H));
            let row = super::super::BarRow::new(screen, bar);
            let host = Rect::from_center_size(pos2(600.0, row.cy), vec2(size, size));
            assert_eq!(popup_host_bottom(host), top - 1.0 - 10.0);
        }
    }
}
