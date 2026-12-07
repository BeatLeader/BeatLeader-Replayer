//! The page's player: [`bsr_player::Player`] wrapped for the browser (wasm-bindgen). The page owns the loop and calls
//! `Player.frame` once per frame. Here: the canvas surface, the GPUDevice's error listener, JS-object handovers, the
//! wasm heap's growth, the panic hook and the player's hooks; every other method forwards to bsr-player. Beside it, the
//! shell logic the page needs every visit (hsv: hsv-config.js's; hud, hitscores, hitsounds: the in-world texts and the
//! hit sound plan; songclock: the song's clock). The doc comments are the JS API's (wasm-bindgen writes them into
//! bsr_web.d.ts).
#![cfg(target_arch = "wasm32")]

use bsr_engine::{gpu, Gpu};
use bsr_player::Error;
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

/// std's allocator with the wasm memory grown geometrically: dlmalloc grows the memory by just what the allocation needs,
/// and Chrome copies the whole memory on every grow. When an allocation grew it, as much again as the heap had (16..128
/// MB) is allocated and freed at once (dlmalloc keeps it as free space), so the memory grows a few times only.
mod heap {
    use core::arch::wasm32::memory_size;
    use std::alloc::{GlobalAlloc, Layout, System};

    pub struct GrowingAlloc;

    const GROW_AHEAD_MIN: usize = 16 << 20;
    const GROW_AHEAD_MAX: usize = 128 << 20;

    fn grow_ahead(pages_before: usize) {
        let bytes = (pages_before * 65536).clamp(GROW_AHEAD_MIN, GROW_AHEAD_MAX);
        if let Ok(layout) = Layout::from_size_align(bytes, 16) {
            // SAFETY: a fresh block of a valid layout, freed at once
            unsafe {
                let p = System.alloc(layout);
                if !p.is_null() {
                    System.dealloc(p, layout);
                }
            }
        }
    }

    // SAFETY: every call goes to std's System allocator; grow_ahead only allocates and frees a block of its own
    unsafe impl GlobalAlloc for GrowingAlloc {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let before = memory_size(0);
            let p = System.alloc(layout);
            if memory_size(0) != before {
                grow_ahead(before);
            }
            p
        }

        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            let before = memory_size(0);
            let p = System.alloc_zeroed(layout);
            if memory_size(0) != before {
                grow_ahead(before);
            }
            p
        }

        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            let before = memory_size(0);
            let p = System.realloc(ptr, layout, new_size);
            if memory_size(0) != before {
                grow_ahead(before);
            }
            p
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            System.dealloc(ptr, layout)
        }
    }
}

#[global_allocator]
static ALLOCATOR: heap::GrowingAlloc = heap::GrowingAlloc;

// bsr_device_errors: the device's uncaptured errors through addEventListener, since Safari's GPUDevice has no
// `onuncapturederror` attribute (wgpu's handler never ran there). `onError` gets "<error class>: <message>".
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
"#)]
extern "C" {
    fn bsr_device_errors(device: &JsValue, on_error: &js_sys::Function);
    fn bsr_present_pump(device: &JsValue, ms: f64, cap_ms: f64);
}

const PRESENT_PUMP_MS: f64 = 1.0;
const PRESENT_PUMP_CAP_MS: f64 = 64.0;

/// The panic message goes to the console and to `globalThis.__bsrPanic`, set before the trap reaches the page (which
/// then only sees "RuntimeError: unreachable executed").
fn install_panic_hook() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        std::panic::set_hook(Box::new(|info| {
            console_error_panic_hook::hook(info);
            let text: String = info.to_string().chars().take(2000).collect();
            let _ = js_sys::Reflect::set(&js_sys::global(), &JsValue::from_str("__bsrPanic"), &JsValue::from_str(&text));
        }));
    });
}

/// Copies an image source's top-left `width` x `height` into `texture` with GPUQueue.copyExternalImageToTexture called
/// directly: wgpu's binding unwraps the result, and a source the browser refuses (Firefox 160: video elements) panicked
/// the page. Returns the browser's error message; None when copied, or off the WebGPU backend.
fn copy_external_image(queue: &wgpu::Queue, texture: &wgpu::Texture, source: &JsValue, width: u32, height: u32, flip_y: bool) -> Option<String> {
    let (Some(queue), Some(target)) = (queue.as_webgpu(), texture.as_webgpu()) else { return None };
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
    let copy: js_sys::Function = match js_sys::Reflect::get(queue, &JsValue::from_str("copyExternalImageToTexture")).map(|f| f.dyn_into()) {
        Ok(Ok(f)) => f,
        _ => return Some("no GPUQueue.copyExternalImageToTexture".into()),
    };
    copy.call3(queue, &src, &dst, &size).err().map(|e| match e.dyn_ref::<js_sys::Error>() {
        Some(err) => String::from(err.message()),
        None => format!("{e:?}"),
    })
}

/// Firefox on Windows (navigator.userAgent). There a bgra8unorm canvas, presented without a readback, leaks one
/// canvas-sized texture per frame in the GPU process (Firefox bug 2094407); an rgba8unorm canvas goes through a readback
/// and stays flat, but its map waits for the GPU process's next device poll unless [`bsr_present_pump`] submits after
/// each frame. The page's `fast_canvas` keeps the preferred bgra8unorm (faster at high refresh rates; the leak on NVIDIA).
fn firefox_windows() -> bool {
    let nav = js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str("navigator")).unwrap_or(JsValue::UNDEFINED);
    let ua = js_sys::Reflect::get(&nav, &JsValue::from_str("userAgent")).ok().and_then(|v| v.as_string()).unwrap_or_default();
    ua.contains("Firefox/") && ua.contains("Windows")
}

fn js(e: Error) -> JsValue {
    JsValue::from_str(&e.0)
}

