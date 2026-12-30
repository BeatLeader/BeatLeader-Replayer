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
            old_dots: info.modifiers.contains("OD")
                || info.mode.contains("OldDots")
                || (parts.len() == 3 && parts[1].parse::<i32>().is_ok_and(|minor| minor < 20)),
        }
    }

    /// The box a good cut has to reach. Pro Mode keeps it: its prefab's 0.5 m heading cube is too
    /// small for the cuts the game counted (35 Pro Mode replays, games 1.21 to 1.40).
    pub fn good(&self, gameplay: GameplayType, cut_direction: i32) -> NoteBox {
        let height = if gameplay == GameplayType::BurstSliderElement {
            0.2
        } else if cut_direction == CUT_ANY && !self.old_dots {
            0.8
        } else {
            0.5
        };
        NoteBox {
            center: Vec3::new(0.0, 0.0, -0.25),
            size: Vec3::new(0.8, height, 1.0),
        }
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
