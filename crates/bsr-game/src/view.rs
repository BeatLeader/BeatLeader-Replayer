//! The viewer's options (the JS player's settings) that change how objects are drawn, not what the game does. With
//! [`ViewOptions::default`] every evaluation takes the plain path.

use std::fmt;
use std::sync::Arc;

use glam::{DVec3, DVec4, Quat, Vec3, Vec4};

use crate::replay::{Pose, ReplayTrack, Tracked};

#[derive(Clone, Copy, PartialEq)]
pub struct ViewOptions {
    /// disableJumps: notes, bombs and chain parts at their end lane x and the height of their time through the whole
    /// flight, without the jump's rotation or the y avoidance (the look toward the player stays).
    pub no_jumps: bool,
    /// showNoteModifierVisuals: false draws GN / DA / SC notes as plain ones; the cuts stay the recorded ones.
    pub modifier_visuals: bool,
    /// movementSmoothing in seconds: the drawn sabers are a zero-phase Gaussian average of the pose over this window.
    pub smoothing: f32,
    /// saberOffset in metres: the drawn sabers and their trails move along the blade (Unity local +z); visual only.
    pub saber_offset: f32,
    /// showTreecks: the drawn sabers take a frame's ReeSabers trick pose where the replay has one.
    pub tricks: bool,
    /// highlightErrors: missed, bad-cut and bomb-hit notes are marked, the walls the player hit mixed 40 % toward yellow.
    pub highlight_errors: bool,
    /// highlight115s: the notes cut for 115 are marked.
    pub highlight_perfect: bool,
}

impl Default for ViewOptions {
    fn default() -> ViewOptions {
        ViewOptions { no_jumps: false, modifier_visuals: true, smoothing: 0.0, saber_offset: 0.0, tricks: false, highlight_errors: false, highlight_perfect: false }
    }
}

impl fmt::Debug for ViewOptions {
    /// The derived text, the later options only when not default (the setup digests' text stays as before).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let d = ViewOptions::default();
        let mut s = f.debug_struct("ViewOptions");
        s.field("no_jumps", &self.no_jumps).field("modifier_visuals", &self.modifier_visuals).field("smoothing", &self.smoothing);
        if self.saber_offset != d.saber_offset {
            s.field("saber_offset", &self.saber_offset);
        }
        if self.tricks != d.tricks {
            s.field("tricks", &self.tricks);
        }
        if self.highlight_errors != d.highlight_errors {
            s.field("highlight_errors", &self.highlight_errors);
        }
        if self.highlight_perfect != d.highlight_perfect {
            s.field("highlight_perfect", &self.highlight_perfect);
        }
        s.finish()
    }
}

/// The options, the smoothing taps, and the replay data some options draw from (kept across option changes).
#[derive(Clone, Default)]
pub struct View {
    pub options: ViewOptions,
    pub kernel: SmoothingKernel,
    pub tricks: Option<Arc<TrickPoses>>,
    pub highlights: Option<Arc<Highlights>>,
}

impl fmt::Debug for View {
    /// The derived text, the replay data only when set (the setup digests' text stays as before).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut s = f.debug_struct("View");
        s.field("options", &self.options).field("kernel", &self.kernel);
        if let Some(t) = &self.tricks {
            s.field("tricks", &(t.left.len(), t.right.len()));
        }
        if let Some(h) = &self.highlights {
            s.field("highlights", &(h.note.iter().filter(|k| k.is_error()).count(), h.note.iter().filter(|&&k| k == NoteHighlight::Perfect).count(), h.obstacle_hit.iter().filter(|&&e| e).count()));
        }
        s.finish()
    }
}

impl View {
    pub fn new(options: ViewOptions) -> View {
        View { options, kernel: SmoothingKernel::new(options.smoothing), tricks: None, highlights: None }
    }

    /// Other options over the same replay data.
    pub fn with_options(&self, options: ViewOptions) -> View {
        View { options, kernel: SmoothingKernel::new(options.smoothing), tricks: self.tricks.clone(), highlights: self.highlights.clone() }
    }

    /// The drawn saber pose: the replay (or trick) pose, smoothed, moved along the blade. The default options give
    /// `kernel.pose` exactly.
    pub fn saber_pose(&self, track: &ReplayTrack, t: f32, which: Tracked) -> Option<Pose> {
        let tricks = if self.options.tricks { self.tricks.as_deref().map(|p| p.hand(which)).filter(|h| !h.is_empty()) } else { None };
        let mut pose = self.kernel.pose_with(track, t, which, tricks)?;
        if self.options.saber_offset != 0.0 {
            pose.position += pose.rotation * Vec3::new(0.0, 0.0, self.options.saber_offset);
        }
        Some(pose)
    }

