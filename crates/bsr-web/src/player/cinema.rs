use wasm_bindgen::prelude::*;

use super::Player;
use crate::browser::{copy_external_image, js_error};

#[wasm_bindgen]
impl Player {
    /// pyro's VideoProjectionEffect: 0 none, 1 it shows the map's cover, 2 an event would pick a clip (not drawn).
    pub fn video_screen(&self) -> u32 {
        self.core.video_screen()
    }

    /// RGBA8 as stored (rows top first, no colour conversion, no premultiply); empty `rgba` clears it.
    pub fn set_video_cover(&mut self, rgba: &[u8], width: u32, height: u32) {
        self.core.set_video_cover(rgba, width, height)
    }

    /// JSON {position, rotation (Unity euler degrees), width, height, curvature (null: automatic), subsurfaces, curveY,
    /// vignette: [elliptical, radius, softness], body, cc, additional: [[position, rotation, scale]...]}; empty: none.
    pub fn set_cinema_screen(&mut self, json: &str) -> Result<(), JsValue> {
        self.core.set_cinema_screen(json).map_err(js_error)
    }

    /// rgba8unorm-srgb with an rgba8unorm view format, made anew for another size; null before a screen's first frame. The
    /// page draws the video into it before `frame`, on the same queue, and asks for it every time.
    pub fn cinema_video_texture(&mut self, width: u32, height: u32) -> JsValue {
        if width == 0 || height == 0 {
            return JsValue::NULL;
        }
        let (gpu, renderer) = self.core.parts_mut();
        match renderer
            .cinema
            .video_texture(&gpu.device, width, height)
            .and_then(|t| t.as_webgpu())
        {
            Some(t) => AsRef::<JsValue>::as_ref(t).clone(),
            None => JsValue::NULL,
        }
    }

    pub fn cinema_gpu_device(&self) -> JsValue {
        self.gpu_device()
    }

    pub fn set_cinema_video_ready(&mut self, ready: bool) {
        self.core.set_cinema_video_ready(ready)
    }

    /// `source`: an ImageBitmap of the thumbnail cropped to the screen's aspect. Returns the browser's error, or "not
    /// ready" before the screens' first frame.
    pub fn set_cinema_still(&mut self, source: JsValue, width: u32, height: u32) -> Option<String> {
        let (gpu, renderer) = self.core.parts_mut();
        if source.is_null() || source.is_undefined() || width == 0 || height == 0 {
            renderer.cinema.clear_still();
            return None;
        }
        let Some(texture) = renderer.cinema.still_texture(&gpu.device, width, height) else {
            return Some("not ready".into());
        };
        let err = copy_external_image(&gpu.queue, texture, &source, width, height, false);
        if err.is_none() {
            renderer.cinema.still_ready = true;
        }
        err
    }

    pub fn cinema_still_ready(&self) -> bool {
        self.core.cinema_still_ready()
    }

    pub fn set_cinema_still_shown(&mut self, on: bool) {
        self.core.set_cinema_still_shown(on)
    }

    /// The mod's 0.92 x its fades, 0..1, linearized as Material.color does; 0 draws no screen.
    pub fn set_cinema_brightness(&mut self, brightness: f32) {
        self.core.set_cinema_brightness(brightness)
    }

    /// JSON {defaults, environment: [EnvironmentModification...]}; empty: none.
    pub fn set_cinema_env(&mut self, json: &str) -> Result<(), JsValue> {
        self.core.set_cinema_env(json).map_err(js_error)
    }

    /// JSON {moved, toggled, skipped, touched}; "null" without modifications.
    pub fn cinema_env_status(&self) -> String {
        self.core.cinema_env_status()
    }
}
