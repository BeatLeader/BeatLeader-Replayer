//! Seek-pure Unity ParticleSystem simulation (environments and Vivify prefabs), no GPU:
//! [`scene::ParticleScene::frame`] writes the live particles of every drawn system as GPU-ready records.
//!
//! - [`sim`]: one ParticleSystem, with the game's own RNG streams where identified.
//! - [`scene`]: the systems of a node tree, their seeds, the particle clock, the per-frame records.
//! - [`events`]: the beatmap-event effects.

pub mod collide;
pub mod curve;
pub mod events;
pub mod field;
pub mod noise;
pub mod rng;
pub mod scene;
pub mod shape;
pub mod sim;
pub mod trail;
pub mod vecmath;

pub use events::{BasicEvents, ParticleEffects};
pub use scene::{ClockParams, FieldInstance, FrameTimes, History, NodePose, NodeView, ParticleInstance, ParticleScene, RenderInfo, SeedRef};
pub use sim::Sim;
