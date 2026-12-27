use super::*;

impl VivifyRenderer {
    /// Diagnostic (bsr-shot --vivify-probe-dump); native only: a blocking read-back.
    pub fn probe_faces_rgba8(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Vec<(usize, u32, [Vec<u8>; 6])> {
        let mut out = Vec::new();
        for (k, g) in self.probes.iter().enumerate() {
            let Some((tex, _)) = &g.cube else { continue };
            let (size, half) = (g.size, g.format == wgpu::TextureFormat::Rgba16Float);
            let bpp = if half { 8 } else { 4 };
            let row = (size * bpp).div_ceil(256) * 256;
            let buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("probe dump"),
                size: (row * size * 6) as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut enc = device.create_command_encoder(&Default::default());
            for face in 0..6u32 {
                enc.copy_texture_to_buffer(
                    wgpu::TexelCopyTextureInfo {
                        texture: tex,
                        mip_level: 0,
                        origin: wgpu::Origin3d {
                            x: 0,
                            y: 0,
                            z: face,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyBufferInfo {
                        buffer: &buf,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: (row * size * face) as u64,
                            bytes_per_row: Some(row),
                            rows_per_image: Some(size),
                        },
                    },
                    wgpu::Extent3d {
                        width: size,
                        height: size,
                        depth_or_array_layers: 1,
                    },
                );
            }
            queue.submit(Some(enc.finish()));
            buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            let Ok(view) = buf.slice(..).get_mapped_range() else {
                continue;
            };
            let data = view.to_vec();
            let enc8 = |v: f32| {
                // NaN as 0, as the GPU converts float to unorm (the 8-bit probes' bytes)
                let v = if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) };
                let s = if v <= 0.0031308 {
                    v * 12.92
                } else {
                    1.055 * v.powf(1.0 / 2.4) - 0.055
                };
                (s * 255.0 + 0.5) as u8
            };
            let faces: [Vec<u8>; 6] = std::array::from_fn(|face| {
                let mut px = Vec::with_capacity((size * size * 4) as usize);
                for y in 0..size {
                    let base = (row * size * face as u32 + row * y) as usize;
                    for x in 0..size as usize {
                        if half {
                            let h = |c: usize| {
                                half_le([
                                    data[base + x * 8 + c * 2],
                                    data[base + x * 8 + c * 2 + 1],
                                ])
                            };
                            px.extend_from_slice(&[enc8(h(0)), enc8(h(1)), enc8(h(2)), 255]);
                        } else {
                            px.extend_from_slice(&[
                                data[base + x * 4],
                                data[base + x * 4 + 1],
                                data[base + x * 4 + 2],
                                255,
                            ]);
                        }
                    }
                }
                px
            });
            out.push((k, size, faces));
        }
        out
    }

    /// Diagnostic (bsr-shot --vivify-uniforms).
    pub fn draw_uniforms(&self, name: &str) -> Vec<String> {
        let mut out = Vec::new();
        for (di, d) in self
            .draws
            .iter()
            .enumerate()
            .filter(|(_, d)| self.pack.tables.materials[d.material].name == name)
        {
            let refl = &self.pack.tables.programs[d.program].reflection;
            for b in &d.blocks {
                let Some(blk) = refl.blocks.iter().find(|x| x.binding == b.binding) else {
                    continue;
                };
                let Some(c) = self.arena.chunks.get(b.region.chunk) else {
                    continue;
                };
                let bytes = &c.mirror
                    [b.region.offset..(b.region.offset + b.region.size).min(c.mirror.len())];
                for m in &blk.members {
                    let at = |e: u32, k: u32| (m.offset + e * m.stride + 4 * k) as usize;
                    let vals: Vec<f32> = (0..m.count.max(1))
                        .flat_map(|e| (0..m.components).map(move |k| (e, k)))
                        .filter_map(|(e, k)| {
                            bytes
                                .get(at(e, k)..at(e, k) + 4)
                                .map(|x| f32::from_le_bytes([x[0], x[1], x[2], x[3]]))
                        })
                        .collect();
                    out.push(format!(
                        "draw {di} pass {} program {} block {} @{}: {} = {vals:?}",
                        d.pass, d.program, blk.name, b.binding, m.name
                    ));
                }
            }
        }
        out
    }

