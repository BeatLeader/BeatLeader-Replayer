//! Chroma environment enhancement

use super::{NodeRef, Trs};

const GAME_CORE: &str = "GameCore";

/// `NodeRef::instance` of Cinema's GameObjects in Chroma's list
pub(crate) const THEATER_INSTANCE: u32 = u32::MAX - 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TheaterPart {
    /// "PlaybackManager", at the origin.
    Root,
    /// "CinemaScreen" or a Chroma copy of it.
    Screen,
    Body,
    Light,
}

impl TheaterPart {
    fn name(self) -> &'static str {
        match self {
            TheaterPart::Root => "PlaybackManager",
            TheaterPart::Screen => "CinemaScreen",
            TheaterPart::Body => "Body",
            TheaterPart::Light => "TheaterDirectionalLight",
        }
    }
}

/// One CinemaScreen GameObject after DelayedStart: the mod's (copy 0) or a Chroma duplicate.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CinemaCopy {
    /// World = local.
    pub transform: Trs,
    /// A duplicate's own (DuplicateInitializer destroys the copied TransformController).
    pub tracks: Vec<String>,
    pub active: bool,
}

#[derive(Clone, Debug)]
pub struct EnvObject {
    pub id: String,
    pub node: NodeRef,
}

mod components;
mod duplicates;
mod editor;
mod geometry;
mod lookup;
mod plan;
#[cfg(test)]
mod tests;
mod tracks;
pub(crate) use components::has_fog_component;
pub use components::{EnvComponents, EnvFog};
pub use editor::{axis_vector, base_objects, matching, ElementAxis, LightElement};
pub use geometry::{is_light_shader, Geometry, GeometryMaterial, GEOMETRY_TYPES};
pub(crate) use plan::{Plan, PlanBuilder};
pub use tracks::EnvTracks;
pub(crate) use tracks::{controller_value, creation_world, RingLink};
