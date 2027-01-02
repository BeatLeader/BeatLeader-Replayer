use super::*;

#[derive(Default)]
pub(in crate::vivify) struct TessellationCheck {
    pub(in crate::vivify) state: u8,
    pub(in crate::vivify) draws: Vec<usize>,
    pub(super) staging: Option<wgpu::Buffer>,
    pub(in crate::vivify) read: Option<Readback>,
}

pub(in crate::vivify) const TESS_ENTRIES: [&str; 3] = ["count", "scan", "emit"];

impl VivifyRenderer {
    /// Diagnostic (bsr-shot --vivify-digest); native only: a blocking read-back.
    pub fn tess_headers(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Vec<String> {
        let mut out = Vec::new();
        let mut tess: Vec<usize> = self
            .geo_out
            .iter()
            .filter(|(_, o)| o.tess)
            .map(|(&di, _)| di)
            .collect();
        tess.sort();
        for di in tess {
            let o = &self.geo_out[&di];
            let read = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("tess header dump"),
                size: 48,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut enc = device.create_command_encoder(&Default::default());
            enc.copy_buffer_to_buffer(&o.buf, 0, &read, 0, 48);
            queue.submit(Some(enc.finish()));
            read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            let Ok(view) = read.slice(..).get_mapped_range() else {
                continue;
            };
            let w: Vec<u32> = bytemuck::cast_slice::<u8, u32>(&view).to_vec();
            out.push(format!(
                "tess draw {di} ({}): header {w:?}",
                self.pack.tables.materials[self.draws[di].material].name
            ));
        }
        out
    }

    fn tess_buffer(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        di: usize,
        g: &pack::GeometryProgram,
        first: u32,
        patches: u32,
        base: i32,
        capacity: u32,
    ) -> bool {
        if !crate::gpu::INDIRECT_DRAWS.load(std::sync::atomic::Ordering::Relaxed) {
            return false;
        }
        let lim = device.limits();
        let max = (lim.max_storage_buffer_binding_size as u64).min(lim.max_buffer_size);
        let fixed = g.tess_words(patches, 0) * 4;
        if patches == 0 || fixed > max {
            return false;
        }
        let capacity = capacity.min(((max - fixed) / (g.record_words as u64 * 4)) as u32);
        let bytes = g.tess_words(patches, capacity) * 4;
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vivify tessellation records"),
            size: bytes,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::INDIRECT,
            mapped_at_creation: false,
        });
        let mut header = vec![0u32; g.tess.map_or(8, |t| t.header_words) as usize];
        header[..4].copy_from_slice(&[first, patches, base as u32, capacity]);
        if header.len() >= 12 {
            header[9] = 1;
        }
        queue.write_buffer(&buf, 0, bytemuck::cast_slice(&header));
        if let Some(o) = self.geo_out.remove(&di) {
            self.geo_bytes = self.geo_bytes.saturating_sub(o.buf.size());
        }
        self.geo_bytes += bytes;
        self.geo_out.insert(
            di,
            GeometryOutput {
                buf,
                prims: capacity,
                group: None,
                tess: true,
                patches,
                sizing: None,
                source: 0,
            },
        );
        self.regroup(device, di);
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn tess_first(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        di: usize,
        g: &pack::GeometryProgram,
        first: u32,
        patches: u32,
        base: i32,
    ) -> bool {
        if !self.tess_buffer(device, queue, di, g, first, patches, base, 0) {
            return false;
        }
        let program = self.draws[di].program;
        let (Some(pipes), Some(o)) = (self.geo_pipes.get(&program), self.geo_out.get(&di)) else {
            return false;
        };
        let Some(group) = o.group.as_ref() else {
            return false;
        };
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vivify tessellation count"),
            size: 32,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("vivify tessellation count"),
        });
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("vivify tessellation count"),
                timestamp_writes: None,
            });
            pass.set_bind_group(0, group, &[]);
            let (x, y) = geo_groups(patches);
            pass.set_pipeline(&pipes[0]);
            pass.dispatch_workgroups(x, y, 1);
            pass.set_pipeline(&pipes[1]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        enc.copy_buffer_to_buffer(&o.buf, 0, &staging, 0, 32);
        queue.submit(Some(enc.finish()));
        let read = Readback::start(staging);
        if let Some(o) = self.geo_out.get_mut(&di) {
            o.sizing = Some(read);
        }
        #[cfg(not(target_arch = "wasm32"))]
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        self.tess_sized(device, queue, di)
    }

    pub(super) fn tess_sized(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        di: usize,
    ) -> bool {
        let Some(o) = self.geo_out.get_mut(&di) else {
            return false;
        };
        let Some(read) = o.sizing.as_ref() else {
            return true;
        };
        let words = match read.poll() {
            ReadState::Pending => return false,
            ReadState::Done(words) => Some(words),
            ReadState::Failed => None,
        };
        o.sizing = None;
        let material = self.pack.tables.materials[self.draws[di].material]
            .name
            .clone();
        let Some(w) = words.filter(|w| w.len() >= 8) else {
            self.log.push(format!("tessellation draw {di} ({material}): its first count was not read back; not drawn until a growth check"));
            return false;
        };
        let Some(g) = self.pack.tables.programs[self.draws[di].program]
            .reflection
            .geometry
        else {
            return false;
        };
        let needed = w[5];
        let ok = self.tess_buffer(device, queue, di, &g, w[0], w[1], w[2] as i32, needed + 64);
        let slots = self.geo_out.get(&di).map_or(0, |o| o.prims);
        self.log.push(format!(
            "tessellation draw {di} ({material}): {} patches, {needed} triangles, {slots} slots{}",
            w[1],
            if ok {
                ""
            } else {
                ": past the device's limits, not drawn"
            }
        ));
        ok
    }

    pub(super) fn tess_check_poll(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let mut grow = Vec::new();
        {
            let mut c = self.tess_check.borrow_mut();
            match c.state {
                1 => match c.staging.take() {
                    Some(s) => {
                        c.read = Some(Readback::start(s));
                        c.state = 2;
                    }
                    None => c.state = 0,
                },
                2 => {
                    let result = c.read.as_ref().map_or(ReadState::Failed, Readback::poll);
                    if !matches!(result, ReadState::Pending) {
                        if let ReadState::Done(w) = result {
                            grow = c.draws.iter().zip(&w).map(|(&di, &n)| (di, n)).collect();
                        }
                        c.staging = c.read.take().map(|r| r.buffer);
                        c.state = 0;
                    }
                }
                _ => {}
            }
        }
        for (di, needed) in grow {
            let Some(o) = self.geo_out.get(&di) else {
                continue;
            };
            if !o.tess || o.sizing.is_some() || needed <= o.prims {
                continue;
            }
            let Some(g) = self.pack.tables.programs[self.draws[di].program]
                .reflection
                .geometry
            else {
                continue;
            };
            let Some(&(first, _, base)) = self
                .meshes
                .get(self.draws[di].mesh)
                .and_then(|m| m.submeshes.get(self.draws[di].submesh))
            else {
                continue;
            };
            let patches = o.patches;
            self.tess_buffer(
                device,
                queue,
                di,
                &g,
                first,
                patches,
                base,
                needed + needed / 4 + 64,
            );
            let slots = self.geo_out.get(&di).map_or(0, |o| o.prims);
            self.log.push(format!(
                "tessellation draw {di}: grown to {slots} slots ({needed} triangles needed)"
            ));
        }
        let mut c = self.tess_check.borrow_mut();
        if c.state == 0 {
            let draws: Vec<usize> = self
                .geo_main
                .iter()
                .copied()
                .filter(|di| {
                    self.geo_out
                        .get(di)
                        .is_some_and(|o| o.tess && o.sizing.is_none())
                })
                .collect();
            if !draws.is_empty() {
                let size = 4 * draws.len() as u64;
                if c.staging.as_ref().is_none_or(|s| s.size() < size) {
                    c.staging = Some(device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("vivify tessellation growth"),
                        size: size.next_power_of_two().max(16),
                        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                        mapped_at_creation: false,
                    }));
                }
            }
            c.draws = draws;
        }
    }
}
