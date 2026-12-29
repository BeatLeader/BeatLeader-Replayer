//! Visual only: the defaults draw what the game draws.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObjectViewer {
    /// Saber local x / y; 1: the game's.
    pub saber_width: f32,
    pub saber_length: f32,
    /// Degrees about the blade axis: left +, right - (SaberFactory).
    pub saber_rotation: f32,
    /// Gamma rgb instead of BombNoteHD's; a Chroma color still wins.
    pub bomb_color: Option<[f32; 3]>,
    /// reducedDebris off
    pub debris: bool,
    /// NoteCutParticlesEffect's and BombExplosionEffect's sparkles; off doesn't simulate them.
    pub cut_sparks: bool,
    /// A custom saber's trails set to their own color take the hand's saber color.
    pub custom_trail_saber_colors: bool,
    /// SaberModelContainer.InitData's trailTintColor alpha.
    pub trail_alpha: f32,
    pub trails: [HandTrail; 2],
    /// Seconds (the game's _trailDuration by default).
    pub trail_duration: f32,
    /// From the tip; 1: the whole blade, the game's.
    pub trail_cover: f32,
    pub custom_trail_length: f32,
    pub custom_trail_flip: bool,
    /// The trail materials' `_MainTex` clamped (SaberFactory's ClampTexture).
    pub custom_trail_clamp: bool,
    /// About each note's own origin (1: the game's size); hitboxes, cuts and scores stay the
    /// recorded ones.
    pub note_scale: f32,
    pub highlight: NoteHighlightStyle,
}

impl Default for ObjectViewer {
    fn default() -> ObjectViewer {
        ObjectViewer {
            saber_width: 1.0,
            saber_length: 1.0,
            saber_rotation: 0.0,
            bomb_color: None,
            debris: true,
            cut_sparks: true,
            custom_trail_saber_colors: false,
            trail_alpha: 1.0,
            trails: [HandTrail::Bright; 2],
            trail_duration: bsr_game::objects::saber_trail::TRAIL_DURATION,
            trail_cover: 1.0,
            custom_trail_length: 1.0,
            custom_trail_flip: false,
            custom_trail_clamp: false,
            note_scale: 1.0,
            highlight: NoteHighlightStyle::default(),
        }
    }
}

impl ObjectViewer {
    pub fn hand(&self, hand: usize) -> glam::Mat4 {
        let w = self.saber_width;
        let scale = glam::Mat4::from_scale(glam::Vec3::new(w, w, self.saber_length));
        if self.saber_rotation == 0.0 {
            return scale;
        }
        let r = if hand == 0 {
            self.saber_rotation
        } else {
            -self.saber_rotation
        };
        scale * glam::Mat4::from_rotation_z(r.to_radians())
    }

    pub fn reshapes_sabers(&self) -> bool {
        self.saber_width != 1.0 || self.saber_length != 1.0 || self.saber_rotation != 0.0
    }

    pub fn custom_trail_points(
        &self,
        bottom: glam::Vec3,
        top: glam::Vec3,
    ) -> (glam::Vec3, glam::Vec3) {
        let bottom = if self.trail_cover < 1.0 {
            top - (top - bottom) * self.trail_cover
        } else {
            bottom
        };
        let (bottom, top) = if self.custom_trail_flip {
            (top, bottom)
        } else {
            (bottom, top)
        };
        let w = self.saber_width;
        let scale = glam::Vec3::new(w, w, self.saber_length);
        (bottom * scale, top * scale)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HandTrail {
    None,
    #[default]
    Bright,
    Dim,
    TimeDependence,
    Slim,
}

impl HandTrail {
    pub fn from_code(code: u32) -> HandTrail {
        match code {
            0 => HandTrail::Bright,
            1 => HandTrail::Dim,
            2 => HandTrail::TimeDependence,
            3 => HandTrail::Slim,
            _ => HandTrail::None,
        }
    }

    pub fn styled(self) -> bool {
        matches!(
            self,
            HandTrail::Dim | HandTrail::TimeDependence | HandTrail::Slim
        )
    }
}

pub const MAX_STOPS: usize = 8;

/// Gamma rgb stops, evenly spaced, the last running back into the first.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HighlightPaint {
    pub count: u32,
    pub stops: [[f32; 3]; MAX_STOPS],
}

impl HighlightPaint {
    pub fn on(&self) -> bool {
        self.count > 0
    }
}

// Rows of [`NoteHighlightStyle::paints`].
pub const HL_MISS: usize = 0;
pub const HL_BAD_CUT: usize = 1;
pub const HL_PERFECT: usize = 2;
/// The map editor's selection: a fixed yellow outline, not a setting.
pub const HL_SELECTED: usize = 3;
pub const HL_SETTINGS_ROWS: usize = 3;
// Columns: the outline, the arrow / dot recolored, the additive note tint.
pub const HL_OUTLINE: usize = 0;

/// A bomb hit takes the bad cut's paints.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteHighlightStyle {
    pub paints: [[HighlightPaint; 3]; 4],
    /// In units of outline.wgsl's OUTLINE_UNIT.
    pub outline_width: f32,
    /// Cycles per second of song time.
    pub gradient_speed: f32,
    pub outline_glow: bool,
}

