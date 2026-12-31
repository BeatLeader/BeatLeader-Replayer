//! ParticleSystemRenderer's geometry expanded on the GPU; the CPU only sorts (m_SortMode By
//! Distance: far to near). Custom streams go in order into TEXCOORD0.. (unfilled (0, 0, 0, 1)); UV3
//! / UV4, rotation speeds, Custom1 / 2, Noise* and MeshIndex stay 0.

use std::collections::HashMap;

use glam::Vec3;

use super::expander_shader::WGSL;

/// A Mesh-mode particle mesh in the expander's tables: (first vertex, vertices, first index,
/// indices).
pub(crate) type MeshRange = (u32, u32, u32, u32);

/// One system's draw this frame: (first index, index count) in [`ParticleExpander::indices`].
pub(crate) type DrawRange = (u32, u32);

pub(crate) struct ParticleExpander {
    vertices_pipeline: wgpu::ComputePipeline,
    indices_pipeline: wgpu::ComputePipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    params: wgpu::Buffer,
    slots: Option<wgpu::Buffer>,
    recs: Option<wgpu::Buffer>,
    mesh_v: Option<wgpu::Buffer>,
    mesh_i: Option<wgpu::Buffer>,
    pub vertices: Option<wgpu::Buffer>,
    pub indices: Option<wgpu::Buffer>,
    group: Option<wgpu::BindGroup>,
    meshes: HashMap<usize, MeshRange>,
    sprite_tables: HashMap<Vec<u32>, u32>,
    mesh_v_cpu: Vec<f32>,
    mesh_i_cpu: Vec<u32>,
    mesh_dirty: bool,
    slots_cpu: Vec<[u32; 24]>,
    slot_sort: Vec<bool>,
    recs_cpu: Vec<[f32; 4]>,
    pub vertex_count: u32,
    pub index_count: u32,
    pub generation: u64,
}

fn stream_words(streams: Option<&[u8]>) -> [u32; 3] {
    let Some(streams) = streams else {
        return [0; 3];
    };
    let mut w = [0u32; 3];
    for &id in streams.iter().filter(|&&id| id > 3).take(8) {
        let n = w[2];
        w[(n / 4) as usize] |= (id as u32) << (8 * (n % 4));
        w[2] += 1;
    }
    w[2] += 1;
    w
}

pub(crate) fn grow(
    device: &wgpu::Device,
    buf: &mut Option<wgpu::Buffer>,
    need: u64,
    usage: wgpu::BufferUsages,
    label: &str,
) -> bool {
    if buf.as_ref().is_none_or(|b| b.size() < need) {
        *buf = Some(device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: need.next_power_of_two().max(256),
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));
        return true;
    }
    false
}

