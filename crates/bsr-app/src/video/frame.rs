use std::sync::{Arc, Mutex};

/// A decoded RGBA frame (times in s). Dropped, its buffer goes back to its decoder's pool.
pub(crate) struct Frame {
    pub(crate) ts: f64,
    pub(crate) dur: f64,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) rgba: Vec<u8>,
    pub(crate) pool: Option<Pool>,
}

impl Drop for Frame {
    fn drop(&mut self) {
        if let Some(pool) = self.pool.take() {
            pool.give(std::mem::take(&mut self.rgba));
        }
    }
}

/// A decoder's frame buffers, reused: a fresh 3.7 MB (720p) buffer costs ~900 page faults at its first write.
#[derive(Clone, Default)]
pub(crate) struct Pool(pub(crate) Arc<Mutex<Vec<Vec<u8>>>>);

/// The element's queue and channel hold up to 2 x AHEAD + 1 frames.
const POOL_KEEP: usize = 2 * super::element::AHEAD + 4;

impl Pool {
    fn give(&self, buffer: Vec<u8>) {
        if let Ok(mut free) = self.0.lock() {
            if free.len() < POOL_KEEP && !buffer.is_empty() {
                free.push(buffer);
            }
        }
    }
}
