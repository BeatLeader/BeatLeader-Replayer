use super::*;

mod tessellation;

pub(super) use tessellation::{TessellationCheck, TESS_ENTRIES};

pub(super) struct GeometryPrepass {
    pub(super) cs: wgpu::ShaderModule,
    pub(super) bind_group_layout: wgpu::BindGroupLayout,
    pub(super) layout: wgpu::PipelineLayout,
    pub(super) bindings: Vec<u32>,
}

pub(super) struct GeometryOutput {
    pub(super) buf: wgpu::Buffer,
    pub(super) prims: u32,
    pub(super) group: Option<wgpu::BindGroup>,
    pub(super) tess: bool,
    pub(super) patches: u32,
    pub(super) sizing: Option<Readback>,
    pub(super) source: u64,
}

pub(super) const GEO_IDLE: f32 = 2.0;

pub(super) fn geo_groups(n: u32) -> (u32, u32) {
    let groups = n.div_ceil(pack::GEOMETRY_WORKGROUP);
    if groups > 65535 {
        (65535, groups.div_ceil(65535))
    } else {
        (groups, 1)
    }
}

impl VivifyRenderer {
    fn ensure_geo(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, di: usize) -> bool {
        let (program, mesh, submesh) = (
            self.draws[di].program,
            self.draws[di].mesh,
            self.draws[di].submesh,
        );
        let Some(g) = self.pack.tables.programs[program].reflection.geometry else {
            return false;
        };
        if !g.inline && !self.geo_pipeline(device, program) {
            return false;
        }
        if self.draws[di].particle.is_some() {
            return self.ensure_particle_geo(device, queue, di, &g);
        }
        if let Some(o) = self.geo_out.get(&di) {
            if o.sizing.is_none() {
                return true;
            }
            return self.tess_sized(device, queue, di);
        }
        let Some(&(first, count, base)) =
            self.meshes.get(mesh).and_then(|m| m.submeshes.get(submesh))
        else {
            return false;
        };
        let prims = count / g.primitive_vertices.max(1);
        if g.tess.is_some() {
            return self.tess_first(device, queue, di, &g, first, prims, base);
        }
        let bytes = if g.inline {
            16
        } else {
            (4 + prims as u64 * g.record_words as u64) * 4
        };
        let lim = device.limits();
        if prims == 0
            || bytes > lim.max_storage_buffer_binding_size as u64
            || bytes > lim.max_buffer_size
        {
            return false;
        }
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vivify geometry records"),
            size: bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(
            &buf,
            0,
            bytemuck::cast_slice(&[first, prims, base as u32, 0]),
        );
        self.geo_bytes += bytes;
        self.geo_out.insert(
            di,
            GeometryOutput {
                buf,
                prims,
                group: None,
                tess: false,
                patches: prims,
                sizing: None,
                source: 0,
            },
        );
        self.regroup(device, di);
        true
    }

    fn ensure_particle_geo(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        di: usize,
        g: &pack::GeometryProgram,
    ) -> bool {
        let Some(slot) = self.draws[di].particle else {
            return false;
        };
        let (first, count) = self.particle_slots[slot].range;
        let prims = count / 3;
        let lim = device.limits();
        let cap = (lim.max_storage_buffer_binding_size as u64).min(lim.max_buffer_size);
        let need = (4 + prims as u64 * g.record_words as u64) * 4;
        let source = self.particle_expander.as_ref().and_then(|x| {
            let (v, i) = (x.vertices.as_ref()?, x.indices.as_ref()?);
            (v.size() <= cap && i.size() <= cap).then_some(x.generation)
        });
        let (Some(source), true, true) = (
            source,
            g.primitive_vertices == 3 && g.tess.is_none() && !g.inline,
            prims > 0 && need <= cap,
        ) else {
            if let Some(o) = self.geo_out.get_mut(&di) {
                o.prims = 0;
            }
            return false;
        };
        if self.geo_out.get(&di).is_none_or(|o| o.buf.size() < need) {
            let bytes = need.next_power_of_two().min(cap);
            let buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("vivify geometry records"),
                size: bytes,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            if let Some(o) = self.geo_out.remove(&di) {
                self.geo_bytes = self.geo_bytes.saturating_sub(o.buf.size());
            }
            self.geo_bytes += bytes;
            self.geo_out.insert(
                di,
                GeometryOutput {
                    buf,
                    prims,
                    group: None,
                    tess: false,
                    patches: prims,
                    sizing: None,
                    source: u64::MAX,
                },
            );
        }
        let o = self.geo_out.get_mut(&di).unwrap();
        o.prims = prims;
        o.patches = prims;
        queue.write_buffer(&o.buf, 0, bytemuck::cast_slice(&[first, prims, 0, 0]));
        if std::mem::replace(&mut o.source, source) != source {
            self.regroup(device, di);
        }
        true
    }

    /// A bind group keeps its buffer alive: the groups are made again without them.
    pub(super) fn free_geometry_records(&mut self, device: &wgpu::Device, time: f32) {
        self.last_active
            .resize(self.instances.len(), f32::NEG_INFINITY);
        for (i, &on) in self.active.iter().enumerate() {
            if on {
                self.last_active[i] = time;
            }
        }
        if self.geo_out.is_empty() {
            return;
        }
        let idle = |i: usize| {
            !self.active.get(i).copied().unwrap_or(false)
                && (time - self.last_active[i]).abs() > GEO_IDLE
        };
        let gone: Vec<usize> = self
            .geo_out
            .keys()
            .copied()
            .filter(|&di| idle(self.draws[di].instance))
            .collect();
        for di in gone {
            if let Some(o) = self.geo_out.remove(&di) {
                self.geo_bytes = self.geo_bytes.saturating_sub(o.buf.size());
            }
            self.geo_faces.retain(|k, _| k.0 != di);
            self.regroup(device, di);
        }
    }

