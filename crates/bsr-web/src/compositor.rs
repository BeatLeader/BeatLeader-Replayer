use bsr_shell_core::json::Json;
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

use crate::browser::{js_error, player_hooks};
use crate::canvas::{
    bsr_present_pump, create_canvas, CanvasHost, PRESENT_PUMP_CAP_MS, PRESENT_PUMP_MS,
};
use crate::player::Player;

#[wasm_bindgen]
pub struct Compositor {
    host: CanvasHost,
    tiles: bsr_engine::compositor::Compositor,
    frame: Option<wgpu::SurfaceTexture>,
    assets: std::rc::Rc<std::cell::RefCell<bsr_engine::shared_assets::SharedAssets>>,
}

#[wasm_bindgen]
impl Compositor {
    pub async fn create(canvas: HtmlCanvasElement) -> Result<Compositor, JsValue> {
        let mut host = create_canvas(canvas, false, false).await?;
        let surface = &host.surface;
        // wgpu reports only Opaque for a WebGPU canvas but configures PreMultiplied: the gaps between tiles stay transparent.
        host.config.alpha_mode = wgpu::CompositeAlphaMode::PreMultiplied;
        surface.configure(&host.gpu.device, &host.config);
        let assets = bsr_engine::shared_assets::SharedAssets::new(&host.gpu.device);
        let tiles = bsr_engine::compositor::Compositor::new(
            &host.gpu.device,
            host.config.format.add_srgb_suffix(),
        );
        Ok(Self {
            host,
            tiles,
            frame: None,
            assets,
        })
    }

    pub fn create_player(&self) -> Player {
        let mut core = bsr_player::Player::new_with_samples(
            self.host.gpu.clone(),
            self.host.config.format.add_srgb_suffix(),
            player_hooks(),
            1,
        );
        core.parts_mut().1.set_target_pool_limit(3);
        Player {
            core,
            surface: None,
            config: self.host.config.clone(),
            pump_device: None,
            gpu_frames: None,
            video_frames: None,
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.frame = None;
        let max = self.host.gpu.device.limits().max_texture_dimension_2d;
        self.host.config.width = width.clamp(1, max);
        self.host.config.height = height.clamp(1, max);
        self.host
            .surface
            .configure(&self.host.gpu.device, &self.host.config);
    }

    pub fn begin(&mut self) -> Result<bool, JsValue> {
        self.frame = None;
        let surface = &self.host.surface;
        match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f)
            | wgpu::CurrentSurfaceTexture::Suboptimal(f) => self.frame = Some(f),
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                surface.configure(&self.host.gpu.device, &self.host.config)
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => (),
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err(JsValue::from_str("compositor surface validation error"))
            }
        }
        self.tiles.begin();
        Ok(self.frame.is_some())
    }

    pub fn environment_chunk(
        &self,
        player: &mut Player,
        revision: &str,
        bytes: &[u8],
    ) -> Result<u32, JsValue> {
        let device = player.core.gpu().device.clone();
        bsr_engine::shared_assets::with_revision(
            &device,
            bsr_engine::shared_assets::hash(revision),
            || player.env_push(bytes),
        )
    }

    pub fn prepare(
        &mut self,
        player: &mut Player,
        time: f64,
        width: u32,
        height: u32,
    ) -> Result<bool, JsValue> {
        player
            .core
            .prepare(time, width.max(1), height.max(1))
            .map_err(js_error)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        player: &mut Player,
        id: u32,
        time: f64,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        scale: f32,
        free: bool,
        raw: bool,
        px: f32,
        py: f32,
        pz: f32,
        yaw: f32,
        pitch: f32,
        fov: f32,
    ) {
        if self.frame.is_none() || width == 0 || height == 0 {
            return;
        }
        let max = self.host.gpu.device.limits().max_texture_dimension_2d;
        let w = ((width as f32 * scale) as u32).clamp(1, max);
        let h = ((height as f32 * scale) as u32).clamp(1, max);
        let gpu = player.core.gpu().clone();
        let target = self.tiles.target(&gpu.device, id, w, h);
        let saved = player.core.renderer().camera;
        if raw {
            if let Some(camera) = player.core.recorded_camera() {
                player.core.parts_mut().1.camera = camera;
            }
        }
        if free {
            player.core.set_free_camera(px, py, pz, yaw, pitch, fov);
        } else if fov > 0.0 {
            player.core.parts_mut().1.camera.fov_y = fov;
        }
        player.core.render(&target, w, h, time);
        player.core.parts_mut().1.camera = saved;
        self.tiles.place(id, [x, y, width, height]);
    }

    pub fn release_targets(&self, player: &mut Player) {
        player.core.parts_mut().1.release_targets();
    }

    pub fn finish_player(&self, player: &mut Player) {
        player.core.finish_frame();
    }

    pub fn present(&mut self) {
        let Some(frame) = self.frame.take() else {
            return;
        };
        let gpu = &self.host.gpu;
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(self.host.config.format.add_srgb_suffix()),
            ..Default::default()
        });
        self.tiles.render(
            &gpu.device,
            &gpu.queue,
            &view,
            self.host.config.width,
            self.host.config.height,
        );
        gpu.queue.present(frame);
        if let Some(device) = &self.host.pump_device {
            bsr_present_pump(device, PRESENT_PUMP_MS, PRESENT_PUMP_CAP_MS);
        }
        if let Some(frames) = &self.host.gpu_frames {
            frames.submitted();
        }
    }

    /// Presented frames whose GPU work is not done yet.
    pub fn gpu_frames_pending(&self) -> u32 {
        self.host
            .gpu_frames
            .as_ref()
            .map_or(0, |frames| frames.pending())
    }

    /// How long ago the oldest of them was presented, in ms.
    pub fn gpu_frames_oldest(&self) -> f64 {
        self.host
            .gpu_frames
            .as_ref()
            .map_or(0.0, |frames| frames.oldest())
    }

    pub fn retain(&mut self, ids: Vec<u32>) {
        self.tiles.retain(&ids);
    }
    pub fn target_count(&self) -> u32 {
        self.tiles.len() as u32
    }
    pub fn asset_stats(&self) -> String {
        let assets = self.assets.borrow();
        Json::object([
            ("hits", Json::Num(assets.hits as f64)),
            ("misses", Json::Num(assets.misses as f64)),
        ])
        .stringify()
    }
    pub fn gpu_device(&self) -> JsValue {
        self.host
            .gpu
            .device
            .as_webgpu()
            .map_or(JsValue::NULL, |d| JsValue::from(d.clone()))
    }
    pub fn gpu_status(&self) -> String {
        let Ok(mut status) = bsr_player::GPU_STATUS.lock() else {
            return String::new();
        };
        if status.starts_with("lost:") {
            status.clone()
        } else {
            std::mem::take(&mut *status)
        }
    }
}
