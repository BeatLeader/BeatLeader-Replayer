use std::sync::Arc;

use bsr_shell_core::settings::Settings;
use egui::{pos2, Galley};

use super::BarRow;
use crate::ui::format::{beats_shown, format_beat, format_seconds};
use crate::ui::style::{self, font, Weight};
use crate::ui::View;

pub(super) const MARGIN_LEFT: f32 = 4.0;
pub(super) const MARGIN_RIGHT: f32 = 6.0;

/// The bar's time readout, laid out before it is placed.
pub(super) struct TimeText(Vec<Arc<Galley>>);

impl TimeText {
    pub(super) fn new(ui: &egui::Ui, row: &BarRow, view: &View, s: &Settings) -> TimeText {
        let f = font(if row.narrow520 { 12.0 } else { 13.0 }, Weight::Regular);
        let painter = ui.painter();
        let mut parts =
            vec![painter.layout_no_wrap(format_seconds(view.time), f.clone(), style::TEXT)];
        if !row.narrow400 {
            let total = if view.duration > 0.0 {
                format_seconds(view.duration)
            } else {
                "-:--".into()
            };
            parts.push(painter.layout_no_wrap(format!(" / {total}"), f.clone(), style::DIM));
        }
        if let (true, Some(timing)) = (
            beats_shown(s, view.map_view.is_some()) && view.loaded,
            view.timing.as_ref(),
        ) {
            let beat = timing.time_to_beat(view.time as f32) as f64;
            if beat.is_finite() {
                parts.push(painter.layout_no_wrap(" · ".into(), f, style::DIM));
                parts.push(painter.layout_no_wrap(
                    format_beat(beat),
                    font(13.0, Weight::Bold),
                    style::TEXT,
                ));
            }
        }
        TimeText(parts)
    }

    pub(super) fn width(&self) -> f32 {
        self.0.iter().map(|g| g.size().x).sum()
    }

    /// Its right edge.
    pub(super) fn paint(self, ui: &egui::Ui, mut x: f32, cy: f32) -> f32 {
        for galley in self.0 {
            let size = galley.size();
            ui.painter()
                .galley(pos2(x, cy - size.y / 2.0), galley, style::TEXT);
            x += size.x;
        }
        x
    }
}
