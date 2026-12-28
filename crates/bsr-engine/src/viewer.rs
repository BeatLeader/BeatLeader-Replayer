//! Visual only: the defaults draw what the game draws.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObjectViewer {
    /// Saber local x / y; 1: the game's.
    pub saber_width: f32,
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
    /// Seconds (the game's _trailDuration by default).
    pub trail_duration: f32,
    /// From the tip; 1: the whole blade, the game's.
    pub trail_cover: f32,
    /// About each note's own origin (1: the game's size); hitboxes, cuts and scores stay the
    /// recorded ones.
    pub note_scale: f32,
    pub highlight: NoteHighlightStyle,
}

impl Default for ObjectViewer {
    fn default() -> ObjectViewer {
        ObjectViewer {
            saber_width: 1.0,
            bomb_color: None,
            debris: true,
            cut_sparks: true,
            custom_trail_saber_colors: false,
            trail_alpha: 1.0,
            trail_duration: bsr_game::objects::saber_trail::TRAIL_DURATION,
            trail_cover: 1.0,
            note_scale: 1.0,
            highlight: NoteHighlightStyle::default(),
        }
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
