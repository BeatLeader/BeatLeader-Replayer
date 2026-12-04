//! The page's playback logic: settings changes, the free camera, a map's settings request, the map view, the
//! song's clock, hit sounds and Cinema.
//!
//! Ports of web/*.js; the JS stays the reference: the tests compare with fixtures computed from it
//! (tools/shell-fixtures.mjs -> tests/fixtures/).

pub mod camera;
pub mod cinema;
pub mod hitplan;
pub mod mapsettings;
pub mod mapview;
pub mod settings_apply;
pub mod songclock;
