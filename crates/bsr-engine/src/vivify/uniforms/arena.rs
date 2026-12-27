pub(super) fn merged_ranges(dirty: &mut [(usize, usize)], gap: usize) -> Vec<(usize, usize)> {
    dirty.sort_unstable();
    let mut out: Vec<(usize, usize)> = Vec::new();
    for &(a, b) in dirty.iter() {
        match out.last_mut() {
            Some(cur) if a <= cur.1 + gap => cur.1 = cur.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::vivify) struct Region {
    pub(in crate::vivify) chunk: usize,
    pub(in crate::vivify) offset: usize,
    pub(in crate::vivify) size: usize,
}

const ARENA_CHUNK: usize = 1 << 20;

const ARENA_ALIGN: usize = 256;

#[derive(Default)]
pub(in crate::vivify) struct Arena {
    pub(in crate::vivify) chunks: Vec<ArenaChunk>,
}

pub(in crate::vivify) struct ArenaChunk {
    pub(in crate::vivify) buffer: wgpu::Buffer,
    pub(in crate::vivify) mirror: Vec<u8>,
    pub(in crate::vivify) dirty: Vec<(usize, usize)>,
}

/// A write_buffer call costs more than copying a few KB along.
const ARENA_MERGE_GAP: usize = 16 << 10;

impl Arena {
    pub(in crate::vivify) fn alloc(&mut self, device: &wgpu::Device, size: usize) -> Region {
        let size = size.max(16).div_ceil(16) * 16;
        let fits = |c: &ArenaChunk| {
            c.mirror.len().div_ceil(ARENA_ALIGN) * ARENA_ALIGN + size <= ARENA_CHUNK
        };
        if self.chunks.last().is_none_or(|c| !fits(c)) {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("vivify uniforms"),
                size: ARENA_CHUNK.max(size) as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.chunks.push(ArenaChunk {
                buffer,
                mirror: Vec::new(),
                dirty: Vec::new(),
            });
        }
        let chunk = self.chunks.len() - 1;
        let c = &mut self.chunks[chunk];
        let offset = c.mirror.len().div_ceil(ARENA_ALIGN) * ARENA_ALIGN;
        c.mirror.resize(offset + size, 0);
        Region {
            chunk,
            offset,
            size,
        }
    }

    pub(in crate::vivify) fn bytes(&mut self, r: Region) -> &mut [u8] {
        let c = &mut self.chunks[r.chunk];
        c.dirty.push((r.offset, r.offset + r.size));
        &mut c.mirror[r.offset..r.offset + r.size]
    }

    pub(in crate::vivify) fn binding(&self, r: Region) -> wgpu::BindingResource<'_> {
        wgpu::BindingResource::Buffer(wgpu::BufferBinding {
            buffer: &self.chunks[r.chunk].buffer,
            offset: r.offset as u64,
            size: std::num::NonZeroU64::new(r.size as u64),
        })
    }

    pub(in crate::vivify) fn upload(&mut self, queue: &wgpu::Queue) {
        for c in self.chunks.iter_mut() {
            for (a, b) in merged_ranges(&mut c.dirty, ARENA_MERGE_GAP) {
                queue.write_buffer(&c.buffer, a as u64, &c.mirror[a..b]);
            }
            c.dirty.clear();
        }
    }

    /// Chunks of `main`'s sizes, so that its regions address this arena too; true when a chunk
    /// was replaced.
    pub(in crate::vivify) fn match_layout(&mut self, device: &wgpu::Device, main: &Arena) -> bool {
        let mut replaced = self.chunks.len() > main.chunks.len();
        self.chunks.truncate(main.chunks.len());
        for (i, m) in main.chunks.iter().enumerate() {
            if let Some(c) = self
                .chunks
                .get_mut(i)
                .filter(|c| c.buffer.size() == m.buffer.size())
            {
                if c.mirror.len() < m.mirror.len() {
                    c.mirror.resize(m.mirror.len(), 0);
                }
                continue;
            }
            let chunk = ArenaChunk {
                buffer: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("vivify uniforms"),
                    size: m.buffer.size(),
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }),
                mirror: vec![0; m.mirror.len()],
                dirty: Vec::new(),
            };
            if i < self.chunks.len() {
                self.chunks[i] = chunk;
                replaced = true;
            } else {
                self.chunks.push(chunk);
            }
        }
        replaced
    }
}
