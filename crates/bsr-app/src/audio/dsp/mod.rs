//! The song voice's signal processing: a windowed-sinc interpolator for rate conversion at any speed, and WSOLA time
//! stretching. `None` from a [`Source`] (past the decoded part) stalls the voice, as the page's streamed copy does.

mod sinc;
#[cfg(test)]
mod tests;
mod wsola;

pub(super) use sinc::Kernel;
pub(super) use wsola::Wsola;

pub(super) trait Source {
    /// Frame `i` (left, right): 0 before the start and past the end of a complete song; None past the decoded part.
    fn frame(&self, i: i64) -> Option<[f32; 2]>;
}
