//! The page's engine package: the player, the compositor and the shell logic the page runs on every visit.
#![cfg(target_arch = "wasm32")]

mod browser;
mod canvas;
mod compositor;
mod heap;
mod player;
mod shell;

#[global_allocator]
static ALLOCATOR: heap::GrowingAlloc = heap::GrowingAlloc;
