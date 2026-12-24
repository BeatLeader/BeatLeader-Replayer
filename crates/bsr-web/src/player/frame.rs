use wasm_bindgen::prelude::*;

use super::Player;
use crate::browser::js_error;
use crate::canvas::{bsr_present_pump, PRESENT_PUMP_CAP_MS, PRESENT_PUMP_MS};

#[wasm_bindgen]
impl Player {
    pub fn resize(&mut self, width: u32, height: u32) {
        // never past the device's texture size (the page clamps first)
        let max = self
            .core
            .gpu()
            .device
            .limits()
            .max_texture_dimension_2d
            .max(1);
        let (width, height) = (width.min(max), height.min(max));
        if width == 0 || height == 0 || (width == self.config.width && height == self.config.height)
        {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        if let Some(surface) = &self.surface {
            surface.configure(&self.core.gpu().device, &self.config);
        }
    }

    /// False when nothing was drawn.
    pub fn frame(&mut self, time: f64) -> Result<bool, JsValue> {
        let (width, height) = (self.config.width, self.config.height);
        if !self.core.prepare(time, width, height).map_err(js_error)? {
            // an environment loading or a Vivify pipeline hold: the canvas keeps its last frame
            return Ok(false);
        }
        let surface = self
            .surface
            .as_ref()
            .ok_or_else(|| JsValue::from_str("compositor players are rendered by their host"))?;
        let frame = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f)
            | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                surface.configure(&self.core.gpu().device, &self.config);
                return Ok(false);
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(false)
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err(JsValue::from_str("surface texture validation error"))
            }
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(self.core.renderer().format),
            ..Default::default()
        });
        self.core.render(&view, width, height, time);
        if let Some(frames) = &mut self.video_frames {
            frames.record(self.core.gpu(), &frame.texture, self.config.format);
        }
        self.core.gpu().queue.present(frame);
        if let Some(device) = &self.pump_device {
            bsr_present_pump(device, PRESENT_PUMP_MS, PRESENT_PUMP_CAP_MS);
        }
        if let Some(frames) = &self.gpu_frames {
            frames.submitted();
        }
        self.core.finish_frame();
        Ok(true)
    }

    /// Presented frames whose GPU work is not done yet.
    pub fn gpu_frames_pending(&self) -> u32 {
        self.gpu_frames
            .as_ref()
            .map_or(0, |frames| frames.pending())
    }

    /// How long ago the oldest of them was presented, in ms.
    pub fn gpu_frames_oldest(&self) -> f64 {
        self.gpu_frames
            .as_ref()
            .map_or(0.0, |frames| frames.oldest())
    }

    pub fn set_profile(&mut self, on: bool) {
        self.core.set_profile(on)
    }

    /// Mean ms per frame since set_profile(true): JSON {frames, flush, game, lights, tracks, applyLights, objects, render}.
    pub fn frame_profile(&self) -> String {
        self.core.frame_profile()
    }

    /// JSON [[step, ms], ...].
    pub fn load_profile(&self) -> String {
        self.core.load_profile()
    }

    pub fn status(&self) -> String {
        self.core.status()
    }
}