thread_local! {
    static PERFORMANCE: Option<web_sys::Performance> = web_sys::window().and_then(|w| w.performance());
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

/// An extension module of the page (web/ext.js): its call, a message in and the answer out (Uint8Arrays); it throws
/// once the module failed.
struct JsBridge(js_sys::Function);

impl bsr_engine::ext::ExtBridge for JsBridge {
    fn call(&mut self, message: &[u8]) -> Result<Vec<u8>, String> {
        let answer = self.0.call1(&JsValue::NULL, &js_sys::Uint8Array::from(message)).map_err(|e| format!("{e:?}"))?;
        Ok(js_sys::Uint8Array::new(&answer).to_vec())
    }

    // the answer stays in JS: a load's tens of megabytes never become one block of this memory
    fn call_in_place(&mut self, message: &[u8]) -> Option<Result<Box<dyn bsr_engine::ext::AnswerBytes>, String>> {
        Some(self.0.call1(&JsValue::NULL, &js_sys::Uint8Array::from(message)).map_err(|e| format!("{e:?}")).map(|answer| {
            let bytes = answer.dyn_into::<js_sys::Uint8Array>().unwrap_or_else(|a| js_sys::Uint8Array::new(&a));
            Box::new(JsAnswer(bytes)) as Box<dyn bsr_engine::ext::AnswerBytes>
        }))
    }
}

struct JsAnswer(js_sys::Uint8Array);

impl bsr_engine::ext::AnswerBytes for JsAnswer {
    fn len(&self) -> usize {
        self.0.length() as usize
    }

    fn read(&self, at: usize, out: &mut [u8]) {
        self.0.subarray(at as u32, (at + out.len()) as u32).copy_to(out);
    }

    // GPUQueue.writeTexture of the answer's own bytes
    fn write_texture(&self, queue: &wgpu::Queue, texture: &wgpu::Texture, w: &bsr_engine::ext::TextureWrite) -> Option<Result<(), String>> {
        let (Some(queue), Some(target)) = (queue.as_webgpu(), texture.as_webgpu()) else { return None };
        let queue: &JsValue = queue.as_ref();
        let write: js_sys::Function = js_sys::Reflect::get(queue, &JsValue::from_str("writeTexture")).ok()?.dyn_into().ok()?;
        let set = |o: &js_sys::Object, k: &str, v: &JsValue| {
            let _ = js_sys::Reflect::set(o, &JsValue::from_str(k), v);
        };
        let xyz = |v: [u32; 3]| js_sys::Array::of3(&JsValue::from(v[0]), &JsValue::from(v[1]), &JsValue::from(v[2].max(1)));
        let dst = js_sys::Object::new();
        set(&dst, "texture", target.as_ref());
        set(&dst, "mipLevel", &JsValue::from(w.mip));
        set(&dst, "origin", &js_sys::Array::of3(&JsValue::from(w.origin[0]), &JsValue::from(w.origin[1]), &JsValue::from(w.origin[2])));
        let layout = js_sys::Object::new();
        set(&layout, "offset", &JsValue::from(0));
        set(&layout, "bytesPerRow", &JsValue::from(w.bytes_per_row));
        set(&layout, "rowsPerImage", &JsValue::from(w.size[1]));
        let data = self.0.subarray(w.at as u32, (w.at + w.len) as u32);
        Some(write.call4(queue, &dst, &data, &layout, &xyz(w.size)).map(|_| ()).map_err(|e| match e.dyn_ref::<js_sys::Error>() {
            Some(err) => String::from(err.message()),
            None => format!("{e:?}"),
        }))
    }
}

#[wasm_bindgen]
pub struct Player {
    core: bsr_player::Player,
    surface: Option<wgpu::Surface<'static>>,
    config: wgpu::SurfaceConfiguration,
    /// The GPUDevice [`bsr_present_pump`] submits on: Firefox on Windows only.
    pump: Option<JsValue>,
}

// Surface/device setup shared by the standalone player and the compositor. A compositor host needs no unused
// player/renderer of its own: only its visible replay children allocate rendering state.
struct CanvasHost {
    gpu: Gpu,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    pump: Option<JsValue>,
}

async fn create_canvas(canvas: HtmlCanvasElement, default_limits: bool, fast_canvas: bool) -> Result<CanvasHost, JsValue> {
    install_panic_hook();
    let width = canvas.width().max(1);
    let height = canvas.height().max(1);
    let instance = gpu::instance();
    let surface = instance
        .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
        .map_err(|e| JsValue::from_str(&gpu::GpuError::Surface(e.to_string()).to_string()))?;
    let limits = if default_limits { gpu::LimitsChoice::SpecDefault } else { gpu::LimitsChoice::Adapter };
    let gpu = Gpu::with_limits(instance, Some(&surface), limits).await.map_err(|e| JsValue::from_str(&e.to_string()))?;
    // uncaptured errors (e.g. out of memory at a large canvas) and the device loss reach the page through
    // [`Player::gpu_status`] and the console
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
        web_sys::console::error_1(&JsValue::from_str(&format!("WebGPU device lost: {reason:?} {msg}")));
        if let Ok(mut s) = bsr_player::GPU_STATUS.lock() {
            *s = format!("lost: {reason:?} {msg}");
        }
    });
    let caps = surface.get_capabilities(&gpu.adapter);
    // 8-bit, written sRGB-encoded like the game's LDR target
    let firefox_rgba = !fast_canvas && firefox_windows() && caps.formats.contains(&wgpu::TextureFormat::Rgba8Unorm);
    let format = if firefox_rgba { wgpu::TextureFormat::Rgba8Unorm } else { caps.formats[0] };
    let pump = if firefox_rgba { gpu.device.as_webgpu().map(|d| JsValue::from(d.clone())) } else { None };
    let view_format = format.add_srgb_suffix();
    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        width,
        height,
        present_mode: wgpu::PresentMode::Fifo,
        desired_maximum_frame_latency: 2,
        // the frame's alpha is the game's bloom mask, not coverage: the canvas is opaque
        alpha_mode: if caps.alpha_modes.contains(&wgpu::CompositeAlphaMode::Opaque) { wgpu::CompositeAlphaMode::Opaque } else { caps.alpha_modes[0] },
        view_formats: vec![view_format],
        color_space: wgpu::SurfaceColorSpace::Auto,
    };
    surface.configure(&gpu.device, &config);
    Ok(CanvasHost { gpu, surface, config, pump })
}

#[wasm_bindgen]
impl Player {
    /// Creates the player on a canvas. Rejects when the browser has no WebGPU. `default_limits`: the WebGPU spec's
    /// default limits instead of the adapter's (a test switch). The canvas takes the browser's preferred format, except in
    /// Firefox on Windows: rgba8unorm with the present pump unless `fast_canvas` ([`firefox_windows`]).
    pub async fn create(canvas: HtmlCanvasElement, default_limits: bool, fast_canvas: bool) -> Result<Player, JsValue> {
        let CanvasHost { gpu, surface, config, pump } = create_canvas(canvas, default_limits, fast_canvas).await?;
        let view_format = config.format.add_srgb_suffix();
        let core = bsr_player::Player::new(gpu, view_format, bsr_player::Hooks { now_ms, random, warn });
        Ok(Player { core, surface: Some(surface), config, pump })
    }

    /// Comparison modes (?bench, ?t=, ?gameSettings=1): true fixes the randoms the game draws per run and per frame (the
    /// per-frame IRandom at the pcref harness's 0.25, the particle systems' per-run seed from the next environment load),
    /// so one URL loaded twice draws the same frame. False (the default) keeps them random as in the game.
    pub fn set_comparison(&mut self, on: bool) {
        self.core.set_comparison(on)
    }

    /// The held comparison frame (?t=) as a pcref capture's freeze shows it: BeatLeader pauses the song at the capture,
    /// so the frame crossing the held time reads zero samples, then `frozen` frames run at timeScale 0 before the shot
    /// (61 for the first pose); the spectrogram and AudioLink see those paused frames. None (the default): normal play.
    pub fn set_capture_freeze(&mut self, frozen: Option<u32>) {
        self.core.set_capture_freeze(frozen)
    }

    /// The environment's draw lists replayed from render bundles (true) or encoded on the passes every frame (false).
    pub fn set_draw_bundles(&mut self, on: bool) {
        self.core.set_draw_bundles(on)
    }

    /// The setup steps of the last load (and jump distance changes) in order: JSON [[step, ms], ...].
    pub fn load_profile(&self) -> String {
        self.core.load_profile()
    }

    /// The song's channel 0 for the spectrogram bands: `complete` = the decode at FMOD's mixer rate (44.1 kHz, what
    /// GetSpectrumData reads), else a playback decode standing in for it; empty = no song. `right`: channel 1 (absent for
    /// a mono song) for AudioLink, passed and kept only when [`Player::audio_link_wanted`].
    pub fn set_song_pcm(&mut self, pcm: Vec<f32>, rate: f32, complete: bool, right: Option<Vec<f32>>) {
        self.core.set_song_pcm(pcm, rate, complete, right)
    }

    /// Channel 0 of a streamed song's playback decode from sample `from` on, standing in until the mixer-rate decode.
    pub fn append_song_pcm(&mut self, pcm: &[f32], rate: f32, from: u32) {
        self.core.append_song_pcm(pcm, rate, from)
    }

    /// Whether the played difficulty requires the AudioLink mod (the session's, else the incoming map's, so a song decoded
    /// before the session counts): the page then hands the song's channel 1 to [`Player::set_song_pcm`].
    pub fn audio_link_wanted(&self) -> bool {
        self.core.audio_link_wanted()
    }

    /// Diagnostics: AudioLink's state: JSON {wanted, session, reads (a Vivify program reads `_AudioTexture`),
    /// pcm: [[ms, samples, rate, complete, channel 1 samples kept], ...] (while required), whole (channel 0's samples and rate once
    /// whole), right (channel 1's samples kept), analysis: {frames, prefix, computed, dfts, heapMB, shown, exact (at
    /// the last frame's time)}, times: {made, shown, exact} (performance.now ms), cost: {frames, bgMs, texMs, lastBg,
    /// lastTex, maxBg, maxTex, bgDfts, texDfts}}.
    pub fn audio_link_state(&self) -> String {
        self.core.audio_link_state()
    }

    /// Diagnostics: starts a readback of the AudioLink texture as the programs read it (call between frames); false
    /// without it. [`Player::audio_link_texels`] returns it once mapped.
    pub fn audio_link_read_start(&mut self) -> bool {
        self.core.audio_link_read_start()
    }