    fn geo_pipeline(&mut self, device: &wgpu::Device, program: usize) -> bool {
        if self.geo_pipes.contains_key(&program) {
            return true;
        }
        let Some(g) = self
            .programs
            .get(program)
            .and_then(|p| p.as_ref())
            .and_then(|p| p.geometry.as_ref())
        else {
            return false;
        };
        // a label per entry point: the page's priming shim finds a primed compile by its label
        let shader = self.pack.tables.programs[program].shader.clone();
        let pipes = self
            .geo_entries(program)
            .iter()
            .map(|e| {
                device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some(&format!("vivify geometry {shader} #{program} {e}")),
                    layout: Some(&g.layout),
                    module: &g.cs,
                    entry_point: Some(e),
                    compilation_options: Default::default(),
                    cache: None,
                })
            })
            .collect();
        self.geo_pipes.insert(program, pipes);
        true
    }

    pub(super) fn geo_entries(&self, program: usize) -> &'static [&'static str] {
        match self.pack.tables.programs[program]
            .reflection
            .geometry
            .as_ref()
            .and_then(|g| g.tess)
        {
            Some(_) => &TESS_ENTRIES,
            None => &["main"],
        }
    }

    pub(super) fn prime_geo(&mut self, device: &wgpu::Device, program: usize) {
        if self.geo_pipes.contains_key(&program) || !self.geo_primed.insert(program) {
            return;
        }
        let Some(g) = self
            .programs
            .get(program)
            .and_then(|p| p.as_ref())
            .and_then(|p| p.geometry.as_ref())
        else {
            return;
        };
        let shader = self.pack.tables.programs[program].shader.clone();
        for e in self.geo_entries(program) {
            let _stand_in = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(&format!("vivify geometry {shader} #{program} {e}")),
                layout: Some(&g.layout),
                module: &g.cs,
                entry_point: Some(e),
                compilation_options: Default::default(),
                cache: None,
            });
        }
    }

    pub(super) fn geo_ready(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        sel: &[usize],
    ) -> Vec<usize> {
        let mut out = Vec::new();
        for &di in sel {
            let d = &self.draws[di];
            if d.caster
                || self.pack.tables.programs[d.program]
                    .reflection
                    .geometry
                    .is_none()
            {
                continue;
            }
            if self.ensure_geo(device, queue, di) {
                out.push(di);
            }
        }
        out
    }

    pub(super) fn encode_geo(
        &self,
        enc: &mut wgpu::CommandEncoder,
        ready: &[usize],
        face: Option<u8>,
    ) {
        if ready.is_empty() {
            return;
        }
        let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("vivify geometry"),
            timestamp_writes: None,
        });
        let (mut n, mut prims) = self.geo_frame.get();
        for &di in ready {
            let (Some(pipe), Some(out)) = (
                self.geo_pipes.get(&self.draws[di].program),
                self.geo_out.get(&di),
            ) else {
                continue;
            };
            let group = match face {
                None => out.group.as_ref(),
                Some(f) => self.geo_faces.get(&(di, f)),
            };
            let Some(group) = group else { continue };
            pass.set_bind_group(0, group, &[]);
            if out.tess {
                if pipe.len() < 3 || out.sizing.is_some() {
                    continue;
                }
                let (x, y) = geo_groups(out.patches);
                pass.set_pipeline(&pipe[0]);
                pass.dispatch_workgroups(x, y, 1);
                pass.set_pipeline(&pipe[1]);
                pass.dispatch_workgroups(1, 1, 1);
                pass.set_pipeline(&pipe[2]);
                pass.dispatch_workgroups(x, y, 1);
                n += 1;
                prims += out.patches as u64;
                continue;
            }
            let Some(pipe) = pipe.first() else { continue };
            pass.set_pipeline(pipe);
            let (x, y) = geo_groups(out.prims);
            pass.dispatch_workgroups(x, y, 1);
            n += 1;
            prims += out.prims as u64;
        }
        self.geo_frame.set((n, prims));
        drop(pass);
        if face.is_none() && std::ptr::eq(ready, self.geo_main.as_slice()) {
            let mut c = self.tess_check.borrow_mut();
            if c.state == 0 && !c.draws.is_empty() {
                if let Some(staging) = c.staging.as_ref() {
                    for (k, di) in c.draws.iter().enumerate() {
                        if let Some(o) = self.geo_out.get(di) {
                            enc.copy_buffer_to_buffer(&o.buf, 20, staging, 4 * k as u64, 4);
                        }
                    }
                    c.state = 1;
                }
            }
        }
    }

    pub(super) fn prepare_geometry_draws(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.geo_list.0 != self.draws.len() {
            self.geo_list = (
                self.draws.len(),
                (0..self.draws.len())
                    .filter(|&di| {
                        self.pack.tables.programs[self.draws[di].program]
                            .reflection
                            .geometry
                            .is_some()
                    })
                    .collect(),
            );
        }
        let shown: Vec<usize> = self
            .geo_list
            .1
            .iter()
            .copied()
            .filter(|&di| self.visible[di] && self.draws[di].pipe.is_some())
            .collect();
        self.geo_main = self.geo_ready(device, queue, &shown);
        self.tess_check_poll(device, queue);
    }
}
