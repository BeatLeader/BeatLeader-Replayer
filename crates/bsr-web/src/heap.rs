//! dlmalloc grows the wasm memory by just what an allocation needs and Chrome copies the whole memory on every grow: a
//! grow is followed by allocating and freeing as much again (16..128 MB), which dlmalloc keeps as free space.

use core::arch::wasm32::memory_size;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use wasm_bindgen::prelude::*;

pub struct GrowingAlloc;

static FAILED_ALLOCATION: AtomicUsize = AtomicUsize::new(0);

/// The size of the last allocation that failed: std aborts on it without a panic, so the page sees only the trap.
#[wasm_bindgen]
pub fn failed_allocation() -> usize {
    FAILED_ALLOCATION.load(Ordering::Relaxed)
}

fn note_failed_allocation(p: *mut u8, size: usize) -> *mut u8 {
    if p.is_null() {
        FAILED_ALLOCATION.store(size, Ordering::Relaxed);
    }
    p
}

const GROW_AHEAD_MIN: usize = 16 << 20;
const GROW_AHEAD_MAX: usize = 128 << 20;

fn grow_ahead(pages_before: usize) {
    let bytes = (pages_before * 65536).clamp(GROW_AHEAD_MIN, GROW_AHEAD_MAX);
    if let Ok(layout) = Layout::from_size_align(bytes, 16) {
        // SAFETY: a fresh block of a valid layout, freed at once
        unsafe {
            let p = System.alloc(layout);
            if !p.is_null() {
                System.dealloc(p, layout);
            }
        }
    }
}

// SAFETY: every call goes to std's System allocator; grow_ahead only allocates and frees a block of its own
unsafe impl GlobalAlloc for GrowingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let before = memory_size(0);
        let p = System.alloc(layout);
        if memory_size(0) != before {
            grow_ahead(before);
        }
        note_failed_allocation(p, layout.size())
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let before = memory_size(0);
        let p = System.alloc_zeroed(layout);
        if memory_size(0) != before {
            grow_ahead(before);
        }
        note_failed_allocation(p, layout.size())
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let before = memory_size(0);
        let p = System.realloc(ptr, layout, new_size);
        if memory_size(0) != before {
            grow_ahead(before);
        }
        note_failed_allocation(p, new_size)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
}
