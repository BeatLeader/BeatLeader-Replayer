use super::*;

const CUTOUT_TEXTURE: &str = "_CutoutTex";

type TextureBinding<'a> = (&'a wgpu::TextureView, &'a wgpu::Sampler);

/// A ForwardAdd face's `_LightTexture0` and `_ShadowMapTexture`.
#[derive(Default)]
pub(super) struct LightTextures<'a> {
    pub(super) cookie: Option<TextureBinding<'a>>,
    pub(super) shadow: Option<(TextureBinding<'a>, TextureDimension)>,
}

impl VivifyRenderer {
    fn texture_for(
        &self,
        material: Option<usize>,
        name: &str,
        dim: &TextureDimension,
        shadow: bool,
    ) -> (&wgpu::TextureView, &wgpu::Sampler) {
        if shadow {
            let view = match dim {
                TextureDimension::Cube => &self.defaults.depth_cube,
                _ => &self.defaults.depth,
            };
            return (view, &self.defaults.shadow_sampler);
        }
        if is_depth_texture(name) && *dim == TextureDimension::D2 {
            let view = self
                .screen
                .as_ref()
                .and_then(|s| s.depth.as_ref())
                .map_or(&self.defaults.black.view, |(_, v)| v);
            return (view, &self.depth_sampler);
        }
        // Unity's globals outside a ForwardAdd pass
        if name == "_LightTexture0" && *dim == TextureDimension::D2 {
            return (&self.defaults.white.view, &self.defaults.white.sampler);
        }
        if name == "_LightTextureB0" && *dim == TextureDimension::D2 {
            if let Some((_, v, s)) = &self.falloff {
                return (v, s);
            }
        }
        // a material declaring the property keeps its own value
        if name == AUDIO_LINK_TEXTURE
            && *dim == TextureDimension::D2
            && material.is_none_or(|m| !self.pack.props(m).iter().any(|p| p.name == name))
        {
            if let Some((_, v, s)) = &self.audio_link {
                return (v, s);
            }
        }
        if name == BLOOM_PRE_PASS_TEXTURE
            && *dim == TextureDimension::D2
            && material.is_none_or(|m| !self.pack.props(m).iter().any(|p| p.name == name))
        {
            if let Some(v) = self.bloom_fog_texture() {
                return (v, &self.clamp_sampler);
            }
        }
        if name == CUTOUT_TEXTURE
            && *dim == TextureDimension::D3
            && material.is_none_or(|m| !self.pack.props(m).iter().any(|p| p.name == name))
        {
            return (&self.defaults.cutout.view, &self.defaults.cutout.sampler);
        }
        if name == SHADOW_MASK_NAME && *dim == TextureDimension::D2 {
            let view = self
                .screen
                .as_ref()
                .and_then(|s| s.shadow.as_ref())
                .map_or(&self.defaults.white.view, |(_, v)| v);
            return (view, &self.clamp_sampler);
        }
        if let Some(&ti) = material.and_then(|m| self.texture_overrides.get(&(m, name.to_string())))
        {
            if let Some(Some(g)) = self.textures.get(ti) {
                if g.dim == *dim {
                    return (&g.view, self.clamped.get(&ti).unwrap_or(&g.sampler));
                }
            }
        }
        if let Some(m) = material.map(|m| &self.pack.tables.materials[m]) {
            if let Some(t) = m
                .textures
                .iter()
                .find(|t| t.name == name)
                .and_then(|t| t.texture)
            {
                if let Some(Some(g)) = self.textures.get(t) {
                    if g.dim == *dim {
                        return (&g.view, self.clamped.get(&t).unwrap_or(&g.sampler));
                    }
                }
            }
        }
        if *dim == TextureDimension::D2 {
            if let Some((_, _, view)) = self
                .screen
                .as_ref()
                .and_then(|s| s.tex.iter().find(|(n, _, _)| n == name))
            {
                return (view, &self.clamp_sampler);
            }
            if let Some(t) = self.named_texture(name) {
                return t;
            }
            for c in &self.layer_cams {
                if c.texture.as_deref() == Some(name) {
                    return (&c.color, &self.clamp_sampler);
                }
                if let (Some(n), Some((_, v))) = (c.depth_texture.as_deref(), &c.depth) {
                    if n == name {
                        return (v, &self.clamp_sampler);
                    }
                }
            }
        }
        let def = match dim {
            // a material's Cube property with no texture: Unity's grey cube; unity_SpecCube0 without a
            // probe: UnityBlackCube
            TextureDimension::Cube | TextureDimension::CubeArray => {
                if material.is_some_and(|m| self.pack.props(m).iter().any(|p| p.name == name)) {
                    &self.defaults.gray_cube
                } else {
                    &self.defaults.black_cube
                }
            }
            TextureDimension::D3 => &self.defaults.d3,
            TextureDimension::D2Array => &self.defaults.array,
            TextureDimension::D2 => {
                let d = material
                    .and_then(|m| self.pack.props(m).iter().find(|p| p.name == name))
                    .map(|p| p.default_texture.as_str())
                    .unwrap_or("");
                match d {
                    "black" => &self.defaults.black,
                    "red" => &self.defaults.red,
                    "gray" | "grey" => &self.defaults.gray,
                    "linearGray" | "linearGrey" => &self.defaults.linear_gray,
                    "bump" => &self.defaults.bump,
                    "white" => &self.defaults.white,
                    // undeclared samplers (unity_SpecCube0 is a cube, _CameraDepthTexture etc.):
                    // black
                    _ => &self.defaults.black,
                }
            }
        };
        (&def.view, &def.sampler)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn make_group_with<'a>(
        &'a self,
        device: &wgpu::Device,
        program: usize,
        material: Option<usize>,
        blocks: Vec<(u32, wgpu::BindingResource<'a>)>,
        frame: &'a wgpu::Buffer,
        main_tex: Option<&'a wgpu::TextureView>,
        geometry_input: Option<(&'a wgpu::Buffer, &'a wgpu::Buffer)>,
        probe: Option<usize>,
        geo_out: Option<&'a wgpu::Buffer>,
        compute: bool,
        light: LightTextures<'a>,
    ) -> wgpu::BindGroup {
        let c = &self.pack.tables.programs[program];
        let p = self.programs[program].as_ref().unwrap();
        let mut entries = vec![wgpu::BindGroupEntry {
            binding: 0,
            resource: frame.as_entire_binding(),
        }];
        for (b, r) in blocks {
            entries.push(wgpu::BindGroupEntry {
                binding: b,
                resource: r,
            });
        }
        let depth_samplers = depth_samplers(&c.reflection);
        let cube = self.probe_view(probe);
        for t in &c.reflection.textures {
            let (view, sampler) = match (main_tex, t.name.as_str(), cube) {
                _ if !t.layers.is_empty() => self.array_for(material, &t.layers),
                (Some(v), "_MainTex", _) => (v, &self.clamp_sampler),
                (_, "unity_SpecCube0", Some(v))
                    if matches!(t.dim, TextureDimension::Cube) && !t.shadow =>
                {
                    v
                }
                (_, "_LightTexture0", _) if t.dim == TextureDimension::D2 && !t.shadow => light
                    .cookie
                    .unwrap_or_else(|| self.texture_for(material, &t.name, &t.dim, t.shadow)),
                (_, SHADOW_MASK_NAME, _) if t.shadow => light
                    .shadow
                    .as_ref()
                    .filter(|(_, dim)| *dim == t.dim)
                    .map(|&(b, _)| b)
                    .unwrap_or_else(|| self.texture_for(material, &t.name, &t.dim, t.shadow)),
                _ => self.texture_for(material, &t.name, &t.dim, t.shadow),
            };
            let sampler = if !t.shadow && depth_samplers.contains(&t.sampler_binding) {
                &self.depth_sampler
            } else {
                sampler
            };
            entries.push(wgpu::BindGroupEntry {
                binding: t.texture_binding,
                resource: wgpu::BindingResource::TextureView(view),
            });
            entries.push(wgpu::BindGroupEntry {
                binding: t.sampler_binding,
                resource: wgpu::BindingResource::Sampler(sampler),
            });
        }
        for s in &c.reflection.samplers {
            let sampler = if !s.comparison && depth_samplers.contains(&s.binding) {
                &self.depth_sampler
            } else {
                &self.inline_samplers[&s.packed]
            };
            entries.push(wgpu::BindGroupEntry {
                binding: s.binding,
                resource: wgpu::BindingResource::Sampler(sampler),
            });
        }
        if let Some(g) = &c.reflection.geometry {
            let (vertices, indices) =
                geometry_input.unwrap_or((&self.quad.vertex_buffer, &self.quad.index_buffer));
            let out = geo_out.unwrap_or(&self.geo_placeholder);
            entries.push(wgpu::BindGroupEntry {
                binding: g.vertex_binding,
                resource: vertices.as_entire_binding(),
            });
            entries.push(wgpu::BindGroupEntry {
                binding: g.index_binding,
                resource: indices.as_entire_binding(),
            });
            entries.push(wgpu::BindGroupEntry {
                binding: g.out_binding,
                resource: out.as_entire_binding(),
            });
            entries.push(wgpu::BindGroupEntry {
                binding: g.draw_binding,
                resource: out.as_entire_binding(),
            });
        }
        let (bindings, layout) = match (compute, p.geometry.as_ref()) {
            (true, Some(g)) => (&g.bindings, &g.bind_group_layout),
            _ => (&p.bindings, &p.bind_group_layout),
        };
        entries.retain(|e| bindings.binary_search(&e.binding).is_ok());
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(if compute {
                "vivify geometry"
            } else {
                "vivify draw"
            }),
            layout,
            entries: &entries,
        })
    }

    pub(super) fn geometry_input(&self, d: &Draw) -> Option<(&wgpu::Buffer, &wgpu::Buffer)> {
        match d.particle {
            Some(_) => self
                .particle_expander
                .as_ref()
                .and_then(|x| x.vertices.as_ref().zip(x.indices.as_ref())),
            None => self
                .meshes
                .get(d.mesh)
                .map(|m| (&m.vertex_buffer, &m.index_buffer)),
        }
    }

    pub(super) fn make_inline_samplers(&mut self, device: &wgpu::Device, program: usize) {
        for s in self.pack.tables.programs[program]
            .reflection
            .samplers
            .clone()
        {
            self.inline_samplers.entry(s.packed).or_insert_with(|| {
                let wrap = |w: u32| match w & 3 {
                    1 => wgpu::AddressMode::ClampToEdge,
                    2 => wgpu::AddressMode::MirrorRepeat,
                    // MirrorOnce has no WebGPU mode: mirrored once then clamped, the clamp's side
                    // differs
                    3 => wgpu::AddressMode::MirrorRepeat,
                    _ => wgpu::AddressMode::Repeat,
                };
                let filter = s.packed & 3;
                let lin = if filter == 0 {
                    wgpu::FilterMode::Nearest
                } else {
                    wgpu::FilterMode::Linear
                };
                device.create_sampler(&wgpu::SamplerDescriptor {
                    label: Some("vivify inline sampler"),
                    address_mode_u: wrap(s.packed >> 2),
                    address_mode_v: wrap(s.packed >> 4),
                    address_mode_w: wrap(s.packed >> 6),
                    mag_filter: lin,
                    min_filter: lin,
                    mipmap_filter: if filter == 2 {
                        wgpu::MipmapFilterMode::Linear
                    } else {
                        wgpu::MipmapFilterMode::Nearest
                    },
                    compare: s.comparison.then_some(wgpu::CompareFunction::LessEqual),
                    ..Default::default()
                })
            });
        }
    }
}