impl Default for NoteHighlightStyle {
    fn default() -> NoteHighlightStyle {
        let mut paints = [[HighlightPaint::default(); 3]; 4];
        paints[HL_SELECTED][HL_OUTLINE].count = 1;
        paints[HL_SELECTED][HL_OUTLINE].stops[0] = [0.22, 0.65, 1.0];
        NoteHighlightStyle {
            paints,
            outline_width: 3.0,
            gradient_speed: 0.5,
            outline_glow: false,
        }
    }
}

impl NoteHighlightStyle {
    pub fn category(mark: bsr_game::replay::view::NoteHighlight) -> Option<usize> {
        use bsr_game::replay::view::NoteHighlight as H;
        match mark {
            H::None => None,
            H::Miss => Some(HL_MISS),
            H::BadCut | H::BombHit => Some(HL_BAD_CUT),
            H::Perfect => Some(HL_PERFECT),
            H::Selected => Some(HL_SELECTED),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{HandTrail, ObjectViewer};
    use glam::{Mat4, Vec3};

    #[test]
    fn defaults_keep_the_file_and_the_saber_width() {
        let (bottom, top) = (Vec3::new(0.0127, 0.0, 0.203), Vec3::new(0.0127, 0.0, 1.076));
        for w in [1.0, 0.75, 1.5] {
            let v = ObjectViewer {
                saber_width: w,
                ..ObjectViewer::default()
            };
            let scale = Vec3::new(w, w, 1.0);
            assert_eq!(
                v.custom_trail_points(bottom, top),
                (bottom * scale, top * scale)
            );
            assert_eq!(v.hand(0), Mat4::from_scale(scale));
            assert_eq!(v.hand(1), Mat4::from_scale(scale));
            assert_eq!(v.reshapes_sabers(), w != 1.0);
        }
    }

    #[test]
    fn length_and_opposite_rotations() {
        let v = ObjectViewer {
            saber_width: 2.0,
            saber_length: 1.5,
            saber_rotation: 90.0,
            ..ObjectViewer::default()
        };
        assert!(v.reshapes_sabers());
        let x = Vec3::X;
        let left = v.hand(0).transform_point3(x);
        let right = v.hand(1).transform_point3(x);
        assert!(left.abs_diff_eq(Vec3::new(0.0, 2.0, 0.0), 1e-6), "{left}");
        assert!(
            right.abs_diff_eq(Vec3::new(0.0, -2.0, 0.0), 1e-6),
            "{right}"
        );
        let tip = v.hand(0).transform_point3(Vec3::Z);
        assert!(tip.abs_diff_eq(Vec3::new(0.0, 0.0, 1.5), 1e-6), "{tip}");
    }

    #[test]
    fn width_from_the_top_then_flip_then_the_hand_scale() {
        let (bottom, top) = (Vec3::new(0.0, 0.0, 0.2), Vec3::new(0.0, 0.0, 1.0));
        let v = ObjectViewer {
            saber_length: 2.0,
            trail_cover: 0.25,
            ..ObjectViewer::default()
        };
        let (b, tp) = v.custom_trail_points(bottom, top);
        assert!(b.abs_diff_eq(Vec3::new(0.0, 0.0, 1.6), 1e-6), "{b}");
        assert_eq!(tp, Vec3::new(0.0, 0.0, 2.0));
        let flipped = ObjectViewer {
            custom_trail_flip: true,
            ..v
        };
        let (b, tp) = flipped.custom_trail_points(bottom, top);
        assert_eq!(b, Vec3::new(0.0, 0.0, 2.0));
        assert!(tp.abs_diff_eq(Vec3::new(0.0, 0.0, 1.6), 1e-6), "{tp}");
    }

    #[test]
    fn hand_trail_codes() {
        let codes: Vec<HandTrail> = (0..6).map(HandTrail::from_code).collect();
        assert_eq!(
            codes,
            [
                HandTrail::Bright,
                HandTrail::Dim,
                HandTrail::TimeDependence,
                HandTrail::Slim,
                HandTrail::None,
                HandTrail::None
            ]
        );
        assert_eq!(
            codes.iter().map(|k| k.styled()).collect::<Vec<_>>(),
            [false, true, true, true, false, false]
        );
    }
}
