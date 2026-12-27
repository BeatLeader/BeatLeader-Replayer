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
    /// Flipped: a negative-determinant matrix, whose winding Unity reverses
    CustomArrow,
    CustomArrowFlipped,
    /// NoteHD / BurstSlider(Head)NoteHD
    NoteCube,
    CustomNote,
    CustomNoteFlipped,
    /// BombNoteHD
    Bomb,
    CustomBomb,
    CustomBombFlipped,
    /// TrackMirror (Custom/Mirror)
    CustomMirror,
    CustomMirrorFlipped,
    /// BombExplosionEffect's DebrisPS: BombDebris meshes with BombNoteHD
    BombDebrisPS,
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
    /// NoteCutParticlesEffect's sparkles (Sparkle.mat, sortingOrder 2: after every lower order)
    NoteSparkles,
    /// BombExplosionEffect's ExplosionSparkles
    BombSparkles,
}

impl Kind {
    pub fn queue(self) -> i32 {
        match self {
            Kind::SaberEdges => 1998,
            Kind::SaberBlade | Kind::SaberBladeOff => 1999,
            Kind::SaberHandle | Kind::WallFrame | Kind::WallDepth | Kind::HeadsetOpaque => 2000,
            Kind::Debris => 2001,
            Kind::Arrow | Kind::ArrowLW | Kind::CustomArrow | Kind::CustomArrowFlipped => 2002,
            Kind::NoteCube | Kind::Bomb | Kind::BombDebrisPS | Kind::NoteCubeLW | Kind::BombLW => {
                2004
            }
            Kind::CustomNote | Kind::CustomNoteFlipped => 2004,
            Kind::CustomBomb | Kind::CustomBombFlipped => 2005,
            Kind::CustomMirror | Kind::CustomMirrorFlipped => 2007,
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
            Kind::NoteSparkles | Kind::BombSparkles => {
                crate::env::particles::sorting_queue(3000, 2)
            }
        }
    }
}

pub(super) const ALL_KINDS: [Kind; 33] = [
    Kind::SaberEdges,
    Kind::SaberBlade,
    Kind::SaberHandle,
    Kind::WallFrame,
    Kind::WallDepth,
    Kind::Debris,
    Kind::Arrow,
    Kind::NoteCube,
    Kind::Bomb,
    Kind::BombDebrisPS,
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
    Kind::NoteSparkles,
    Kind::BombSparkles,
];

pub(super) const CUSTOM_KINDS: [Kind; 8] = [
    Kind::CustomArrow,
    Kind::CustomArrowFlipped,
    Kind::CustomNote,
    Kind::CustomNoteFlipped,
    Kind::CustomBomb,
    Kind::CustomBombFlipped,
    Kind::CustomMirror,
    Kind::CustomMirrorFlipped,
];

pub(super) fn custom_kind(material: bsr_vivify::pack::GameMaterial, flipped: bool) -> Kind {
    use bsr_vivify::pack::GameMaterial as G;
    match (material, flipped) {
        (G::NoteHD, false) => Kind::CustomNote,
        (G::NoteHD, true) => Kind::CustomNoteFlipped,
        (G::NoteArrowHD, false) => Kind::CustomArrow,
        (G::NoteArrowHD, true) => Kind::CustomArrowFlipped,
        (G::BombNoteHD, false) => Kind::CustomBomb,
        (G::BombNoteHD, true) => Kind::CustomBombFlipped,
        (G::TrackMirror, false) => Kind::CustomMirror,
        (G::TrackMirror, true) => Kind::CustomMirrorFlipped,
    }
}

pub(super) fn flipped(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::CustomArrowFlipped
            | Kind::CustomNoteFlipped
            | Kind::CustomBombFlipped
            | Kind::CustomMirrorFlipped
    )
}

pub(super) fn track_mirror(kind: Kind) -> bool {
    matches!(kind, Kind::CustomMirror | Kind::CustomMirrorFlipped)
}

/// Not reflected: ObstacleCore (layer 27), ShockwaveEffect (17), the post-off fake glow, the
/// DepthWrite box, and the camera-facing Sparkle.mat billboards (Cull Back under invertCulling).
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
            | Kind::NoteSparkles
            | Kind::BombSparkles
    )
}

/// Default 0, Note 8, NoteDebris 9, Obstacle 11, Saber 12, NeonLight 13, the note-cut effects 16.
pub(super) fn kind_layer(kind: Kind) -> u32 {
    match kind {
        Kind::BombSparkles | Kind::BombDebrisPS => 0,
        Kind::NoteSparkles => 16,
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

/// Where the module's HideVanilla puts a kind's draws (VanillaEffectsManager.Apply on the base
/// game effects).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EffectLayer {
    Own,
    Hidden,
    Moved(u32),
}

/// Of the VanillaEffects the viewer draws only the cut sparks and the bomb explosion's sparkles.
pub(super) fn effect_layer(hide: &bsr_ext::HideVanilla, kind: Kind) -> EffectLayer {
    use bsr_ext::vanilla_effect::*;
    let bit = match kind {
        Kind::NoteSparkles => CUT_SPARKS,
        Kind::BombSparkles => BOMB_EXPLOSION,
        _ => return EffectLayer::Own,
    };
    if hide.effects & bit != 0 {
        return EffectLayer::Hidden;
    }
    match hide.effect_layers[index(bit)] {
        Some(l) => EffectLayer::Moved(u32::from(l.min(31))),
        None => EffectLayer::Own,
    }
}

/// A view of culling mask `mask` draws it; u32::MAX, the main view and the side views, tests no
/// layer of the viewer's own, and a moved effect there takes the camera's mask.
pub(super) fn drawn_in(kind: Kind, effect: EffectLayer, mask: u32, camera: u32) -> bool {
    match effect {
        EffectLayer::Hidden => false,
        EffectLayer::Moved(l) => {
            let mask = if mask == u32::MAX { camera } else { mask };
            (mask >> l) & 1 == 1
        }
        EffectLayer::Own => {
            mask == u32::MAX || unity_layer(kind).is_some_and(|l| (mask >> l) & 1 == 1)
        }
    }
}

/// ScreenDisplacementHD's _GrabTexture1 (group 2), grabbed once per frame before the first of them.
pub(super) fn grabs(kind: Kind) -> bool {
    matches!(kind, Kind::WallCoreGrab | Kind::Shockwave)
}

/// The ShadowCaster passes of the opaque queues: Custom/SaberBlade's Fallback chain ends in Legacy
/// VertexLit's; walls cast only their DepthWrite box.
pub(super) const SOFT_CASTERS: [Kind; 12] = [
    Kind::NoteCube,
    Kind::Bomb,
    Kind::Debris,
    Kind::Arrow,
    Kind::SaberEdges,
    Kind::SaberBlade,
    Kind::SaberHandle,
    Kind::WallDepth,
    // Custom/NoteLW's ShadowCaster shrinks the mesh like its colour pass; GlowingInstancedLW has none
    Kind::NoteCubeLW,
    Kind::BombLW,
    Kind::SaberEdgesLW,
    Kind::SaberBladeOff,
];
