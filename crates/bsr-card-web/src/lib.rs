#![cfg(target_arch = "wasm32")]

use std::cell::RefCell;

use bsr_card::{FontSet, Images, Preview};
use js_sys::Uint8Array;
use wasm_bindgen::prelude::*;

thread_local! {
    static FONTS: RefCell<FontSet> = RefCell::new(FontSet::default());
}

fn preview(kind: &str, json: &str) -> Result<Preview, JsError> {
    Preview::from_json(kind, json).map_err(|error| JsError::new(&error.to_string()))
}

/// What to fetch for a card: `{images: [URLs], fonts: [file names not added yet]}`. `kind`: `replay` with
/// `api.beatleader.com/score/<id>`'s answer, or `map`, `playlist`, `live` or `home` with the card's fields (bsr-card's
/// MapCard, PlaylistCard, LiveCard, HomeCard).
#[wasm_bindgen(js_name = cardNeeds)]
pub fn card_needs(kind: &str, json: &str) -> Result<String, JsError> {
    let preview = preview(kind, json)?;
    let fonts = FONTS.with_borrow(|fonts| preview.missing_fonts(fonts));
    Ok(serde_json::json!({
        "images": preview.image_urls(),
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

/// `images`: a Uint8Array for each of `cardNeeds`' URLs in its order, `undefined` for one that couldn't be fetched.
#[wasm_bindgen(js_name = renderCard)]
pub fn render_card(
    kind: &str,
    json: &str,
    images: Vec<JsValue>,
    width: u32,
) -> Result<Vec<u8>, JsError> {
    let preview = preview(kind, json)?;
    let bytes: Vec<Option<Vec<u8>>> = images
        .iter()
        .map(|image| image.dyn_ref::<Uint8Array>().map(Uint8Array::to_vec))
        .collect();
    let images = Images::new(
        preview.image_urls(),
        bytes.iter().map(Option::as_deref).collect(),
    );
    FONTS
        .with_borrow(|fonts| bsr_card::render(&preview, &images, fonts, width))
        .map_err(|error| JsError::new(&error.to_string()))
}
