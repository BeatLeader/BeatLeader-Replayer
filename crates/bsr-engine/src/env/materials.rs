use super::lights::DebugParams;
use super::textures::sampler_for;
use super::*;

pub(super) fn param_block(params: &[u8]) -> Vec<u8> {
    let mut p = params.to_vec();
    while p.len() < 16 || p.len() % 16 != 0 {
        p.push(0);
    }
    p
}

/// None = not drawn (unported).
pub(super) fn resolve_material(m: &bsr_pack::Material) -> Option<(Family, FamilyMaterial, i32)> {
    let entry = m.entry.as_ref();
    let queue = entry
        .and_then(|e| e["renderQueue"].as_i64())
        .unwrap_or(2000) as i32;
    let shader = entry.and_then(|e| e["shader"].as_str()).unwrap_or("");
    let has = |slot: &str| {
        m.textures.contains_key(slot) || (slot == "_MainTex" && m.main_texture.is_some())
    };
    let fm = match (Family::of(shader), entry) {
        (Some(Family::SimpleLit), Some(e)) => (Family::SimpleLit, material::simple_lit(e, has)),
        (Some(Family::CustomParticles), Some(e)) => (
            Family::CustomParticles,
            material::custom_particles(e, has, has("_MainTex")),
        ),
        (Some(Family::FakeGlow), Some(e)) => {
            (Family::FakeGlow, material::fake_glow(e, has("_MainTex")))
        }
        (Some(Family::Mirror), Some(e)) => (Family::Mirror, material::mirror(e, has)),
        (Some(Family::DepthOnly), Some(e)) => (Family::DepthOnly, material::depth_only(e)),
        (Some(Family::Neon), Some(e)) => (Family::Neon, material::neon(e)),
        (Some(Family::Sprite3), Some(e)) => (Family::Sprite3, material::sprite3(e)),
        (Some(Family::Spectrogram), Some(e)) => (Family::Spectrogram, material::spectrogram(e)),
        (Some(Family::WaterLit), Some(e)) => (Family::WaterLit, material::water_lit(e, has)),
        (Some(Family::Clouds), Some(e)) => (Family::Clouds, material::clouds(e)),
        (Some(Family::Rain), Some(e)) => (Family::Rain, material::rain(e)),
        (Some(Family::Glowing), Some(e)) => (Family::Glowing, material::glowing(e)),
        (Some(Family::Lightning), Some(e)) => (Family::Lightning, material::lightning(e)),
        (Some(Family::CloudsOpaque), Some(e)) => (Family::CloudsOpaque, material::clouds_opaque(e)),
        (Some(Family::UnlitSpectrogram), Some(e)) => {
            (Family::UnlitSpectrogram, material::unlit_spectrogram(e))
        }
        (Some(Family::Classic), Some(e)) => (Family::Classic, material::classic(e)),
        _ => {
            if queue >= 2500 || !DEBUG_UNPORTED {
                return None;
            }
            let mut color = entry
                .and_then(|e| e["color"].as_array())
                .map(|a| {
                    [0, 1, 2, 3].map(|i| a.get(i).and_then(|v| v.as_f64()).unwrap_or(1.0) as f32)
                })
                .unwrap_or(m.base_color);
            let linear = entry
                .and_then(|e| e["linearParams"].as_array())
                .is_some_and(|l| l.iter().any(|p| p.as_str() == Some("_Color")));
            if linear {
                for c in &mut color[..3] {
                    *c = srgb_to_linear(*c);
                }
            }
            let tex = m
                .main_texture
                .or_else(|| m.textures.get("_MainTex").copied());
            let params = DebugParams {
                color,
                flags: [tex.is_some() as u32 as f32, 0.0, 0.0, 0.0],
            };
            let mut state = RenderState::OPAQUE;
            if m.double_sided {
                state.cull = None;
            }
            (
                Family::Debug,
                FamilyMaterial {
                    defines: BTreeSet::new(),
                    params: bytemuck::bytes_of(&params).to_vec(),
                    slots: vec!["_MainTex"],
                    state,
                },
            )
        }
    };
    Some((fm.0, fm.1, queue))
}

impl EnvScene {
    pub(super) fn make_group(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        label: &str,
        params: &[u8],
        textures: &[Option<u32>],
    ) -> u32 {
        self.make_group_ubo(device, queue, label, params, textures)
            .0
    }

