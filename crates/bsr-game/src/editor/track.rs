use crate::heck::noodle::FrameView;
use crate::objects::arcs::{evaluate_track_arc, ArcState};
use crate::objects::notes::{chroma_note_color, evaluate_track_note, NoteState};
use crate::objects::obstacles::{evaluate_track_obstacle, ObstacleState};
use crate::{FrameState, Level};

/// Objects by beat along the lane, no jump: the cursor's beat on the cut plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackLayout {
    pub beat_length: f32,
    pub ahead: f32,
    pub behind: f32,
}

pub(crate) fn track_objects(
    level: &Level,
    time: f32,
    layout: &TrackLayout,
    view: Option<&FrameView>,
    out: &mut FrameState,
) {
    let cursor = level.timeline.time_to_beat(time);
    let (from, to) = (cursor - layout.behind, cursor + layout.ahead);
    let beat = |t: f32| level.timeline.time_to_beat(t);
    let shift = |b: f32| (b - cursor) * layout.beat_length;
    for (i, n) in level.notes.iter().enumerate() {
        let b = beat(n.time);
        if b < from || b > to {
            continue;
        }
        if n.cut_at.is_finite() && time > n.cut_at + 2e-4 {
            continue;
        }
        let mut s = NoteState::default();
        evaluate_track_note(level, i as u32, time, shift(b), &mut s);
        if let (true, Some(view)) = (level.mods.chroma, view) {
            s.chroma_color = chroma_note_color(level, n, time, view);
        }
        s.highlight = level.view.note_highlight(i as u32);
        out.notes.push(s);
    }
    for (i, o) in level.obstacles.iter().enumerate() {
        let (b0, b1) = (beat(o.time), beat(o.time + o.duration));
        if b0.max(b1) < from || b0.min(b1) > to {
            continue;
        }
        let mut s = ObstacleState::default();
        let length = (b1 - b0) * layout.beat_length;
        evaluate_track_obstacle(level, i as u32, time, shift(b0), length, &mut s);
        crate::objects::obstacles::highlight(level, i as u32, &mut s);
        out.obstacles.push(s);
    }
    for (i, a) in level.arcs.iter().enumerate() {
        let (b0, b1) = (beat(a.time), beat(a.tail_time));
        if b1 < from || b0 > to {
            continue;
        }
        let mut s = ArcState::default();
        let length = (b1 - b0) * layout.beat_length;
        evaluate_track_arc(level, i as u32, time, shift(b0), length, &mut s);
        crate::objects::arcs::highlight(level, i as u32, &mut s);
        out.arcs.push(s);
    }
}
