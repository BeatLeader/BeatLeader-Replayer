//! Beat Saber data formats: map zips and BeatLeader replays (both streamable; replays also written), Info.dat v2/v4
//! and difficulty files v2/v3/v4 in one model (customData kept raw), beat-to-time conversion; with the `ta` feature
//! TournamentAssistant's TARF recordings and TA live packets as BSOR.
//!
//! Byte slices only: no filesystem, no threads (runs in wasm32-unknown-unknown).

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
