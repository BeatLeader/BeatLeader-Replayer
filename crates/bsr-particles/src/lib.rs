//! Seek-pure Unity ParticleSystem simulation; no GPU.

// `!(a > b)` keeps NaN on the negated side on purpose
#![allow(clippy::neg_cmp_op_on_partial_ord)]

pub mod collide;
mod curve;
pub mod emitted;
pub mod events;
pub mod field;
pub mod line;
mod noise;
mod rng;
pub mod scene;
mod shape;
pub mod sim;
pub mod trail;
pub mod trail_renderer;
mod vecmath;

pub use curve::{Curve, CurveKey};
pub use events::{BasicEvents, ParticleEffects};
pub use scene::{
    ClockParams, FieldInstance, FrameTimes, History, NodePose, NodeView, ParticleInstance,
    ParticleScene, RenderInfo, SeedRef,
};
pub use sim::{AnimatedProperty, Sim};
