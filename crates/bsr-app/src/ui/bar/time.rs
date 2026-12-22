use std::sync::Arc;

use bsr_shell_core::settings::Settings;
use egui::{pos2, vec2, Align2, Color32, Galley, Id, Rect, Sense};

use super::BarRow;
use bsr_shell_play::mapview::format_beat;
use bsr_shell_play::timeline::{duration_text, format_seconds};

use crate::ui::format::beats_shown;
use crate::ui::style::{self, font, rgba, Weight};
use crate::ui::{Action, View};

pub(super) const MARGIN_LEFT: f32 = 4.0;
pub(super) const MARGIN_RIGHT: f32 = 6.0;
const BEAT_PAD_X: f32 = 5.0;
const BEAT_MIN_W: f32 = 44.0;

fn parse_beat(raw: &str) -> Option<f64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let parts: Vec<&str> = s.split_whitespace().collect();
    if parts.len() == 2 {
        let whole: f64 = parts[0].parse().ok()?;
        let (n, d) = parts[1].split_once('/')?;
        let num: f64 = n.trim().parse().ok()?;
        let den: f64 = d.trim().parse().ok()?;
        if !whole.is_finite() || !num.is_finite() || !den.is_finite() || den == 0.0 {
            return None;
        }
        let frac = num / den;
        let v = if whole < 0.0 {
            whole - frac
        } else {
            whole + frac
        };
        return v.is_finite().then_some(v.max(0.0));
    }
    if let Some((n, d)) = s.split_once('/') {
        let num: f64 = n.trim().parse().ok()?;
        let den: f64 = d.trim().parse().ok()?;
        if !num.is_finite() || !den.is_finite() || den == 0.0 {
            return None;
        }
        let v = num / den;
        return v.is_finite().then_some(v.max(0.0));
    }
    let v: f64 = s.parse().ok()?;
    v.is_finite().then_some(v.max(0.0))
}

/// The bar's time readout (and editable beat counter), laid out before it is placed.
pub(super) struct TimeText {
    parts: Vec<Arc<Galley>>,
    beat: Option<(String, Arc<Galley>)>,
}

impl TimeText {
    pub(super) fn new(
        ui: &egui::Ui,
        row: &BarRow,
        view: &View,
        s: &Settings,
        beat_edit: Option<&str>,
    ) -> TimeText {
        let f = font(if row.narrow520 { 12.0 } else { 13.0 }, Weight::Regular);
        let painter = ui.painter();
        let mut parts =
            vec![painter.layout_no_wrap(format_seconds(view.time, false), f.clone(), style::TEXT)];
        if !row.narrow400 {
            let total = duration_text(view.duration);
            parts.push(painter.layout_no_wrap(format!(" / {total}"), f.clone(), style::DIM));
        }
        let mut beat = None;
        if let (true, Some(timing)) = (
            beats_shown(s, view.map_view.is_some()) && view.loaded,
            view.timing.as_ref(),
        ) {
            let b = timing.time_to_beat(view.time as f32) as f64;
            if b.is_finite() {
                parts.push(painter.layout_no_wrap(" · ".into(), f, style::DIM));
                let formatted = format_beat(b);
                let shown = match beat_edit {
                    Some(t) if !t.is_empty() => t.to_owned(),
                    _ => formatted.clone(),
                };
                let galley = painter.layout_no_wrap(shown, font(13.0, Weight::Bold), style::TEXT);
                beat = Some((formatted, galley));
            }
        }
        TimeText { parts, beat }
    }

    pub(super) fn width(&self) -> f32 {
        let base: f32 = self.parts.iter().map(|g| g.size().x).sum();
        let beat_w = self
            .beat
            .as_ref()
            .map_or(0.0, |(_, g)| (g.size().x + BEAT_PAD_X * 2.0).max(BEAT_MIN_W));
        base + beat_w
    }

    /// Its right edge.
    pub(super) fn paint(
        self,
        ui: &mut egui::Ui,
        mut x: f32,
        cy: f32,
        beat_edit: &mut Option<String>,
        actions: &mut Vec<Action>,
    ) -> f32 {
        for galley in self.parts {
            let size = galley.size();
            ui.painter()
                .galley(pos2(x, cy - size.y / 2.0), galley, style::TEXT);
            x += size.x;
        }
        if let Some((formatted, galley)) = self.beat {
            let bw = (galley.size().x + BEAT_PAD_X * 2.0).max(BEAT_MIN_W);
            let br = Rect::from_min_size(pos2(x, cy - 11.0), vec2(bw, 22.0));
            let r = ui
                .interact(br, Id::unique("song-beat-edit"), Sense::CLICK)
                .on_hover_text("Current beat — click to jump to a beat (e.g. 85.5 or 85 2/5)");
            let focused = beat_edit.is_some();
            if focused {
                ui.painter().rect_filled(br, 6.0, style::ACCENT);
            } else if r.hovered() {
                ui.painter().rect_filled(br, 6.0, rgba(255, 255, 255, 0.08));
            }
            if r.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
            }
            let shown = match beat_edit.as_deref() {
                Some(t) if !t.is_empty() => t,
                _ => formatted.as_str(),
            };
            ui.painter().text(
                br.center(),
                Align2::CENTER_CENTER,
                shown,
                font(13.0, Weight::Bold),
                if focused { Color32::WHITE } else { style::TEXT },
            );
            if r.clicked() && !focused {
                *beat_edit = Some(String::new());
            } else if focused {
                let events = ui.ctx().input(|i| i.events.clone());
                let mut close = None;
                for e in events {
                    match e {
                        egui::Event::Text(t) => {
                            if let Some(buf) = beat_edit {
                                for c in t.chars() {
                                    if (c.is_ascii_digit() || matches!(c, '.' | '/' | ' '))
                                        && buf.len() < 16
                                    {
                                        buf.push(c);
                                    }
                                }
                            }
                        }
                        egui::Event::Key {
                            key,
                            pressed: true,
                            ..
                        } => match key {
                            egui::Key::Enter => close = Some(true),
                            egui::Key::Escape => close = Some(false),
                            egui::Key::Backspace => {
                                if let Some(buf) = beat_edit {
                                    buf.pop();
                                }
                            }
                            _ => {}
                        },
                        _ => {}
                    }
                }
                match close {
                    Some(true) => {
                        if let Some(buf) = beat_edit.take() {
                            if let Some(b) = parse_beat(&buf) {
                                actions.push(Action::SeekBeat(b));
                            }
                        }
                    }
                    Some(false) => *beat_edit = None,
                    None => {}
                }
                if beat_edit.is_some()
                    && ui.ctx().input(|i| i.pointer.any_pressed())
                    && !ui
                        .ctx()
                        .input(|i| i.pointer.interact_pos())
                        .is_some_and(|p| br.contains(p))
                {
                    if let Some(buf) = beat_edit.take() {
                        if let Some(b) = parse_beat(&buf) {
                            actions.push(Action::SeekBeat(b));
                        }
                    }
                }
            }
            x = br.right();
        } else {
            *beat_edit = None;
        }
        x
    }
}
