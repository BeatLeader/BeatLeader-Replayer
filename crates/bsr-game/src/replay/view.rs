//! The viewer's options (the JS player's settings): how objects are drawn, not what the game does.

use std::fmt;
use std::sync::Arc;

use glam::{DVec3, DVec4, Quat, Vec3, Vec4};

use crate::editor::Marks;
use crate::replay::{Pose, ReplayTrack, Tracked};

#[derive(Clone, Copy, PartialEq)]
pub struct ViewOptions {
    pub no_jumps: bool,
    pub no_note_look: bool,
    pub no_arc_miss_fade: bool,
    pub modifier_visuals: bool,
    pub smoothing: f32,
    /// saberOffset in metres: the drawn sabers and their trails move along the blade
    pub saber_offset: f32,
    /// showTreecks: the drawn sabers take a frame's ReeSabers trick pose where the replay has one.
    pub tricks: bool,
    pub highlight_errors: bool,
    pub highlight_perfect: bool,
}

impl Default for ViewOptions {
    fn default() -> ViewOptions {
        ViewOptions {
            no_jumps: false,
            no_note_look: false,
            no_arc_miss_fade: false,
            modifier_visuals: true,
            smoothing: 0.0,
            saber_offset: 0.0,
            tricks: false,
            highlight_errors: false,
            highlight_perfect: false,
        }
    }
}

impl fmt::Debug for ViewOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let d = ViewOptions::default();
        let mut s = f.debug_struct("ViewOptions");
        s.field("no_jumps", &self.no_jumps)
            .field("modifier_visuals", &self.modifier_visuals)
            .field("smoothing", &self.smoothing);
        if self.no_note_look != d.no_note_look {
            s.field("no_note_look", &self.no_note_look);
        }
        if self.no_arc_miss_fade != d.no_arc_miss_fade {
            s.field("no_arc_miss_fade", &self.no_arc_miss_fade);
        }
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

#[derive(Clone, Default)]
pub struct View {
    pub options: ViewOptions,
    pub kernel: SmoothingKernel,
    pub tricks: Option<Arc<TrickPoses>>,
    pub highlights: Option<Arc<Highlights>>,
    pub marks: Option<Arc<Marks>>,
}

impl fmt::Debug for View {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut s = f.debug_struct("View");
        s.field("options", &self.options)
            .field("kernel", &self.kernel);
        if let Some(t) = &self.tricks {
            s.field("tricks", &(t.left.len(), t.right.len()));
        }
        if let Some(h) = &self.highlights {
            s.field(
                "highlights",
                &(
                    h.note.iter().filter(|k| k.is_error()).count(),
                    h.note
                        .iter()
                        .filter(|&&k| k == NoteHighlight::Perfect)
                        .count(),
                    h.obstacle_hit.iter().filter(|&&e| e).count(),
                ),
            );
        }
        if let Some(m) = &self.marks {
            s.field("marks", &m.count());
        }
        s.finish()
    }
}

impl View {
    pub fn new(options: ViewOptions) -> View {
        View {
            options,
            kernel: SmoothingKernel::new(options.smoothing),
            tricks: None,
            highlights: None,
            marks: None,
        }
    }

    pub fn with_options(&self, options: ViewOptions) -> View {
        View {
            options,
            kernel: SmoothingKernel::new(options.smoothing),
            tricks: self.tricks.clone(),
            highlights: self.highlights.clone(),
            marks: self.marks.clone(),
        }
    }

    pub fn saber_pose(&self, track: &ReplayTrack, t: f32, which: Tracked) -> Option<Pose> {
        let tricks = if self.options.tricks {
            self.tricks
                .as_deref()
                .map(|p| p.hand(which))
                .filter(|h| !h.is_empty())
        } else {
            None
        };
        let mut pose = self.kernel.pose_with(track, t, which, tricks)?;
        if self.options.saber_offset != 0.0 {
            pose.position += pose.rotation * Vec3::new(0.0, 0.0, self.options.saber_offset);
        }
        Some(pose)
    }

    pub fn note_highlight(&self, note: u32) -> NoteHighlight {
        if self.marked(|m| &m.note, note) {
            return NoteHighlight::Selected;
        }
        let Some(h) = self.highlights.as_deref() else {
            return NoteHighlight::None;
        };
        match h.note.get(note as usize).copied().unwrap_or_default() {
            k if k.is_error() && self.options.highlight_errors => k,
            NoteHighlight::Perfect if self.options.highlight_perfect => NoteHighlight::Perfect,
            _ => NoteHighlight::None,
        }
    }

    fn marked(&self, list: impl Fn(&Marks) -> &Vec<bool>, index: u32) -> bool {
        self.marks
            .as_deref()
            .is_some_and(|m| list(m).get(index as usize).copied().unwrap_or(false))
    }

    pub fn has_highlights(&self) -> bool {
        self.highlights.is_some() || self.marks.is_some()
    }

    pub fn obstacle_marked(&self, obstacle: u32) -> bool {
        self.marked(|m| &m.obstacle, obstacle)
    }

    pub fn obstacle_highlight(&self, obstacle: u32, base: Vec4) -> Option<Vec4> {
        if self.obstacle_marked(obstacle) {
            return Some(selected_blue(base));
        }
        let h = self.highlights.as_deref()?;
        if !(self.options.highlight_errors
            && h.obstacle_hit
                .get(obstacle as usize)
                .copied()
                .unwrap_or(false))
        {
            return None;
        }
        Some(yellowed(base))
    }

    pub fn arc_highlight(&self, arc: u32, base: Vec4) -> Option<Vec4> {
        self.marked(|m| &m.arc, arc).then(|| selected_blue(base))
    }
}

