//! The environment's particle systems on the GPU (bsr-particles simulates them): every drawn system is one indirect
//! CustomParticles draw (billboards over a shared unit quad, or its particle mesh) instanced over its live particles.
//! One buffer write per frame carries the indirect arguments, the record offsets and the packed records.
//!
//! Buffer layout: the head = `[(vec4 offset of draw d's records, its DrawData slot); D] [pad to 4 words] [5 words of
//! draw_indexed_indirect args per draw]` padded to 256 bytes, then the records (2 vec4s per plain billboard, 4 per
//! stretched / World-aligned / mesh particle). The vertex stage reads `records[head[2·draw] + instance_index · stride]`:
//! indirect draws start at instance 0 (`first_instance` needs the optional indirect-first-instance feature).

use bsr_particles::{NodePose, ParticleScene};
use bytemuck::{Pod, Zeroable};
use serde_json::Value;
use std::collections::HashMap;

/// Storage-binding offsets must be multiples of 256 (minStorageBufferOffsetAlignment).
pub const HEAD_ALIGN: u64 = 256;

/// The per-system parameter block appended to the CustomParticles material block (custom_particles.wgsl `psys_*`).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct ParticleParams {
    /// Render mode, alignment, _MinParticleSize, _MaxParticleSize (ParticleSystemRenderer).
    pub a: [f32; 4],
    /// −pivot.x, −pivot.y, lengthScale, velocityScale.
    pub b: [f32; 4],
    /// Texture sheet tiles x, y, the draw's index in the head, 0.
    pub c: [f32; 4],
    /// _SoftFactor, the record stride (vec4s), 0, 0.
    pub d: [f32; 4],
}

/// The particle geometry appended to the environment's vertex / index buffers: the billboard unit quad and every
/// particle mesh (Unity space and winding).
pub struct Geometry {
    pub vertices: Vec<u8>,
    pub indices: Vec<u16>,
    /// (base vertex, first index, index count) relative to the appended block.
    pub quad: (i32, u32, u32),
    pub meshes: HashMap<String, (i32, u32, u32)>,
}

fn vertex(out: &mut Vec<u8>, p: [f32; 3], n: [f32; 3], c: [u8; 4], uv: [f32; 2]) {
    for f in p.iter().chain(&n).chain(&[1.0f32, 0.0, 0.0, 1.0]) {
        out.extend_from_slice(&f.to_le_bytes());
    }
    out.extend_from_slice(&c);
    for f in uv.iter().chain(&[0.0f32; 4]) {
        out.extend_from_slice(&f.to_le_bytes());
    }
}

/// The quad (uv0 = the corner's Unity uv, clockwise as the camera sees it) and the lighting.json particle meshes.
pub fn geometry(lighting: &Value) -> Geometry {
    let mut g = Geometry { vertices: Vec::new(), indices: Vec::new(), quad: (0, 0, 6), meshes: HashMap::new() };
    let corners = [[0.0f32, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    for c in corners {
        vertex(&mut g.vertices, [c[0] - 0.5, c[1] - 0.5, 0.0], [0.0, 0.0, -1.0], [255; 4], c);
    }
    g.indices.extend_from_slice(&[0, 2, 1, 0, 3, 2]);
    let mut base = 4i32;
    if let Some(meshes) = lighting["particleMeshes"].as_object() {
        for (key, m) in meshes {
            let fl = |k: &str| -> Vec<f32> { m[k].as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect()).unwrap_or_default() };
            let (verts, normals, uv) = (fl("verts"), fl("normals"), fl("uv"));
            let colors = fl("colors");
            let tris: Vec<u32> = m["tris"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64()).map(|x| x as u32).collect()).unwrap_or_default();
            let vc = verts.len() / 3;
            if vc == 0 || vc > 65536 || tris.is_empty() {
                continue;
            }
            for i in 0..vc {
                let n = if normals.len() >= vc * 3 { [normals[i * 3], normals[i * 3 + 1], normals[i * 3 + 2]] } else { [0.0, 0.0, -1.0] };
                // the exporter wrote uv0's V in glTF space: back to Unity's
                let u = if uv.len() >= vc * 2 { [uv[i * 2], 1.0 - uv[i * 2 + 1]] } else { [0.0, 0.0] };
                let cc = if colors.len() >= vc * 4 { [0, 1, 2, 3].map(|k| (colors[i * 4 + k].clamp(0.0, 1.0) * 255.0).round() as u8) } else { [255; 4] };
                vertex(&mut g.vertices, [verts[i * 3], verts[i * 3 + 1], verts[i * 3 + 2]], n, cc, u);
            }
            let first = g.indices.len() as u32;
            g.indices.extend(tris.iter().map(|&t| t as u16));
            g.meshes.insert(key.clone(), (base, first, tris.len() as u32));
            base += vc as i32;
        }
    }
    g
}

