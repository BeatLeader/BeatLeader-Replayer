//! The canvas's frames as NV12 for the page's video encoder: each drawn frame converted on the GPU into the next of a
//! few buffers the page maps, so the encoder gets frames in memory and the browser reads no canvas back.

use bsr_engine::gpu::Gpu;
use bsr_engine::nv12::Nv12;
use wasm_bindgen::prelude::*;

use super::Player;

pub(crate) struct VideoFrames {
    nv12: Nv12,
    size: (u32, u32),
    buffers: Vec<wgpu::Buffer>,
    next: usize,
    /// The buffer the frame drawn last went to, until the page takes it.
    drawn: Option<usize>,
}

impl VideoFrames {
    /// The canvas's `texture`, read in its non-sRGB `format`, into the next buffer.
    pub(crate) fn record(
        &mut self,
        gpu: &Gpu,
        texture: &wgpu::Texture,
        format: wgpu::TextureFormat,
    ) {
        if (texture.width(), texture.height()) != self.size {
            return;
        }
        let scene = texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(format),
            ..Default::default()
        });
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("video frame"),
            });
        let buffer = &self.buffers[self.next];
        self.nv12.record(&gpu.device, &mut encoder, &scene, buffer);
        gpu.queue.submit(Some(encoder.finish()));
        self.drawn = Some(self.next);
        self.next = (self.next + 1) % self.buffers.len();
    }
}

#[wasm_bindgen]
impl Player {
    /// From here each drawn frame is also converted into the next of `buffers` buffers in turn, at the canvas's size
    /// (even): the page unmaps a buffer before a frame is drawn into it again.
    pub fn start_video_frames(&mut self, buffers: u32) {
        let (width, height) = (self.config.width, self.config.height);
        let gpu = self.core.gpu();
        let nv12 = Nv12::new(gpu, width, height);
        let buffers = (0..buffers.max(1))
            .map(|_| {
                gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("video frame"),
                    size: nv12.buffer_size(),
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                })
            })
            .collect();
        self.video_frames = Some(VideoFrames {
            nv12,
            size: (width, height),
            buffers,
            next: 0,
            drawn: None,
        });
        self.set_canvas_usage(
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
    }

    pub fn stop_video_frames(&mut self) {
        if self.video_frames.take().is_some() {
            self.set_canvas_usage(wgpu::TextureUsages::RENDER_ATTACHMENT);
        }
    }

    /// The GPUBuffer the frame drawn last went to, once; null when no frame was converted since.
    pub fn take_video_frame(&mut self) -> JsValue {
        let Some(frames) = &mut self.video_frames else {
            return JsValue::NULL;
        };
        frames
            .drawn
            .take()
            .and_then(|k| frames.buffers[k].as_webgpu())
            .map_or(JsValue::NULL, |buffer| JsValue::clone(buffer.as_ref()))
    }

    /// Bytes per row in the frames' buffers: the luma rows, then the interleaved chroma rows.
    pub fn video_frame_row(&self) -> u32 {
        self.video_frames
            .as_ref()
            .map_or(0, |frames| frames.nv12.row())
    }
}

impl Player {
    fn set_canvas_usage(&mut self, usage: wgpu::TextureUsages) {
        self.config.usage = usage;
        if let Some(surface) = &self.surface {
            surface.configure(&self.core.gpu().device, &self.config);
        }
    }
}
