//! Cinema / BeatSaberTheater videos. The mod's rules (BeatSaberTheater, GPL-3.0) as cinema.js ports them; cinema.js
//! names its sources.

mod config;
mod scene;
mod screen;
mod sources;
mod sync;

pub use config::{duration_of, parse_config, user_offset, CONFIG_NAMES};
pub use scene::cinema_scene;
pub use screen::{color_correction, screen_of, ScreenOptions};
pub use sources::{
    file_safe, is_media_url, sources_of, sources_with, youtube_id, DebugParams, Source, RETRY_MS,
};
pub use sync::{Act, Element, FrameIn, FrameOut, Still, VideoSync};
