use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn characteristic_icon(name: &str) -> Option<String> {
    bsr_shell_play::preview::characteristic_icon(name).map(str::to_owned)
}