    /// What the options mark on a drawn note (the renderer adds the viewer's highlight style to its own color).
    pub fn note_highlight(&self, note: u32) -> NoteHighlight {
        let Some(h) = self.highlights.as_deref() else { return NoteHighlight::None };
        match h.note.get(note as usize).copied().unwrap_or_default() {
            k if k.is_error() && self.options.highlight_errors => k,
            NoteHighlight::Perfect if self.options.highlight_perfect => NoteHighlight::Perfect,
            _ => NoteHighlight::None,
        }
    }

    /// highlightErrors on a wall the player hit: `base` mixed 40 % toward yellow.
    pub fn obstacle_highlight(&self, obstacle: u32, base: Vec4) -> Option<Vec4> {
        let h = self.highlights.as_deref()?;
        if !(self.options.highlight_errors && h.obstacle_hit.get(obstacle as usize).copied().unwrap_or(false)) {
            return None;
        }
        Some(base.lerp(Vec4::new(1.0, 1.0, 0.0, base.w), 0.4))
    }
}

/// Per hand, the (frame song time, trick pose) of every frame the ReeSabers trick data overrides, in frame order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrickPoses {
    pub left: Vec<(f32, Pose)>,
    pub right: Vec<(f32, Pose)>,
}

impl TrickPoses {
    /// None when the replay has no decodable trick data.
    pub fn new(replay: &bsr_format::bsor::Replay) -> Option<TrickPoses> {
        let tricks = bsr_format::bsor::decode_tricks(replay.custom_data("reesabers:tricks-replay")?)?;
        let (left, right) = bsr_format::bsor::trick_poses(&replay.frames, &tricks);
        let list = |poses: Vec<Option<bsr_format::bsor::Pose>>| -> Vec<(f32, Pose)> {
            poses
                .iter()
                .zip(&replay.frames)
                .filter_map(|(p, f)| {
                    p.map(|p| (f.time, Pose { position: Vec3::new(p.position.x, p.position.y, p.position.z), rotation: Quat::from_xyzw(p.rotation.x, p.rotation.y, p.rotation.z, p.rotation.w) }))
                })
                .collect()
        };
        Some(TrickPoses { left: list(left), right: list(right) })
    }

    pub fn hand(&self, which: Tracked) -> &[(f32, Pose)] {
        match which {
            Tracked::Left => &self.left,
            Tracked::Right => &self.right,
            Tracked::Head => &[],
        }
    }
}

/// A good cut scoring over 115 counts as a bad cut.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NoteHighlight {
    #[default]
    None,
    Miss,
    BadCut,
    BombHit,
    Perfect,
}

impl NoteHighlight {
    pub fn is_error(self) -> bool {
        matches!(self, NoteHighlight::Miss | NoteHighlight::BadCut | NoteHighlight::BombHit)
    }
}

/// What the highlights mark, per object of the level.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Highlights {
    pub note: Vec<NoteHighlight>,
    /// A recorded wall hit in (wall time - 0.1, wall end + 0.1).
    pub obstacle_hit: Vec<bool>,
}

impl Highlights {
    pub fn new(level: &crate::Level, scores: &[crate::scoring::NoteScore], walls: &[bsr_format::bsor::WallEvent]) -> Highlights {
        use bsr_format::bsor::NoteEventType;
        let mut note = vec![NoteHighlight::None; level.notes.len()];
        for (e, ev) in level.replay.events.iter().enumerate() {
            let kind = match ev.event_type {
                NoteEventType::Miss => NoteHighlight::Miss,
                NoteEventType::Bad => NoteHighlight::BadCut,
                NoteEventType::Bomb => NoteHighlight::BombHit,
                _ => continue,
            };
            if let Some(n) = level.event_note(e) {
                note[n as usize] = kind;
            }
        }
        for s in scores {
            if let Some(slot) = note.get_mut(s.note as usize) {
                if s.cut_score == 115 {
                    *slot = NoteHighlight::Perfect;
                } else if s.cut_score > 115 {
                    *slot = NoteHighlight::BadCut;
                }
            }
        }
        let obstacle_hit = level.obstacles.iter().map(|o| walls.iter().any(|w| w.time < o.time + o.duration + 0.1 && w.time > o.time - 0.1)).collect();
        Highlights { note, obstacle_hit }
    }
}

