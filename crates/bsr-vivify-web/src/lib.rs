//! The Vivify converter package, run in a Web Worker for difficulties that require Vivify.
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

/// The Windows bundle first; when `androidWanted` is not 0, `finish` takes the Android bundle (its GLSL) too.
#[wasm_bindgen]
pub struct Converter {
    inner: Option<bsr_vivify::convert::Conversion>,
    has_text: bool,
}

#[wasm_bindgen]
impl Converter {
    #[wasm_bindgen(constructor)]
    pub fn new(windows: &[u8], request: &str) -> Result<Converter, JsValue> {
        let req: bsr_vivify::pack::Request = serde_json::from_str(request)
            .map_err(|e| JsValue::from_str(&format!("Vivify request: {e}")))?;
        let now = || performance_now();
        let conversion =
            bsr_vivify::convert::begin(windows, &req, &now).map_err(|e| JsValue::from_str(&e))?;
        Ok(Converter {
            inner: Some(conversion),
            has_text: true,
        })
    }

    #[wasm_bindgen(getter, js_name = hasText)]
    pub fn has_text(&self) -> bool {
        self.has_text
    }

    #[wasm_bindgen(js_name = androidWanted)]
    pub fn android_wanted(&self) -> u32 {
        self.inner.as_ref().map_or(0, |c| c.android_wanted() as u32)
    }

    pub fn finish(&mut self, android: Option<Vec<u8>>) -> Result<Vec<u8>, JsValue> {
        let conversion = self
            .inner
            .take()
            .ok_or_else(|| JsValue::from_str("Vivify conversion already finished"))?;
        let now = || performance_now();
        let pack = conversion.finish(android.as_deref(), &now);
        self.has_text = bsr_vivify::pack::has_text(&pack);
        Ok(pack)
    }
}

#[wasm_bindgen]
pub fn convert_custom(kind: &str, bytes: &[u8]) -> Result<Vec<u8>, JsValue> {
    let kind = bsr_vivify::custom::Kind::parse(kind)
        .ok_or_else(|| JsValue::from_str(&format!("unknown custom model kind {kind:?}")))?;
    bsr_vivify::custom::convert(kind, bytes, &|| performance_now())
        .map_err(|e| JsValue::from_str(&e))
}
