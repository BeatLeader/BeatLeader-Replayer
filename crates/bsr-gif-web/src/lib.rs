//! GIFs of the page's frames, loaded with the page's first clip.
#![cfg(target_arch = "wasm32")]

use wasm_bindgen::prelude::*;

fn error(e: impl std::fmt::Display) -> JsError {
    JsError::new(&e.to_string())
}

fn finished() -> JsError {
    JsError::new("the GIF is finished")
}

#[wasm_bindgen]
pub struct GifWriter(Option<bsr_gif::GifWriter<Vec<u8>>>);

#[wasm_bindgen]
impl GifWriter {
    #[wasm_bindgen(constructor)]
    pub fn new(width: u16, height: u16) -> Result<GifWriter, JsError> {
        bsr_gif::GifWriter::new(Vec::new(), width, height, &bsr_gif::Options::default())
            .map(|writer| GifWriter(Some(writer)))
            .map_err(error)
    }

    /// `rgba`: the frame's pixels row by row; `delay` in hundredths of a second.
    pub fn frame(&mut self, rgba: &[u8], delay: u16) -> Result<(), JsError> {
        self.0
            .as_mut()
            .ok_or_else(finished)?
            .frame(rgba, delay)
            .map_err(error)
    }

    /// The bytes written so far.
    pub fn size(&self) -> usize {
        self.0.as_ref().map_or(0, |writer| writer.output().len())
    }

    pub fn finish(&mut self) -> Result<Vec<u8>, JsError> {
        self.0.take().ok_or_else(finished)?.finish().map_err(error)
    }
}

/// The delay after frame `index` at `fps`, in hundredths of a second.
#[wasm_bindgen]
pub fn delay(index: u32, fps: f64) -> u16 {
    bsr_gif::delay(index as u64, fps)
}
