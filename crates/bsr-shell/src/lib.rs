//! The web page's shell logic for the native app: platform-neutral ports of web/*.js, no GPU. The JS stays the
//! reference: the tests compare with fixtures computed from it (tools/shell-fixtures.mjs -> tests/fixtures/).

pub mod camera;
pub mod cinema;
pub mod customlevels;
pub mod deeplink;
pub mod hit_scores;
pub mod hitplan;
pub mod hsv;
pub mod hsvedit;
pub mod hud;
pub mod json;
pub mod mapsettings;
pub mod mapsfolder;
pub mod mapview;
pub mod playlist;
pub mod tmp_text;
pub mod query;
pub mod reesabers;
pub mod settings;
pub mod settings_apply;
pub mod songclock;
pub mod songcore;
pub mod sources;
