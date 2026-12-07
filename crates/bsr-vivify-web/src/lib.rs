//! The Vivify converter as its own wasm module (site/src/app/pkg-vivify), loaded in a Web Worker only for difficulties
//! that require Vivify; the main module (bsr-web) carries just the pack reader.
//!
//! Build: `wasm-pack build crates/bsr-vivify-web --target web --out-dir ../../site/src/app/pkg-vivify --release`.
#![cfg(target_arch = "wasm32")]

use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = performance, js_name = now)]
    fn performance_now() -> f64;
}

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
}

/// A conversion in two steps: the Windows bundle first; then `androidWanted()` says whether a pass waits for the
/// Android bundle's GLSL, and `finish(android?)` writes the pack. `request`: `Player.vivify_request()`'s `.request`
/// plus the replay's game version.
#[wasm_bindgen]
pub struct Converter {
    inner: Option<bsr_vivify::convert::Conversion>,
    has_text: bool,
}

#[wasm_bindgen]
impl Converter {
    #[wasm_bindgen(constructor)]
    pub fn new(windows: &[u8], request: &str) -> Result<Converter, JsValue> {
        let req: bsr_vivify::pack::Request = serde_json::from_str(request).map_err(|e| JsValue::from_str(&format!("Vivify request: {e}")))?;
        let now = || performance_now();
        let c = bsr_vivify::convert::begin(windows, &req, &now).map_err(|e| JsValue::from_str(&e))?;
        Ok(Converter { inner: Some(c), has_text: true })
    }

    /// The finished pack's prefabs hold TextMeshPro text (bsr_vivify::pack::has_text).
    #[wasm_bindgen(getter, js_name = hasText)]
    pub fn has_text(&self) -> bool {
        self.has_text
    }

    /// The passes whose Windows program failed and that the Android bundle's GLSL may draw (0: no fetch needed).
    #[wasm_bindgen(js_name = androidWanted)]
    pub fn android_wanted(&self) -> u32 {
        self.inner.as_ref().map_or(0, |c| c.android_wanted() as u32)
    }

    /// The pack (once).
    pub fn finish(&mut self, android: Option<Vec<u8>>) -> Result<Vec<u8>, JsValue> {
        let c = self.inner.take().ok_or_else(|| JsValue::from_str("Vivify conversion already finished"))?;
        let now = || performance_now();
        let pack = c.finish(android.as_deref(), &now);
        self.has_text = bsr_vivify::pack::has_text(&pack);
        Ok(pack)
    }
}


/// A custom model file of `kind` ("saber", "note" or "wall") as a pack.
#[wasm_bindgen]
pub fn convert_custom(kind: &str, bytes: &[u8]) -> Result<Vec<u8>, JsValue> {
    let kind = bsr_vivify::custom::Kind::parse(kind).ok_or_else(|| JsValue::from_str(&format!("unknown custom model kind {kind:?}")))?;
    bsr_vivify::custom::convert(kind, bytes, &|| performance_now()).map_err(|e| JsValue::from_str(&e))
}
