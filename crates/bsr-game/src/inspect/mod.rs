//! Every cut of a replay against the note it cut: where the note stood, the blade that cut it and
//! how far apart the two were, as the game's own checks see them.

mod boxes;
mod cuts;
mod geometry;
#[cfg(test)]
mod tests;

pub use boxes::{has_modifier, BoxRules, NoteBox, BOMB_RADIUS};
pub(crate) use cuts::PlacedLevel;
pub use cuts::{
    check_cuts, flags, link_reach, BladeCheck, CutCheck, CutReport, CutRules, NotePlacement,
    NoteTurn,
};
pub use geometry::{Blade, OrientedBox};
