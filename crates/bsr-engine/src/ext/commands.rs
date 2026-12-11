use super::*;

impl ExtRenderer {
    pub(super) fn apply(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, answer: &[u8]) {
        let commands = match ext::decode_commands(answer) {
            Ok(c) => c,
            Err(e) => return self.fail(format!("bad answer: {e}")),
        };
        for c in commands {
            if let Err(e) = self.run(device, queue, c) {
                self.error(e);
            }
        }
        self.draws.sort_by_key(sort_key);
    }

    /// A command that doesn't decode, or runs past the answer's end, stops the module after the
    /// commands before it.
    pub(super) fn apply_in_place(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        answer: &dyn AnswerBytes,
    ) {
        let len = answer.len();
        // window[k] is the answer's byte window_at + k
        let mut window: Vec<u8> = Vec::new();
        let mut window_at = 0;
        let mut own: Vec<u8> = Vec::new();
        let mut at = 0;
        while at < len {
            if len - at < 6 {
                return self.fail("bad answer: a command header past its end".into());
            }
            if at < window_at || at + 6 > window_at + window.len() {
                fill_window(answer, &mut window, &mut window_at, at);
            }
            let head = &window[at - window_at..at - window_at + 6];
            let tag = u16::from_le_bytes([head[0], head[1]]);
            let n = u32::from_le_bytes([head[2], head[3], head[4], head[5]]) as usize;
            if n > len - at - 6 {
                return self.fail("bad answer: a command past its end".into());
            }
            if (tag == WRITE_BUFFER || tag == WRITE_TEXTURE) && n > IN_PLACE_CHUNK {
                if let Err(e) = self.write_in_place(device, queue, answer, tag, at + 6, n) {
                    self.error(e);
                }
                at += 6 + n;
                continue;
            }
            let bytes: &[u8] = if 6 + n > IN_PLACE_WINDOW {
                own.clear();
                own.resize(6 + n, 0);
                answer.read(at, &mut own);
                &own
            } else {
                if at + 6 + n > window_at + window.len() {
                    fill_window(answer, &mut window, &mut window_at, at);
                }
                &window[at - window_at..at - window_at + 6 + n]
            };
            let command = match ext::decode_commands(bytes) {
                Ok(mut c) if c.len() == 1 => c.pop().unwrap(),
                Ok(_) => return self.fail("bad answer: a command's length".into()),
                Err(e) => return self.fail(format!("bad answer: {e}")),
            };
            if let Err(e) = self.run(device, queue, command) {
                self.error(e);
            }
            at += 6 + n;
        }
        self.draws.sort_by_key(sort_key);
    }

