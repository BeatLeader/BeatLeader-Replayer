//! The Clip tool (app/clip.rs makes the file): a rectangle of the view dragged on a mask over the scene (frame.rs), a
//! range of the song between two edges on the seek track (range.rs), and the tool's bar at the top (bar.rs).

mod bar;
mod frame;
mod range;

use egui::{Pos2, Rect};

use self::frame::Grab;
use super::{Action, Ui, View};
use crate::app::clip::{ClipAction, ClipStatus, ClipView};

/// The range the tool opens with, around the time shown.
const BEFORE: f64 = 4.0;
const AFTER: f64 = 1.0;
const MIN_SECONDS: f64 = 0.5;
const MAX_SECONDS: f64 = 30.0;
const FULL: Rect = Rect {
    min: Pos2::ZERO,
    max: Pos2 { x: 1.0, y: 1.0 },
};

pub(super) struct ClipEdit {
    from: f64,
    until: f64,
    /// Fractions of the view.
    rect: Rect,
    /// What the pointer holds, with the rectangle and the point (fractions) at its press.
    drag: Option<(Grab, Rect, Pos2)>,
    /// The range's edge dragged on the timeline: true the end.
    edge: Option<bool>,
    /// The load the tool was opened on.
    serial: u32,
    escape: bool,
}

impl ClipEdit {
    fn new(view: &View) -> ClipEdit {
        let (start, end) = view.clip.span;
        let end = end.max(start);
        let t = view.time.clamp(start, end);
        let (mut from, mut until) = (t - BEFORE, t + AFTER);
        if until > end {
            from -= until - end;
            until = end;
        }
        if from < start {
            until = end.min(until + start - from);
            from = start;
        }
        ClipEdit {
            from,
            until,
            rect: FULL,
            drag: None,
            edge: None,
            serial: view.serial,
            escape: false,
        }
    }

    /// The start, the end kept within MAX_SECONDS.
    fn set_from(&mut self, t: f64, span: (f64, f64)) {
        let start = span.0;
        self.from = t.clamp(start, start.max(self.until - MIN_SECONDS));
        self.until = self.until.min(self.from + MAX_SECONDS);
    }

    fn set_until(&mut self, t: f64, span: (f64, f64)) {
        let end = span.1;
        self.until = t.clamp(end.min(self.from + MIN_SECONDS), end.max(self.from));
        self.from = self.from.max(self.until - MAX_SECONDS);
    }

    /// The rectangle as ClipAction::Make takes it: x0, y0, x1, y1.
    fn crop(&self) -> [f64; 4] {
        let r = self.rect;
        [
            r.min.x as f64,
            r.min.y as f64,
            r.max.x as f64,
            r.max.y as f64,
        ]
    }
}

/// The view's width / height.
fn aspect(screen: Rect) -> f64 {
    screen.width() as f64 / screen.height().max(1.0) as f64
}

fn busy(clip: &ClipView) -> bool {
    matches!(clip.status, ClipStatus::Loading | ClipStatus::Rendering(_))
}

impl Ui {
    pub(super) fn toggle_clip(&mut self, view: &View, actions: &mut Vec<Action>) {
        if self.clip.is_some() {
            self.close_clip(actions);
        } else if view.clip.available {
            self.clip = Some(ClipEdit::new(view));
            self.popover = None;
            actions.push(Action::Clip(ClipAction::Open));
        }
    }

    fn close_clip(&mut self, actions: &mut Vec<Action>) {
        self.clip = None;
        actions.push(Action::Clip(ClipAction::Close));
    }

    /// Escape: a clip on its way stops, else the tool closes.
    pub(super) fn clip_escape(&mut self) -> bool {
        let Some(edit) = &mut self.clip else {
            return false;
        };
        edit.escape = true;
        true
    }

    /// The tool takes the scene's presses: no camera drag while it is open.
    pub fn clip_open(&self) -> bool {
        !self.hidden && self.clip.is_some()
    }

    /// Under the bar and the panels: the mask, the rectangle and its handles; then the tool's bar on top.
    pub(super) fn clip_ui(&mut self, ui: &mut egui::Ui, view: &View, actions: &mut Vec<Action>) {
        let Some(mut edit) = self.clip.take() else {
            return;
        };
        if !view.has_load || self.open_box || !view.clip.available || edit.serial != view.serial {
            actions.push(Action::Clip(ClipAction::Close));
            return;
        }
        let clip = &view.clip;
        if std::mem::take(&mut edit.escape) {
            if busy(clip) {
                actions.push(Action::Clip(ClipAction::Cancel));
            } else {
                actions.push(Action::Clip(ClipAction::Close));
                return;
            }
        }
        let screen = ui.ctx().viewport_rect();
        let editable = matches!(clip.status, ClipStatus::Idle | ClipStatus::Failed(_));
        frame::clip_frame(ui, screen, &mut edit, editable, clip.size);
        if self.clip_bar(ui, screen, &mut edit, view, actions) {
            self.close_clip(actions);
        } else {
            self.clip = Some(edit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::bar::{clock, megabytes};
    use super::*;

    #[test]
    fn ranges_keep_their_limits() {
        let mut edit = ClipEdit {
            from: 10.0,
            until: 15.0,
            rect: FULL,
            drag: None,
            edge: None,
            serial: 0,
            escape: false,
        };
        edit.set_until(9.0, (0.0, 100.0));
        assert_eq!(edit.until, 10.5);
        edit.set_until(80.0, (0.0, 100.0));
        assert_eq!((edit.from, edit.until), (50.0, 80.0));
        edit.set_from(85.0, (0.0, 100.0));
        assert_eq!(edit.from, 79.5);
        assert_eq!(clock(83.25), "1:23.3");
        assert_eq!(megabytes(13_600_000), "13.6 MB");
    }
}
