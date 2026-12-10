//! Unity skins before the vertex stage, so the translated programs can't: a compute pass skins into
//! the root bone's space, where Unity draws a skinned mesh.

use super::*;

use std::collections::HashMap;

use glam::Mat4;

use crate::vivify::particles::expander::grow;

const WGSL: &str = r#"
struct Params { counts: vec4<u32> };
// a skinned renderer this frame: (first source vertex, vertices, first bone, first output vertex)
@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> slots: array<vec4<u32>>;
@group(0) @binding(2) var<storage, read> src: array<f32>;
@group(0) @binding(3) var<storage, read> skin: array<u32>;
@group(0) @binding(4) var<storage, read> bones: array<mat4x4<f32>>;
@group(0) @binding(5) var<storage, read_write> dst: array<f32>;

fn normalize_or_zero(v: vec3<f32>) -> vec3<f32> {
    let r = 1.0 / length(v);
    if (r > 0.0 && r < 3.0e38) { return v * r; }
    return vec3<f32>(0.0);
}

@compute @workgroup_size(64)
fn skin_vertices(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) nw: vec3<u32>) {
    let g = id.x + id.y * nw.x * 64u;
    if (g >= P.counts.y) { return; }
    // the slot: output ranges are consecutive, by slot
    var lo = 0u;
    var hi = P.counts.x;
    loop {
        if (hi - lo <= 1u) { break; }
        let mid = (lo + hi) / 2u;
        if (slots[mid].w <= g) { lo = mid; } else { hi = mid; }
    }
    let s = slots[lo];
    let v = s.x + (g - s.w);
    let o = v * 46u;
    let k = v * 8u;
    var m = mat4x4<f32>(vec4<f32>(0.0), vec4<f32>(0.0), vec4<f32>(0.0), vec4<f32>(0.0));
    for (var j = 0u; j < 4u; j = j + 1u) {
        let w = bitcast<f32>(skin[k + 4u + j]);
        if (w != 0.0) {
            m = m + bones[s.z + skin[k + j]] * w;
        }
    }
    let m3 = mat3x3<f32>(m[0].xyz, m[1].xyz, m[2].xyz);
    let p = m * vec4<f32>(src[o], src[o + 1u], src[o + 2u], 1.0);
    let n = normalize_or_zero(m3 * vec3<f32>(src[o + 3u], src[o + 4u], src[o + 5u]));
    let t = normalize_or_zero(m3 * vec3<f32>(src[o + 6u], src[o + 7u], src[o + 8u]));
    let d = g * 46u;
    dst[d] = p.x; dst[d + 1u] = p.y; dst[d + 2u] = p.z;
    dst[d + 3u] = n.x; dst[d + 4u] = n.y; dst[d + 5u] = n.z;
    dst[d + 6u] = t.x; dst[d + 7u] = t.y; dst[d + 8u] = t.z; dst[d + 9u] = src[o + 9u];
    for (var c = 10u; c < 46u; c = c + 1u) {
        dst[d + c] = src[o + c];
    }
}
"#;

pub(crate) struct SkinExpander {
    pipeline: wgpu::ComputePipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    params: wgpu::Buffer,
    /// (first source vertex, vertices, bind poses)
    meshes: HashMap<usize, (u32, u32, Vec<Mat4>)>,
    src_cpu: Vec<f32>,
    skin_cpu: Vec<u32>,
    dirty: bool,
    src: Option<wgpu::Buffer>,
    skin: Option<wgpu::Buffer>,
    slots: Option<wgpu::Buffer>,
    bones: Option<wgpu::Buffer>,
    pub vertices: Option<wgpu::Buffer>,
    group: Option<wgpu::BindGroup>,
    slots_cpu: Vec<[u32; 4]>,
    bones_cpu: Vec<Mat4>,
    pub vertex_count: u32,
}