    pub(super) fn write_in_place(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        answer: &dyn AnswerBytes,
        tag: u16,
        at: usize,
        n: usize,
    ) -> Result<(), String> {
        let header = if tag == WRITE_BUFFER { 16 } else { 40 };
        if n < header {
            return Err("bad write: its header".into());
        }
        let mut head = [0u8; 40];
        answer.read(at, &mut head[..header]);
        let word = |k: usize| u32::from_le_bytes([head[k], head[k + 1], head[k + 2], head[k + 3]]);
        if tag == WRITE_BUFFER {
            // id u32, offset u64, data (u32 length, bytes)
            let id = word(0);
            let offset = word(4) as u64 | (word(8) as u64) << 32;
            let len = word(12) as usize;
            if len > n - 16 {
                return Err(format!("bad write: buffer {id}'s data past its end"));
            }
            let b = self
                .buffers
                .get(&id)
                .ok_or_else(|| format!("write: no buffer {id}"))?;
            // WebGPU's writeBuffer takes 4-byte multiples at 4-byte offsets
            if offset % 4 != 0 || offset + (len as u64).next_multiple_of(4) > b.size() {
                return Err(format!(
                    "write: buffer {id} at {offset} + {len} of {}",
                    b.size()
                ));
            }
            let mut chunk = vec![0u8; IN_PLACE_CHUNK.min(len.next_multiple_of(4))];
            let mut k = 0;
            while k < len {
                let m = IN_PLACE_CHUNK.min(len - k);
                let padded = m.next_multiple_of(4);
                answer.read(at + 16 + k, &mut chunk[..m]);
                chunk[m..padded].fill(0);
                queue.write_buffer(b, offset + k as u64, &chunk[..padded]);
                k += m;
            }
            return Ok(());
        }
        // id u32, mip u32, origin [u32; 3], size [u32; 3], bytes_per_row u32, data (u32 length,
        // bytes)
        let (id, mip) = (word(0), word(4));
        let origin = [word(8), word(12), word(16)];
        let size = [word(20), word(24), word(28)];
        let bytes_per_row = word(32);
        let len = word(36) as usize;
        if len > n - 40 {
            return Err(format!("bad write: texture {id}'s data past its end"));
        }
        let t = self
            .textures
            .get(&id)
            .ok_or_else(|| format!("write: no texture {id}"))?;
        // One write, never in rows: a partial write of a fresh layer makes Dawn clear the whole
        // layer first (lazy initialization), several times slower.
        let write = TextureWrite {
            mip,
            origin,
            size,
            bytes_per_row,
            at: at + 40,
            len,
        };
        let (done, e) = crate::vivify::scoped(device, || answer.write_texture(queue, t, &write));
        if let Some(done) = done {
            done.map_err(|e| format!("write texture {id}: {e}"))?;
            crate::gpu::staged(queue, write.len);
            return checked(e, || format!("write texture {id}"));
        }
        let mut data = vec![0u8; write.len];
        answer.read(write.at, &mut data);
        let (_, e) = crate::vivify::scoped(device, || {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: t,
                    mip_level: mip,
                    origin: wgpu::Origin3d {
                        x: origin[0],
                        y: origin[1],
                        z: origin[2],
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(size[1]),
                },
                wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: size[2].max(1),
                },
            )
        });
        crate::gpu::staged(queue, data.len());
        checked(e, || format!("write texture {id}"))
    }

    pub(super) fn run(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        c: Command<'_>,
    ) -> Result<(), String> {
        let made = match &c {
            Command::Shader { id, .. } => Some((Kind::Shader, *id)),
            Command::Layout { id, .. } => Some((Kind::Layout, *id)),
            Command::RenderPipeline(d) => Some((Kind::RenderPipeline, d.id)),
            Command::ComputePipeline { id, .. } => Some((Kind::ComputePipeline, *id)),
            Command::Buffer { id, .. } => Some((Kind::Buffer, *id)),
            Command::Texture { id, .. } => Some((Kind::Texture, *id)),
            Command::View { id, .. } => Some((Kind::View, *id)),
            Command::Sampler { id, .. } => Some((Kind::Sampler, *id)),
            Command::BindGroup { id, .. } => Some((Kind::BindGroup, *id)),
            _ => None,
        };
        if let Some((kind, id)) = made {
            self.made(kind, id);
        }
        match c {
            Command::Version { version, name } => {
                self.version = Some(version);
                self.name = name.to_string();
            }
            Command::Log { level, text } => match level {
                ext::LogLevel::Error => log::error!("extension {}: {text}", self.name),
                ext::LogLevel::Warn => log::warn!("extension {}: {text}", self.name),
                ext::LogLevel::Info => log::info!("extension {}: {text}", self.name),
                ext::LogLevel::Debug => log::debug!("extension {}: {text}", self.name),
            },
            Command::Shader { id, source } => {
                let (m, e) = crate::vivify::scoped(device, || {
                    device.create_shader_module(wgpu::ShaderModuleDescriptor {
                        label: Some(&format!("ext shader {id}")),
                        source: wgpu::ShaderSource::Wgsl(source.into()),
                    })
                });
                self.shaders.insert(id, m);
                checked(e, || format!("shader {id}"))?;
            }
            Command::Layout { id, entries } => {
                let entries: Vec<wgpu::BindGroupLayoutEntry> =
                    entries.iter().map(layout_entry).collect();
                let (l, e) = crate::vivify::scoped(device, || {
                    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some(&format!("ext layout {id}")),
                        entries: &entries,
                    })
                });
                self.layouts.insert(id, l);
                checked(e, || format!("layout {id}"))?;
            }
            Command::RenderPipeline(desc) => {
                let mut bytes = Vec::new();
                Command::RenderPipeline(desc.clone()).put(&mut bytes);
                self.pipeline_commands.insert(desc.id, bytes);
                self.pipelines.remove(&desc.id);
                self.build_render(device, desc.id)?;
            }
            Command::ComputePipeline {
                id,
                shader,
                entry,
                layouts,
            } => {
                let module = self
                    .shaders
                    .get(&shader)
                    .ok_or_else(|| format!("compute pipeline {id}: no shader {shader}"))?
                    .clone();
                let layouts = layouts
                    .iter()
                    .map(|l| {
                        self.layouts
                            .get(l)
                            .cloned()
                            .ok_or_else(|| format!("compute pipeline {id}: no layout {l}"))
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let (label, entry) = (format!("ext{} compute {id}", self.tag), entry.to_string());
                let labels = vec![format!("compute:{label}")];
                let make: compile::Make = Box::new(move |device| {
                    let layouts: Vec<Option<&wgpu::BindGroupLayout>> =
                        layouts.iter().map(Some).collect();
                    let (p, e) = crate::vivify::scoped(device, || {
                        let layout =
                            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                                label: Some(&label),
                                bind_group_layouts: &layouts,
                                ..Default::default()
                            });
                        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                            label: Some(&label),
                            layout: Some(&layout),
                            module: &module,
                            entry_point: Some(&entry),
                            compilation_options: Default::default(),
                            cache: None,
                        })
                    });
                    checked(e, || format!("compute pipeline {id}"))?;
                    Ok(Built::Compute(p))
                });
                self.computes.remove(&id);
                self.compute_ids.insert(id);
                self.building.remove(&Key::Compute(id));
                match self.compiler.build(
                    device,
                    Key::Compute(id),
                    labels,
                    make,
                    self.sync_pipelines,
                ) {
                    Some(built) => {
                        if let Built::Compute(p) = built? {
                            self.computes.insert(id, p);
                        }
                    }
                    None => self.building_since(Key::Compute(id), Kind::ComputePipeline, id),
                }
            }
            Command::Buffer { id, size, usage } => {
                let (b, e) = crate::vivify::scoped(device, || {
                    device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some(&format!("ext buffer {id}")),
                        size: size.max(4).next_multiple_of(4),
                        usage: buffer_usage(usage),
                        mapped_at_creation: false,
                    })
                });
                self.buffers.insert(id, b);
                checked(e, || format!("buffer {id}"))?;
            }
            Command::Texture { id, desc } => {
                let (dimension, layers) = match desc.dim {
                    ext::TextureDim::D3 => (wgpu::TextureDimension::D3, desc.layers.max(1)),
                    _ => (wgpu::TextureDimension::D2, desc.layers.max(1)),
                };
                let (t, e) = crate::vivify::scoped(device, || {
                    device.create_texture(&wgpu::TextureDescriptor {
                        label: Some(&format!("ext texture {id}")),
                        size: wgpu::Extent3d {
                            width: desc.width.max(1),
                            height: desc.height.max(1),
                            depth_or_array_layers: layers,
                        },
                        mip_level_count: desc.mips.max(1),
                        sample_count: 1,
                        dimension,
                        format: texture_format(desc.format),
                        usage: texture_usage(desc.usage),
                        view_formats: &[],
                    })
                });
                self.textures.insert(id, t);
                checked(e, || format!("texture {id}"))?;
            }
            Command::View { id, desc } => {
                let t = self
                    .textures
                    .get(&desc.texture)
                    .ok_or_else(|| format!("view {id}: no texture {}", desc.texture))?;
                let v = t.create_view(&wgpu::TextureViewDescriptor {
                    label: Some(&format!("ext view {id}")),
                    dimension: Some(view_dimension(desc.dim)),
                    base_mip_level: desc.base_mip,
                    mip_level_count: (desc.mips > 0).then_some(desc.mips),
                    base_array_layer: desc.base_layer,
                    array_layer_count: (desc.layers > 0).then_some(desc.layers),
                    ..Default::default()
                });
                self.views.insert(id, v);
            }
            Command::Sampler { id, desc } => {
                let s = device.create_sampler(&wgpu::SamplerDescriptor {
                    label: Some(&format!("ext sampler {id}")),
                    address_mode_u: address_mode(desc.address[0]),
                    address_mode_v: address_mode(desc.address[1]),
                    address_mode_w: address_mode(desc.address[2]),
                    mag_filter: filter_mode(desc.mag),
                    min_filter: filter_mode(desc.min),
                    mipmap_filter: mipmap_filter_mode(desc.mip),
                    lod_min_clamp: desc.lod_min,
                    lod_max_clamp: desc.lod_max,
                    compare: desc.compare.map(compare),
                    anisotropy_clamp: desc.anisotropy.max(1),
                    border_color: None,
                });
                self.samplers.insert(id, s);
            }
            Command::BindGroup {
                id,
                layout,
                entries,
            } => {
                let l = self
                    .layouts
                    .get(&layout)
                    .ok_or_else(|| format!("bind group {id}: no layout {layout}"))?;
                let mut resources = Vec::with_capacity(entries.len());
                for en in &entries {
                    let resource = match en.resource {
                        ext::Resource::Buffer {
                            id: b,
                            offset,
                            size,
                        } => {
                            let buffer = self
                                .buffers
                                .get(&b)
                                .ok_or_else(|| format!("bind group {id}: no buffer {b}"))?;
                            wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer,
                                offset,
                                size: wgpu::BufferSize::new(size),
                            })
                        }
                        ext::Resource::View(v) => wgpu::BindingResource::TextureView(
                            self.views
                                .get(&v)
                                .ok_or_else(|| format!("bind group {id}: no view {v}"))?,
                        ),
                        ext::Resource::Sampler(s) => wgpu::BindingResource::Sampler(
                            self.samplers
                                .get(&s)
                                .ok_or_else(|| format!("bind group {id}: no sampler {s}"))?,
                        ),
                    };
                    resources.push(wgpu::BindGroupEntry {
                        binding: en.binding,
                        resource,
                    });
                }
                let (g, e) = crate::vivify::scoped(device, || {
                    device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some(&format!("ext group {id}")),
                        layout: l,
                        entries: &resources,
                    })
                });
                self.groups.insert(id, g);
                checked(e, || format!("bind group {id}"))?;
            }
            Command::Free { kind, id } => {
                let found = match kind {
                    Kind::Shader => self.shaders.remove(&id).is_some(),
                    Kind::Layout => self.layouts.remove(&id).is_some(),
                    Kind::RenderPipeline => {
                        self.compiler.cancel(Key::Render(id));
                        self.building.remove(&Key::Render(id));
                        self.pipelines.remove(&id);
                        self.pipeline_commands.remove(&id).is_some()
                    }
                    Kind::ComputePipeline => {
                        self.compiler.cancel(Key::Compute(id));
                        self.building.remove(&Key::Compute(id));
                        self.computes.remove(&id);
                        self.compute_ids.remove(&id)
                    }
                    Kind::Buffer => self.buffers.remove(&id).is_some(),
                    Kind::Texture => self.textures.remove(&id).is_some(),
                    Kind::View => self.views.remove(&id).is_some(),
                    Kind::Sampler => self.samplers.remove(&id).is_some(),
                    Kind::BindGroup => self.groups.remove(&id).is_some(),
                };
                self.seqs.remove(&(kind, id));
                if !found {
                    return Err(format!("free: no {kind:?} {id}"));
                }
            }
            Command::WriteBuffer { id, offset, data } => {
                let b = self
                    .buffers
                    .get(&id)
                    .ok_or_else(|| format!("write: no buffer {id}"))?;
                // WebGPU's writeBuffer takes 4-byte multiples at 4-byte offsets
                if offset % 4 != 0 || offset + (data.len() as u64).next_multiple_of(4) > b.size() {
                    return Err(format!(
                        "write: buffer {id} at {offset} + {} of {}",
                        data.len(),
                        b.size()
                    ));
                }
                if data.len() % 4 == 0 {
                    queue.write_buffer(b, offset, data);
                } else {
                    let mut padded = data.to_vec();
                    padded.resize(data.len().next_multiple_of(4), 0);
                    queue.write_buffer(b, offset, &padded);
                }
            }
            Command::WriteTexture {
                id,
                mip,
                origin,
                size,
                bytes_per_row,
                data,
            } => {
                let t = self
                    .textures
                    .get(&id)
                    .ok_or_else(|| format!("write: no texture {id}"))?;
                let (_, e) = crate::vivify::scoped(device, || {
                    queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: t,
                            mip_level: mip,
                            origin: wgpu::Origin3d {
                                x: origin[0],
                                y: origin[1],
                                z: origin[2],
                            },
                            aspect: wgpu::TextureAspect::All,
                        },
                        data,
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(bytes_per_row),
                            rows_per_image: Some(size[1]),
                        },
                        wgpu::Extent3d {
                            width: size[0],
                            height: size[1],
                            depth_or_array_layers: size[2].max(1),
                        },
                    )
                });
                crate::gpu::staged(queue, data.len());
                checked(e, || format!("write texture {id}"))?;
            }
            Command::CopyBuffer {
                src,
                src_offset,
                dst,
                dst_offset,
                size,
            } => self.work.push((
                Work::Copy {
                    src,
                    src_offset,
                    dst,
                    dst_offset,
                    size,
                },
                self.calls,
            )),
            Command::Dispatch {
                pipeline,
                groups,
                count,
            } => self.work.push((
                Work::Dispatch {
                    pipeline,
                    groups,
                    count,
                },
                self.calls,
            )),
            Command::OffscreenPass {
                color,
                clear,
                draws,
            } => self.work.push((
                Work::Offscreen {
                    color,
                    clear,
                    draws,
                },
                self.calls,
            )),
            Command::Draw(d) => self.draws.push(d),
            Command::HideVanilla(h) => self.hide = h,
            Command::ScreenPass { draws, composite } => self.screen = Some((draws, composite)),
        }
        Ok(())
    }
}

pub(super) fn fill_window(
    answer: &dyn AnswerBytes,
    window: &mut Vec<u8>,
    window_at: &mut usize,
    at: usize,
) {
    let m = IN_PLACE_WINDOW.min(answer.len() - at);
    window.resize(m, 0);
    answer.read(at, window);
    *window_at = at;
}

pub(super) fn checked(e: Option<String>, what: impl FnOnce() -> String) -> Result<(), String> {
    match e {
        Some(e) => Err(format!("{}: {}", what(), crate::vivify::one_line(&e))),
        None => Ok(()),
    }
}