    /// Diagnostics: the readback's texels, 128 x 64 RGBA f32 (row 0 first); empty while on its way or without one.
    pub fn audio_link_texels(&mut self) -> Vec<f32> {
        self.core.audio_link_texels()
    }

    /// The score at the last frame: [score, max possible score, multiplier, multiplier progress 0..1, combo, max combo,
    /// mistakes, accuracy 0..1, energy 0..1, full-combo accuracy 0..1]; empty without a session.
    pub fn score_hud(&self) -> Vec<f32> {
        self.core.score_hud()
    }

    /// The session's timeline over the frames so far (the accuracy graph and markers): JSON
    /// {accuracy: [[note time, accuracy 0..1 after it], ...], markers: [{type, time, accuracy, ...}], frames} with
    /// marker types miss, badCut, bomb (a hit), wall (+ duration: the head's stay in it), pause (+ duration, s), start
    /// (a practice start), fail (the recorded fail, else where the energy reached 0) and maxStreak (+ count: the longest
    /// run of 115 cuts, at its first note). It grows while frames arrive (`frames`: how many it covers).
    pub fn timeline(&self) -> String {
        self.core.timeline()
    }

    /// The spectrogram bands of the last frame (diagnostics).
    pub fn spectrum(&self) -> Vec<f32> {
        self.core.spectrum()
    }

    /// The viewer's drawing options (settings keys): `no_jumps` = disableJumps, `modifier_visuals` =
    /// showNoteModifierVisuals, `smoothing_ms` = movementSmoothing, `saber_offset` = saberOffset (m), `tricks` =
    /// showTreecks, `highlight_errors` / `highlight_perfect` = highlightErrors / highlight115s. From the next frame;
    /// the saber trails take a new smoothing / offset / tricks at once. They stay for the next sessions.
    #[allow(clippy::too_many_arguments)]
    pub fn set_view(&mut self, no_jumps: bool, modifier_visuals: bool, smoothing_ms: f32, saber_offset: f32, tricks: bool, highlight_errors: bool, highlight_perfect: bool) {
        self.core.set_view(no_jumps, modifier_visuals, smoothing_ms, saber_offset, tricks, highlight_errors, highlight_perfect)
    }

    /// The viewer's colors, JSON {saberA, saberB, light0, light1, back0, back1, walls, bombs} of `#rrggbb` or null (the
    /// map's). The object colors change at once; the light show is set up again in slices (the current one plays until
    /// it is ready).
    pub fn set_colors(&mut self, json: &str) -> Result<(), JsValue> {
        self.core.set_colors(json).map_err(js)
    }

    /// Starts an extension module (bsr-ext) by its call function (web/ext.js); null stops it. Its name; an error when
    /// it was refused.
    pub fn set_extension(&mut self, call: Option<js_sys::Function>) -> Result<String, JsValue> {
        let bridge = call.map(|f| Box::new(JsBridge(f)) as Box<dyn bsr_engine::ext::ExtBridge>);
        self.core.set_ext(bridge).map_err(|e| JsValue::from_str(&e))
    }

    /// A preset file for the extension module under `key` (the presets portal's file id), sent once however many slots
    /// equip it (web/ext.js loadSetup).
    pub fn extension_asset(&mut self, key: u32, name: &str, data: &[u8]) {
        self.core.ext_asset(key, name, data)
    }

    /// No slot equips the asset under `key` any more.
    pub fn extension_drop_asset(&mut self, key: u32) {
        self.core.ext_drop_asset(key)
    }

    /// A slot of ReeSabers' equipped lists takes the asset under `key`: `category` 0 sabers, 1 controllers, 2 menu,
    /// 3 platform, 4 headset, 5 notes, 6 bombs; `hand` 0 left / color A, 1 right / color B (0 for platform, headset,
    /// bombs); `index` the group's place, 0 to 3; `settings` a SetupDocument group as JSON (colorSettings, tweaks,
    /// ignoreSmoothing, visibility). An error for JSON it can't read.
    pub fn extension_equip(&mut self, category: u8, hand: u8, index: u8, key: u32, settings: &str) -> Result<(), JsValue> {
        self.core.ext_equip(category, hand, index, key, settings).map_err(|e| JsValue::from_str(&e))
    }

    /// New settings for an equipped slot (as [`Player::extension_equip`]), its preset kept.
    pub fn extension_settings(&mut self, category: u8, hand: u8, index: u8, settings: &str) -> Result<(), JsValue> {
        self.core.ext_settings(category, hand, index, settings).map_err(|e| JsValue::from_str(&e))
    }

    /// The slot empty.
    pub fn extension_unequip(&mut self, category: u8, hand: u8, index: u8) {
        self.core.ext_unequip(category, hand, index)
    }

    /// The extension module (JSON {name, failed, errors, building, built}), null without one.
    pub fn extension_status(&self) -> String {
        self.core.ext_status()
    }

    /// No extension module, or its pipelines are all built (it draws).
    pub fn extension_ready(&self) -> bool {
        self.core.ext_ready()
    }

    /// The viewer's switches: `debris` = !reducedDebris, `saber_width` = saberWidth / 100, `game_trail`: trailType
    /// "bright" (the game's trail; the other styles: [`Player::set_trail_style`]).
    pub fn set_switches(&mut self, debris: bool, saber_width: f32, game_trail: bool) {
        self.core.set_switches(debris, saber_width, game_trail)
    }

    /// The Notes tab's look (a viewer feature): `scale` = noteScale / 100 (notes, bombs and their debris; 1 = the
    /// game's), the highlight style of highlightErrors / highlight115s: `outline_width` (units of 6 mm in the world),
    /// `gradient_speed` (cycles per second, 0 still), `outline_glow` (the outline in the bloom) and `paints`: 9 × 25
    /// floats, per category (miss, bad cut, 115) its outline, arrow / dot and tint paint as [stop count (0 = off), then
    /// 8 × rgb (C# gamma)].
    pub fn set_note_style(&mut self, scale: f32, outline_width: f32, gradient_speed: f32, outline_glow: bool, paints: &[f32]) {
        self.core.set_note_style(scale, outline_width, gradient_speed, outline_glow, paints)
    }

    /// The viewer's options of the game's trail: `length` = gameTrailLength (frames at 60 FPS; 24 = the game's
    /// _trailDuration 0.4 s) and `cover` = trailWidth / 100 (the part of the blade it spans from the tip; 1 = the game's).
    pub fn set_game_trail(&mut self, length: f32, cover: f32) {
        self.core.set_game_trail(length, cover)
    }

    /// The game's options a replay viewer applies: `hide_spawn_effect` (hideNoteSpawnEffect), `arc_intensity`
    /// (arcVisibility: None 0 / Low 0.5 / Standard 1 / High 1.5), `trail_intensity` (saberTrailIntensity), `smoke` /
    /// `screen_displacement` (QualitySettings smokeGraphics / screenDisplacementEffects; the note-cut shockwave sits under
    /// a screenDisplacement activator), `shockwaves` (maxShockwaveParticles > 0), `mirror` (0 Off, 1 Medium, 2 High) and
    /// `bloom` (false: NoPostProcessMainEffectSO). A smoke / screen displacement / mirror / bloom change sets the light
    /// show up again in slices. (false, 1, 0.5, true, true, true, 2, true) = the pcref harness's settings.
    #[allow(clippy::too_many_arguments)]
    pub fn set_game_options(&mut self, hide_spawn_effect: bool, arc_intensity: f32, trail_intensity: f32, smoke: bool, screen_displacement: bool, shockwaves: bool, mirror: u32, bloom: bool) {
        self.core.set_game_options(hide_spawn_effect, arc_intensity, trail_intensity, smoke, screen_displacement, shockwaves, mirror, bloom)
    }

    /// The environment and its lights only: no notes, bombs, walls, arcs, sabers, trails, debris, spawn flashes,
    /// shockwaves, HUD or flying scores.
    pub fn set_environment_only(&mut self, on: bool) {
        self.core.set_environment_only(on)
    }

