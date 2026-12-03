//! The settings panel's map-settings banner and its rows' tags (web/map-settings.js): under the panel's title while the
//! map has a settings request or Vivify-set settings; each held row gets a "MAP" / "VIVIFY" tag and its control locked.

use bsr_shell::json::Json;
use bsr_shell::mapsettings::norm;
use bsr_shell::settings::{Holder, Settings};
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind};

use super::style::{self, font, rgba, Weight};
use super::widgets::{pill, text_width};
use super::{panes, Action, Ui};

#[derive(Clone, Debug, PartialEq)]
pub struct MapSettingsView {
    pub has_map: bool,
    pub applied: bool,
    pub game_view: bool,
    /// (key, the map's value, the user's value, the source text).
    pub keys: Vec<(String, Json, Option<Json>, String)>,
    /// The fields not applied: (label, value, reason).
    pub skipped: Vec<(String, String, &'static str)>,
    /// Vivify's marks: (key, text, locked); key "notes": every Notes row.
    pub marks: Vec<(String, &'static str, bool)>,
}

/// A setting's row label and control, from the page's panes.
fn control_of(key: &str) -> Option<(&'static str, &'static panes::Control)> {
    for (_, p) in super::tabs() {
        for item in &p.items {
            if let panes::Item::Row {
                label, controls, ..
            } = item
            {
                for c in controls {
                    let k = match c {
                        panes::Control::Check(k) | panes::Control::Color(k) => *k,
                        panes::Control::Range { key, .. }
                        | panes::Control::Select { key, .. }
                        | panes::Control::HlPaint { key, .. } => *key,
                        panes::Control::Jd => continue,
                    };
                    if k == key {
                        return Some((label, c));
                    }
                }
            }
        }
    }
    None
}

/// The hand-built volume rows' labels.
const VOLUME_LABELS: [(&str, &str); 3] = [
    ("volume", "Master"),
    ("musicMix", "Music"),
    ("hitSoundMix", "Hit sounds"),
];

fn label_of(key: &str) -> &str {
    VOLUME_LABELS
        .iter()
        .find(|v| v.0 == key)
        .map(|v| v.1)
        .or_else(|| control_of(key).map(|c| c.0))
        .unwrap_or(key)
}

/// A value as its control shows it (on / off, the option's text, the number; a volume as its %).
fn shown(key: &str, value: Option<&Json>) -> String {
    let text = value.map_or_else(|| "undefined".to_owned(), Json::to_js_string);
    if VOLUME_LABELS.iter().any(|v| v.0 == key) {
        return format!(
            "{}%",
            (bsr_shell::settings_apply::clamp01(bsr_shell::json::js_parse_float(&text)) * 100.0)
                .round()
        );
    }
    match control_of(key).map(|c| c.1) {
        Some(panes::Control::Check(_)) => (if value.is_some_and(Json::truthy) {
            "on"
        } else {
            "off"
        })
        .to_owned(),
        Some(panes::Control::Select { options, .. }) => options
            .iter()
            .find(|o| o.0 == text)
            .map_or(text, |o| o.1.to_owned()),
        _ => text,
    }
}

/// A held row's tag: (text, tooltip, locked, Vivify's colours).
pub(super) fn row_tag(
    view: Option<&MapSettingsView>,
    s: &Settings,
    key: &str,
    tab: &str,
) -> Option<(&'static str, String, bool, bool)> {
    let v = view?;
    if v.applied && s.holder(key) == Some(Holder::Map) {
        let src = v
            .keys
            .iter()
            .find(|k| k.0 == key)
            .map_or("", |k| k.3.as_str());
        let yours = shown(key, s.user_value(key));
        return Some(("MAP", format!("Set by this map's settings request ({src}). Yours: {yours}; back with Revert above, or with Map settings overrides: Ignore (Player tab)."), true, false));
    }
    let m = v
        .marks
        .iter()
        .find(|m| m.0 == key || (m.0 == "notes" && tab == "notes"))?;
    Some(("VIVIFY", m.1.to_owned(), m.2, true))
}

/// The tag after a row's label (.mapTag).
pub(super) fn paint_tag(
    ui: &egui::Ui,
    label: Rect,
    tag: &(&'static str, String, bool, bool),
    id: Id,
) {
    let f = font(10.0, Weight::Bold);
    let spaced: String = tag.0.chars().flat_map(|c| [c, '\u{200a}']).collect();
    let w = text_width(ui, spaced.trim_end(), &f) + 12.0;
    let r = Rect::from_min_size(
        pos2(label.right() + 8.0, label.center().y - 8.0),
        vec2(w, 16.0),
    );
    let (bg, fg) = if tag.3 {
        (
            rgba(142, 84, 233, 0.28),
            Color32::from_rgb(0xe2, 0xd4, 0xff),
        )
    } else {
        (
            rgba(232, 49, 125, 0.22),
            Color32::from_rgb(0xff, 0xd0, 0xe2),
        )
    };
    ui.painter().rect_filled(r, 6.0, bg);
    ui.painter()
        .text(r.center(), Align2::CENTER_CENTER, spaced.trim_end(), f, fg);
    let _ = ui
        .interact(r, id, Sense::hover())
        .on_hover_text(tag.1.as_str());
}

/// A locked control: dimmed (the page's disabled input).
pub(super) fn dim(ui: &egui::Ui, control: Rect) {
    ui.painter()
        .rect_filled(control.expand(2.0), 10.0, rgba(18, 18, 26, 0.62));
}

impl Ui {
    /// The banner at `top` in the panel: the title and what the request sets, Revert / Apply (this load only), the
    /// Details list. Returns the height it takes with its margin.
    pub(super) fn map_settings_banner(
        &mut self,
        ui: &egui::Ui,
        panel: Rect,
        top: f32,
        v: &MapSettingsView,
        actions: &mut Vec<Action>,
    ) -> f32 {
        let rect_w = panel.width() - 24.0;
        let left = panel.left() + 12.0;
        let applied = v.has_map && v.applied;
        let differ = v
            .keys
            .iter()
            .filter(|k| norm(Some(&k.1)) != norm(k.2.as_ref()))
            .count();
        let title = if v.has_map {
            if applied {
                "Map settings override applied"
            } else {
                "Map settings override available"
            }
        } else {
            "Settings set by this Vivify map"
        };
        let mut parts = Vec::new();
        if v.has_map {
            let n = v.keys.len();
            parts.push(format!(
                "This map sets {n} setting{}{}",
                if n > 1 { "s" } else { "" },
                if differ > 0 {
                    format!(
                        " ({differ} differ{} from yours).",
                        if differ > 1 { "" } else { "s" }
                    )
                } else {
                    ", all as yours.".into()
                }
            ));
        }
        if v.has_map && !applied && v.game_view {
            parts.push("Not applied in the game's view.".into());
        }
        if !v.marks.is_empty() {
            parts.push("Some settings do not apply to the Vivify content: marked “Vivify”.".into());
        }
        let bf = font(13.0, Weight::Regular);
        let button = if v.has_map {
            Some(if applied { "Revert" } else { "Apply" })
        } else {
            None
        };
        let bw = button.map_or(0.0, |b| text_width(ui, b, &bf) + 28.0);
        let text_w =
            rect_w - 12.0 - 8.0 - 16.0 - 10.0 - if button.is_some() { bw + 10.0 } else { 0.0 };
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = text_w;
        job.append(
            title,
            0.0,
            egui::TextFormat {
                font_id: font(12.0, Weight::Semibold),
                color: style::TEXT,
                ..Default::default()
            },
        );
        job.append(
            &format!(" {}", parts.join(" ")),
            0.0,
            egui::TextFormat {
                font_id: font(12.0, Weight::Regular),
                color: style::DIM,
                ..Default::default()
            },
        );
        let galley = ui.painter().layout_job(job);
        let head_h = galley.size().y.max(30.0);
        // The list: each key (yours → the map's), the not-applied fields.
        let mut items: Vec<(String, String, String, bool)> = Vec::new();
        for (k, map_v, mine, src) in &v.keys {
            let same = norm(Some(map_v)) == norm(mine.as_ref());
            let label = label_of(k).to_owned();
            let value = if same {
                shown(k, mine.as_ref())
            } else {
                format!("{} → {}", shown(k, mine.as_ref()), shown(k, Some(map_v)))
            };
            items.push((label, value, src.clone(), same));
        }
        for (label, value, reason) in &v.skipped {
            items.push((
                label.clone(),
                if value.is_empty() {
                    "not applied".into()
                } else {
                    format!("{value}, not applied")
                },
                format!("Not applied: {reason}"),
                true,
            ));
        }
        let list_h = if self.banner_details && !items.is_empty() {
            (items.len() as f32 * 17.0 + 6.0).min(132.0)
        } else {
            0.0
        };
        let details_h = if items.is_empty() {
            0.0
        } else {
            4.0 + 16.0 + list_h
        };
        let h = 8.0 + head_h + details_h + 6.0;
        let rect = Rect::from_min_size(pos2(left, top), vec2(rect_w, h));
        let (bg, border) = if applied {
            (rgba(232, 49, 125, 0.12), rgba(232, 49, 125, 0.35))
        } else {
            (rgba(255, 255, 255, 0.06), style::BORDER)
        };
        ui.painter().rect_filled(rect, 12.0, bg);
        ui.painter()
            .rect_stroke(rect, 12.0, Stroke::new(1.0, border), StrokeKind::Inside);
        super::widgets::probe(ui, || "banner".to_owned(), rect, Some(applied));
        let cy = rect.top() + 8.0 + head_h / 2.0;
        self.icons.paint(
            ui,
            "sliders-h",
            Rect::from_center_size(pos2(rect.left() + 12.0 + 8.0, cy), vec2(16.0, 16.0)),
            if applied { style::ACCENT } else { style::DIM },
        );
        let tx = rect.left() + 12.0 + 16.0 + 10.0;
        ui.painter()
            .galley(pos2(tx, cy - galley.size().y / 2.0), galley, style::DIM);
        if let Some(b) = button {
            let br = Rect::from_min_size(pos2(rect.right() - 8.0 - bw, cy - 15.0), vec2(bw, 30.0));
            let tip = if applied {
                "Your own settings for this replay (the next one asks again)"
            } else {
                "The map's settings for this replay"
            };
            let r =
                pill(ui, br, Id::unique("map-settings-toggle"), b, false, 13.0).on_hover_text(tip);
            super::widgets::probe(ui, || "button:mapSettings".to_owned(), br, Some(applied));
            if r.clicked() {
                actions.push(Action::MapSettingsApply(!applied));
            }
        }
        if !items.is_empty() {
            let sy = rect.top() + 8.0 + head_h + 4.0;
            let sf = font(11.5, Weight::Regular);
            let sr = Rect::from_min_size(
                pos2(tx, sy),
                vec2(text_width(ui, "Details", &sf) + 12.0, 16.0),
            );
            let r = ui.interact(sr, Id::unique("map-settings-details"), Sense::CLICK);
            ui.painter().text(
                pos2(sr.left(), sr.center().y),
                Align2::LEFT_CENTER,
                if self.banner_details {
                    "▾ Details"
                } else {
                    "▸ Details"
                },
                sf.clone(),
                if r.hovered() {
                    style::TEXT
                } else {
                    style::FAINT
                },
            );
            super::widgets::probe(
                ui,
                || "button:mapSettingsDetails".to_owned(),
                sr,
                Some(self.banner_details),
            );
            if r.clicked() {
                self.banner_details = !self.banner_details;
            }
            if self.banner_details {
                let list = Rect::from_min_max(
                    pos2(tx, sr.bottom() + 4.0),
                    pos2(rect.right() - 8.0 - 8.0, sr.bottom() + 4.0 + list_h - 6.0),
                );
                let p = ui.painter().with_clip_rect(list);
                let mut y = list.top();
                for (i, (label, value, tip, faint)) in items.iter().enumerate() {
                    let c = if *faint { style::FAINT } else { style::DIM };
                    p.text(
                        pos2(list.left(), y + 8.0),
                        Align2::LEFT_CENTER,
                        label,
                        sf.clone(),
                        c,
                    );
                    p.text(
                        pos2(list.right(), y + 8.0),
                        Align2::RIGHT_CENTER,
                        value,
                        sf.clone(),
                        if *faint { style::FAINT } else { style::TEXT },
                    );
                    let row = Rect::from_min_size(pos2(list.left(), y), vec2(list.width(), 17.0))
                        .intersect(list);
                    if row.height() > 0.0 && !tip.is_empty() {
                        let _ = ui
                            .interact(row, Id::unique("map-settings-item").with(i), Sense::hover())
                            .on_hover_text(tip.as_str());
                    }
                    y += 17.0;
                }
            }
        }
        h + 8.0
    }
}