fn yellowed(base: Vec4) -> Vec4 {
    base.lerp(Vec4::new(1.0, 1.0, 0.0, base.w), 0.4)
}

fn selected_blue(base: Vec4) -> Vec4 {
    base.lerp(Vec4::new(0.22, 0.65, 1.0, base.w), 0.55)
}

/// Per hand, the (frame song time, trick pose) of every frame the ReeSabers trick data overrides
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrickPoses {
    pub left: Vec<(f32, Pose)>,
    pub right: Vec<(f32, Pose)>,
}

impl TrickPoses {
    pub fn new(replay: &bsr_format::bsor::Replay) -> Option<TrickPoses> {
        let tricks =
            bsr_format::bsor::decode_tricks(replay.custom_data("reesabers:tricks-replay")?)?;
        let (left, right) = bsr_format::bsor::trick_poses(&replay.frames, &tricks);
        let list = |poses: Vec<Option<bsr_format::bsor::Pose>>| -> Vec<(f32, Pose)> {
            poses
                .iter()
                .zip(&replay.frames)
                .filter_map(|(p, f)| {
                    p.map(|p| {
                        (
                            f.time,
                            Pose {
                                position: Vec3::new(p.position.x, p.position.y, p.position.z),
                                rotation: Quat::from_xyzw(
                                    p.rotation.x,
                                    p.rotation.y,
                                    p.rotation.z,
                                    p.rotation.w,
                                ),
                            },
                        )
                    })
                })
                .collect()
        };
        Some(TrickPoses {
            left: list(left),
            right: list(right),
        })
    }

    pub fn hand(&self, which: Tracked) -> &[(f32, Pose)] {
        match which {
            Tracked::Left => &self.left,
            Tracked::Right => &self.right,
            Tracked::Head => &[],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NoteHighlight {
    #[default]
    None,
    Miss,
    BadCut,
    BombHit,
    Perfect,
    /// The map editor's selection.
    Selected,
}

impl NoteHighlight {
    pub fn is_error(self) -> bool {
        matches!(
            self,
            NoteHighlight::Miss | NoteHighlight::BadCut | NoteHighlight::BombHit
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Highlights {
    pub note: Vec<NoteHighlight>,
    pub obstacle_hit: Vec<bool>,
}

impl Highlights {
    pub fn new(
        level: &crate::Level,
        scores: &[crate::scoring::NoteScore],
        walls: &[bsr_format::bsor::WallEvent],
    ) -> Highlights {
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
        let obstacle_hit = level
            .obstacles
            .iter()
            .map(|o| {
                walls
                    .iter()
                    .any(|w| w.time < o.time + o.duration + 0.1 && w.time > o.time - 0.1)
            })
            .collect();
        Highlights { note, obstacle_hit }
    }
}

const MAX_TAP_SPACING: f64 = 0.004;

#[derive(Clone, Debug, PartialEq)]
pub struct SmoothingKernel {
    pub window: f32,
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
            let offset = if half != 0 {
                i as f64 / half as f64 * (w / 2.0)
            } else {
                0.0
            };
            let weight = if half != 0 {
                (-0.5 * (offset / (w / 4.0)).powi(2)).exp()
            } else {
                1.0
            };
            taps.push((offset, weight));
            sum += weight;
        }
        taps.iter_mut().for_each(|t| t.1 /= sum);
        SmoothingKernel {
            window: w as f32,
            taps,
        }
    }

    pub fn is_identity(&self) -> bool {
        self.taps.len() <= 1
    }

    pub fn pose(&self, track: &ReplayTrack, t: f32, which: Tracked) -> Option<Pose> {
        self.pose_with(track, t, which, None)
    }

    pub fn pose_with(
        &self,
        track: &ReplayTrack,
        t: f32,
        which: Tracked,
        overrides: Option<&[(f32, Pose)]>,
    ) -> Option<Pose> {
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
            let q = DVec4::new(
                p.rotation.x as f64,
                p.rotation.y as f64,
                p.rotation.z as f64,
                p.rotation.w as f64,
            );
            let sign = if weight > 0.0 && rotation.dot(q) < 0.0 {
                -w
            } else {
                w
            };
            position += p.position.as_dvec3() * w;
            rotation += q * sign;
            weight += w;
        }
        if weight > 0.0 {
            position /= weight;
        }
        let len = rotation.length();
        let rotation = if len > 0.0 {
            rotation / len
        } else {
            DVec4::new(0.0, 0.0, 0.0, 1.0)
        };
        Some(Pose {
            position: Vec3::new(position.x as f32, position.y as f32, position.z as f32),
            rotation: Quat::from_xyzw(
                rotation.x as f32,
                rotation.y as f32,
                rotation.z as f32,
                rotation.w as f32,
            ),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kernel_matches_the_js_taps() {
        let k = SmoothingKernel::new(0.0);
        assert_eq!(k.taps, vec![(0.0, 1.0)]);
        assert!(k.is_identity());
        let k = SmoothingKernel::new(0.1);
        assert_eq!(k.taps.len(), 27);
        assert!((k.taps[0].0 + 0.05).abs() < 1e-8 && (k.taps[26].0 - 0.05).abs() < 1e-8);
        let sum: f64 = k.taps.iter().map(|t| t.1).sum();
        assert!((sum - 1.0).abs() < 1e-12);
        assert!((k.taps[0].1 - k.taps[26].1).abs() < 1e-15);
        assert!(k.taps[13].1 > k.taps[12].1);
        assert!((k.taps[0].1 / k.taps[13].1 - (-2.0f64).exp()).abs() < 1e-12);
    }
}