    /// QualitySettings.antiAliasing: 0 Off or 4 (the sample counts WebGPU draws). A change recreates the main-pass
    /// pipelines.
    pub fn set_anti_aliasing(&mut self, level: u32) {
        self.core.set_anti_aliasing(level)
    }

    /// EnvironmentEffectsFilterPreset for every difficulty (the game keeps one for Expert+ and one for the rest): 0 All
    /// effects, 1 Strobe filter, 2 No effects (the game's No effects load: the environment's default lightshow, else the
    /// default events).
    pub fn set_effects_filter(&mut self, preset: u32) {
        self.core.set_effects_filter(preset)
    }

    /// Chroma's player settings: Disable Chroma Events, Disable Environment Enhancements, Disable Note Coloring; they stay
    /// for the next sessions. Chroma turning on or off sets the level up again as a load does and the light show in
    /// slices; Disable Environment Enhancements sets the light show up again in slices; Disable Note Coloring takes
    /// effect at once.
    pub fn set_chroma(&mut self, events_disabled: bool, environment_disabled: bool, note_colors_disabled: bool) {
        self.core.set_chroma(events_disabled, environment_disabled, note_colors_disabled)
    }

    /// Chroma on the played difficulty (Heck's ModuleManager input: the info's requirements / suggestions of it):
    /// JSON {required, suggested, legacy ("Chroma Lighting Events"), active (Chroma runs under the current settings)},
    /// "null" before the info (or without the difficulty).
    pub fn map_chroma_capability(&self) -> String {
        self.core.map_chroma_capability()
    }

    /// The environment parts hidden, per environment: JSON {"<pack name>": [part keys]}; a change of the loaded
    /// environment's sets the light show up again.
    pub fn set_env_parts(&mut self, hidden: &str) {
        self.core.set_env_parts(hidden)
    }

    /// The loaded environment's parts: JSON [{key, name, group: "lights" | "objects" | "atmosphere", count}] ("[]" before
    /// an environment; "Chroma objects" joins once a Chroma show with geometry is bound).
    pub fn env_parts(&self) -> String {
        self.core.env_parts()
    }

    /// Orthographic side view `index` (0 Back, 1 Right, 2 Top) and its pan (metres along the view's own right and up).
    pub fn set_side_view(&mut self, index: u32, enabled: bool, frustum: f32, far: f32, pan_x: f32, pan_y: f32) {
        self.core.set_side_view(index, enabled, frustum, far, pan_x, pan_y)
    }

    /// The side view shown fullscreen (0 Back, 1 Right, 2 Top), -1 = the main view. Drawn only while that view is
    /// enabled.
    pub fn set_side_view_fullscreen(&mut self, index: i32) {
        self.core.set_side_view_fullscreen(index)
    }

    /// trailType's overlay styles (1 dim, 2 time dependence, 3 slim; 0 none) with trailLength (frames at 60 FPS) and
    /// goodTdColor / badTdColor (rgb 0..1); the game's trail is [`Player::set_switches`]. `cover` = trailWidth / 100, `tip`
    /// = tipTrail (a thin ribbon along the tip's path over any type; without a style its strips are `length` long).
    pub fn set_trail_style(&mut self, kind: u32, length: f32, good: &[f32], bad: &[f32], cover: f32, tip: bool) {
        self.core.set_trail_style(kind, length, good, bad, cover, tip)
    }

    /// showHitboxes, showSaberAxes, headsetOpacity / 100, showEyeTracking and eyeTrackingSmoothing (ms).
    pub fn set_debug_views(&mut self, hitboxes: bool, axes: bool, headset: f32, gaze: bool, gaze_smoothing_ms: f32) {
        self.core.set_debug_views(hitboxes, axes, headset, gaze, gaze_smoothing_ms)
    }

    /// The headset model (quest.obj text).
    pub fn set_headset_model(&mut self, obj: &str) {
        self.core.set_headset_model(obj)
    }

    pub fn has_eye_tracking(&mut self) -> bool {
        self.core.has_eye_tracking()
    }

    /// Whether the replay has ReeSabers trick data.
    pub fn has_tricks(&self) -> bool {
        self.core.has_tricks()
    }

    /// The HUD font atlas: the Teko-Bold MSDF PNG's RGBA pixels.
    pub fn set_hud_atlas(&mut self, width: u32, height: u32, rgba: Vec<u8>) {
        self.core.set_hud_atlas(width, height, rgba)
    }

    /// The in-world HUD's quads (bsr_engine::overlay::HudQuad, 28 floats each: origin + kind, u + opacity, v, uv, color,
    /// color2, params; world space). Empty = no HUD.
    pub fn set_hud(&mut self, quads: &[f32]) {
        self.core.set_hud(quads)
    }

    /// The flying score / bad-cut / miss effects (bsr_game::hit_scores) whose event frame lies in `[time - window,
    /// time]`, [`HIT_SCORE_RECORD`] floats each: kind (0 good cut, 1 bad cut, 2 miss, 3
    /// bomb hit), gameplay (0 note, 1 chain head, 2 chain link, 3 bomb), event index, presented at, animation start
    /// (song s), position xyz (world), world rotation xyzw, before / center / after-cut score at `time`, the after-cut
    /// score when presented, the final after-cut score, finished at `time` (0 / 1), finished when presented, the note
    /// score definition (max center, min / max before, min / max after, fixed), cut normal xyz, the note's position at
    /// the cut xyz, cut point xyz, saber type ok, direction ok, speed ok, cut too soon, color type (0 A, 1 B, -1 none),
    /// note time, finish time, late (no bad-cut effect), its HitScoreVisualizer picker turn, the event frame, the JS
    /// player's miss frame and position xyz; then the replay's time scale as the last value. Empty without a session.
    pub fn hit_scores(&mut self, time: f32, window: f32) -> Vec<f32> {
        self.core.hit_scores(time, window)
    }

    /// The environment's EnvironmentSizeData.floorType (FlyingScoreSpawner: CloseTo0 = AboveGround): 1 CloseTo0, 0
    /// NoFloor, -1 no environment loaded.
    pub fn floor_type(&self) -> i32 {
        self.core.floor_type()
    }

    /// The flying scores' quads (bsr_engine::overlay::HudQuad, 28 floats each, world space), drawn this frame and the
    /// next until replaced; empty = none.
    pub fn set_hit_score_quads(&mut self, quads: &[f32]) {
        self.core.set_hit_score_quads(quads)
    }

    /// The jump the next [`Player::start`] sets the level up with: `kind` 0 = the replay's (the default), 3 with a
    /// distance in metres = ?jd=.
    pub fn set_start_jump(&mut self, kind: u32, value: f32) {
        self.core.set_start_jump(kind, value)
    }

    /// The session's jump (the JD slider: a fixed half jump duration JD / (2 · base NJS); the game's Dynamic / Static
    /// note jump options). The level is set up again with it; the song time stays.
    pub fn set_jump(&mut self, kind: u32, value: f32) {
        self.core.set_jump(kind, value)
    }

    /// The JD slider's values: [the jump distance at `time` (NJS events move it), the map's default, the replay's
    /// recorded one (0 when not over 5: not used), 1 when the map has NJS events else 0, the override (0: none)]; empty
    /// without a session.
    pub fn jump_info(&self, time: f32) -> Vec<f32> {
        self.core.jump_info(time)
    }

    /// The game's cut sounds (NoteCutSoundEffectManager), sorted by time, 6 floats each: [note time, colour (0 left /
    /// 1 right), short set (0 / 1), volume multiplier, replay result (0 none, 1 good cut, 2 bad cut, 3 miss), the song
    /// time BeatLeader's replayer delivers the cut (infinity: none)].
    pub fn cut_sounds(&self) -> Vec<f32> {
        self.core.cut_sounds()
    }

    /// The before-cut volume of each cut sound per replay frame (relative to a good cut's level), in cut_sounds()' order:
    /// per sound [n, then n x (song time, volume)].
    pub fn cut_sound_envelopes(&self) -> Vec<f32> {
        self.core.cut_sound_envelopes()
    }