/// Seconds.
const MAX_TAP_SPACING: f64 = 0.004;

/// Taps evenly spaced over [-window / 2, window / 2], Gaussian weights (sigma = window / 4) normalized to 1; a zero
/// window is the single tap (0, 1).
#[derive(Clone, Debug, PartialEq)]
pub struct SmoothingKernel {
    pub window: f32,
    /// (time offset s, weight).
    pub taps: Vec<(f64, f64)>,
}

impl Default for SmoothingKernel {
    fn default() -> SmoothingKernel {
        SmoothingKernel::new(0.0)
    }
}

impl SmoothingKernel {
    pub fn new(window: f32) -> SmoothingKernel {
        let w = if window > 0.0 { window as f64 } else { 0.0 };
        let half = (w / 2.0 / MAX_TAP_SPACING).ceil() as i64;
        let mut taps = Vec::with_capacity((2 * half + 1) as usize);
        let mut sum = 0.0;
        for i in -half..=half {
            let offset = if half != 0 { i as f64 / half as f64 * (w / 2.0) } else { 0.0 };
            let weight = if half != 0 { (-0.5 * (offset / (w / 4.0)).powi(2)).exp() } else { 1.0 };
            taps.push((offset, weight));
            sum += weight;
        }
        taps.iter_mut().for_each(|t| t.1 /= sum);
        SmoothingKernel { window: w as f32, taps }
    }

    pub fn is_identity(&self) -> bool {
        self.taps.len() <= 1
    }

    /// The weighted mean of the pose at each tap: rotations summed with each one's sign flipped onto the running sum's
    /// hemisphere, then normalized.
    pub fn pose(&self, track: &ReplayTrack, t: f32, which: Tracked) -> Option<Pose> {
        self.pose_with(track, t, which, None)
    }

    /// [`SmoothingKernel::pose`] with some frame poses replaced by `overrides` ((frame time, pose)).
    pub fn pose_with(&self, track: &ReplayTrack, t: f32, which: Tracked, overrides: Option<&[(f32, Pose)]>) -> Option<Pose> {
        let at = |t: f32| match overrides {
            Some(o) => track.pose_at_with(t, which, o),
            None => track.pose_at(t, which),
        };
        if self.is_identity() {
            return at(t);
        }
        let mut position = DVec3::ZERO;
        let mut rotation = DVec4::ZERO;
        let mut weight = 0.0f64;
        for &(offset, w) in &self.taps {
            let p = at((t as f64 + offset) as f32)?;
            let q = DVec4::new(p.rotation.x as f64, p.rotation.y as f64, p.rotation.z as f64, p.rotation.w as f64);
            let sign = if weight > 0.0 && rotation.dot(q) < 0.0 { -w } else { w };
            position += p.position.as_dvec3() * w;
            rotation += q * sign;
            weight += w;
        }
        if weight > 0.0 {
            position /= weight;
        }
        let len = rotation.length();
        let rotation = if len > 0.0 { rotation / len } else { DVec4::new(0.0, 0.0, 0.0, 1.0) };
        Some(Pose {
            position: Vec3::new(position.x as f32, position.y as f32, position.z as f32),
            rotation: Quat::from_xyzw(rotation.x as f32, rotation.y as f32, rotation.z as f32, rotation.w as f32),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kernel_matches_the_js_taps() {
        // a zero window is plain interpolation
        let k = SmoothingKernel::new(0.0);
        assert_eq!(k.taps, vec![(0.0, 1.0)]);
        assert!(k.is_identity());
        // 100 ms: 27 taps from -50 to 50 ms, symmetric, summing to 1, peak in the middle
        let k = SmoothingKernel::new(0.1);
        assert_eq!(k.taps.len(), 27);
        assert!((k.taps[0].0 + 0.05).abs() < 1e-8 && (k.taps[26].0 - 0.05).abs() < 1e-8);
        let sum: f64 = k.taps.iter().map(|t| t.1).sum();
        assert!((sum - 1.0).abs() < 1e-12);
        assert!((k.taps[0].1 - k.taps[26].1).abs() < 1e-15);
        assert!(k.taps[13].1 > k.taps[12].1);
        // the edge taps sit at 2 sigma: exp(-2) of the centre's weight
        assert!((k.taps[0].1 / k.taps[13].1 - (-2.0f64).exp()).abs() < 1e-12);
    }
}
