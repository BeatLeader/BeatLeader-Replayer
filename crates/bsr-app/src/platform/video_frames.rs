use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Instant;

use crate::video::frame::Pool;
use crate::video::STATS;

thread_local! {
    /// One video per decode thread.
    static POOL: Pool = Pool::default();
}

static FIRST_OUTPUT_LOGGED: AtomicBool = AtomicBool::new(false);

pub(super) fn thread_pool() -> Pool {
    POOL.with(Pool::clone)
}

/// A buffer of `len` bytes: a free one's old contents, else zeros.
pub(super) fn take_buffer(pool: &Pool, len: usize) -> Vec<u8> {
    if let Ok(mut free) = pool.0.lock() {
        while let Some(buffer) = free.pop() {
            if buffer.len() == len {
                STATS.reused_buffers.fetch_add(1, Relaxed);
                return buffer;
            }
        }
    }
    vec![0u8; len]
}

/// B G R X rows to R G B A (alpha 255), a word at a time (vectorized by the compiler).
fn bgrx_to_rgba(source: &[u8], destination: &mut [u8]) {
    for (d, s) in destination
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(source.chunks_exact(4))
    {
        let v = u32::from_le_bytes([s[0], s[1], s[2], s[3]]);
        let o = ((v >> 16) & 0xff) | (v & 0xff00) | ((v & 0xff) << 16) | 0xff00_0000;
        d.copy_from_slice(&o.to_le_bytes());
    }
}

/// `height` rows of `pitch` bytes at `base` into `out` as RGBA rows: as they are when `rgba`, else from B G R X.
///
/// # Safety
/// `base` points at `height` readable rows of `pitch` bytes, each at least `width * 4` bytes long.
pub(super) unsafe fn copy_rows(
    base: *const u8,
    pitch: isize,
    width: usize,
    height: usize,
    rgba: bool,
    out: &mut [u8],
) {
    let copy_started = Instant::now();
    let row_len = width * 4;
    // SAFETY: the caller's rows
    unsafe {
        if rgba && pitch == row_len as isize {
            out.copy_from_slice(std::slice::from_raw_parts(base, row_len * height));
        } else {
            for y in 0..height {
                let row = std::slice::from_raw_parts(base.offset(pitch * y as isize), row_len);
                let destination = &mut out[y * row_len..(y + 1) * row_len];
                if rgba {
                    destination.copy_from_slice(row);
                } else {
                    bgrx_to_rgba(row, destination);
                }
            }
        }
    }
    STATS.copy.add(copy_started.elapsed());
    STATS.frames.fetch_add(1, Relaxed);
    if rgba {
        STATS.frames_without_swap.fetch_add(1, Relaxed);
    }
}

/// The process's first frame out: true once.
pub(super) fn first_output() -> bool {
    !FIRST_OUTPUT_LOGGED.swap(true, Relaxed)
}

/// The lowest and highest alpha of a frame's first row.
pub(super) fn first_row_alpha(rgba: &[u8], width: usize) -> [u8; 2] {
    let (low, high) = rgba[..width * 4]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| p[3])
        .fold((255u8, 0u8), |(low, high), a| (low.min(a), high.max(a)));
    [low, high]
}
