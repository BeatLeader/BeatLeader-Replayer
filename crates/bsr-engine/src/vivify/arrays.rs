use super::resources::{texture_format, texture_sampler};
use super::*;

pub(super) struct ArrayJob {
    pub(super) material: usize,
    pub(super) layers: Vec<String>,
}

fn material_programs(m: &pack::MaterialEntry) -> impl Iterator<Item = usize> + '_ {
    m.passes
        .iter()
        .chain(m.caster.iter())
        .chain(m.cube_caster.iter())
        .chain(m.add.iter().map(|a| &a.pass))
        .chain(m.vertex_lit.iter())
        .flat_map(|p| std::iter::once(p.program).chain(p.variants.iter().map(|v| v.program)))
}

pub(super) fn array_jobs(pack: &Pack) -> Vec<ArrayJob> {
    let t = &pack.tables;
    let mut jobs: Vec<ArrayJob> = Vec::new();
    for (mi, m) in t.materials.iter().enumerate() {
        for p in material_programs(m) {
            for s in &t.programs[p].reflection.textures {
                if !s.layers.is_empty()
                    && !jobs
                        .iter()
                        .any(|j| j.material == mi && j.layers == s.layers)
                {
                    jobs.push(ArrayJob {
                        material: mi,
                        layers: s.layers.clone(),
                    });
                }
            }
        }
    }
    jobs
}

pub(super) fn array_only_textures(pack: &Pack, show: &VivifyShow) -> Vec<bool> {
    let t = &pack.tables;
    let (mut layer, mut other) = (vec![false; t.textures.len()], vec![false; t.textures.len()]);
    let jobs = array_jobs(pack);
    for (mi, m) in t.materials.iter().enumerate() {
        let layers: std::collections::HashSet<&str> = jobs
            .iter()
            .filter(|j| j.material == mi)
            .flat_map(|j| j.layers.iter().map(String::as_str))
            .collect();
        let mut plain: std::collections::HashSet<&str> = std::collections::HashSet::new();
        for p in material_programs(m) {
            let r = &t.programs[p].reflection;
            plain.extend(
                r.textures
                    .iter()
                    .filter(|s| s.layers.is_empty())
                    .map(|s| s.name.as_str()),
            );
            plain.extend(
                r.blocks
                    .iter()
                    .flat_map(|b| &b.members)
                    .filter_map(|x| x.name.strip_suffix("_TexelSize")),
            );
        }
        for b in &m.textures {
            let Some(ti) = b.texture else { continue };
            if layers.contains(b.name.as_str()) && !plain.contains(b.name.as_str()) {
                layer[ti] = true;
            } else {
                other[ti] = true;
            }
        }
    }
    for n in t.prefabs.values().flatten() {
        let refs = n
            .lights
            .iter()
            .filter_map(|l| l.cookie)
            .chain(n.probe.iter().filter_map(|p| p.custom))
            .chain(n.camera.iter().filter_map(|c| c.target))
            .chain(n.video.iter().filter_map(|v| v.target_texture))
            .chain(
                n.renderers
                    .iter()
                    .filter_map(|r| r.graphic.as_ref())
                    .flat_map(|g| g.sprites.iter().map(|&(ti, _)| ti)),
            );
        for ti in refs {
            other[ti] = true;
        }
    }
    for ti in t.clips.iter().flat_map(|c| c.sprites.iter().flatten()) {
        other[*ti] = true;
    }
    for e in &show.props {
        for p in &e.props {
            if let bsr_game::vivify::PropSource::Texture(name) = &p.source {
                if let Some(&ti) = t.texture_names.get(name) {
                    other[ti] = true;
                }
            }
        }
    }
    t.textures
        .iter()
        .enumerate()
        .map(|(i, x)| layer[i] && !other[i] && x.render_target.is_none())
        .collect()
}

