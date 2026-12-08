use super::PointType;

/// AnimateTrack properties (Track.RegisterProperty), then Chroma's AnimateComponent fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Prop {
    Position,
    LocalPosition,
    Rotation,
    LocalRotation,
    Scale,
    OffsetPosition,
    OffsetWorldRotation,
    Dissolve,
    DissolveArrow,
    Time,
    Interactable,
    Color,
    // the v2 fog track (FogAnimatorV2)
    FogAttenuation,
    FogOffset,
    FogStartY,
    FogHeight,
    // AnimateComponent BloomFogEnvironment / TubeBloomPrePassLight fields
    CompFogAttenuation,
    CompFogOffset,
    CompFogStartY,
    CompFogHeight,
    CompTubeColorAlphaMul,
    CompTubeBloomFogMul,
}

pub(crate) const N_PROPS: usize = 22;

impl Prop {
    pub const ALL: [Prop; N_PROPS] = [
        Prop::Position,
        Prop::LocalPosition,
        Prop::Rotation,
        Prop::LocalRotation,
        Prop::Scale,
        Prop::OffsetPosition,
        Prop::OffsetWorldRotation,
        Prop::Dissolve,
        Prop::DissolveArrow,
        Prop::Time,
        Prop::Interactable,
        Prop::Color,
        Prop::FogAttenuation,
        Prop::FogOffset,
        Prop::FogStartY,
        Prop::FogHeight,
        Prop::CompFogAttenuation,
        Prop::CompFogOffset,
        Prop::CompFogStartY,
        Prop::CompFogHeight,
        Prop::CompTubeColorAlphaMul,
        Prop::CompTubeBloomFogMul,
    ];

    pub fn ty(self) -> PointType {
        use Prop::*;
        match self {
            Position | LocalPosition | Scale | OffsetPosition => PointType::Vec3,
            Rotation | LocalRotation | OffsetWorldRotation => PointType::Quat,
            Color => PointType::Vec4,
            _ => PointType::Float,
        }
    }

    /// An AnimateComponent field: no repeat, never marks the track updated.
    pub fn is_component(self) -> bool {
        (self as u8) >= Prop::CompFogAttenuation as u8
    }

    pub(super) fn v3_name(self) -> Option<&'static str> {
        use Prop::*;
        Some(match self {
            Position => "position",
            LocalPosition => "localPosition",
            Rotation => "rotation",
            LocalRotation => "localRotation",
            Scale => "scale",
            OffsetPosition => "offsetPosition",
            OffsetWorldRotation => "offsetWorldRotation",
            Dissolve => "dissolve",
            DissolveArrow => "dissolveArrow",
            Time => "time",
            Interactable => "interactable",
            Color => "color",
            _ => return None,
        })
    }
}

/// AssignPathAnimation properties (Track.RegisterPathProperty).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PathProp {
    OffsetPosition,
    OffsetWorldRotation,
    Scale,
    LocalRotation,
    DefinitePosition,
    Dissolve,
    DissolveArrow,
    Interactable,
    Color,
}

pub(crate) const N_PATH: usize = 9;

impl PathProp {
    pub const ALL: [PathProp; N_PATH] = [
        PathProp::OffsetPosition,
        PathProp::OffsetWorldRotation,
        PathProp::Scale,
        PathProp::LocalRotation,
        PathProp::DefinitePosition,
        PathProp::Dissolve,
        PathProp::DissolveArrow,
        PathProp::Interactable,
        PathProp::Color,
    ];

    pub fn ty(self) -> PointType {
        use PathProp::*;
        match self {
            OffsetPosition | Scale | DefinitePosition => PointType::Vec3,
            OffsetWorldRotation | LocalRotation => PointType::Quat,
            Color => PointType::Vec4,
            _ => PointType::Float,
        }
    }

    pub(crate) fn v3_name(self) -> &'static str {
        use PathProp::*;
        match self {
            OffsetPosition => "offsetPosition",
            OffsetWorldRotation => "offsetWorldRotation",
            Scale => "scale",
            LocalRotation => "localRotation",
            DefinitePosition => "definitePosition",
            Dissolve => "dissolve",
            DissolveArrow => "dissolveArrow",
            Interactable => "interactable",
            Color => "color",
        }
    }

    pub fn v2_name(self) -> &'static str {
        use PathProp::*;
        match self {
            OffsetPosition => "_position",
            OffsetWorldRotation => "_rotation",
            Scale => "_scale",
            LocalRotation => "_localRotation",
            DefinitePosition => "_definitePosition",
            Dissolve => "_dissolve",
            DissolveArrow => "_dissolveArrow",
            Interactable => "_interactable",
            Color => "_color",
        }
    }
}

/// Track.GetAliases: `_position` drives Heck's position AND Noodle's offsetPosition.
pub(super) fn v2_track_aliases(key: &str) -> &'static [Prop] {
    use Prop::*;
    match key {
        "_position" => &[Position, OffsetPosition],
        "_localPosition" => &[LocalPosition],
        "_rotation" => &[Rotation, OffsetWorldRotation],
        "_localRotation" => &[LocalRotation],
        "_scale" => &[Scale],
        "_dissolve" => &[Dissolve],
        "_dissolveArrow" => &[DissolveArrow],
        "_time" => &[Time],
        "_interactable" => &[Interactable],
        "_color" => &[Color],
        "_attenuation" => &[FogAttenuation],
        "_offset" => &[FogOffset],
        "_startY" => &[FogStartY],
        "_height" => &[FogHeight],
        _ => &[],
    }
}

/// Track.GetPathAliases.
pub(super) fn v2_path_alias(key: &str) -> Option<PathProp> {
    PathProp::ALL.iter().copied().find(|p| p.v2_name() == key)
}
