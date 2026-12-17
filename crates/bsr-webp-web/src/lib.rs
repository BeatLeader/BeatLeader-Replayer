//! Animated WebPs of the page's frames, loaded with the page's first WebP clip.
#![cfg(target_arch = "wasm32")]

use std::io::Cursor;

use wasm_bindgen::prelude::*;

fn error(e: impl std::fmt::Display) -> JsError {
    JsError::new(&e.to_string())
}

fn finished() -> JsError {
    JsError::new("the WebP is finished")
}

#[wasm_bindgen]
pub struct WebpWriter(Option<bsr_webp::WebpWriter<Cursor<Vec<u8>>>>);

#[wasm_bindgen]
impl WebpWriter {
    #[wasm_bindgen(constructor)]
    pub fn new(width: u32, height: u32) -> Result<WebpWriter, JsError> {
        bsr_webp::WebpWriter::new(
            Cursor::new(Vec::new()),
            width,
            height,
            &bsr_webp::Options::default(),
        )
        .map(|writer| WebpWriter(Some(writer)))
        .map_err(error)
    }

    /// `rgba`: the frame's pixels row by row; `delay` in milliseconds.
    pub fn frame(&mut self, rgba: &[u8], delay: u32) -> Result<(), JsError> {
        self.0
            .as_mut()
            .ok_or_else(finished)?
            .frame(rgba, delay)
            .map_err(error)
    }

    /// The bytes written so far.
    pub fn size(&self) -> usize {
        self.0
            .as_ref()
            .map_or(0, |writer| writer.output().get_ref().len())
    }

    pub fn finish(&mut self) -> Result<Vec<u8>, JsError> {
        self.0
            .take()
            .ok_or_else(finished)?
            .finish()
            .map(Cursor::into_inner)
            .map_err(error)
    }
}

/// The delay after frame `index` at `fps`, in milliseconds.
#[wasm_bindgen]
pub fn delay(index: u32, fps: f64) -> u32 {
    bsr_webp::delay(index as u64, fps)
}
