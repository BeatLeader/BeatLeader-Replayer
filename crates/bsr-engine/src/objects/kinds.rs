/// In render-queue order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// GlowSaberInstancedHD
    SaberEdges,
    SaberBlade,
    SaberHandle,
    /// ObstacleFrameHD
    WallFrame,
    /// ObstacleCore/DepthWrite (Custom/CutoutShadowCaster): only its ShadowCaster pass draws
    WallDepth,
    /// NoteDebrisHD
    Debris,
    /// NoteArrowHD
    Arrow,
    /// NoteHD / BurstSlider(Head)NoteHD
    NoteCube,
    /// BombNoteHD
    Bomb,
    /// The viewer's highlight outline (not the game's): back faces of the grown mesh.
    NoteOutline,
    CircleGlow,
    /// BeatEffect.mat
    BeatEffectSprite,
    /// ObstacleCoreHD: the grab-pass shader with a grab texture, else Mul + Add blend passes for
    /// its undisplaced term.
    WallCoreGrab,
    WallCoreMul,
    WallCoreAdd,
    /// Custom/ObstacleCoreLW: ObstacleMaterialSetter's core without screenDisplacementEffects.
    WallCoreLW,
    /// ScreenDisplacementHD "Shockwave"
    Shockwave,
    ArrowGlow,
    /// SlashTrail
    SaberTrail,
    /// SliderCrossedStrips
    Arc,
    /// ObstacleFakeGlowTextured (only without post-processing)
    WallFakeGlow,
    /// The viewer's headset model (not the game's): opaque at 100 %, translucent without ZWrite
    /// below.
    HeadsetOpaque,
    HeadsetBlend,
    /// The main effect off: the ConditionalMaterialSwitchers' LW materials (NoteLW, BombNoteLW,
    /// NoteArrowLW, GlowSaberInstancedLW, SlashTrailLW) and SaberBlade without MAIN_EFFECT_ENABLED.
    NoteCubeLW,
    BombLW,
    ArrowLW,
    SaberEdgesLW,
    SaberBladeOff,
    SaberTrailLW,
    /// BasicSaberModel's FakeGlow0 / FakeGlow1: ConditionalActivation shows them only with the main
    /// effect off.
    SaberFakeGlow,
}

impl Kind {
    pub fn queue(self) -> i32 {
        match self {
            Kind::SaberEdges => 1998,
            Kind::SaberBlade | Kind::SaberBladeOff => 1999,
            Kind::SaberHandle | Kind::WallFrame | Kind::WallDepth | Kind::HeadsetOpaque => 2000,
            Kind::Debris => 2001,
            Kind::Arrow | Kind::ArrowLW => 2002,
            Kind::NoteCube | Kind::Bomb | Kind::NoteCubeLW | Kind::BombLW => 2004,
            Kind::NoteOutline => 2005,
            Kind::CircleGlow => 2600,
            Kind::HeadsetBlend => 3000,
            Kind::BeatEffectSprite => 3001,
            Kind::WallCoreGrab | Kind::WallCoreMul | Kind::WallCoreAdd => 3003,
            Kind::Shockwave => 3004,
            Kind::ArrowGlow | Kind::SaberTrail => 3005,
            Kind::Arc => 3007,
            Kind::SaberEdgesLW => 3013,
            Kind::WallCoreLW => 3500,
            Kind::WallFakeGlow => 3501,
            Kind::SaberFakeGlow => 3510,
            Kind::SaberTrailLW => 3600,
        }
    }
}

pub(super) const ALL_KINDS: [Kind; 30] = [
    Kind::SaberEdges,
    Kind::SaberBlade,
    Kind::SaberHandle,
    Kind::WallFrame,
    Kind::WallDepth,
    Kind::Debris,
    Kind::Arrow,
    Kind::NoteCube,
    Kind::Bomb,
    Kind::NoteOutline,
    Kind::CircleGlow,
    Kind::BeatEffectSprite,
    Kind::WallCoreGrab,
    Kind::WallCoreMul,
    Kind::WallCoreAdd,
    Kind::WallCoreLW,
    Kind::Shockwave,
    Kind::ArrowGlow,
    Kind::SaberTrail,
    Kind::Arc,
    Kind::WallFakeGlow,
    Kind::HeadsetOpaque,
    Kind::HeadsetBlend,
    Kind::NoteCubeLW,
    Kind::BombLW,
    Kind::ArrowLW,
    Kind::SaberEdgesLW,
    Kind::SaberBladeOff,
    Kind::SaberTrailLW,
    Kind::SaberFakeGlow,
];

/// ObstacleCore (layer 27) and the ShockwaveEffect (17) are not reflected, the fake glow is off
/// with post-processing, the DepthWrite box draws no color.
pub(super) fn mirrored(kind: Kind) -> bool {
    !matches!(
        kind,
        Kind::WallCoreGrab
            | Kind::WallCoreMul
            | Kind::WallCoreAdd
            | Kind::WallCoreLW
            | Kind::WallFakeGlow
            | Kind::Shockwave
            | Kind::WallDepth
    )
}

/// Note 8, NoteDebris 9, Obstacle 11, Saber 12, NeonLight 13.
pub(super) fn kind_layer(kind: Kind) -> u32 {
    match kind {
        Kind::Debris => 9,
        Kind::WallFrame => 11,
        Kind::SaberEdges
        | Kind::SaberBlade
        | Kind::SaberHandle
        | Kind::SaberTrail
        | Kind::SaberEdgesLW
        | Kind::SaberBladeOff
        | Kind::SaberTrailLW
        | Kind::SaberFakeGlow => 12,
        Kind::BeatEffectSprite => 13,
        _ => 8,
    }
}

/// None for the viewer's own kinds.
pub(super) fn unity_layer(kind: Kind) -> Option<u32> {
    match kind {
        Kind::HeadsetOpaque | Kind::HeadsetBlend | Kind::NoteOutline => None,
        Kind::WallCoreGrab
        | Kind::WallCoreMul
        | Kind::WallCoreAdd
        | Kind::WallCoreLW
        | Kind::WallDepth => Some(27),
        Kind::WallFakeGlow => Some(0),
        Kind::Shockwave => Some(17),
        k => Some(kind_layer(k)),
    }
}

/// ScreenDisplacementHD's _GrabTexture1 (group 2), grabbed once per frame before the first of them.
pub(super) fn grabs(kind: Kind) -> bool {
    matches!(kind, Kind::WallCoreGrab | Kind::Shockwave)
}

/// The ShadowCaster passes of the opaque queues: Custom/SaberBlade's Fallback chain ends in Legacy
/// VertexLit's; walls cast only their DepthWrite box.
pub(super) const SOFT_CASTERS: [Kind; 13] = [
    Kind::NoteCube,
    Kind::Bomb,
    Kind::Debris,
    Kind::Arrow,
    Kind::SaberEdges,
    Kind::SaberBlade,
    Kind::SaberHandle,
    Kind::WallDepth,
    // Custom/NoteLW and GlowingInstancedLW have the HD ShadowCaster pass too
    Kind::NoteCubeLW,
    Kind::BombLW,
    Kind::ArrowLW,
    Kind::SaberEdgesLW,
    Kind::SaberBladeOff,
];
