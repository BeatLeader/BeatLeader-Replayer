use bsr_player::{Error, Hooks};
use wasm_bindgen::prelude::*;

/// `globalThis.__bsrPanic` keeps the message: the page itself only sees "RuntimeError: unreachable executed".
pub(crate) fn install_panic_hook() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        std::panic::set_hook(Box::new(|info| {
            console_error_panic_hook::hook(info);
            let text: String = info.to_string().chars().take(2000).collect();
            let _ = js_sys::Reflect::set(
                &js_sys::global(),
                &JsValue::from_str("__bsrPanic"),
                &JsValue::from_str(&text),
            );
        }));
    });
}

/// Called directly: wgpu's binding unwraps the result, and Firefox 160 refuses video elements.
pub(crate) fn copy_external_image(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    source: &JsValue,
    width: u32,
    height: u32,
    flip_y: bool,
) -> Option<String> {
    let (Some(queue), Some(target)) = (queue.as_webgpu(), texture.as_webgpu()) else {
        return None;
    };
    let queue: &JsValue = queue.as_ref();
    let set = |o: &js_sys::Object, k: &str, v: &JsValue| {
        let _ = js_sys::Reflect::set(o, &JsValue::from_str(k), v);
    };
    let src = js_sys::Object::new();
    set(&src, "source", source);
    set(&src, "flipY", &JsValue::from_bool(flip_y));
    let dst = js_sys::Object::new();
    set(&dst, "texture", target.as_ref());
    set(&dst, "colorSpace", &JsValue::from_str("srgb"));
    set(&dst, "premultipliedAlpha", &JsValue::FALSE);
    let size = js_sys::Array::of2(&JsValue::from(width), &JsValue::from(height));
    let copy: js_sys::Function =
        match js_sys::Reflect::get(queue, &JsValue::from_str("copyExternalImageToTexture"))
            .map(|f| f.dyn_into())
        {
            Ok(Ok(f)) => f,
            _ => return Some("no GPUQueue.copyExternalImageToTexture".into()),
        };
    copy.call3(queue, &src, &dst, &size)
        .err()
        .map(|e| match e.dyn_ref::<js_sys::Error>() {
            Some(err) => String::from(err.message()),
            None => format!("{e:?}"),
        })
}

pub(crate) fn js_error(e: Error) -> JsValue {
    JsValue::from_str(&e.0)
}

thread_local! {
    static PERFORMANCE: Option<web_sys::Performance> = web_sys::window().and_then(|w| w.performance());
}

pub(crate) fn player_hooks() -> Hooks {
    Hooks {
        now_ms,
        random,
        warn,
    }
}

fn now_ms() -> f64 {
    PERFORMANCE.with(|p| p.as_ref().map_or(0.0, |p| p.now()))
}

fn random() -> f64 {
    js_sys::Math::random()
}

fn warn(message: &str) {
    web_sys::console::warn_1(&JsValue::from_str(message));
}
