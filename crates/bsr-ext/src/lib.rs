//! The viewer / extension-module protocol. MIT licensed (see LICENSE), unlike the workspace.

#![forbid(unsafe_code)]

#[macro_use]
mod wire;
mod command;
mod frame;
mod message;
mod resources;
mod settings;
#[cfg(test)]
mod tests;

pub use command::*;
pub use frame::*;
pub use message::*;
pub use resources::*;
pub use settings::*;
pub use wire::{Reader, Wire};

use std::fmt;

/// The viewer refuses a module of another version.
pub const VERSION: u32 = 10;

/// Group 0 of a scene draw.
pub const FRAME_WGSL: &str = include_str!("frame.wgsl");

/// Group 0 of a screen draw.
pub const SCREEN_WGSL: &str = include_str!("screen.wgsl");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error(pub &'static str);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;
