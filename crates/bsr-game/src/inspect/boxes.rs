use bsr_format::bsor::ReplayInfo;
use glam::{Mat4, Vec3};

use super::geometry::OrientedBox;
use crate::level::time_rows::{GameplayType, CUT_ANY};

/// A collider in the note's local space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteBox {
    pub center: Vec3,
    pub size: Vec3,
}

pub const BOMB_RADIUS: f32 = 0.18;

/// What changes the notes' colliders in a play.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BoxRules {
    pub pro_mode: bool,
    pub small_notes: bool,
    /// Dots with the arrows' box: games before 1.20, Old Dots, an OldDots mode.
    pub old_dots: bool,
}

impl BoxRules {
    pub fn of(info: &ReplayInfo) -> BoxRules {
        // no version given: BeatLeader's replayer reads it as 0.0.0
        let version = if info.game_version.is_empty() {
            "0.0.0"
        } else {
            info.game_version.as_str()
        };
        let parts: Vec<&str> = version.split('.').collect();
        BoxRules {
            pro_mode: has_modifier(&info.modifiers, "PM"),
            small_notes: has_modifier(&info.modifiers, "SC"),
            old_dots: info.modifiers.contains("OD")
                || info.mode.contains("OldDots")
                || (parts.len() == 3 && parts[1].parse::<i32>().is_ok_and(|minor| minor < 20)),
        }
    }

    /// The box a good cut has to reach. A Pro Mode note has a 0.5 m cube on it and another right
    /// before it, one box together, and trailing cubes when it is fast (`trailing_cube`): 56,000 good
    /// cuts of 210 Pro Mode replays all reach those. Chain heads keep the plain box.
    ///
    /// `link_reach`: how far (m) a chain link's box is drawn out towards the link before it, which is
    /// as far as the notes travel between the two.
    pub fn good(&self, gameplay: GameplayType, cut_direction: i32, link_reach: f32) -> NoteBox {
        if self.trails(gameplay) {
            // Small Notes shrinks the cubes like every box but halves the distance between them
            let ahead = if self.small_notes { 1.0 / 3.0 } else { 0.5 };
            return NoteBox {
                center: Vec3::new(0.0, 0.0, -0.5 * ahead),
                size: Vec3::new(0.5, 0.5, 0.5 + ahead),
            };
        }
        let height = if gameplay == GameplayType::BurstSliderElement {
            0.2
        } else if cut_direction == CUT_ANY && !self.old_dots {
            0.8
        } else {
            0.5
        };
        // the reach isn't scaled with the note's box
        let reach = link_reach / if self.small_notes { 0.75 } else { 1.0 };
        NoteBox {
            center: Vec3::new(0.0, 0.0, -0.25 - 0.5 * reach),
            size: Vec3::new(0.8, height, 1.0 + reach),
        }
    }

    pub(super) fn trails(&self, gameplay: GameplayType) -> bool {
        self.pro_mode && gameplay == GameplayType::Normal
    }

    /// The box that counts a bad cut.
    pub fn bad(&self, gameplay: GameplayType) -> NoteBox {
        NoteBox {
            center: Vec3::ZERO,
            size: if gameplay == GameplayType::BurstSliderElement {
                Vec3::new(0.35, 0.1, 0.35)
            } else if self.pro_mode {
                Vec3::splat(0.5)
            } else {
                Vec3::splat(0.35)
            },
        }
    }
}

pub fn has_modifier(modifiers: &str, code: &str) -> bool {
    modifiers.split(',').any(|m| m.trim() == code)
}

impl NoteBox {
    /// In the world, on a note drawn at `note`. Small Notes halves the note but scales its boxes by
    /// 2 - 0.5.
    pub fn place(&self, note: Mat4) -> OrientedBox {
        let axes = [note.x_axis, note.y_axis, note.z_axis].map(|a| a.truncate());
        let scale = axes[0].length();
        let grown = 2.0 - scale;
        OrientedBox {
            center: note.transform_point3(self.center * grown),
            axes: axes.map(Vec3::normalize_or_zero),
            half: [self.size.x, self.size.y, self.size.z].map(|v| v * 0.5 * scale * grown),
        }
    }
}
