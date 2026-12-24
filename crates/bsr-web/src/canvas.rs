use bsr_engine::{gpu, Gpu};
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

use crate::browser::install_panic_hook;

// Safari's GPUDevice has no `onuncapturederror` attribute (wgpu's handler never runs there).
#[wasm_bindgen(inline_js = r#"
export function bsr_device_errors(device, onError) {
    device.addEventListener('uncapturederror', e => {
        const err = e.error;
        const kind = (err && err.constructor && err.constructor.name) || 'GPUError';
        onError(kind + ': ' + String((err && err.message) || err));
    });
}
// After a frame on Firefox's readback present: empty submits every `ms` ms until the queue's work is done (at most
// `capMs`). Each submit polls the device in Firefox's GPU process, where the present's map completes; else that waits
// for the next frame's submit or a 100 ms poll timer.
export function bsr_present_pump(device, ms, capMs) {
    const queue = device.queue;
    const t0 = performance.now();
    let done = false;
    let asked = false;
    const tick = () => {
        if (done || performance.now() - t0 > capMs) return;
        if (!asked) {
            asked = true;
            queue.onSubmittedWorkDone().then(() => { done = true; }, () => { done = true; });
        }
        queue.submit([]);
        setTimeout(tick, ms);
    };
    setTimeout(tick, 0);
}
// The presented frames whose GPU work is not done yet.
export class GpuFrames {
    constructor(device) {
        this.queue = device.queue;
        this.sent = [];
    }
    get pending() {
        return this.sent.length;
    }
    // How long ago the oldest of them was presented, in ms.
    get oldest() {
        return this.sent.length ? performance.now() - this.sent[0] : 0;
    }
    submitted() {
        this.sent.push(performance.now());
        const done = () => { this.sent.shift(); };
        this.queue.onSubmittedWorkDone().then(done, done);
    }
}
"#)]
extern "C" {
    fn bsr_device_errors(device: &JsValue, on_error: &js_sys::Function);
    pub(crate) fn bsr_present_pump(device: &JsValue, ms: f64, cap_ms: f64);
    pub(crate) type GpuFrames;
    #[wasm_bindgen(constructor)]
    fn new(device: &JsValue) -> GpuFrames;
    #[wasm_bindgen(method)]
    pub(crate) fn submitted(this: &GpuFrames);
    #[wasm_bindgen(method, getter)]
    pub(crate) fn pending(this: &GpuFrames) -> u32;
    #[wasm_bindgen(method, getter)]
    pub(crate) fn oldest(this: &GpuFrames) -> f64;
}

pub(crate) const PRESENT_PUMP_MS: f64 = 1.0;

pub(crate) const PRESENT_PUMP_CAP_MS: f64 = 64.0;

/// Firefox on Windows leaks a canvas-sized texture per frame with a bgra8unorm canvas (bug 2094407); an rgba8unorm
/// canvas reads back instead, and its map waits for a device poll unless [`bsr_present_pump`] submits after each frame.
fn firefox_windows() -> bool {
    let nav = js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str("navigator"))
        .unwrap_or(JsValue::UNDEFINED);
    let ua = js_sys::Reflect::get(&nav, &JsValue::from_str("userAgent"))
        .ok()
        .and_then(|v| v.as_string())
        .unwrap_or_default();
    ua.contains("Firefox/") && ua.contains("Windows")
}

pub(crate) struct CanvasHost {
    pub(crate) gpu: Gpu,
    pub(crate) surface: wgpu::Surface<'static>,
    pub(crate) config: wgpu::SurfaceConfiguration,
    pub(crate) pump_device: Option<JsValue>,
    pub(crate) gpu_frames: Option<GpuFrames>,
}

pub(crate) async fn create_canvas(
    canvas: HtmlCanvasElement,
    default_limits: bool,
    fast_canvas: bool,
) -> Result<CanvasHost, JsValue> {
    install_panic_hook();
    let width = canvas.width().max(1);
    let height = canvas.height().max(1);
    let instance = gpu::instance();
    let surface = instance
        .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
        .map_err(|e| JsValue::from_str(&gpu::GpuError::Surface(e.to_string()).to_string()))?;
    let limits = if default_limits {
        gpu::LimitsChoice::SpecDefault
    } else {
        gpu::LimitsChoice::Adapter
    };
    let gpu = Gpu::with_limits(instance, Some(&surface), limits)
        .await
        .map_err(|e| JsValue::from_str(&e.to_string()))?;
    if let Some(raw) = gpu.device.as_webgpu() {
        let on_error = Closure::<dyn FnMut(String)>::new(|msg: String| {
            web_sys::console::error_1(&JsValue::from_str(&format!("WebGPU error: {msg}")));
            if let Ok(mut s) = bsr_player::GPU_STATUS.lock() {
                if s.is_empty() {
                    *s = format!("error: {}", msg.chars().take(300).collect::<String>());
                }
            }
        });
        bsr_device_errors(raw.as_ref(), on_error.as_ref().unchecked_ref());
        on_error.forget();
    }
    gpu.device.set_device_lost_callback(|reason, msg| {
        web_sys::console::error_1(&JsValue::from_str(&format!(
            "WebGPU device lost: {reason:?} {msg}"
        )));
        if let Ok(mut s) = bsr_player::GPU_STATUS.lock() {
            *s = format!("lost: {reason:?} {msg}");
        }
    });
    let caps = surface.get_capabilities(&gpu.adapter);
    // 8-bit, written sRGB-encoded like the game's LDR target
    let firefox_rgba = !fast_canvas
        && firefox_windows()
        && caps.formats.contains(&wgpu::TextureFormat::Rgba8Unorm);
    let format = if firefox_rgba {
        wgpu::TextureFormat::Rgba8Unorm
    } else {
        caps.formats[0]
    };
    let pump_device = if firefox_rgba {
        gpu.device.as_webgpu().map(|d| JsValue::from(d.clone()))
    } else {
        None
    };
    let gpu_frames = gpu
        .device
        .as_webgpu()
        .map(|d| GpuFrames::new(&JsValue::from(d.clone())));
    let view_format = format.add_srgb_suffix();
    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        width,
        height,
        present_mode: wgpu::PresentMode::Fifo,
        desired_maximum_frame_latency: 2,
        // the frame's alpha is the game's bloom mask, not coverage: the canvas is opaque
        alpha_mode: if caps.alpha_modes.contains(&wgpu::CompositeAlphaMode::Opaque) {
            wgpu::CompositeAlphaMode::Opaque
        } else {
            caps.alpha_modes[0]
        },
        view_formats: vec![view_format],
        color_space: wgpu::SurfaceColorSpace::Auto,
    };
    surface.configure(&gpu.device, &config);
    Ok(CanvasHost {
        gpu,
        surface,
        config,
        pump_device,
        gpu_frames,
    })
}
