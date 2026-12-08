#![cfg(target_arch = "wasm32")]

use std::cell::RefCell;

use bsr_card::{Card, CardImages, FontSet};
use wasm_bindgen::prelude::*;

thread_local! {
    static FONTS: RefCell<FontSet> = RefCell::new(FontSet::default());
}

fn card(score_json: &str) -> Result<Card, JsError> {
    Card::from_score_json(score_json).map_err(|error| JsError::new(&error.to_string()))
}

/// What to fetch for a score's card (`api.beatleader.com/score/<id>`'s answer): `{images: {cover, avatar, effect},
/// fonts: [file names not added yet]}`.
#[wasm_bindgen(js_name = cardNeeds)]
pub fn card_needs(score_json: &str) -> Result<String, JsError> {
    let card = card(score_json)?;
    let fonts = FONTS.with_borrow(|fonts| fonts.missing(card.texts()));
    Ok(serde_json::json!({
        "images": {
            "cover": card.cover_url,
            "avatar": card.avatar_url,
            "effect": card.effect.as_ref().map(|effect| &effect.url),
        },
        "fonts": fonts,
    })
    .to_string())
}

/// Kept for the isolate's lifetime; a file already added (by a concurrent request) is ignored.
#[wasm_bindgen(js_name = addFont)]
pub fn add_font(name: &str, data: Vec<u8>) -> Result<(), JsError> {
    if FONTS.with_borrow(|fonts| fonts.contains(name)) {
        return Ok(());
    }
    let data: &'static [u8] = data.leak();
    FONTS
        .with_borrow_mut(|fonts| fonts.add(name, data))
        .map_err(|error| JsError::new(&error.to_string()))
}

#[wasm_bindgen(js_name = renderCard)]
pub fn render_card(
    score_json: &str,
    cover: Option<Vec<u8>>,
    avatar: Option<Vec<u8>>,
    effect: Option<Vec<u8>>,
    width: u32,
) -> Result<Vec<u8>, JsError> {
    let card = card(score_json)?;
    let images = CardImages {
        cover: cover.as_deref(),
        avatar: avatar.as_deref(),
        effect: effect.as_deref(),
    };
    FONTS
        .with_borrow(|fonts| bsr_card::render(&card, &images, fonts, width))
        .map_err(|error| JsError::new(&error.to_string()))
}