impl SkinExpander {
    pub fn new(device: &wgpu::Device) -> SkinExpander {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vivify skin"),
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
            label: Some("vivify skin"),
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
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vivify skin"),
            bind_group_layouts: &[Some(&bgl)],
            ..Default::default()
        });
        // its own label: async_pipelines.rs finds a primed compile by it
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("vivify skin vertices"),
            layout: Some(&layout),
            module: &module,
            entry_point: Some("skin_vertices"),
            compilation_options: Default::default(),
            cache: None,
        });
        SkinExpander {
            pipeline,
            bind_group_layout: bgl,
            params: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("vivify skin params"),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            meshes: HashMap::new(),
            src_cpu: Vec::new(),
            skin_cpu: Vec::new(),
            dirty: true,
            src: None,
            skin: None,
            slots: None,
            bones: None,
            vertices: None,
            group: None,
            slots_cpu: Vec::new(),
            bones_cpu: Vec::new(),
            vertex_count: 0,
        }
    }

    pub fn mesh(
        &mut self,
        key: usize,
        data: impl FnOnce() -> (Vec<f32>, Vec<u32>, Vec<Mat4>),
    ) -> u32 {
        if let Some(m) = self.meshes.get(&key) {
            return m.1;
        }
        let (v, s, bind) = data();
        let n = (v.len() / 46).min(s.len() / 8) as u32;
        let first = (self.src_cpu.len() / 46) as u32;
        self.src_cpu.extend_from_slice(&v[..n as usize * 46]);
        self.skin_cpu.extend_from_slice(&s[..n as usize * 8]);
        self.meshes.insert(key, (first, n, bind));
        self.dirty = true;
        n
    }

    pub fn begin(&mut self) {
        self.slots_cpu.clear();
        self.bones_cpu.clear();
        self.vertex_count = 0;
    }

    pub fn push(
        &mut self,
        key: usize,
        root_inv: Mat4,
        bone_world: impl Fn(usize) -> Mat4,
    ) -> Option<u32> {
        let (first, n, bind) = self.meshes.get(&key)?;
        let bone0 = self.bones_cpu.len() as u32;
        for (i, b) in bind.iter().enumerate() {
            self.bones_cpu.push(root_inv * bone_world(i) * *b);
        }
        if bind.is_empty() {
            self.bones_cpu.push(Mat4::IDENTITY);
        }
        let out = self.vertex_count;
        self.slots_cpu.push([*first, *n, bone0, out]);
        self.vertex_count += n;
        Some(out)
    }

    pub fn run(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.vertex_count == 0 {
            return;
        }
        let mut changed = false;
        if self.dirty {
            self.src = Some(crate::gpu::create_buffer_init(
                device,
                queue,
                &wgpu::util::BufferInitDescriptor {
                    label: Some("vivify skinned meshes"),
                    contents: bytemuck::cast_slice(&self.src_cpu),
                    usage: wgpu::BufferUsages::STORAGE,
                },
            ));
            self.skin = Some(crate::gpu::create_buffer_init(
                device,
                queue,
                &wgpu::util::BufferInitDescriptor {
                    label: Some("vivify skins"),
                    contents: bytemuck::cast_slice(&self.skin_cpu),
                    usage: wgpu::BufferUsages::STORAGE,
                },
            ));
            self.dirty = false;
            changed = true;
        }
        let slots: &[u8] = bytemuck::cast_slice(&self.slots_cpu);
        let bones: Vec<f32> = self
            .bones_cpu
            .iter()
            .flat_map(|m| m.to_cols_array())
            .collect();
        changed |= grow(
            device,
            &mut self.slots,
            slots.len() as u64,
            wgpu::BufferUsages::STORAGE,
            "vivify skin slots",
        );
        changed |= grow(
            device,
            &mut self.bones,
            (bones.len() * 4) as u64,
            wgpu::BufferUsages::STORAGE,
            "vivify skin bones",
        );
        changed |= grow(
            device,
            &mut self.vertices,
            self.vertex_count as u64 * 184,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::VERTEX,
            "vivify skinned vertices",
        );
        if changed || self.group.is_none() {
            fn b(binding: u32, buf: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
                wgpu::BindGroupEntry {
                    binding,
                    resource: buf.as_entire_binding(),
                }
            }
            self.group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("vivify skin"),
                layout: &self.bind_group_layout,
                entries: &[
                    b(0, &self.params),
                    b(1, self.slots.as_ref().unwrap()),
                    b(2, self.src.as_ref().unwrap()),
                    b(3, self.skin.as_ref().unwrap()),
                    b(4, self.bones.as_ref().unwrap()),
                    b(5, self.vertices.as_ref().unwrap()),
                ],
            }));
        }
        queue.write_buffer(
            &self.params,
            0,
            bytemuck::cast_slice(&[self.slots_cpu.len() as u32, self.vertex_count, 0, 0]),
        );
        queue.write_buffer(self.slots.as_ref().unwrap(), 0, slots);
        queue.write_buffer(
            self.bones.as_ref().unwrap(),
            0,
            bytemuck::cast_slice(&bones),
        );
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("vivify skin"),
        });
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("vivify skin"),
                timestamp_writes: None,
            });
            pass.set_bind_group(0, self.group.as_ref().unwrap(), &[]);
            let groups = self.vertex_count.div_ceil(64);
            let (x, y) = if groups > 65535 {
                (65535, groups.div_ceil(65535))
            } else {
                (groups, 1)
            };
            pass.set_pipeline(&self.pipeline);
            pass.dispatch_workgroups(x, y, 1);
        }
        queue.submit(Some(enc.finish()));
    }
}

