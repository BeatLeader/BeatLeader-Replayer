use bsr_shell_play::skip::{IntroSkip, SkipFrame};
use wasm_bindgen::prelude::*;

use super::hotkeys::HotkeyNotice;

#[wasm_bindgen]
#[derive(Default)]
pub struct IntroSkipState(IntroSkip);

#[wasm_bindgen]
impl IntroSkipState {
    #[wasm_bindgen(constructor)]
    pub fn new() -> IntroSkipState {
        IntroSkipState::default()
    }

    #[wasm_bindgen(getter)]
    pub fn kind(&self) -> String {
        self.0.kind.map_or("", |k| k.name()).into()
    }

    pub fn reset(&mut self) {
        self.0.reset();
    }

    pub fn wants_map(&self, duration: f64) -> bool {
        self.0.wants_map(duration)
    }

    pub fn read_map(&mut self, duration: f64, span: &[f32]) {
        self.0.read_map(duration, span);
    }

    pub fn tick(
        &mut self,
        t: f64,
        playing: bool,
        auto_intro: bool,
        auto_outro: bool,
        now_ms: f64,
    ) -> Option<f64> {
        self.0.tick(SkipFrame {
            time: t,
            playing,
            auto_intro,
            auto_outro,
            now_ms,
        })
    }

    pub fn notice(&self) -> Option<HotkeyNotice> {
        self.0.kind.map(|k| k.notice().into())
    }

    pub fn skip(&mut self, now_ms: f64) -> Option<f64> {
        self.0.skip(now_ms)
    }
}
