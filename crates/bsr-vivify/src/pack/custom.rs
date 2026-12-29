use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SaberInfo {
    pub name: String,
    pub author: String,
    /// None keeps the game's saber for that hand
    pub sides: [Option<String>; 2],
    #[serde(default)]
    pub auxiliary: Vec<String>,
    /// `_Color` the hand's color, `_OtherColor` the other hand's
    pub color_bindings: Vec<(usize, String)>,
    pub trails: [Vec<SaberTrail>; 2],
    pub scripts_ignored: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NoteInfo {
    pub name: String,
    pub author: String,
    /// LeftArrow, RightArrow, LeftDot, RightDot; None keeps the game's note
    pub notes: [Option<String>; 4],
    /// LeftHead, RightHead, LeftLink, RightLink
    pub chains: [Option<String>; 4],
    /// dot chain heads, left and right; None uses the head
    #[serde(default)]
    pub chain_dots: [Option<String>; 2],
    pub bomb: Option<String>,
    /// the left and right halves of Debris, ChainHeadDebris and ChainLinkDebris
    pub debris: [[Option<String>; 2]; 3],
    pub show_arrows: bool,
    /// `_Color` the side's color, `_OtherColor` the other side's
    pub color_bindings: Vec<(usize, String)>,
    /// CustomNotes: `_Color` only, the side's color times this, alpha included
    #[serde(default)]
    pub color_strength: Option<f32>,
    /// `_SlicePos` and `_CutPlane` per piece, `_TransformOffset` baked per renderer
    pub slice_materials: Vec<usize>,
    pub scripts_ignored: usize,
    /// CustomNotes' MaterialSwapper: drawn as the game's material, with their own `_Color`
    #[serde(default)]
    pub game_materials: Vec<(usize, GameMaterial)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GameMaterial {
    NoteHD,
    NoteArrowHD,
    BombNoteHD,
    TrackMirror,
}

impl GameMaterial {
    pub const ALL: [GameMaterial; 4] = [
        GameMaterial::NoteHD,
        GameMaterial::NoteArrowHD,
        GameMaterial::BombNoteHD,
        GameMaterial::TrackMirror,
    ];

    pub fn name(self) -> &'static str {
        match self {
            GameMaterial::NoteHD => "NoteHD",
            GameMaterial::NoteArrowHD => "NoteArrowHD",
            GameMaterial::BombNoteHD => "BombNoteHD",
            GameMaterial::TrackMirror => "TrackMirror",
        }
    }

    /// m_CustomRenderQueue
    pub fn queue(self) -> i64 {
        match self {
            GameMaterial::NoteHD => 2004,
            GameMaterial::NoteArrowHD => 2002,
            GameMaterial::BombNoteHD => 2005,
            GameMaterial::TrackMirror => 2007,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WallInfo {
    pub name: String,
    pub author: String,
    /// None keeps the game's part (unless disabled)
    pub core: Option<String>,
    pub frame: Option<String>,
    pub disable_core: bool,
    pub disable_frame: bool,
    pub disable_fake_glow: bool,
    /// `_Color` the scheme's wall color, `_OtherColor` black
    pub color_bindings: Vec<(usize, String)>,
    pub scripts_ignored: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaberTrail {
    /// None: the game's trail material
    pub material: Option<String>,
    /// in the hand's space
    pub bottom: [f32; 3],
    pub top: [f32; 3],
    pub kind: SaberTrailKind,
}

/// The game's SaberTrail as CustomSabersLite and CustomModels set it up: the trail color times the
/// multiplier (gamma) as vertex color and as `_Color`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaberTrailKind {
    pub duration: f32,
    pub white_section: f32,
    pub color: TrailColor,
    pub multiplier: [f32; 4],
    /// CustomModels crops the uv y
    #[serde(default)]
    pub uv_crop: Option<f32>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum TrailColor {
    /// saber A's (0) or B's (1) color, whichever hand the trail is on
    Saber(usize),
    Fixed([f32; 4]),
}