impl ParticleExpander {
    pub fn new(device: &wgpu::Device) -> ParticleExpander {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vivify particles"),
            source: wgpu::ShaderSource::Wgsl(WGSL.into()),
        });
        let storage = |binding, read_only| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vivify particles"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                storage(1, true),
                storage(2, true),
                storage(3, true),
                storage(4, true),
                storage(5, false),
                storage(6, false),
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vivify particles"),
            bind_group_layouts: &[Some(&bgl)],
            ..Default::default()
        });
        // one label per entry point: async_pipelines.rs finds a primed compile by its label
        let pipe = |entry: &str| {
            let label = format!("vivify particles {entry}");
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(&label),
                layout: Some(&layout),
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        ParticleExpander {
            vertices_pipeline: pipe("vertices"),
            indices_pipeline: pipe("indices"),
            bind_group_layout: bgl,
            params: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("vivify particles params"),
                size: 80,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            slots: None,
            recs: None,
            mesh_v: None,
            mesh_i: None,
            vertices: None,
            indices: None,
            group: None,
            meshes: HashMap::new(),
            sprite_tables: HashMap::new(),
            mesh_v_cpu: Vec::new(),
            mesh_i_cpu: Vec::new(),
            mesh_dirty: true,
            slots_cpu: Vec::new(),
            slot_sort: Vec::new(),
            recs_cpu: Vec::new(),
            vertex_count: 0,
            index_count: 0,
            generation: 0,
        }
    }

    pub fn mesh(
        &mut self,
        key: usize,
        vertices: impl FnOnce() -> (Vec<f32>, Vec<u32>),
    ) -> MeshRange {
        if let Some(r) = self.meshes.get(&key) {
            return *r;
        }
        let (v, i) = vertices();
        let r = (
            (self.mesh_v_cpu.len() / 8) as u32,
            (v.len() / 46) as u32,
            self.mesh_i_cpu.len() as u32,
            i.len() as u32,
        );
        for x in v.chunks_exact(46) {
            self.mesh_v_cpu
                .extend_from_slice(&[x[0], x[1], x[2], x[3], x[4], x[5], x[14], x[15]]);
        }
        self.mesh_i_cpu.extend_from_slice(&i);
        self.mesh_dirty = true;
        self.meshes.insert(key, r);
        r
    }

    fn sprite_table(&mut self, rects: &[[f32; 4]]) -> u32 {
        let key: Vec<u32> = rects.iter().flatten().map(|x| x.to_bits()).collect();
        if let Some(&at) = self.sprite_tables.get(&key) {
            return at;
        }
        let at = self.mesh_v_cpu.len() as u32;
        self.mesh_v_cpu.extend(rects.iter().flatten());
        let padded = self.mesh_v_cpu.len().div_ceil(8) * 8;
        self.mesh_v_cpu.resize(padded, 0.0);
        self.mesh_dirty = true;
        self.sprite_tables.insert(key, at);
        at
    }

    pub fn begin(&mut self) {
        self.slots_cpu.clear();
        self.slot_sort.clear();
        self.recs_cpu.clear();
        self.vertex_count = 0;
        self.index_count = 0;
    }

    /// Diagnostic (bsr-shot --vivify-digest).
    pub fn digest(&self) -> (u64, u32, u32) {
        use std::hash::Hasher;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        h.write(bytemuck::cast_slice(&self.slots_cpu));
        h.write(bytemuck::cast_slice(&self.recs_cpu));
        (h.finish(), self.vertex_count, self.index_count)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        recs: &[[f32; 4]],
        first: u32,
        count: u32,
        stride: u32,
        r: &bsr_particles::RenderInfo,
        mesh: Option<MeshRange>,
        sort: bool,
        eye: Vec3,
        data_at: Option<u32>,
    ) -> DrawRange {
        let mode = r.mode as u32;
        let (per_v, per_i) = match (mode, mesh) {
            (4, Some(m)) => (m.1, m.3),
            (4, None) => return (self.index_count, 0),
            _ => (4, 6),
        };
        let rec_off = self.recs_cpu.len() as u32;
        let rec = |k: u32| -> &[[f32; 4]] {
            let s = (first + k * stride) as usize;
            recs.get(s..s + stride as usize).unwrap_or(&[])
        };
        if sort {
            let mut order: Vec<u32> = (0..count).collect();
            let d = |k: u32| {
                rec(k).first().map_or(0.0, |a| {
                    (Vec3::new(a[0], a[1], a[2]) - eye).length_squared()
                })
            };
            order.sort_by(|&x, &y| d(y).total_cmp(&d(x)));
            for k in order {
                self.recs_cpu.extend_from_slice(rec(k));
            }
        } else {
            let s = first as usize;
            self.recs_cpu
                .extend_from_slice(recs.get(s..s + (count * stride) as usize).unwrap_or(&[]));
        }
        let (v_off, i_off) = (self.vertex_count, self.index_count);
        let m = mesh.unwrap_or((0, 0, 0, 0));
        let f = |x: f32| x.to_bits();
        let [lo, hi, n] = stream_words(data_at.and(r.custom_streams.as_deref()));
        let (sprite_at, tiles_x) = if r.sprite_rects.is_empty() {
            (0, r.tiles[0].max(1) as f32)
        } else {
            (
                self.sprite_table(&r.sprite_rects),
                -(r.sprite_rects.len() as f32),
            )
        };
        self.slots_cpu.push([
            rec_off,
            stride,
            count,
            mode,
            r.align as u32,
            v_off,
            i_off,
            m.0,
            m.1,
            m.2,
            m.3,
            sprite_at,
            f(tiles_x),
            f(r.tiles[1].max(1) as f32),
            f(r.pivot[0]),
            f(r.pivot[1]),
            f(r.min_size),
            f(r.max_size),
            f(r.length_scale),
            f(r.velocity_scale),
            lo,
            hi,
            n,
            if n > 0 { data_at.unwrap_or(stride) } else { 0 },
        ]);
        self.slot_sort.push(sort);
        self.vertex_count += count * per_v;
        self.index_count += count * per_i;
        (i_off, count * per_i)
    }

    pub fn push_trails(&mut self, recs: &[[f32; 4]], first: u32, count: u32) -> DrawRange {
        let points = bsr_particles::trail::TRAIL_POINTS as u32;
        let stride = bsr_particles::trail::TRAIL_STRIDE;
        let rec_off = self.recs_cpu.len() as u32;
        let s = first as usize;
        self.recs_cpu
            .extend_from_slice(recs.get(s..s + (count * stride) as usize).unwrap_or(&[]));
        let (v_off, i_off) = (self.vertex_count, self.index_count);
        let mut slot = [0u32; 24];
        slot[..8].copy_from_slice(&[rec_off, stride, count, 6, 0, v_off, i_off, 0]);
        slot[8] = points;
        slot[12] = 1f32.to_bits();
        slot[13] = 1f32.to_bits();
        self.slots_cpu.push(slot);
        self.slot_sort.push(false);
        self.vertex_count += count * points * 2;
        self.index_count += count * (points - 1) * 6;
        (i_off, count * (points - 1) * 6)
    }

    pub fn run(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        right: Vec3,
        up: Vec3,
        fwd: Vec3,
        eye: Vec3,
        focal_x: f32,
    ) {
        self.dispatch(device, queue, None, right, up, fwd, eye, focal_x, false);
    }

    /// Called between the main pass's submission and the view's: each reads geometry facing its
    /// camera.
    pub fn run_view(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        right: Vec3,
        up: Vec3,
        fwd: Vec3,
        eye: Vec3,
        half_x: f32,
    ) {
        if self.index_count == 0 {
            return;
        }
        let sorted = self.slot_sort.iter().any(|&s| s);
        let recs = sorted.then(|| {
            let mut recs = self.recs_cpu.clone();
            for (s, _) in self
                .slots_cpu
                .iter()
                .zip(&self.slot_sort)
                .filter(|(_, &on)| on)
            {
                let (off, stride, count) = (s[0] as usize, s[1] as usize, s[2] as usize);
                let Some(src) = self.recs_cpu.get(off..off + stride * count) else {
                    continue;
                };
                let d = |k: usize| {
                    src.get(k * stride).map_or(0.0, |a| {
                        (Vec3::new(a[0], a[1], a[2]) - eye).length_squared()
                    })
                };
                let mut order: Vec<usize> = (0..count).collect();
                order.sort_by(|&x, &y| d(y).total_cmp(&d(x)));
                for (j, k) in order.into_iter().enumerate() {
                    recs[off + j * stride..off + (j + 1) * stride]
                        .copy_from_slice(&src[k * stride..(k + 1) * stride]);
                }
            }
            recs
        });
        self.dispatch(device, queue, recs, right, up, fwd, eye, half_x, true);
    }

    #[allow(clippy::too_many_arguments)]
    fn dispatch(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        recs_view: Option<Vec<[f32; 4]>>,
        right: Vec3,
        up: Vec3,
        fwd: Vec3,
        eye: Vec3,
        w: f32,
        ortho: bool,
    ) {
        if self.index_count == 0 {
            return;
        }
        let mut changed = false;
        if self.mesh_dirty {
            let v = if self.mesh_v_cpu.is_empty() {
                vec![0.0f32; 8]
            } else {
                self.mesh_v_cpu.clone()
            };
            let i = if self.mesh_i_cpu.is_empty() {
                vec![0u32; 4]
            } else {
                self.mesh_i_cpu.clone()
            };
            self.mesh_v = Some(crate::gpu::create_buffer_init(
                device,
                queue,
                &wgpu::util::BufferInitDescriptor {
                    label: Some("vivify particle meshes"),
                    contents: bytemuck::cast_slice(&v),
                    usage: wgpu::BufferUsages::STORAGE,
                },
            ));
            self.mesh_i = Some(crate::gpu::create_buffer_init(
                device,
                queue,
                &wgpu::util::BufferInitDescriptor {
                    label: Some("vivify particle mesh indices"),
                    contents: bytemuck::cast_slice(&i),
                    usage: wgpu::BufferUsages::STORAGE,
                },
            ));
            self.mesh_dirty = false;
            changed = true;
        }
        let slots: &[u8] = bytemuck::cast_slice(&self.slots_cpu);
        let recs: &[u8] = bytemuck::cast_slice(recs_view.as_deref().unwrap_or(&self.recs_cpu));
        changed |= grow(
            device,
            &mut self.slots,
            slots.len() as u64,
            wgpu::BufferUsages::STORAGE,
            "vivify particle systems",
        );
        changed |= grow(
            device,
            &mut self.recs,
            (recs.len() as u64).max(16),
            wgpu::BufferUsages::STORAGE,
            "vivify particle records",
        );
        let remade = grow(
            device,
            &mut self.vertices,
            self.vertex_count as u64 * 184,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::VERTEX,
            "vivify particle vertices",
        ) | grow(
            device,
            &mut self.indices,
            self.index_count as u64 * 4,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::INDEX,
            "vivify particle indices",
        );
        if remade {
            self.generation += 1;
        }
        changed |= remade;
        if changed || self.group.is_none() {
            fn b(binding: u32, buf: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
                wgpu::BindGroupEntry {
                    binding,
                    resource: buf.as_entire_binding(),
                }
            }
            self.group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("vivify particles"),
                layout: &self.bind_group_layout,
                entries: &[
                    b(0, &self.params),
                    b(1, self.slots.as_ref().unwrap()),
                    b(2, self.recs.as_ref().unwrap()),
                    b(3, self.mesh_v.as_ref().unwrap()),
                    b(4, self.mesh_i.as_ref().unwrap()),
                    b(5, self.vertices.as_ref().unwrap()),
                    b(6, self.indices.as_ref().unwrap()),
                ],
            }));
        }
        let mut params = [0u32; 20];
        let fl = |v: Vec3, w: f32| [v.x.to_bits(), v.y.to_bits(), v.z.to_bits(), w.to_bits()];
        params[0..4].copy_from_slice(&fl(right, 0.0));
        params[4..8].copy_from_slice(&fl(up, 0.0));
        params[8..12].copy_from_slice(&fl(fwd, 0.0));
        params[12..16].copy_from_slice(&fl(eye, w));
        params[16..20].copy_from_slice(&[
            self.slots_cpu.len() as u32,
            self.vertex_count,
            self.index_count,
            ortho as u32,
        ]);
        queue.write_buffer(&self.params, 0, bytemuck::cast_slice(&params));
        queue.write_buffer(self.slots.as_ref().unwrap(), 0, slots);
        if !recs.is_empty() {
            queue.write_buffer(self.recs.as_ref().unwrap(), 0, recs);
        }
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("vivify particles"),
        });
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("vivify particles"),
                timestamp_writes: None,
            });
            pass.set_bind_group(0, self.group.as_ref().unwrap(), &[]);
            for (pipeline, n) in [
                (&self.vertices_pipeline, self.vertex_count),
                (&self.indices_pipeline, self.index_count),
            ] {
                // 64 per workgroup, rows of at most 65535 workgroups
                let groups = n.div_ceil(64);
                let (x, y) = if groups > 65535 {
                    (65535, groups.div_ceil(65535))
                } else {
                    (groups, 1)
                };
                pass.set_pipeline(pipeline);
                pass.dispatch_workgroups(x, y, 1);
            }
        }
        queue.submit(Some(enc.finish()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expander_wgsl_validates() {
        let module = naga::front::wgsl::parse_str(WGSL)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(WGSL)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(WGSL)));
    }

    #[test]
    fn stream_words_pack_texcoord_streams() {
        assert_eq!(
            stream_words(Some(&[0, 10, 12, 24, 19])),
            [10 | 12 << 8 | 24 << 16 | 19 << 24, 0, 5]
        );
        assert_eq!(
            stream_words(Some(&[0, 1, 3, 4, 10, 19, 23, 20])),
            [4 | 10 << 8 | 19 << 16 | 23 << 24, 20, 6]
        );
        assert_eq!(stream_words(Some(&[0, 3])), [0, 0, 1]);
        assert_eq!(stream_words(None), [0, 0, 0]);
    }
}