pub(super) struct SkinnedSlot {
    pub(super) instance: usize,
    pub(super) node: usize,
    pub(super) mesh: usize,
    /// None: outside the prefab (identity)
    pub(super) bones: Vec<Option<usize>>,
    pub(super) root: Option<usize>,
    pub(super) base: Option<u32>,
}

impl VivifyRenderer {
    pub(super) fn update_skins(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.skinned.is_empty() {
            return;
        }
        let skinner = self
            .skin_expander
            .get_or_insert_with(|| crate::vivify::skinning::SkinExpander::new(device));
        skinner.begin();
        for s in self.skinned.iter_mut() {
            s.base = None;
            let inst = &self.instances[s.instance];
            if !self.active.get(s.instance).copied().unwrap_or(false)
                || !inst.active.get(s.node).copied().unwrap_or(false)
            {
                continue;
            }
            let pack = &self.pack;
            let mesh = s.mesh;
            skinner.mesh(mesh, || {
                let mt = &pack.tables.meshes[mesh];
                let sk = mt.skin.as_ref().expect("a skinned mesh");
                let words: Vec<u32> = pack
                    .blob(sk.vertices)
                    .chunks_exact(4)
                    .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                    .collect();
                let bind: Vec<Mat4> = pack
                    .floats(sk.bind_poses)
                    .chunks_exact(16)
                    .map(|c| Mat4::from_cols_slice(c))
                    .collect();
                (pack.floats(mt.vertices), words, bind)
            });
            let root = inst.world[s.root.unwrap_or(s.node)];
            let bones = &s.bones;
            s.base = skinner.push(mesh, root.inverse(), |i| {
                bones
                    .get(i)
                    .copied()
                    .flatten()
                    .and_then(|n| inst.world.get(n).copied())
                    .unwrap_or(Mat4::IDENTITY)
            });
        }
        skinner.run(device, queue);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn skin_wgsl_validates() {
        let module = naga::front::wgsl::parse_str(super::WGSL)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(super::WGSL)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::default(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(super::WGSL)));
        let ep = module
            .entry_points
            .iter()
            .find(|e| e.name == "skin_vertices")
            .expect("entry point");
        assert_eq!(ep.workgroup_size, [64, 1, 1]);
        let bindings: Vec<u32> = module
            .global_variables
            .iter()
            .filter_map(|(_, g)| g.binding.as_ref().map(|b| b.binding))
            .collect();
        assert_eq!(bindings, [0, 1, 2, 3, 4, 5]);
    }
}
