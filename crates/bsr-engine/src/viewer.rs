//! The viewer's switches the object renderer reads: visual only, the defaults draw what the game draws.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObjectViewer {
    /// The saber meshes scaled across the blade (saber local x / y). 1: the game's.
    pub saber_width: f32,
    /// The bombs' _SimpleColor (gamma rgb) instead of BombNoteHD's; a Chroma color still wins.
    pub bomb_color: Option<[f32; 3]>,
    /// The cut debris drawn (reducedDebris off).
    pub debris: bool,
    /// The game's saberTrailIntensity: SaberModelContainer.InitData's trailTintColor alpha.
    pub trail_alpha: f32,
    /// The game's trail length in seconds (its _trailDuration by default).
    pub trail_duration: f32,
    /// The part of the blade the game's trail spans from the tip (1: the whole blade, the game's).
    pub trail_cover: f32,
    /// The drawn notes and their debris scaled about their own origin (1: the game's size); hitboxes, cuts and scores
    /// stay the recorded ones.
    pub note_scale: f32,
    pub highlight: NoteHighlightStyle,
}

impl Default for ObjectViewer {
    fn default() -> ObjectViewer {
        ObjectViewer {
            saber_width: 1.0,
            bomb_color: None,
            debris: true,
            trail_alpha: 1.0,
            trail_duration: bsr_game::saber_trail::TRAIL_DURATION,
            trail_cover: 1.0,
            note_scale: 1.0,
            highlight: NoteHighlightStyle::default(),
        }
    }
}

/// The most stops a highlight gradient has (a paint slot's p[0..8]).
pub const MAX_STOPS: usize = 8;

/// One highlight effect's paint: off (no stops), a color (one stop) or a cyclic gradient (gamma rgb stops, evenly
/// spaced, the last running back into the first).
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

// The highlight categories (rows of [`NoteHighlightStyle::paints`]).
pub const HL_MISS: usize = 0;
pub const HL_BAD_CUT: usize = 1;
pub const HL_PERFECT: usize = 2;
// The highlight effects (columns): the outline, the arrow / dot recolored, the additive note tint.
pub const HL_OUTLINE: usize = 0;
pub const HL_DECAL: usize = 1;
pub const HL_TINT: usize = 2;

/// The viewer's highlight look: a paint per category (a bomb hit takes the bad cut's) and effect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteHighlightStyle {
    pub paints: [[HighlightPaint; 3]; 3],
    /// The outline's world width in units of outline.wgsl's OUTLINE_UNIT.
    pub outline_width: f32,
    /// Cycles per second of song time.
    pub gradient_speed: f32,
    /// The outline writes the bloom mask.
    pub outline_glow: bool,
}

impl Default for NoteHighlightStyle {
    fn default() -> NoteHighlightStyle {
        NoteHighlightStyle { paints: [[HighlightPaint::default(); 3]; 3], outline_width: 3.0, gradient_speed: 0.5, outline_glow: false }
    }
}

impl NoteHighlightStyle {
    pub fn category(mark: bsr_game::view::NoteHighlight) -> Option<usize> {
        use bsr_game::view::NoteHighlight as H;
        match mark {
            H::None => None,
            H::Miss => Some(HL_MISS),
            H::BadCut | H::BombHit => Some(HL_BAD_CUT),
            H::Perfect => Some(HL_PERFECT),
        }
    }
}
