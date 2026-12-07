//! The map preview's chip and picker: bsr-shell-play's preview (the characteristics' icons).

use wasm_bindgen::prelude::*;

/// The icon's file stem in assets/characteristics for a characteristic in any case; none draws the cube.
#[wasm_bindgen]
pub fn characteristic_icon(name: &str) -> Option<String> {
    bsr_shell_play::preview::characteristic_icon(name).map(str::to_owned)
}
