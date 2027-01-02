mod audio;
mod camera;
mod cinema;
mod editor;
mod extension;
mod frame;
mod hud;
mod inspect;
mod map;
mod options;
mod replay;
mod session;
mod song_view;
mod video_frames;
mod vivify;

use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

use crate::browser::player_hooks;
use crate::canvas::{create_canvas, CanvasHost, GpuFrames};
use video_frames::VideoFrames;

#[wasm_bindgen]
pub struct Player {
    pub(crate) core: bsr_player::Player,
    pub(crate) surface: Option<wgpu::Surface<'static>>,
    pub(crate) config: wgpu::SurfaceConfiguration,
    pub(crate) pump_device: Option<JsValue>,
    pub(crate) gpu_frames: Option<GpuFrames>,
    pub(crate) video_frames: Option<VideoFrames>,
}

#[wasm_bindgen]
impl Player {
    pub async fn create(
        canvas: HtmlCanvasElement,
        default_limits: bool,
        fast_canvas: bool,
    ) -> Result<Player, JsValue> {
        let CanvasHost {
            gpu,
            surface,
            config,
            pump_device,
            gpu_frames,
        } = create_canvas(canvas, default_limits, fast_canvas).await?;
        let view_format = config.format.add_srgb_suffix();
        let core = bsr_player::Player::new(gpu, view_format, player_hooks());
        Ok(Player {
            core,
            surface: Some(surface),
            config,
            pump_device,
            gpu_frames,
            video_frames: None,
        })
    }

    pub fn max_texture_size(&self) -> u32 {
        self.core.max_texture_size()
    }

    /// "" fine, "error: <message>" an uncaptured error since the last call, "lost: <reason> <message>" a lost device.
    pub fn gpu_status(&self) -> String {
        self.core.gpu_status()
    }

    pub fn adapter_info(&self) -> String {
        self.core.adapter_info()
    }

    pub fn gpu_device(&self) -> JsValue {
        self.core
            .gpu()
            .device
            .as_webgpu()
            .map_or(JsValue::NULL, |d| JsValue::from(d.clone()))
    }

    pub fn device_limits(&self) -> String {
        self.core.device_limits()
    }
}

/// The page's DOM texts' atlas: white, with the MSDF alpha rounded as JS's Math.round.
#[wasm_bindgen]
pub fn msdf_alpha(rgba: &mut [u8]) {
    bsr_player::msdf_alpha(rgba)
}

#[wasm_bindgen]
pub fn map_environment(info: &[u8], mode: &str, difficulty: &str) -> Option<String> {
    bsr_player::map_environment(info, mode, difficulty)
}