    /// The song times of the viewer's hit sounds, sorted: `real` = when the replay's good and bad cuts of notes and chain
    /// heads are delivered, else every color note's and chain head's time (no fakes).
    pub fn hit_times(&self, real: bool) -> Vec<f32> {
        self.core.hit_times(real)
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        // never past the device's texture size (the page clamps first)
        let max = self.core.gpu().device.limits().max_texture_dimension_2d.max(1);
        let (width, height) = (width.min(max), height.min(max));
        if width == 0 || height == 0 || (width == self.config.width && height == self.config.height) {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        if let Some(surface) = &self.surface { surface.configure(&self.core.gpu().device, &self.config); }
    }

    /// The device's largest 2D texture size (the canvas's limit).
    pub fn max_texture_size(&self) -> u32 {
        self.core.max_texture_size()
    }

    /// The WebGPU device's state: "" fine, "error: <message>" an uncaptured error since the last call (e.g. an
    /// allocation that ran out of memory; cleared by the call), "lost: <reason> <message>" the device is gone (kept).
    pub fn gpu_status(&self) -> String {
        self.core.gpu_status()
    }

    pub fn frame(&mut self, time: f64) -> Result<(), JsValue> {
        let (width, height) = (self.config.width, self.config.height);
        if !self.core.prepare(time, width, height).map_err(js)? {
            // an environment loading or a Vivify pipeline hold: the canvas keeps its last frame
            return Ok(());
        }
        let surface = self.surface.as_ref().ok_or_else(|| JsValue::from_str("compositor players are rendered by their host"))?;
        let frame = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                surface.configure(&self.core.gpu().device, &self.config);
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => return Ok(()),
            wgpu::CurrentSurfaceTexture::Validation => return Err(JsValue::from_str("surface texture validation error")),
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(self.core.renderer().format),
            ..Default::default()
        });
        self.core.render(&view, width, height, time);
        self.core.gpu().queue.present(frame);
        if let Some(device) = &self.pump {
            bsr_present_pump(device, PRESENT_PUMP_MS, PRESENT_PUMP_CAP_MS);
        }
        self.core.finish_frame();
        Ok(())
    }

    /// Frame cost split: true starts summing (and clears), false stops. [`Player::frame_profile`] reads it.
    pub fn set_profile(&mut self, on: bool) {
        self.core.set_profile(on)
    }

    /// Mean ms per frame since [`Player::set_profile`]: JSON {frames, flush, game, lights (the light show), tracks
    /// (Chroma's track-driven environment objects), applyLights, objects, render (surface texture, encode, submit,
    /// present)}.
    pub fn frame_profile(&self) -> String {
        self.core.frame_profile()
    }

    pub fn adapter_info(&self) -> String {
        self.core.adapter_info()
    }

    /// The browser's GPUDevice (null natively): the page watches its `lost` promise to stop calling into the player at
    /// once.
    pub fn gpu_device(&self) -> JsValue {
        self.core.gpu().device.as_webgpu().map_or(JsValue::NULL, |d| JsValue::from(d.clone()))
    }

    /// The device's limits the player's layouts depend on (JSON): per shader stage sampled textures, samplers, storage
    /// buffers, uniform buffers, storage textures; bind groups, inter-stage variables, color attachment bytes per sample,
    /// the largest 2D texture, buffer and storage binding.
    pub fn device_limits(&self) -> String {
        self.core.device_limits()
    }

    /// The camera that renders: 0 = the free camera ([`Player::set_free_camera`]), 1 = the first-person camera
    /// ([`Player::set_fpv`]), 2 = the recorded head pose as it is (comparisons).
    pub fn set_camera_mode(&mut self, mode: u32) {
        self.core.set_camera_mode(mode)
    }

    /// The first-person camera's settings (cameraZPosition m, cameraXRotation °, position / rotation smoothing,
    /// forceForwardLookDirection, fov °) and cameraUprightTilt ° (with Force look upright: the tilt after levelling).
    #[allow(clippy::too_many_arguments)]
    pub fn set_fpv(&mut self, z_offset: f32, x_rotation: f32, position_smoothing: f32, rotation_smoothing: f32, force_upright: bool, fov: f32, upright_tilt: f32) {
        self.core.set_fpv(z_offset, x_rotation, position_smoothing, rotation_smoothing, force_upright, fov, upright_tilt)
    }

    /// The song's length in seconds once the page has decoded it: the FireEffects' last continuous segment ends there
    /// (maps whose info has no songDuration).
    pub fn set_song_length(&mut self, seconds: f32) {
        self.core.set_song_length(seconds)
    }

    /// The first-person camera jumps to its target on the next frame (after a seek).
    pub fn snap_camera(&mut self) {
        self.core.snap_camera()
    }

    /// The camera of the last frame: [x, y, z, qx, qy, qz, qw, vertical fov °] (Unity space), then the HUD's yaw (°,
    /// EnvironmentSpawnRotation's angle on 90 / 360 levels, else 0).
    pub fn camera_state(&self) -> Vec<f32> {
        self.core.camera_state()
    }

    /// The played difficulty's first and last object times (notes, and walls other than the one-wide ones in the outer
    /// lanes: the intro skip's); empty without a session.
    pub fn object_span(&self) -> Vec<f32> {
        self.core.object_span()
    }

    pub fn time_to_beat(&self, time: f32) -> f32 {
        self.core.time_to_beat(time)
    }

    pub fn beat_to_time(&self, beat: f32) -> f32 {
        self.core.beat_to_time(beat)
    }

    /// The recorded fps of the replay frame at song time `time` (0 without frames).
    pub fn replay_fps(&self, time: f32) -> u32 {
        self.core.replay_fps(time)
    }

    /// "Interpolate replay frames" off: the song time to draw the scene at for `time`, the recorded frame at or before
    /// it, held until the next one; `time` before the first frame or without a session.
    pub fn frame_time(&self, time: f64) -> f64 {
        self.core.frame_time(time)
    }

    /// The map's cover image file (a zip's entry or a map folder file the page passed), when it has arrived.
    pub fn map_cover(&self) -> Option<Vec<u8>> {
        self.core.map_cover()
    }

    /// The map's cover image file name (its info.dat's), once the info is in; empty when it names none.
    pub fn map_cover_name(&self) -> String {
        self.core.map_cover_name()
    }

    /// The environment's video screen (pyro's VideoProjectionEffect): 0 = none (or no session / environment yet), 1 = it
    /// shows the map's cover (no event of the screen's `_videoEventType`: [`Player::set_video_cover`]), 2 = an event would
    /// pick a clip (not drawn: the screen stays empty).
    pub fn video_screen(&self) -> u32 {
        self.core.video_screen()
    }

    /// The map's cover on the environment's video screen: the image file's RGBA8 pixels as stored (rows top first, no
    /// colour conversion, no premultiply), its width and height; empty `rgba` clears it (the material's own state). Call
    /// once the environment is loaded; it stays with that environment until set again.
    pub fn set_video_cover(&mut self, rgba: &[u8], width: u32, height: u32) {
        self.core.set_video_cover(rgba, width, height)
    }

    /// Cinema / BeatSaberTheater's video screen: JSON {position: [x, y, z],
    /// rotation: [x, y, z] (Unity euler degrees), width, height, curvature: degrees | null (automatic), subsurfaces: n |
    /// null, curveY, vignette: [elliptical, radius, softness], body, cc: {brightness, contrast, saturation, hue, exposure,
    /// gamma} | null, additional: [[position, rotation, scale]...] (the config's additionalScreens)}, or empty: none. The
    /// engine draws every screen from the frames the page draws ([`Player::cinema_video_texture`]) or the still
    /// ([`Player::set_cinema_still`]).
    pub fn set_cinema_screen(&mut self, json: &str) -> Result<(), JsValue> {
        self.core.set_cinema_screen(json).map_err(js)
    }

    /// Cinema's video texture for a frame of `width` x `height` (every screen is drawn from it): the GPUTexture
    /// (rgba8unorm-srgb with an rgba8unorm view format the page draws the video's external texture into, before
    /// [`Player::frame`] on the same queue), made anew for another size or after the screens' GPU state was; null before
    /// a screen's first prepared frame. The page asks for it every time it draws (never a destroyed one).
    pub fn cinema_video_texture(&mut self, width: u32, height: u32) -> JsValue {
        if width == 0 || height == 0 {
            return JsValue::NULL;
        }
        let (gpu, renderer) = self.core.parts_mut();
        match renderer.cinema.video_texture(&gpu.device, width, height).and_then(|t| t.as_webgpu()) {
            Some(t) => AsRef::<JsValue>::as_ref(t).clone(),
            None => JsValue::NULL,
        }
    }

    /// The GPUDevice the engine renders with (the page draws the video's frames on it), or null.
    pub fn cinema_gpu_device(&self) -> JsValue {
        self.gpu_device()
    }

    /// The page drew a frame of the current video into [`Player::cinema_video_texture`] (true), or none of it yet (false:
    /// a new source, a failed one).
    pub fn set_cinema_video_ready(&mut self, ready: bool) {
        self.core.set_cinema_video_ready(ready)
    }

    /// Cinema's still (the screens before the video's first frame and while it cannot load): `source` an ImageBitmap of
    /// the video's thumbnail cropped to the screen's aspect, `width` x `height`; null: none. Returns the browser's error
    /// message when it refuses the copy, or "not ready" before the screens' first frame (the page tries again).
    pub fn set_cinema_still(&mut self, source: JsValue, width: u32, height: u32) -> Option<String> {
        let (gpu, renderer) = self.core.parts_mut();
        if source.is_null() || source.is_undefined() || width == 0 || height == 0 {
            renderer.cinema.clear_still();
            return None;
        }
        let Some(texture) = renderer.cinema.still_texture(&gpu.device, width, height) else { return Some("not ready".into()) };
        let err = copy_external_image(&gpu.queue, texture, &source, width, height, false);
        if err.is_none() {
            renderer.cinema.still_ready = true;
        }
        err
    }

    /// The thumbnail is in the engine's texture (false again after the screens' GPU state was made anew: the page copies
    /// it again).
    pub fn cinema_still_ready(&self) -> bool {
        self.core.cinema_still_ready()
    }

    /// The screens are drawn from the still (true) or from the video's frames (false).
    pub fn set_cinema_still_shown(&mut self, on: bool) {
        self.core.set_cinema_still_shown(on)
    }

    /// The Cinema screen's brightness (the mod's 0.92 x its fades), 0..1: the screen's colour (linearized as
    /// Material.color does); 0 draws no screen, the body shows at full brightness.
    pub fn set_cinema_brightness(&mut self, brightness: f32) {
        self.core.set_cinema_brightness(brightness)
    }

    /// Cinema / BeatSaberTheater's environment modifications: JSON {defaults: bool,
    /// environment: [EnvironmentModification...]}, or empty: none. A change sets the session's light show up again.
    pub fn set_cinema_env(&mut self, json: &str) -> Result<(), JsValue> {
        self.core.set_cinema_env(json).map_err(js)
    }

    /// A map file by its name next to the info (a zip's entry or a local folder file the page passed: Cinema's
    /// cinema-video.json / theater-video.json), once it has arrived; None when the map has none.
    pub fn map_extra_file(&self, name: &str) -> Option<Vec<u8>> {
        self.core.map_extra_file(name)
    }

    /// Cinema / BeatSaberTheater's capability ("Cinema" / "Theater", any case) among the difficulties' requirements and
    /// suggestions: JSON {any, played}; "null" before the info.
    pub fn map_cinema_capability(&self) -> String {
        self.core.map_cinema_capability()
    }

    /// Heck's SettingsSetter request of the played difficulty: its info custom data's `_settings`, raw. JSON {difficulty
    /// (the info's name), settings (null without one)}, "null" before the info or without the difficulty.
    pub fn map_settings(&self) -> String {
        self.core.map_settings()
    }

    /// What the attached light show's Cinema modifications did: JSON {moved, toggled, skipped: [...], touched: [...]}, or
    /// "null" without them.
    pub fn cinema_env_status(&self) -> String {
        self.core.cinema_env_status()
    }

    /// The free camera (Unity space): position, yaw and pitch in degrees (Euler (pitch, yaw, 0): positive pitch looks
    /// down), vertical field of view in degrees.
    pub fn set_free_camera(&mut self, x: f32, y: f32, z: f32, yaw: f32, pitch: f32, fov: f32) {
        self.core.set_free_camera(x, y, z, yaw, pitch, fov)
    }

    /// The camera now: [x, y, z, yaw, pitch, fov] (yaw / pitch of its forward axis, degrees).
    pub fn camera_pose(&self) -> Vec<f32> {
        self.core.camera_pose()
    }

    /// Starts a new replay: drops the session and everything received. `mode` / `difficulty`: the played
    /// characteristic and difficulty when known before the replay's info (a BeatLeader score), else empty.
    pub fn reset(&mut self, mode: &str, difficulty: &str) {
        self.core.reset(mode, difficulty)
    }

    /// Another replay, or the map preview, on the map the player has: the session and the replay go, the map's files,
    /// its parsed difficulty, the environment and the Vivify content stay. False unless `mode` / `difficulty` are the
    /// played ones and their files are in.
    pub fn swap_replay(&mut self, mode: &str, difficulty: &str) -> bool {
        self.core.swap_replay(mode, difficulty)
    }

    /// The kept Vivify content is not this replay's (its game version's text): dropped, the request made again for the
    /// page's conversion.
    pub fn vivify_reload(&mut self) {
        self.core.vivify_reload()
    }

    /// The next replay (or the preview) of the same map and difficulty staged beside the session that plays: fed inside
    /// `stage_focus` pairs, set up to the renderer's stages, made the session by `stage_commit`. False unless a session
    /// plays and `mode` / `difficulty` are its own.
    pub fn stage_replay(&mut self, mode: &str, difficulty: &str) -> bool {
        self.core.stage_replay(mode, difficulty)
    }

    /// A fresh load (its own map) staged beside the session that plays (a live stream's next map or menu), fed and
    /// committed as `stage_replay`'s. False unless a session plays and an environment is loaded.
    pub fn stage_load(&mut self, mode: &str, difficulty: &str) -> bool {
        self.core.stage_load(mode, difficulty)
    }

    /// The staged switch's state is the player's for the calls that follow (true), or back (false).
    pub fn stage_focus(&mut self, on: bool) -> bool {
        self.core.stage_focus(on)
    }

    /// The staged switch's level and light show are set up (its commit can run).
    pub fn stage_ready(&self) -> bool {
        self.core.stage_ready()
    }

    /// The staged switch becomes the session: the setup_step JSON, or undefined (not ready).
    pub fn stage_commit(&mut self) -> Result<Option<String>, JsValue> {
        self.core.stage_commit().map_err(js)
    }

    /// The staged switch dropped; the session plays on.
    pub fn stage_cancel(&mut self) {
        self.core.stage_cancel()
    }

    /// The difficulties of the map's Info.dat once it is in (null before): JSON [{characteristic, difficulties:
    /// [{difficulty, rank, label}]}] in the info's order (`label`: _difficultyLabel, else null).
    pub fn map_difficulties(&self) -> String {
        self.core.map_difficulties()
    }

    /// The characteristic and difficulty to play, picked from [`Player::map_difficulties`]; before the session starts.
    pub fn set_played(&mut self, mode: &str, difficulty: &str) {
        self.core.set_played(mode, difficulty)
    }

    /// Begins a map preview session once the played difficulty's files are in: a stand-in player, the level's perfect
    /// cuts (or with `pass_through` its misses); no sabers. False while a file is missing. [`Player::setup_step`] does
    /// the work as for a replay.
    pub fn start_preview(&mut self, pass_through: bool) -> Result<bool, JsValue> {
        self.core.start_preview(pass_through).map_err(js)
    }

    /// A map preview's notes cut perfectly (false, the default) or flying past (true): the results and everything built
    /// from them are set again (the page asks for the hit sounds again). The song time stays.
    pub fn set_preview_pass_through(&mut self, pass_through: bool) {
        self.core.set_preview_pass_through(pass_through)
    }

    /// The session is a map preview: Some(pass-through), else None (a replay).
    pub fn preview_mode(&self) -> Option<bool> {
        self.core.preview_mode()
    }

    /// Begins a map preview session in the game's Zen Mode: no note, bomb, chain or arc; `walls` 0 none (the game's
    /// Zen), 1 the decorative walls only, 2 all (Chroma's Force Zen Mode Walls). False while a file is missing.
    pub fn start_preview_zen(&mut self, walls: u32) -> Result<bool, JsValue> {
        self.core.start_preview_zen(walls).map_err(js)
    }

    /// The map preview is in Zen Mode: its walls' code (0 / 1 / 2), else undefined.
    pub fn preview_zen(&self) -> Option<u32> {
        self.core.preview_zen()
    }

    /// The viewer's object switches, draw-only: the hidden kinds' bits (1 notes, 2 bombs, 4 chains, 8 arcs, 16 walls in
    /// the grid, 32 sabers and their trails, 64 the headset, 128 decorative walls; 0: everything drawn).
    pub fn set_hidden_objects(&mut self, hidden: u32) {
        self.core.set_hidden_objects(hidden)
    }

    pub fn hidden_objects(&self) -> u32 {
        self.core.hidden_objects()
    }

    /// The played difficulty's editor bookmarks: JSON [{beat, time, name, color: [r, g, b, a] | null}] in time order; []
    /// without a session.
    pub fn map_bookmarks(&self) -> String {
        self.core.map_bookmarks()
    }

    /// The played difficulty's BPM regions (a beat step's grid starts at its region): [start beat, start time, bpm, ...];
    /// the start BPM alone as one region at 0 when the map has no changes; empty without a session.
    pub fn bpm_regions(&self) -> Vec<f32> {
        self.core.bpm_regions()
    }

    /// The replay's first bytes. Returns the info + frames layout as JSON, or None when the info does not end within
    /// `bytes`.
    pub fn replay_head(&mut self, bytes: &[u8]) -> Result<Option<String>, JsValue> {
        self.core.replay_head(bytes).map_err(js)
    }

    /// The sections after the frames (bytes from the frames' end: notes, walls, heights, pauses, controller offsets
    /// and, when the range reaches the end of the file, the custom data).
    pub fn replay_tail(&mut self, bytes: &[u8]) -> Result<(), JsValue> {
        self.core.replay_tail(bytes).map_err(js)
    }

    /// The custom data section, fetched after playback started.
    pub fn replay_custom_data(&mut self, bytes: &[u8]) -> Result<(), JsValue> {
        self.core.replay_custom_data(bytes).map_err(js)
    }

    /// The replay's last frame record (92 bytes the page fetched with the tail): its song time is the replay's end.
    pub fn replay_last_frame(&mut self, bytes: &[u8]) {
        self.core.replay_last_frame(bytes)
    }

    /// Frame bytes as they arrive (any chunking, whole 92-byte records in file order). Returns the song time of the
    /// last frame received so far (-1 without frames).
    pub fn replay_frames(&mut self, bytes: &[u8]) -> f64 {
        self.core.replay_frames(bytes)
    }

    /// The frames' range has been read to its end.
    pub fn replay_frames_done(&mut self) {
        self.core.replay_frames_done()
    }

    /// A whole BSOR file (the download-first path and local files). Returns the info JSON.
    pub fn replay_whole(&mut self, bytes: &[u8]) -> Result<String, JsValue> {
        self.core.replay_whole(bytes).map_err(js)
    }

    /// Replay loading progress: JSON {info, tail, framesReceived, frameCount, lastFrameTime, framesComplete, replayEnd};
    /// a live recording's also `live` {pending, applies, lastApplyMs, maxApplyMs, endType}.
    pub fn replay_status(&self) -> String {
        self.core.replay_status()
    }

    /// A live recording's `info` section struct (after its type byte): an open-ended replay. Returns the info JSON.
    pub fn live_info(&mut self, bytes: &[u8]) -> Result<String, JsValue> {
        self.core.live_info(bytes).map_err(js)
    }

    /// A live recording's notes / walls / heights / pauses section (type byte included). Returns the event count.
    pub fn live_events(&mut self, bytes: &[u8]) -> Result<u32, JsValue> {
        self.core.live_events(bytes).map_err(js)
    }

    /// A live recording's `end` section: its final info struct, the end type and the fail time.
    pub fn live_end_info(&mut self, bytes: &[u8], end_type: i32, fail_time: f32) -> Result<(), JsValue> {
        self.core.live_end_info(bytes, end_type, fail_time).map_err(js)
    }

    /// The live events received go into the session when the song time is within `lead` s of the earliest (infinite:
    /// now). True when applied.
    pub fn live_apply(&mut self, time: f64, lead: f32) -> bool {
        self.core.live_apply(time, lead)
    }

    /// The map folder's info.dat (BeatLeader's mirror). Returns JSON {files: [[name, mirror path]...], environment,
    /// songFilename, songDuration, songName, bpm}: the files the played difficulty needs and where the mirror keeps
    /// them (v4 lightshows at `<Characteristic>/<Difficulty>.lightshow.dat`).
    pub fn map_info(&mut self, bytes: &[u8]) -> Result<String, JsValue> {
        self.core.map_info(bytes).map_err(js)
    }

    /// Drops the map files received (the map folder failed: the zip follows).
    pub fn map_reset(&mut self) {
        self.core.map_reset()
    }

    /// The environment scene of the played difficulty once the map's info is in (None before; empty = none named).
    pub fn environment(&self) -> Option<String> {
        self.core.environment()
    }

    /// One file of the map folder, under the name the info gives it.
    pub fn map_file(&mut self, name: &str, bytes: &[u8]) {
        self.core.map_file(name, bytes)
    }

    /// Every map file there is has arrived (a file still missing then is missing).
    pub fn map_files_done(&mut self) {
        self.core.map_files_done()
    }

    /// The next bytes of a map zip: entries inflate as their bytes arrive. Returns how many entries are in.
    pub fn map_zip_push(&mut self, bytes: &[u8]) -> Result<u32, JsValue> {
        self.core.map_zip_push(bytes).map_err(js)
    }

    /// The zip has been read to its end (entries streaming could not read come from the central directory now).
    pub fn map_zip_end(&mut self) -> Result<(), JsValue> {
        self.core.map_zip_end().map_err(js)
    }

    /// A custom model's pack (`kind`: "saber", "note" or "wall"), installed in slices like the Vivify map's.
    pub fn custom_begin(&mut self, kind: &str, bytes: Vec<u8>) -> Result<(), JsValue> { self.core.custom_begin(kind, bytes).map_err(js) }
    pub fn custom_step(&mut self, kind: &str, ms: f64) -> Result<u32, JsValue> { self.core.custom_step(kind, ms).map_err(js) }
    pub fn custom_cancel(&mut self, kind: &str) -> Result<(), JsValue> { self.core.custom_cancel(kind).map_err(js) }
    pub fn custom_clear(&mut self, kind: &str) -> Result<(), JsValue> { self.core.custom_clear(kind).map_err(js) }
    pub fn custom_report(&self, kind: &str) -> Result<String, JsValue> { self.core.custom_report(kind).map_err(js) }

    /// What the session's Vivify needs (JSON; null when the played difficulty does not require Vivify): the converter's
    /// request {prefabs, materials, windows_crc, android_crc} (the lazy module's input with the bundles) and whether the
    /// map's files hold the bundles (`bundles`: {windows, android}).
    pub fn vivify_request(&self) -> String {
        self.core.vivify_request()
    }

    /// The converted pack of the session's Vivify (the lazy module's output, or a stored pack): parsed now, uploaded by
    /// [`Player::vivify_step`] in slices.
    pub fn vivify_begin(&mut self, pack: Vec<u8>) -> Result<(), JsValue> {
        self.core.vivify_begin(pack).map_err(js)
    }

    /// Advances the Vivify load for about `ms` (the pack's tables, textures, meshes, shader modules, draws; then the
    /// pipelines compile asynchronously): 2 once the content draws, 1 while only the compiles are left (the page waits
    /// a frame), 0 with more work to do.
    pub fn vivify_step(&mut self, ms: f64) -> Result<u32, JsValue> {
        self.core.vivify_step(ms).map_err(js)
    }

    /// What the session's Vivify content controls that the viewer's settings would change otherwise (null without Vivify
    /// objects; the map takes precedence): JSON {trails, sabers, notes, settings}: the map sets the saber trails, its own
    /// sabers (the saber width does not apply), its own notes (the Notes tab's size and highlights do not apply);
    /// `settings`: the web settings keys concerned ("notes": the Notes tab's keys).
    pub fn vivify_controlled(&self) -> String {
        self.core.vivify_controlled()
    }

    /// The Vivify content of the session (JSON: {report, log, load, timings}; null when none is drawn).
    pub fn vivify_report(&self) -> String {
        self.core.vivify_report()
    }

    /// The Vivify VideoPlayers of the last frame (JSON [[video, texture, time, playing]]): the page plays each clip
    /// ([`Player::vivify_video_clip`]) at `time` and copies its frame into RenderTexture `texture`
    /// ([`Player::vivify_video_frame`]).
    pub fn vivify_video_frames(&self) -> String {
        self.core.vivify_video_frames()
    }

    /// A Vivify VideoClip's encoded file (WebM / MP4: its container in [`Player::vivify_video_clip_type`]).
    pub fn vivify_video_clip(&self, video: usize) -> Option<Vec<u8>> {
        self.core.vivify_video_clip(video)
    }

    pub fn vivify_video_clip_type(&self, video: usize) -> Option<String> {
        self.core.vivify_video_clip_type(video)
    }

    /// Copies an image source's current picture (`width` x `height`) into a Vivify RenderTexture, rows flipped (Unity's
    /// textures are stored bottom-up); the part both have (a VideoPlayer's scaling to its target is not reproduced).
    /// `source`: the video element where the browser copies one, else an ImageBitmap or a canvas of its frame (Firefox
    /// 160 copies no video element). Returns the browser's error message; None: copied, or no such RenderTexture.
    pub fn vivify_video_frame(&self, texture: usize, source: JsValue, width: u32, height: u32) -> Option<String> {
        let tex = self.core.renderer().vivify.as_ref().and_then(|v| v.video_target(texture))?;
        let (w, h) = (width.min(tex.width()), height.min(tex.height()));
        if w == 0 || h == 0 {
            return None;
        }
        copy_external_image(&self.core.gpu().queue, tex, &source, w, h, true)
    }

    /// A Vivify RenderTexture's GPUTexture (null without it): the page draws an imported external texture of the clip's
    /// video element into it (Firefox: no main-thread copy of the frame).
    pub fn vivify_video_texture(&self, texture: usize) -> JsValue {
        let tex = self.core.renderer().vivify.as_ref().and_then(|v| v.video_target(texture));
        tex.and_then(|t| t.as_webgpu()).map_or(JsValue::NULL, |t| JsValue::from(t.clone()))
    }

    /// The played difficulty is loadable: Ok(true) when every file it needs is in, Ok(false) while one is still
    /// missing, an error when the map cannot play it. The difficulty is parsed once, by the setup.
    pub fn map_ready(&self) -> Result<bool, JsValue> {
        self.core.map_ready().map_err(js)
    }

    /// New bytes of the song entry of a streamed zip (the inflated prefix grows while the zip downloads; the guess
    /// before the info is in is the first audio-looking entry). None when nothing new.
    pub fn song_bytes(&mut self) -> Option<Vec<u8>> {
        self.core.song_bytes()
    }

    /// The song entry is complete (everything [`Player::song_bytes`] gives is the whole file).
    pub fn song_done(&self) -> bool {
        self.core.song_done()
    }

    /// The streamed song turned out to be the wrong entry (the info names another): the page drops what it decoded
    /// and takes [`Player::song_bytes`] from the start. Clears the flag.
    pub fn song_restart(&mut self) -> bool {
        self.core.song_restart()
    }

    /// Begins setting up the session from what has arrived: the info, the tail, the played difficulty's files and at
    /// least two frames. False while something is missing. With frames still arriving, the level is set up for
    /// streaming. [`Player::setup_step`] does the work.
    pub fn start(&mut self) -> Result<bool, JsValue> {
        self.core.start().map_err(js)
    }

    /// Advances the setup [`Player::start`] began for about `ms` milliseconds (at least one step; infinity: to the
    /// end). Returns JSON {environment, songName, duration, ...} once the session is set up, else None.
    pub fn setup_step(&mut self, ms: f64) -> Result<Option<String>, JsValue> {
        self.core.setup_step(ms).map_err(js)
    }

    /// Loads a map zip and a BSOR replay whole and sets the session up in one call. Returns the
    /// [`Player::setup_step`] JSON.
    pub fn load_replay(&mut self, map_zip: &[u8], bsor: &[u8]) -> Result<String, JsValue> {
        self.core.load_replay(map_zip, bsor).map_err(js)
    }

    /// The map's song file whole (for the page's audio decode when it does not stream it).
    pub fn take_song(&mut self) -> Option<Vec<u8>> {
        self.core.take_song()
    }

    /// Loads the objects asset file (note, bomb, wall, arc and saber meshes and textures).
    pub fn load_objects(&mut self, bytes: &[u8]) -> Result<String, JsValue> {
        self.core.load_objects(bytes).map_err(js)
    }

    /// Starts loading a `.bsenv` environment pack that streams in ([`Player::env_push`] its inflated bytes as they
    /// arrive). The environment shown so far stays until the new pack's tables and geometry are in.
    pub fn env_stream_begin(&mut self) {
        self.core.env_stream_begin()
    }

    /// The pack's next bytes. Once its tables and geometry are in (the first few MB: the texel data is the pack's last
    /// and largest section) the scene is begun on them (textures created, the levels in so far written, the page's
    /// `step_env` calls start the pipelines' compiles); later bytes write the texture levels they complete. Returns 0
    /// while the tables are still arriving, 1 once the scene is begun, 2 once every texture level is written.
    pub fn env_push(&mut self, chunk: &[u8]) -> Result<u32, JsValue> {
        self.core.env_push(chunk).map_err(js)
    }

    /// The pack has been read to its end: an error when it was cut short.
    pub fn env_stream_end(&mut self) -> Result<(), JsValue> {
        self.core.env_stream_end().map_err(js)
    }

    /// One loading step (up to `max_pipelines` pipelines, then the session's light show in [`LIGHT_SLICE_MS`] slices);
    /// the stats text once the environment is ready and the light show attached.
    pub fn step_env(&mut self, max_pipelines: u32) -> Result<Option<String>, JsValue> {
        self.core.step_env(max_pipelines).map_err(js)
    }

    /// Loads a `.bsenv` environment pack in one call (and, with a session, its light show); returns its stats as text.
    pub fn load_env(&mut self, bytes: &[u8]) -> Result<String, JsValue> {
        self.core.load_env(bytes).map_err(js)
    }

    /// Session state for the page: JSON {started, framesReceived, framesComplete, lastFrameTime, replayEnd, live notes,
    /// walls and arcs of the last frame, lightsComplete (the light show runs on the whole frame timeline)}.
    pub fn status(&self) -> String {
        self.core.status()
    }
}

/// The Teko MSDF atlas as the page's DOM texts draw it: rewritten in place as white with the MSDF alpha at the atlas
/// resolution, rounded as JS's Math.round (the same bytes as the page's old loop).
#[wasm_bindgen]
pub fn msdf_alpha(rgba: &mut [u8]) {
    bsr_player::msdf_alpha(rgba)
}

/// The environment scene a map folder's info.dat plays `mode` / `difficulty` in, without a player (the page starts the
/// environment pack's download while the player is still being created). None when the bytes are no info.
#[wasm_bindgen]
pub fn map_environment(info: &[u8], mode: &str, difficulty: &str) -> Option<String> {
    bsr_player::map_environment(info, mode, difficulty)
}


mod cards;
mod cinema;
mod compositor;
mod customlevels;
mod custommodels;
mod hitscores;
mod hitsounds;
mod hsv;
mod hsvconfigs;
mod hud;
mod leaderboard;
mod loading;
mod mapsettings;
mod mapview;
mod playback;
mod preview;
mod reesabers;
mod songclock;
mod viewer;
mod vivify;
