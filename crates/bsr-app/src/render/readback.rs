//! Frames read back through a ring of buffers, so the GPU draws the next frame while the last one is mapped.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use bsr_engine::gpu::Gpu;

const ROW_ALIGNMENT: u32 = 256;
const RING: usize = 3;

struct Slot {
    buffer: wgpu::Buffer,
    mapped: Arc<AtomicBool>,
}

pub(super) struct Ring {
    /// Bytes per row in the buffers.
    pub(super) row: u32,
    /// Bytes per row in a frame.
    tight: usize,
    rows: usize,
    slots: Vec<Slot>,
    /// Slots in submission order.
    pending: VecDeque<usize>,
}

impl Ring {
    /// Frames of `rows` rows of `tight` bytes.
    pub(super) fn new(device: &wgpu::Device, label: &str, tight: u32, rows: u32) -> Ring {
        let row = tight.div_ceil(ROW_ALIGNMENT) * ROW_ALIGNMENT;
        let slots = (0..RING)
            .map(|_| Slot {
                buffer: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(label),
                    size: row as u64 * rows as u64,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                }),
                mapped: Arc::new(AtomicBool::new(false)),
            })
            .collect();
        Ring {
            row,
            tight: tight as usize,
            rows: rows as usize,
            slots,
            pending: VecDeque::with_capacity(RING),
        }
    }

    /// `record` copies a frame into the buffer it is given; returns the frames whose readback finished, oldest first.
    pub(super) fn push(
        &mut self,
        gpu: &Gpu,
        label: &str,
        record: impl FnOnce(&mut wgpu::CommandEncoder, &wgpu::Buffer),
    ) -> Vec<Vec<u8>> {
        let mut ready = Vec::new();
        if self.pending.len() == RING {
            gpu.device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("poll");
            ready.extend(self.take_mapped());
        }
        let slot = (0..RING)
            .find(|k| !self.pending.contains(k))
            .expect("a free readback slot");
        let buffer = &self.slots[slot].buffer;
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some(label) });
        record(&mut encoder, buffer);
        gpu.queue.submit(Some(encoder.finish()));
        let mapped = self.slots[slot].mapped.clone();
        mapped.store(false, Ordering::Release);
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                result.expect("map the frame");
                mapped.store(true, Ordering::Release);
            });
        self.pending.push_back(slot);
        let _ = gpu.device.poll(wgpu::PollType::Poll);
        ready.extend(self.take_mapped());
        ready
    }

    /// The frames still on their way.
    pub(super) fn finish(&mut self, gpu: &Gpu) -> Vec<Vec<u8>> {
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("poll");
        self.take_mapped()
    }

    fn take_mapped(&mut self) -> Vec<Vec<u8>> {
        let mut frames = Vec::new();
        while let Some(&slot) = self.pending.front() {
            if !self.slots[slot].mapped.load(Ordering::Acquire) {
                break;
            }
            self.pending.pop_front();
            frames.push(self.read(slot));
        }
        frames
    }

    fn read(&self, slot: usize) -> Vec<u8> {
        let buffer = &self.slots[slot].buffer;
        let row = self.row as usize;
        let mut frame = Vec::with_capacity(self.tight * self.rows);
        {
            let data = buffer.slice(..).get_mapped_range().expect("mapped");
            for k in 0..self.rows {
                frame.extend_from_slice(&data[k * row..k * row + self.tight]);
            }
        }
        buffer.unmap();
        frame
    }
}
