use bsr_vivify::pack::{text_drawn, Content};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn vivify_text_drawn(game_version: Option<String>) -> bool {
    text_drawn(game_version.as_deref())
}

#[wasm_bindgen]
pub fn vivify_content_fits(text_drawn: bool, has_text: bool, game_version: Option<String>) -> bool {
    Content {
        text_drawn,
        has_text,
    }
    .fits(game_version.as_deref())
}
