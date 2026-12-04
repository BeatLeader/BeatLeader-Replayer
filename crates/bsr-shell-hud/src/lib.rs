//! The page's in-world texts: the HUD, TextMeshPro layout, the flying hit scores, HitScoreVisualizer configs and
//! the Hit scores tab's editor.
//!
//! Ports of web/*.js; the JS stays the reference: the tests compare with fixtures computed from it
//! (tools/shell-fixtures.mjs -> tests/fixtures/).

pub mod hit_scores;
pub mod hsv;
pub mod hsvedit;
pub mod hud;
pub mod tmp_text;
