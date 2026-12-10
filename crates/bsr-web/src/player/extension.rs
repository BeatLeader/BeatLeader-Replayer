use wasm_bindgen::prelude::*;

use super::Player;

#[wasm_bindgen]
impl Player {
    pub fn set_extension(&mut self, call: Option<js_sys::Function>) -> Result<String, JsValue> {
        let bridge = call.map(|f| Box::new(JsBridge(f)) as Box<dyn bsr_engine::ext::ExtBridge>);
        self.core.set_ext(bridge).map_err(|e| JsValue::from_str(&e))
    }

    pub fn extension_asset(&mut self, key: u32, name: &str, data: &[u8]) {
        self.core.ext_asset(key, name, data)
    }

    pub fn extension_drop_asset(&mut self, key: u32) {
        self.core.ext_drop_asset(key)
    }

    /// `category`: 0 sabers, 1 controllers, 2 menu, 3 platform, 4 headset, 5 notes, 6 bombs; `hand`: 0 left, 1 right;
    /// `settings`: a SetupDocument group's JSON.
    pub fn extension_equip(
        &mut self,
        category: u8,
        hand: u8,
        index: u8,
        key: u32,
        settings: &str,
    ) -> Result<(), JsValue> {
        self.core
            .ext_equip(category, hand, index, key, settings)
            .map_err(|e| JsValue::from_str(&e))
    }

    pub fn extension_settings(
        &mut self,
        category: u8,
        hand: u8,
        index: u8,
        settings: &str,
    ) -> Result<(), JsValue> {
        self.core
            .ext_settings(category, hand, index, settings)
            .map_err(|e| JsValue::from_str(&e))
    }

    /// `preferences`: BeatLeader's `setup.preferences` JSON (null: the defaults).
    pub fn extension_preferences(&mut self, preferences: &str) -> Result<(), JsValue> {
        self.core
            .ext_preferences(preferences)
            .map_err(|e| JsValue::from_str(&e))
    }

    pub fn extension_unequip(&mut self, category: u8, hand: u8, index: u8) {
        self.core.ext_unequip(category, hand, index)
    }

    /// JSON {name, failed, errors, building, built}; null without one.
    pub fn extension_status(&self) -> String {
        self.core.ext_status()
    }

    pub fn extension_ready(&self) -> bool {
        self.core.ext_ready()
    }
}

struct JsBridge(js_sys::Function);

impl bsr_engine::ext::ExtBridge for JsBridge {
    fn call(&mut self, message: &[u8]) -> Result<Vec<u8>, String> {
        let answer = self
            .0
            .call1(&JsValue::NULL, &js_sys::Uint8Array::from(message))
            .map_err(|e| format!("{e:?}"))?;
        Ok(js_sys::Uint8Array::new(&answer).to_vec())
    }

    // the answer stays in JS: a load's tens of megabytes never become one block of this memory
    fn call_in_place(
        &mut self,
        message: &[u8],
    ) -> Option<Result<Box<dyn bsr_engine::ext::AnswerBytes>, String>> {
        Some(
            self.0
                .call1(&JsValue::NULL, &js_sys::Uint8Array::from(message))
                .map_err(|e| format!("{e:?}"))
                .map(|answer| {
                    let bytes = answer
                        .dyn_into::<js_sys::Uint8Array>()
                        .unwrap_or_else(|a| js_sys::Uint8Array::new(&a));
                    Box::new(JsAnswer(bytes)) as Box<dyn bsr_engine::ext::AnswerBytes>
                }),
        )
    }
}

struct JsAnswer(js_sys::Uint8Array);

impl bsr_engine::ext::AnswerBytes for JsAnswer {
    fn len(&self) -> usize {
        self.0.length() as usize
    }

    fn read(&self, at: usize, out: &mut [u8]) {
        self.0
            .subarray(at as u32, (at + out.len()) as u32)
            .copy_to(out);
    }

    fn write_texture(
        &self,
        queue: &wgpu::Queue,
        texture: &wgpu::Texture,
        w: &bsr_engine::ext::TextureWrite,
    ) -> Option<Result<(), String>> {
        let (Some(queue), Some(target)) = (queue.as_webgpu(), texture.as_webgpu()) else {
            return None;
        };
        let queue: &JsValue = queue.as_ref();
        let write: js_sys::Function =
            js_sys::Reflect::get(queue, &JsValue::from_str("writeTexture"))
                .ok()?
                .dyn_into()
                .ok()?;
        let set = |o: &js_sys::Object, k: &str, v: &JsValue| {
            let _ = js_sys::Reflect::set(o, &JsValue::from_str(k), v);
        };
        let xyz = |v: [u32; 3]| {
            js_sys::Array::of3(
                &JsValue::from(v[0]),
                &JsValue::from(v[1]),
                &JsValue::from(v[2].max(1)),
            )
        };
        let dst = js_sys::Object::new();
        set(&dst, "texture", target.as_ref());
        set(&dst, "mipLevel", &JsValue::from(w.mip));
        set(
            &dst,
            "origin",
            &js_sys::Array::of3(
                &JsValue::from(w.origin[0]),
                &JsValue::from(w.origin[1]),
                &JsValue::from(w.origin[2]),
            ),
        );
        let layout = js_sys::Object::new();
        set(&layout, "offset", &JsValue::from(0));
        set(&layout, "bytesPerRow", &JsValue::from(w.bytes_per_row));
        set(&layout, "rowsPerImage", &JsValue::from(w.size[1]));
        let data = self.0.subarray(w.at as u32, (w.at + w.len) as u32);
        Some(
            write
                .call4(queue, &dst, &data, &layout, &xyz(w.size))
                .map(|_| ())
                .map_err(|e| match e.dyn_ref::<js_sys::Error>() {
                    Some(err) => String::from(err.message()),
                    None => format!("{e:?}"),
                }),
        )
    }
}
