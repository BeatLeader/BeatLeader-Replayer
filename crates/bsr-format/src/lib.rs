//! Beat Saber data formats from byte slices (no filesystem, no threads: runs in wasm32-unknown-unknown).

pub mod beatmap;
pub mod bsor;
pub mod info;
pub mod json;
pub mod mirror;
pub mod package;
#[cfg(feature = "ta")]
pub mod ta;
pub mod timing;
pub mod zip;

pub use beatmap::{Beatmap, MapError, MapVersion};
pub use bsor::{BsorStream, Replay};
pub use info::Info;
pub use package::{LoadedMap, MapFiles};
pub use timing::BpmTimeline;
pub use zip::{ZipEntry, ZipStream};
