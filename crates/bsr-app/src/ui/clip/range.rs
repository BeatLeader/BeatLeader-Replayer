use egui::{pos2, vec2, Color32, CursorIcon, Id, Rect, Sense, Stroke, StrokeKind};

use super::busy;
use crate::ui::style::{self, rgba};
use crate::ui::widgets;
use crate::ui::{Action, Ui, View};

impl Ui {
    /// The range on the seek track: its span and its two edges, dragged to set the start and the end (the view shows
    /// the time dragged to).
    pub(in crate::ui) fn clip_range(
        &mut self,
        ui: &egui::Ui,
        track: Rect,
        view: &View,
        actions: &mut Vec<Action>,
    ) {
        let Some(edit) = &mut self.clip else {
            return;
        };
        let clip = &view.clip;
        if view.duration <= 0.0 {
            return;
        }
        let at = |t: f64| track.left() + track.width() * (t / view.duration).clamp(0.0, 1.0) as f32;
        let to_time =
            |x: f32| ((x - track.left()) / track.width()).clamp(0.0, 1.0) as f64 * view.duration;
        let enabled = !busy(clip);
        let painter = ui.painter();
        let span = Rect::from_min_max(
            pos2(at(edit.from), track.top() + 4.0),
            pos2(at(edit.until), track.top() + 14.0),
        );
        painter.rect_filled(span, 0.0, rgba(232, 49, 125, 0.32));
        for y in [span.top() + 0.75, span.bottom() - 0.75] {
            painter.line_segment(
                [pos2(span.left(), y), pos2(span.right(), y)],
                Stroke::new(1.5, style::ACCENT),
            );
        }
        widgets::probe(ui, || "clip:span".to_owned(), span, None);
        for end in [false, true] {
            let x = at(if end { edit.until } else { edit.from });
            let r = Rect::from_min_size(pos2(x - 5.0, track.top()), vec2(10.0, 18.0));
            let name = if end { "until" } else { "from" };
            let sense = if enabled { Sense::DRAG } else { Sense::hover() };
            let response = ui
                .interact(r, Id::unique("clip-edge").with(end), sense)
                .on_hover_text(if end {
                    "The clip's end"
                } else {
                    "The clip's start"
                });
            widgets::probe(ui, || format!("clip:edge:{name}"), r, None);
            if enabled && (response.hovered() || response.dragged()) {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
            }
            if enabled && response.hovered() && ui.input(|i| i.pointer.primary_pressed()) {
                edit.edge = Some(end);
            }
            let alpha = if enabled { 1.0 } else { 0.6 };
            painter.rect_filled(r, 4.0, style::ACCENT.gamma_multiply(alpha));
            painter.rect_stroke(
                r,
                4.0,
                Stroke::new(2.0, Color32::WHITE.gamma_multiply(alpha)),
                StrokeKind::Inside,
            );
        }
        let (down, pointer) = ui.input(|i| (i.pointer.primary_down(), i.pointer.interact_pos()));
        if let (Some(end), Some(pointer), true) = (edit.edge, pointer, enabled) {
            let t = to_time(pointer.x);
            let before = (edit.from, edit.until);
            if end {
                edit.set_until(t, clip.span);
            } else {
                edit.set_from(t, clip.span);
            }
            if (edit.from, edit.until) != before {
                actions.push(Action::Seek(if end { edit.until } else { edit.from }));
            }
        }
        if !down || !enabled {
            edit.edge = None;
        }
    }
}
