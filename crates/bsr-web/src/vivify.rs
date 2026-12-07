//! site/src/app/vivify.ts's kept content (bsr_vivify::pack's Content): a map switch keeps the converted Vivify content
//! when it draws the same for the next replay.

use bsr_vivify::pack::{text_drawn, Content};
use wasm_bindgen::prelude::*;

/// Whether the game draws Vivify's TextMeshPro text for a replay of this version ("1.40.8_7379"; none: unknown, drawn).
#[wasm_bindgen]
pub fn vivify_text_drawn(game_version: Option<String>) -> bool {
    text_drawn(game_version.as_deref())
}

/// The content converted for a replay (`text_drawn` for its version, `has_text`: the pack holds text) serves a replay
/// of `game_version`.
#[wasm_bindgen]
pub fn vivify_content_fits(text_drawn: bool, has_text: bool, game_version: Option<String>) -> bool {
    Content {
        text_drawn,
        has_text,
    }
    .fits(game_version.as_deref())
}
