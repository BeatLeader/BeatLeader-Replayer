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
    pub bomb: Option<String>,
    /// the left and right halves of Debris, ChainHeadDebris and ChainLinkDebris
    pub debris: [[Option<String>; 2]; 3],
    pub show_arrows: bool,
    /// `_Color` the side's color, `_OtherColor` the other side's
    pub color_bindings: Vec<(usize, String)>,
    /// `_SlicePos` and `_CutPlane` per piece, `_TransformOffset` baked per renderer
    pub slice_materials: Vec<usize>,
    pub scripts_ignored: usize,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum SaberTrailKind {
    /// SaberFactory's SFTrail: one snapshot per frame for `length` frames, `granularity` rows, rows
    /// below `white_step` lerped from white, the raw saber color as vertex color, the material's
    /// own `_Color`.
    Frames {
        length: u32,
        granularity: u32,
        white_step: f32,
    },
    /// CustomModels' CustomSaberTrail, the game's SaberTrail: the raw trail color as vertex color
    /// and as `_Color`, uv y cropped at 0.98.
    Timed {
        duration: f32,
        white_section: f32,
        color: TrailColor,
        multiplier: [f32; 4],
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum TrailColor {
    /// saber A's (0) or B's (1) color, whichever hand the trail is on
    Saber(usize),
    Fixed([f32; 4]),
}
