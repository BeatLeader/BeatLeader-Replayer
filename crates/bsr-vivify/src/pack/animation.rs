use serde::{Deserialize, Serialize};

use super::Blob;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimatorState {
    pub name: String,
    pub clip: Option<usize>,
    pub speed: f32,
    pub cycle_offset: f32,
    pub looped: bool,
    #[serde(default)]
    pub transitions: Vec<AnimatorTransition>,
    /// the Float parameter (name hash) the speed is multiplied by
    #[serde(default)]
    pub speed_param: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimatorLayer {
    pub default_state: usize,
    pub states: Vec<AnimatorState>,
    pub weight: f32,
    /// checked before the current state's
    #[serde(default)]
    pub any_state: Vec<AnimatorTransition>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimatorController {
    pub name: String,
    pub layers: Vec<AnimatorLayer>,
    #[serde(default)]
    pub params: Vec<AnimatorParameter>,
}

/// Animator.StringToHash (CRC-32) of the name; type 1 Float, 3 Int, 4 Bool, 9 Trigger.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimatorParameter {
    pub hash: u32,
    pub name: String,
    pub kind: u8,
    pub default: f32,
}

/// `mode` 1 If, 2 IfNot, 3 Greater, 4 Less, 6 Equals, 7 NotEqual.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimatorCondition {
    pub mode: u8,
    pub param: u32,
    pub threshold: f32,
}

/// `dest` follows exit / entry selectors; `duration` in seconds when `fixed_duration`, else a
/// fraction of the source's length; `exit_time` normalized (below 1: every loop; from 1 on: once);
/// `interruption` 0 None, 1 Source, 2 Destination, 3 SourceThenDestination, 4
/// DestinationThenSource.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimatorTransition {
    pub dest: usize,
    pub duration: f32,
    pub offset: f32,
    pub exit_time: f32,
    pub has_exit_time: bool,
    pub fixed_duration: bool,
    pub interruption: u8,
    pub can_self: bool,
    pub conditions: Vec<AnimatorCondition>,
}

/// `comp`: the component of a Transform's local TRS (Euler in degrees, localEulerAnglesRaw), of a
/// material property (colors in gamma, like Material.SetColor) or the material slot (indexing
/// [`Clip::pptr`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AnimTarget {
    Position,
    Rotation,
    Euler,
    Scale,
    Active,
    Material(String),
    MaterialColor(String),
    MaterialSlot,
    Other(String),
    Human(u16),
    Particle(String),
    Camera(String),
    RendererEnabled,
    Light(String),
    /// A RectTransform's m_AnchoredPosition x / y.
    AnchoredPosition,
    /// An Image's m_Color or a TextMeshPro's m_fontColor component (gamma).
    GraphicColor,
    /// An Image's m_Sprite: the value indexes [`Clip::sprites`].
    GraphicSprite,
    /// A ParticleSystemRenderer's m_MaxParticleSize.
    ParticleMaxSize,
    /// A SpriteRenderer's m_Sprite: the value indexes [`Clip::frames`].
    RendererSprite,
}

pub const CAMERA_PROPERTIES: [&str; 4] = [
    "orthographic size",
    "field of view",
    "near clip plane",
    "far clip plane",
];

/// Light bindings (colour in gamma, as serialized); "m_Enabled" is the Behaviour's.
pub const LIGHT_PROPERTIES: [&str; 9] = [
    "m_Intensity",
    "m_Color.r",
    "m_Color.g",
    "m_Color.b",
    "m_Color.a",
    "m_Range",
    "m_SpotAngle",
    "m_Enabled",
    "m_Shadows.m_Strength",
];

/// Unity's streamed clips: piecewise cubics `((a d + b) d + c) d + e` (d = time - the key's time);
/// `keys`: f32 x 5 per key (time, a, b, c, e), ascending.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Curve {
    pub path: u32,
    pub target: AnimTarget,
    pub comp: u8,
    pub keys: Blob,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Clip {
    pub name: String,
    pub start: f32,
    pub stop: f32,
    pub looped: bool,
    pub curves: Vec<Curve>,
    /// pptrCurveMapping's materials
    pub pptr: Vec<Option<usize>>,
    /// pptrCurveMapping's sprites an Image shows: their textures
    #[serde(default)]
    pub sprites: Vec<Option<usize>>,
    /// pptrCurveMapping's sprites a SpriteRenderer shows: [`super::SpriteFrame::sprite`] ids
    #[serde(default)]
    pub frames: Vec<Option<u32>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Avatar {
    pub name: String,
    pub source: i64,
    pub nodes: Vec<AvatarNode>,
    pub axes: Vec<MuscleAxes>,
    /// per body bone in Mecanim's order (Hips, Left / Right UpperLeg, LowerLeg, Foot, Spine, Chest,
    /// UpperChest, Neck, Head, Left / Right Shoulder, UpperArm, LowerArm, Hand, Toes, Eye, Jaw) its
    /// node, -1 when not mapped
    pub body: Vec<i32>,
    /// per hand: thumb, index, middle, ring, little x (proximal, intermediate, distal)
    pub hands: Vec<Vec<i32>>,
    /// m_RootX; a clip's RootT is in units of `scale`
    pub root_t: [f32; 3],
    pub root_q: [f32; 4],
    pub scale: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AvatarNode {
    pub path: u32,
    pub parent: i32,
    pub axes: i32,
    pub t: [f32; 3],
    pub q: [f32; 4],
    pub s: [f32; 3],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MuscleAxes {
    pub pre: [f32; 4],
    pub post: [f32; 4],
    pub sgn: [f32; 3],
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub length: f32,
    pub kind: u32,
}