/// One drawn system.
pub struct SysDraw {
    pub system: usize,
    pub node: u32,
    pub base_vertex: i32,
    pub first_index: u32,
    pub index_count: u32,
    /// The per-system material bind group (the material's block + ParticleParams).
    pub group: u32,
    pub defines: std::collections::BTreeSet<String>,
    pub state: crate::material::RenderState,
    /// The render queue the draw sorts by (sorting order > 0: after every order-0 transparent).
    pub queue: i32,
    pub soft: bool,
    /// On a layer the High mirror preset reflects (its reflection pipeline exists); `layer` decides per preset.
    pub reflected: bool,
    pub layer: u32,
    pub slot: u32,
    /// The material (EnvScene's index) and block the group is made again from when the material resolves anew.
    pub material: u32,
    pub params: ParticleParams,
}

pub struct EnvParticles {
    pub scene: ParticleScene,
    pub draws: Vec<SysDraw>,
    pub buffer: wgpu::Buffer,
    pub head_bytes: u64,
    /// In vec4s.
    pub capacity: u32,
    args_word: usize,
    /// The buffer's contents: the head (as u32 bits) then the records.
    upload: Vec<[f32; 4]>,
    ranges: Vec<(u32, u32)>,
    /// A soft-particle system drew this frame (the soft-depth pass runs).
    pub soft_visible: bool,
    /// Particles drawn last frame.
    pub drawn: u32,
    /// The last color each Particles light unit set.
    pub unit_colors: HashMap<usize, [f32; 4]>,
    pub effects: Option<bsr_particles::ParticleEffects>,
}

impl EnvParticles {
    pub fn new(device: &wgpu::Device, scene: ParticleScene, draws: Vec<SysDraw>) -> EnvParticles {
        let n = draws.len().max(1);
        let args_word = (2 * n).div_ceil(4) * 4;
        let head_bytes = ((args_word + 5 * n) as u64 * 4).div_ceil(HEAD_ALIGN) * HEAD_ALIGN;
        let capacity: u32 = draws.iter().map(|d| scene.systems[d.system].capacity as u32 * scene.systems[d.system].stride).sum::<u32>().max(4);
        let size = head_bytes + capacity as u64 * 16;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("particles"),
            size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        EnvParticles {
            scene,
            draws,
            buffer,
            head_bytes,
            capacity,
            args_word,
            upload: Vec::new(),
            ranges: Vec::new(),
            soft_visible: false,
            drawn: 0,
            unit_colors: HashMap::new(),
            effects: None,
        }
    }

    /// The byte offset of draw `d`'s indirect arguments.
    pub fn args_offset(&self, d: usize) -> u64 {
        ((self.args_word + 5 * d) * 4) as u64
    }

    /// Simulates the frame at `song_time` and uploads the head and the records in one write.
    pub fn update(&mut self, queue: &wgpu::Queue, song_time: f64, pose: &dyn Fn(u32) -> NodePose) {
        if let Some(fx) = &mut self.effects {
            fx.frame(&mut self.scene, song_time);
        }
        // the records append after the head's vec4s
        let head_vec4 = self.head_bytes as usize / 16;
        self.upload.clear();
        self.upload.resize(head_vec4, [0.0; 4]);
        self.scene.frame(song_time, pose, &mut self.upload, &mut self.ranges);
        let total = ((self.upload.len() - head_vec4) as u32).min(self.capacity);
        let mut soft = false;
        let mut drawn = 0;
        let (head, _) = self.upload.split_at_mut(head_vec4);
        let head: &mut [u32] = bytemuck::cast_slice_mut(head);
        for (di, d) in self.draws.iter().enumerate() {
            let (first, count) = self.ranges.get(d.system).copied().unwrap_or((0, 0));
            // within the record region
            let first = first.saturating_sub(head_vec4 as u32);
            let stride = self.scene.systems[d.system].stride;
            let count = count.min(total.saturating_sub(first) / stride);
            head[2 * di] = first;
            head[2 * di + 1] = d.slot;
            let a = self.args_word + 5 * di;
            head[a] = d.index_count;
            head[a + 1] = count;
            head[a + 2] = d.first_index;
            head[a + 3] = d.base_vertex as u32;
            head[a + 4] = 0;
            soft |= d.soft && count > 0;
            drawn += count;
        }
        self.soft_visible = soft;
        self.drawn = drawn;
        let bytes: &[u8] = bytemuck::cast_slice(&self.upload[..head_vec4 + total as usize]);
        queue.write_buffer(&self.buffer, 0, bytes);
    }
}
