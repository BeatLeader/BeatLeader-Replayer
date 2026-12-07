use std::sync::OnceLock;

use bsr_shell_core::json::Json;
use bsr_shell_core::settings::Settings;
use bsr_shell_play::mapsettings::banner::{self, BannerFacts, LineKind, MapLayer, SettingRows};
use egui::{pos2, vec2, Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind};

use super::select::option_text;
use super::Tab;
use crate::ui::icons::Icon;
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::widgets::{self, pill, text_width};
use crate::ui::{Action, Ui};

const HAIR_SPACE: char = '\u{200a}';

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
    /// The Environment row's "map" option as named for the loaded map.
    pub environment_option: Option<String>,
}

/// The settings panel's rows (shared/settings-panel.json), as the banner's texts read them.
fn rows() -> &'static SettingRows {
    static ROWS: OnceLock<SettingRows> = OnceLock::new();
    ROWS.get_or_init(|| {
        SettingRows::parse(include_str!("../../../../../shared/settings-panel.json"))
    })
}

/// (key, value) entries.
type Entries = Vec<(String, Json)>;

impl MapSettingsView {
    /// The request's values and sources as bsr-shell-play's banner takes them.
    fn layer(&self) -> (Entries, Entries) {
        self.keys
            .iter()
            .map(|(key, value, _, source)| {
                (
                    (key.clone(), value.clone()),
                    (key.clone(), Json::Str(source.clone())),
                )
            })
            .unzip()
    }

    fn user(&self, key: &str) -> Option<Json> {
        self.keys
            .iter()
            .find(|k| k.0 == key)
            .and_then(|k| k.2.clone())
    }

    /// The Environment row's "map" option as named for the loaded map.
    fn option_text(&self, key: &str, value: &str, text: &str) -> String {
        option_text(key, &(value, text), self.environment_option.as_deref()).to_owned()
    }
}

pub(super) fn row_tag(
    view: Option<&MapSettingsView>,
    s: &Settings,
    key: &str,
    tab: Tab,
) -> Option<(&'static str, String, bool, bool)> {
    let v = view?;
    if v.applied && v.keys.iter().any(|k| k.0 == key) {
        let (values, sources) = v.layer();
        let layer = MapLayer {
            values: &values,
            sources: &sources,
            applied: true,
        };
        let option_text = |k: &str, value: &str, text: &str| v.option_text(k, value, text);
        let yours = rows().text(key, s.user_value(key), &option_text);
        return Some((
            "MAP",
            banner::map_mark_title(&layer, key, &yours),
            true,
            false,
        ));
    }
    let m = v
        .marks
        .iter()
        .find(|m| m.0 == key || (m.0 == "notes" && tab == Tab::Notes))?;
    Some(("VIVIFY", m.1.to_owned(), m.2, true))
}

pub(super) fn paint_tag(
    ui: &egui::Ui,
    label: Rect,
    tag: &(&'static str, String, bool, bool),
    id: Id,
) {
    let f = font(10.0, Weight::Bold);
    let spaced: String = tag.0.chars().flat_map(|c| [c, HAIR_SPACE]).collect();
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

pub(super) fn dim(ui: &egui::Ui, control: Rect) {
    ui.painter()
        .rect_filled(control.expand(2.0), 10.0, rgba(18, 18, 26, 0.62));
}

impl Ui {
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
        let (values, sources) = v.layer();
        let skipped: Vec<(String, String, String)> = v
            .skipped
            .iter()
            .map(|(label, value, reason)| (label.clone(), value.clone(), (*reason).to_owned()))
            .collect();
        let user = |key: &str| v.user(key);
        let facts = BannerFacts {
            map: v.has_map.then_some(MapLayer {
                values: &values,
                sources: &sources,
                applied: v.applied,
            }),
            user: &user,
            skipped: &skipped,
            vivify_marks: v.marks.len(),
            game_view: v.game_view,
        };
        let option_text = |k: &str, value: &str, text: &str| v.option_text(k, value, text);
        let shown = banner::banner(rows(), &facts, &option_text);
        let applied = shown.applied;
        let title = shown.title.as_str();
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
            &format!(" {}", shown.detail),
            0.0,
            egui::TextFormat {
                font_id: font(12.0, Weight::Regular),
                color: style::DIM,
                ..Default::default()
            },
        );
        let galley = ui.painter().layout_job(job);
        let head_h = galley.size().y.max(30.0);
        // (label, value, title, faint: as the user's or not applied)
        let items: Vec<(String, String, String, bool)> = shown
            .lines
            .iter()
            .map(|l| {
                (
                    l.label.clone(),
                    l.value.clone(),
                    l.title.clone(),
                    l.kind != LineKind::Plain,
                )
            })
            .collect();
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
        widgets::probe(ui, || "banner".to_owned(), rect, Some(applied));
        let cy = rect.top() + 8.0 + head_h / 2.0;
        self.icons.paint(
            ui,
            Icon::SlidersH,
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
            widgets::probe(ui, || "button:mapSettings".to_owned(), br, Some(applied));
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
            widgets::probe(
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
