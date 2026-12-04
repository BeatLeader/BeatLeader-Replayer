//! The page's shell logic every part shares: JSON and numbers as the page's JavaScript holds them, the URL's
//! query, the settings and the hosts the page fetches from.
//!
//! Ports of web/*.js; the JS stays the reference: the tests compare with fixtures computed from it
//! (tools/shell-fixtures.mjs -> tests/fixtures/).

pub mod json;
pub mod query;
pub mod settings;
pub mod sources;