impl VivifyRenderer {
    pub(super) fn build_array(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        job: &ArrayJob,
        ready: &[bool],
        built: &mut HashMap<Vec<usize>, usize>,
    ) {
        let m = &self.pack.tables.materials[job.material];
        let ids: Option<Vec<usize>> = job
            .layers
            .iter()
            .map(|n| m.textures.iter().find(|b| b.name == *n)?.texture)
            .collect();
        let made = match ids {
            Some(ids) => match built.get(&ids) {
                Some(&i) => Ok(i),
                None => self.upload_array(device, queue, &ids, ready).map(|g| {
                    self.texture_arrays.push(g);
                    let i = self.texture_arrays.len() - 1;
                    built.insert(ids, i);
                    i
                }),
            },
            None => Err("a layer has no texture".to_string()),
        };
        let index = match made {
            Ok(i) => Some(i),
            Err(why) => {
                self.log.push(format!(
                    "texture array {} ({} layers) not built: {why}; the layers' defaults stand in",
                    job.layers[0],
                    job.layers.len()
                ));
                self.default_array(device, queue, job)
            }
        };
        if let Some(i) = index {
            self.array_slots
                .entry(job.material)
                .or_default()
                .push((job.layers.clone(), i));
        }
    }

    fn upload_array(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        ids: &[usize],
        ready: &[bool],
    ) -> Result<GpuTexture, String> {
        let max_layers = device.limits().max_texture_array_layers;
        if ids.len() as u32 > max_layers {
            return Err(format!(
                "{} layers, over this device's {max_layers}",
                ids.len()
            ));
        }
        if let Some(&i) = ids
            .iter()
            .find(|&&i| !ready.get(i).copied().unwrap_or(false))
        {
            return Err(format!(
                "texture {} not uploaded",
                self.pack.tables.textures[i].name
            ));
        }
        let textures = &self.pack.tables.textures;
        let first = &textures[ids[0]];
        let format = texture_format(first);
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vivify texture array"),
            size: wgpu::Extent3d {
                width: first.width,
                height: first.height,
                depth_or_array_layers: ids.len() as u32,
            },
            mip_level_count: first.mips.max(1),
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let mut bytes = 0;
        for (layer, &i) in ids.iter().enumerate() {
            for l in &textures[i].levels {
                let data = self.pack.blob(l.data);
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &tex,
                        mip_level: l.level,
                        origin: wgpu::Origin3d {
                            x: 0,
                            y: 0,
                            z: layer as u32,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    data,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(l.bytes_per_row),
                        rows_per_image: Some(l.rows),
                    },
                    wgpu::Extent3d {
                        width: l.width,
                        height: l.height,
                        depth_or_array_layers: 1,
                    },
                );
                crate::gpu::staged(queue, data.len());
                bytes += data.len();
            }
        }
        self.log.push(format!(
            "texture array {} ({} layers, {format:?} {}x{}, {} mips): {bytes} bytes",
            first.name,
            ids.len(),
            first.width,
            first.height,
            first.mips.max(1)
        ));
        let view = tex.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        Ok(GpuTexture {
            view,
            sampler: texture_sampler(device, first),
            size: [first.width, first.height],
            dim: TextureDimension::D2Array,
            target: None,
        })
    }

    fn default_array(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        job: &ArrayJob,
    ) -> Option<usize> {
        let n = job.layers.len() as u32;
        if n > device.limits().max_texture_array_layers {
            return None;
        }
        let props = self.pack.props(job.material);
        let data: Vec<u8> = job
            .layers
            .iter()
            .flat_map(|name| {
                let d = props
                    .iter()
                    .find(|p| p.name == *name)
                    .map_or("", |p| p.default_texture.as_str());
                pack::builtin_texture(d)
                    .unwrap_or([0.0; 4])
                    .map(|c| (c * 255.0).round() as u8)
            })
            .collect();
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vivify default array"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: n,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            tex.as_image_copy(),
            &data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            tex.size(),
        );
        let view = tex.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        self.texture_arrays.push(GpuTexture {
            view,
            sampler: self.defaults.white.sampler.clone(),
            size: [1, 1],
            dim: TextureDimension::D2Array,
            target: None,
        });
        Some(self.texture_arrays.len() - 1)
    }

    pub(super) fn array_for(
        &self,
        material: Option<usize>,
        layers: &[String],
    ) -> (&wgpu::TextureView, &wgpu::Sampler) {
        let g = material
            .and_then(|m| self.array_slots.get(&m))
            .and_then(|v| v.iter().find(|(l, _)| l == layers))
            .map_or(&self.defaults.array, |&(_, i)| &self.texture_arrays[i]);
        (&g.view, &g.sampler)
    }
}
