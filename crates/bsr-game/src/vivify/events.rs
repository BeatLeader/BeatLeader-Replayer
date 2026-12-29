use crate::heck::easing::Easing;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PropKind {
    Texture,
    Color,
    Float,
    Vector,
    Keyword,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PropSource {
    Const([f32; 4]),
    Texture(String),
    Def(u32),
}

#[derive(Clone, Debug)]
pub struct PropSet {
    pub id: String,
    pub kind: PropKind,
    pub source: PropSource,
}

/// The property sheet an event writes
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Target {
    Material(String),
    Global,
    RenderSettings,
    QualitySettings,
}

pub(crate) const QUALITY_MODELLED: [&str; 10] = [
    "pixelLightCount",
    "realtimeReflectionProbes",
    "softParticles",
    "shadows",
    "shadowResolution",
    "shadowProjection",
    "shadowCascades",
    "shadowDistance",
    "shadowNearPlaneOffset",
    "shadowCascade2Split",
];

/// AssignObjectPrefab's collections: the note and debris track dictionaries
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PrefabSlot {
    ColorNote,
    AnyDirectionNote,
    BombNote,
    BurstSlider,
    BurstSliderElement,
    ColorNoteDebris,
    BurstSliderDebris,
    BurstSliderElementDebris,
    SaberA,
    SaberB,
    TrailA,
    TrailB,
}

impl PrefabSlot {
    pub fn is_list(self) -> bool {
        matches!(
            self,
            PrefabSlot::SaberA | PrefabSlot::SaberB | PrefabSlot::TrailA | PrefabSlot::TrailB
        )
    }
}

/// A saber trail's TrailProperties with FollowedSaberTrail.InitProperties' defaults applied.
#[derive(Clone, Debug, PartialEq)]
pub struct TrailProps {
    pub top: [f32; 3],
    pub bottom: [f32; 3],
    pub duration: f32,
    pub sampling_frequency: i32,
    pub granularity: i32,
}

/// One assignment of an AssignObjectPrefab event.
#[derive(Clone, Debug)]
pub struct AssignEvent {
    pub time: f32,
    pub ord: u32,
    pub slot: PrefabSlot,
    pub tracks: Vec<String>,
    pub asset: Option<String>,
    /// LoadMode.Single (the default) clears the set first; Additive adds.
    pub single: bool,
    pub trail: Option<TrailProps>,
}

#[derive(Clone, Debug)]
pub struct PropEvent {
    pub time: f32,
    pub duration: f32,
    pub easing: Easing,
    pub target: Target,
    pub props: Vec<PropSet>,
    pub ord: u32,
}

#[derive(Clone, Debug, Default)]
pub struct TransformData {
    pub position: Option<[f32; 3]>,
    pub local_position: Option<[f32; 3]>,
    pub rotation: Option<[f32; 3]>,
    pub local_rotation: Option<[f32; 3]>,
    pub scale: Option<[f32; 3]>,
}

#[derive(Clone, Debug)]
pub struct PrefabEvent {
    pub time: f32,
    pub asset: String,
    pub id: Option<String>,
    pub tracks: Vec<String>,
    pub transform: TransformData,
    /// DestroyObject's time.
    pub destroyed: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BlitOrder {
    BeforeSkybox,
    AfterSkybox,
    BeforeOpaque,
    AfterOpaque,
    BeforeAlpha,
    AfterAlpha,
    BeforeMainEffect,
    AfterMainEffect,
}

#[derive(Clone, Debug)]
pub struct BlitEvent {
    pub time: f32,
    pub duration: f32,
    pub asset: Option<String>,
    pub priority: i32,
    /// None = every pass (Graphics.Blit pass -1).
    pub pass: Option<i32>,
    pub order: BlitOrder,
    pub source: String,
    pub destinations: Vec<String>,
    pub ord: u32,
}

/// CreateScreenTexture: a render texture `id` (a global texture) at the camera's size
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenTextureEvent {
    pub time: f32,
    pub id: String,
    pub x_ratio: f32,
    pub y_ratio: f32,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub format: Option<String>,
    /// FilterMode name.
    pub filter: Option<String>,
    pub destroyed: Option<f32>,
}

/// A camera's culling (CullingTextureTracker): the tracks' objects drawn alone
#[derive(Clone, Debug, PartialEq, Default)]
pub struct CullingT {
    pub tracks: Vec<String>,
    pub whitelist: bool,
}

/// CameraProperty: each field set by the event (`Some`) or left; a set field's `None`
#[derive(Clone, Debug, PartialEq, Default)]
pub struct CameraProps {
    /// DepthTextureMode flags, OR-ed with the camera's own.
    pub depth_texture_mode: Option<Option<u32>>,
    /// CameraClearFlags.
    pub clear_flags: Option<Option<u32>>,
    pub background_color: Option<Option<[f32; 4]>>,
    pub culling: Option<Option<CullingT>>,
    pub bloom_pre_pass: Option<Option<bool>>,
    pub main_effect: Option<Option<bool>>,
}

/// CreateCamera: a second camera at the main camera's pose rendering into `texture`
#[derive(Clone, Debug, PartialEq)]
pub struct CameraEvent {
    pub time: f32,
    pub id: String,
    pub texture: Option<String>,
    pub depth_texture: Option<String>,
    pub props: CameraProps,
    pub destroyed: Option<f32>,
}

/// SetCameraProperty on the cameras of `id` ("_Main" by default).
#[derive(Clone, Debug, PartialEq)]
pub struct CameraPropEvent {
    pub time: f32,
    pub id: String,
    pub props: CameraProps,
}

/// AnimatorPropertyType.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimatorKind {
    Bool,
    Float,
    Integer,
    Trigger,
}

/// A constant is in .x: a bool 0 / 1, a trigger 1 = SetTrigger / 0 = ResetTrigger.
#[derive(Clone, Debug)]
pub struct AnimatorProp {
    pub name: String,
    pub kind: AnimatorKind,
    pub source: PropSource,
}

/// SetAnimatorProperty on every Animator of prefab instance `id` at its time.
#[derive(Clone, Debug)]
pub struct AnimatorEvent {
    pub time: f32,
    pub duration: f32,
    pub easing: Easing,
    pub id: String,
    pub props: Vec<AnimatorProp>,
}

/// The writes of the SetAnimatorProperty events into one parameter of one instance's Animators
#[derive(Clone, Debug, Default)]
pub struct AnimatorWrites {
    pub name: String,
    pub kind: Option<AnimatorKind>,
    pub writes: Vec<(f32, f32)>,
    pub triggers: Vec<(f32, bool)>,
}
