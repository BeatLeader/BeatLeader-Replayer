use super::*;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct SkyParams {
    pub(super) tint: [f32; 4],
}

/// BloomPrePassBackgroundColorsGradient (+ FromColorSchemeColors overrides).
pub(super) struct Background {
    /// BloomPrePassNonLightPass execution time: 1 BeforeBlur, 2 AfterBlur.
    pub(super) exec: i64,
    pub(super) tint: [f32; 3],
    pub(super) elements: Vec<([f32; 4], f32, f32)>,
    /// (loadFromColorScheme, environmentColor, intensity, own color)
    pub(super) overrides: Vec<(bool, i64, f32, Option<[f32; 4]>)>,
    pub(super) node: Option<String>,
    pub(super) node_index: Option<u32>,
}

impl Renderer {
    pub(super) fn build_sky(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<(), String> {
        let elements: Vec<([f32; 4], f32, f32)> = match &self.background {
            Some(bg) => bg
                .elements
                .iter()
                .enumerate()
                .map(|(i, &(c, t, e))| match bg.overrides.get(i) {
                    // BloomPrePassBackgroundColorsGradientFromColorSchemeColors:
                    // environmentColor{0,1}[Boost] x intensity (the boost getters fall back to the
                    // normal colors), alpha kept
                    Some(&(true, which, k, _)) => {
                        let base = self.scheme.as_ref().map_or([0.0; 4], |s| match which {
                            1 => s.color1,
                            2 => {
                                if s.supports_boost {
                                    s.color0_boost
                                } else {
                                    s.color0
                                }
                            }
                            3 => {
                                if s.supports_boost {
                                    s.color1_boost
                                } else {
                                    s.color1
                                }
                            }
                            _ => s.color0,
                        });
                        ([base[0] * k, base[1] * k, base[2] * k, c[3]], t, e)
                    }
                    // SetColorsToElements copies every element's color, a non-scheme one's own
                    // serialized color too
                    Some(&(false, _, _, Some(own))) => (own, t, e),
                    _ => (c, t, e),
                })
                .collect(),
            None => Vec::new(),
        };
        let gradient = post::gradient_texture(device, queue, &elements);
        let mut entries = vec![wgpu::BindGroupEntry {
            binding: 0,
            resource: self.sky_params.as_entire_binding(),
        }];
        let sampler = self.linear_clamp.clone();
        for s in 0..TEXTURE_SLOTS {
            entries.push(wgpu::BindGroupEntry {
                binding: 1 + 2 * s,
                resource: wgpu::BindingResource::TextureView(if s == 0 {
                    &gradient
                } else {
                    &self.black
                }),
            });
            entries.push(wgpu::BindGroupEntry {
                binding: 2 + 2 * s,
                resource: wgpu::BindingResource::Sampler(&sampler),
            });
        }
        self.sky_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sky"),
            layout: &self.material_layout,
            entries: &entries,
        }));
        Ok(())
    }

    /// The pre-pass gradient (additive), the BloomSkyboxQuad of the main pass and of the reflection
    /// (ZTest LEqual, no ZWrite, no culling).
    pub(super) fn sky_keys(&self) -> [PipelineKey; 3] {
        let none = BTreeSet::new();
        let skybox: BTreeSet<String> = ["SKY_BOX".to_string()].into_iter().collect();
        let mut sky_quad = RenderState::OPAQUE;
        sky_quad.depth_write = false;
        sky_quad.depth_compare = wgpu::CompareFunction::GreaterEqual;
        sky_quad.cull = None;
        [
            PipelineKey {
                family: Family::Sky,
                defines: none,
                state: RenderState::additive(wgpu::BlendOperation::Add),
                pass: PassKind::Prepass,
            },
            PipelineKey {
                family: Family::Sky,
                defines: skybox.clone(),
                state: sky_quad,
                pass: PassKind::Main,
            },
            PipelineKey {
                family: Family::Sky,
                defines: skybox,
                state: sky_quad,
                pass: PassKind::Mirror,
            },
        ]
    }

    pub(super) fn ensure_sky_pipelines(&mut self, device: &wgpu::Device) -> Result<(), String> {
        if self.sky_pipelines.is_none() {
            let [gradient_after, main, mirror] = self.sky_keys();
            let gradient_after = self.pipeline(device, &gradient_after)?;
            let main = self.pipeline(device, &main)?;
            let mirror = self.pipeline(device, &mirror)?;
            self.sky_pipelines = Some((gradient_after, main, mirror));
        }
        Ok(())
    }

    /// The background's FromColorScheme stops resolve against it.
    pub fn set_color_scheme(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scheme: &bsr_game::lights::LightColorScheme,
    ) {
        self.scheme = Some(scheme.clone());
        self.objects.light_scheme = self.scheme;
        if let Some(v) = self.vivify.as_mut() {
            v.set_audio_link_scheme(scheme);
        }
        let _ = self.build_sky(device, queue);
        self.rebuild_bundles(device);
    }
}

pub(super) fn parse_background(lighting: &serde_json::Value) -> Option<Background> {
    let bg = &lighting["background"];
    if bg["type"].as_str() != Some("gradient") {
        return None;
    }
    let f = |v: &serde_json::Value, d: f64| v.as_f64().unwrap_or(d) as f32;
    let col =
        |v: &serde_json::Value| [0, 1, 2, 3].map(|i| f(&v[i], if i == 3 { 1.0 } else { 0.0 }));
    let elements: Vec<([f32; 4], f32, f32)> = bg["elements"]
        .as_array()?
        .iter()
        .map(|e| (col(&e["color"]), f(&e["startT"], 0.0), f(&e["exp"], 1.0)))
        .collect();
    if elements.is_empty() {
        return None;
    }
    let overrides = bg["fromColorScheme"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|o| {
                    (
                        o["loadFromColorScheme"].as_bool().unwrap_or(false),
                        o["environmentColor"].as_i64().unwrap_or(0),
                        f(&o["intensity"], 1.0),
                        o["color"].as_array().map(|_| col(&o["color"])),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let tint = col(&bg["tintColor"]);
    Some(Background {
        exec: bg["executionTimeType"].as_i64().unwrap_or(2),
        tint: [tint[0], tint[1], tint[2]],
        elements,
        overrides,
        node: bg["node"].as_str().map(str::to_string),
        node_index: None,
    })
}