    pub(super) fn make_group_ubo(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        label: &str,
        params: &[u8],
        textures: &[Option<u32>],
    ) -> (u32, wgpu::Buffer) {
        let ubo = crate::gpu::create_buffer_init(
            device,
            queue,
            &wgpu::util::BufferInitDescriptor {
                label: Some("material params"),
                contents: &param_block(params),
                usage: wgpu::BufferUsages::UNIFORM,
            },
        );
        let mut slot_views: Vec<(wgpu::TextureView, wgpu::Sampler)> = Vec::new();
        for s in 0..TEXTURE_SLOTS as usize {
            slot_views.push(match textures.get(s).copied().flatten() {
                Some(i) if self.texture_records[i as usize].faces <= 1 => (
                    self.views[i as usize].clone(),
                    sampler_for(
                        device,
                        &self.texture_records[i as usize],
                        &mut self.samplers,
                    ),
                ),
                _ => (self.white_view.clone(), self.default_sampler.clone()),
            });
        }
        let mut entries = vec![wgpu::BindGroupEntry {
            binding: 0,
            resource: ubo.as_entire_binding(),
        }];
        for (s, (view, sampler)) in slot_views.iter().enumerate() {
            entries.push(wgpu::BindGroupEntry {
                binding: 1 + 2 * s as u32,
                resource: wgpu::BindingResource::TextureView(view),
            });
            entries.push(wgpu::BindGroupEntry {
                binding: 2 + 2 * s as u32,
                resource: wgpu::BindingResource::Sampler(sampler),
            });
        }
        self.material_groups
            .push(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &self.material_layout,
                entries: &entries,
            }));
        ((self.material_groups.len() - 1) as u32, ubo)
    }

    /// Off: the families whose programs differ resolve from material::main_effect_off's entry; read
    /// by the next build.
    pub fn set_main_effect(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, on: bool) {
        if self.main_effect_materials == on {
            return;
        }
        self.main_effect_materials = on;
        for mi in 0..self.materials.len() {
            let Some(res) = self.materials[mi].take() else {
                continue;
            };
            let entry = if on {
                res.entry.clone()
            } else {
                material::main_effect_off(&res.entry)
            };
            let has = |slot: &str| {
                res.fm
                    .slots
                    .iter()
                    .zip(&res.textures)
                    .any(|(s, t)| *s == slot && t.is_some())
            };
            let fm = match res.family {
                Family::SimpleLit => Some(material::simple_lit(&entry, has)),
                Family::CustomParticles => {
                    Some(material::custom_particles(&entry, has, has("_MainTex")))
                }
                Family::Sprite3 => Some(material::sprite3(&entry)),
                Family::Neon => Some(material::neon(&entry)),
                _ => None,
            };
            let mut res = res;
            if let Some(fm) = fm.filter(|fm| fm.slots == res.fm.slots) {
                res.group = self.make_group(
                    device,
                    queue,
                    "material (main effect)",
                    &fm.params,
                    &res.textures,
                );
                res.fm = fm;
            }
            self.materials[mi] = Some(res);
        }
        let Some(mut particles) = self.particles.take() else {
            return;
        };
        for d in &mut particles.draws {
            let Some(res) = self
                .materials
                .get(d.material as usize)
                .and_then(Option::as_ref)
            else {
                continue;
            };
            let mut defines = res.fm.defines.clone();
            defines.insert("CP_PARTICLE".to_string());
            if d.soft {
                defines.insert("CP_SOFT".to_string());
            }
            let mut params = res.fm.params.clone();
            params.extend_from_slice(bytemuck::bytes_of(&d.params));
            let (state, textures) = (res.fm.state, res.textures.clone());
            d.group = self.make_group(device, queue, "particles (main effect)", &params, &textures);
            d.defines = defines;
            d.state = state;
            self.pipeline_id(Family::CustomParticles, &d.defines, d.state, PassKind::Main);
            if d.reflected {
                self.pipeline_id(
                    Family::CustomParticles,
                    &d.defines,
                    d.state,
                    PassKind::Mirror,
                );
            }
        }
        self.particles = Some(particles);
    }

    pub(super) fn pipeline_id(
        &mut self,
        family: Family,
        defines: &BTreeSet<String>,
        state: RenderState,
        pass: PassKind,
    ) -> u32 {
        let mut state = state;
        if pass == PassKind::Prepass {
            // the pre-pass buffers have no depth: draw order alone decides
            state.depth_write = false;
            state.depth_compare = wgpu::CompareFunction::Always;
            state.stencil = None;
        }
        let key = PipelineKey {
            family,
            defines: defines.clone(),
            state,
            pass,
        };
        if let Some(&i) = self.pipeline_index.get(&key) {
            return i;
        }
        let i = self.pipelines.len() as u32;
        self.pipelines.push(key.clone());
        self.pipeline_index.insert(key, i);
        i
    }

    pub(super) fn make_group_raw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        label: &str,
        params: &[u8],
        tex: Option<u32>,
    ) -> u32 {
        let ubo = crate::gpu::create_buffer_init(
            device,
            queue,
            &wgpu::util::BufferInitDescriptor {
                label: Some("material params"),
                contents: &param_block(params),
                usage: wgpu::BufferUsages::UNIFORM,
            },
        );
        let (view, sampler) = match tex {
            Some(i) => (
                self.views[i as usize].clone(),
                sampler_for(
                    device,
                    &self.texture_records[i as usize],
                    &mut self.samplers,
                ),
            ),
            None => (self.white_view.clone(), self.default_sampler.clone()),
        };
        let mut entries = vec![wgpu::BindGroupEntry {
            binding: 0,
            resource: ubo.as_entire_binding(),
        }];
        for s in 0..TEXTURE_SLOTS {
            let (v, smp) = if s == 0 {
                (&view, &sampler)
            } else {
                (&self.white_view, &self.default_sampler)
            };
            entries.push(wgpu::BindGroupEntry {
                binding: 1 + 2 * s,
                resource: wgpu::BindingResource::TextureView(v),
            });
            entries.push(wgpu::BindGroupEntry {
                binding: 2 + 2 * s,
                resource: wgpu::BindingResource::Sampler(smp),
            });
        }
        self.material_groups
            .push(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &self.material_layout,
                entries: &entries,
            }));
        (self.material_groups.len() - 1) as u32
    }
}
