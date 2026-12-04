//! The page's maps and lists: playlists, My maps, maps looked up in CustomLevels and their SongCore hashes.
//!
//! Ports of web/*.js; the JS stays the reference: the tests compare with fixtures computed from it
//! (tools/shell-fixtures.mjs -> tests/fixtures/).

pub mod customlevels;
pub mod mapsfolder;
pub mod playlist;
pub mod songcore;