    /// Diagnostic (bsr-shot --vivify-dump-rt); native only: a blocking read-back.
    pub fn render_texture_dump(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        name: &str,
    ) -> Vec<String> {
        let mut out = Vec::new();
        let found = self
            .pack
            .tables
            .texture_names
            .get(name)
            .copied()
            .or_else(|| {
                self.pack
                    .tables
                    .textures
                    .iter()
                    .position(|t| t.name == name && t.render_target.is_some())
            });
        let Some(ti) = found else {
            let rts: Vec<&str> = self
                .pack
                .tables
                .textures
                .iter()
                .filter(|t| t.render_target.is_some())
                .map(|t| t.name.as_str())
                .collect();
            out.push(format!(
                "no texture named {name:?}; the RenderTextures: {rts:?}"
            ));
            return out;
        };
        let Some((rt, size)) = self
            .textures
            .get(ti)
            .and_then(|g| g.as_ref())
            .and_then(|g| g.target.as_ref().map(|rt| (rt, g.size)))
        else {
            out.push(format!("texture {name:?} ({ti}) has no render target"));
            return out;
        };
        let (w, h) = (size[0], size[1]);
        let fmt = rt.color.format();
        out.push(format!(
            "render texture {name:?} ({ti}): {w} x {h} {fmt:?}, depth {:?}, last drawn at {:?}",
            rt.depth.as_ref().map(|d| d.format()),
            self.camera_content.get(&ti)
        ));
        let read = |tex: &wgpu::Texture,
                    aspect: wgpu::TextureAspect,
                    bpp: u32|
         -> Option<(u32, Vec<u8>)> {
            let row = (w * bpp).div_ceil(256) * 256;
            let buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rt dump"),
                size: (row * h) as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut enc = device.create_command_encoder(&Default::default());
            enc.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &buf,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(row),
                        rows_per_image: Some(h),
                    },
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
            queue.submit(Some(enc.finish()));
            buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            let view = buf.slice(..).get_mapped_range().ok()?;
            Some((row, view.to_vec()))
        };
        let bpp = match fmt {
            wgpu::TextureFormat::Rgba16Float => 8,
            wgpu::TextureFormat::R16Float => 2,
            wgpu::TextureFormat::Rgba8Unorm
            | wgpu::TextureFormat::Rgba8UnormSrgb
            | wgpu::TextureFormat::Bgra8Unorm
            | wgpu::TextureFormat::Bgra8UnormSrgb => 4,
            f => {
                out.push(format!("colour format {f:?} not dumped"));
                0
            }
        };
        if bpp > 0 {
            if let Some((row, data)) = read(&rt.color, wgpu::TextureAspect::All, bpp) {
                let mut nonzero = 0;
                let mut sums = [0.0f64; 4];
                let listed = w * h <= 4096;
                for y in 0..h {
                    for x in 0..w {
                        let b = (row * y + x * bpp) as usize;
                        let px: [f32; 4] = match bpp {
                            8 => std::array::from_fn(|c| {
                                half_le([data[b + c * 2], data[b + c * 2 + 1]])
                            }),
                            2 => [half_le([data[b], data[b + 1]]), 0.0, 0.0, 0.0],
                            _ => std::array::from_fn(|c| data[b + c] as f32 / 255.0),
                        };
                        for c in 0..4 {
                            sums[c] += px[c] as f64;
                        }
                        if px.iter().any(|&v| v != 0.0) {
                            nonzero += 1;
                            if listed {
                                out.push(format!(
                                    "  {x} {y} {:.5} {:.5} {:.5} {:.5}",
                                    px[0], px[1], px[2], px[3]
                                ));
                            }
                        }
                    }
                }
                let n = (w * h) as f64;
                out.push(format!(
                    "  {nonzero} of {} texels not zero; means {:.5} {:.5} {:.5} {:.5} (as stored)",
                    w * h,
                    sums[0] / n,
                    sums[1] / n,
                    sums[2] / n,
                    sums[3] / n
                ));
            }
        }
        if let Some(d) = rt.depth.as_ref().filter(|d| {
            d.format().has_stencil_aspect() && d.usage().contains(wgpu::TextureUsages::COPY_SRC)
        }) {
            if let Some((row, data)) = read(d, wgpu::TextureAspect::StencilOnly, 1) {
                for y in 0..h {
                    let vals: Vec<String> = (0..w)
                        .map(|x| data[(row * y + x) as usize].to_string())
                        .collect();
                    out.push(format!("  stencil row {y}: {}", vals.join(" ")));
                }
            }
        }
        out
    }

    /// Diagnostic (bsr-shot --vivify-dump-rt-raw): the game probe's TexelDumps layout; native only.
    pub fn render_texture_texels(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        name: &str,
    ) -> Option<(u32, u32, Vec<[f32; 4]>)> {
        let ti = self
            .pack
            .tables
            .texture_names
            .get(name)
            .copied()
            .or_else(|| {
                self.pack
                    .tables
                    .textures
                    .iter()
                    .position(|t| t.name == name && t.render_target.is_some())
            })?;
        let (rt, size) = self
            .textures
            .get(ti)
            .and_then(|g| g.as_ref())
            .and_then(|g| g.target.as_ref().map(|rt| (rt, g.size)))?;
        read_texels(device, queue, &rt.color, size[0], size[1]).map(|px| (size[0], size[1], px))
    }

    pub fn before_texels(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Option<(u32, u32, Vec<[f32; 4]>)> {
        let t = self.before_dump.as_ref()?;
        read_texels(device, queue, t, t.width(), t.height()).map(|px| (t.width(), t.height(), px))
    }

    pub(super) fn debug_hidden(&self, di: usize) -> bool {
        let h = &self.debug_hide;
        let d = &self.draws[di];
        if d.particle.is_some() {
            return h.particles;
        }
        if h.canvases && self.canvas_place(di).is_some() {
            return true;
        }
        let Some((instance, root)) = h.subtree.filter(|s| s.0 == d.instance) else {
            return false;
        };
        let nodes = &self.instances[instance].nodes;
        let mut n = Some(d.node);
        while let Some(i) = n {
            if i == root {
                return true;
            }
            n = nodes[i].parent;
        }
        false
    }

    pub fn debug_top_objects(&self) -> Vec<(usize, usize, u32, String, usize)> {
        let mut out = Vec::new();
        for (ii, inst) in self.instances.iter().enumerate() {
            if !self.active.get(ii).copied().unwrap_or(false) {
                continue;
            }
            let count = inst.nodes.len();
            let (mut subtree, mut own) = (vec![0usize; count], vec![0usize; count]);
            let mut children = vec![Vec::new(); count];
            for (ni, node) in inst.nodes.iter().enumerate() {
                if let Some(p) = node.parent {
                    children[p].push(ni);
                }
            }
            for (di, d) in self.draws.iter().enumerate() {
                if d.instance != ii
                    || d.particle.is_some()
                    || d.caster
                    || !self.visible.get(di).copied().unwrap_or(false)
                {
                    continue;
                }
                own[d.node] += 1;
                let mut n = Some(d.node);
                while let Some(i) = n {
                    subtree[i] += 1;
                    n = inst.nodes[i].parent;
                }
            }
            let live = |n: usize| -> Vec<usize> {
                children[n]
                    .iter()
                    .copied()
                    .filter(|&c| subtree[c] > 0)
                    .collect()
            };
            for root in (0..count).filter(|&i| inst.nodes[i].parent.is_none() && subtree[i] > 0) {
                out.push((ii, root, 0, inst.nodes[root].name.clone(), subtree[root]));
                let (mut at, mut path) = (root, String::new());
                loop {
                    let next = live(at);
                    if own[at] > 0 || next.len() != 1 {
                        break;
                    }
                    at = next[0];
                    path = format!("{path}{}/", inst.nodes[at].name);
                }
                let mut found = Vec::new();
                for c in live(at) {
                    let name = format!("{path}{}", inst.nodes[c].name);
                    let below = live(c);
                    if below.len() > 1 {
                        for g in below {
                            let part = format!("{name}/{}", inst.nodes[g].name);
                            found.push((ii, g, 2, part, subtree[g]));
                        }
                    }
                    found.push((ii, c, 1, name, subtree[c]));
                }
                found.sort_by_key(|f| std::cmp::Reverse(f.4));
                found.truncate(60);
                out.extend(found);
            }
        }
        out
    }
}

#[derive(Clone, Debug, Default)]
pub struct DebugHide {
    pub subtree: Option<(usize, usize)>,
    pub particles: bool,
    pub canvases: bool,
    pub blits: bool,
    pub sky: bool,
}
