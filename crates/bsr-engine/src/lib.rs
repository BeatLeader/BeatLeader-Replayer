//! WebGPU rendering engine for Beat Saber replays.
//!
//! Everything is in Unity space with the game's D3D conventions (left-handed, clockwise front faces, reversed-Z
//! depth).

pub mod async_pipelines;
pub mod backdrop;
pub mod camera;
pub mod compositor;
pub mod shared_assets;
pub mod chroma;
pub mod cinema;
pub mod collision;
pub mod env;
pub mod ext;
pub mod env_parts;
pub mod gpu;
pub mod legacy_anim;
pub mod limits;
pub mod material;
pub mod objects;
pub mod graphics;
pub mod overlay;
pub mod side_views;
pub mod particles;
pub mod post;
pub mod preprocess;
pub mod renderer;
pub mod tubes;
pub mod viewer;
pub mod vivify;
mod vivify_particles;
pub mod vivify_video;
mod vivify_skin;

pub use bsr_particles;
pub use camera::Camera;
pub use gpu::Gpu;
pub use renderer::Renderer;
