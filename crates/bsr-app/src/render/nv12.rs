//! The scene as NV12 frames for the encoder, read back while the next ones draw.

use bsr_engine::gpu::Gpu;
use bsr_engine::nv12::Nv12;

use super::readback::Ring;
use crate::gpu::Scene;

pub(crate) struct Nv12Reader {
    nv12: Nv12,
    ring: Ring,
}

impl Nv12Reader {
    /// `width` and `height` even.
    pub(crate) fn new(gpu: &Gpu, width: u32, height: u32) -> Nv12Reader {
        let nv12 = Nv12::new(gpu, width, height);
        let ring = Ring::new(&gpu.device, "nv12 readback", width, height + height / 2);
        debug_assert_eq!(ring.row, nv12.row());
        Nv12Reader { nv12, ring }
    }

    /// Converts the scene and starts its readback; returns the frames whose readback finished, oldest first (tight
    /// NV12: the luma rows, then the interleaved chroma rows).
    pub(crate) fn push(&mut self, gpu: &Gpu, scene: &Scene) -> Vec<Vec<u8>> {
        let source = scene.encoded_view();
        let nv12 = &self.nv12;
        self.ring.push(gpu, "nv12", |encoder, buffer| {
            nv12.record(&gpu.device, encoder, &source, buffer)
        })
    }

    /// The frames still on their way.
    pub(crate) fn finish(&mut self, gpu: &Gpu) -> Vec<Vec<u8>> {
        self.ring.finish(gpu)
    }
}
