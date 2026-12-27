use super::*;

mod convolve;
mod render;
#[cfg(test)]
mod tests;

pub(super) use convolve::Convolution;

/// Unity's probe render textures have 24 depth bits; the stencil keeps the passes' stencil state.
pub(super) const PROBE_DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;

pub(super) struct GpuProbe {
    pub(super) instance: usize,
    pub(super) node: usize,
    pub(super) cube: Option<(wgpu::Texture, wgpu::TextureView)>,
    pub(super) faces: Vec<wgpu::TextureView>,
    pub(super) depth: Option<wgpu::TextureView>,
    pub(super) format: wgpu::TextureFormat,
    pub(super) size: u32,
    pub(super) custom: Option<usize>,
    pub(super) rendered: f32,
    chain: Option<convolve::ProbeChain>,
}

/// Unity's (and D3D's / WebGPU's) cubemap faces in layer order: (forward, up) of the view that
/// fills each. Row 0 is the view's top, column 0 its left, its right `up x forward` (left-handed),
/// as the cube addressing reads them.
const CUBE_FACES: [([f32; 3], [f32; 3]); 6] = [
    ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ([0.0, 1.0, 0.0], [0.0, 0.0, -1.0]),
    ([0.0, -1.0, 0.0], [0.0, 0.0, 1.0]),
    ([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
    ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
];

/// Unity's choice: the highest importance among the boxes holding it, then the smaller box, then
/// the lower index.
pub(super) fn pick_probe(pos: Vec3, live: &[(usize, Vec3, Vec3, i64, f32)]) -> Option<usize> {
    live.iter()
        .filter(|(_, lo, hi, _, _)| pos.cmpge(*lo).all() && pos.cmple(*hi).all())
        .max_by(|a, b| a.3.cmp(&b.3).then(b.4.total_cmp(&a.4)).then(b.0.cmp(&a.0)))
        .map(|l| l.0)
}

pub(super) fn cube_face_view(face: usize, pos: Vec3) -> Mat4 {
    let (f, u) = CUBE_FACES[face];
    let (f, u) = (Vec3::from(f), Vec3::from(u));
    let r = u.cross(f);
    Mat4::from_cols(r.extend(0.0), u.extend(0.0), f.extend(0.0), pos.extend(1.0)).inverse()
}

impl VivifyRenderer {
    /// HDR: half floats, as Unity's ARGBHalf; a Baked probe has no texture in a bundle.
    pub(super) fn add_probe(
        &mut self,
        device: &wgpu::Device,
        ii: usize,
        ni: usize,
        p: &pack::ReflectionProbe,
    ) {
        let custom = p.custom.filter(|&t| {
            self.textures
                .get(t)
                .and_then(|g| g.as_ref())
                .is_some_and(|g| matches!(g.dim, TextureDimension::Cube))
        });
        let size = p
            .resolution
            .clamp(16, device.limits().max_texture_dimension_2d.min(2048));
        let format = if p.hdr {
            wgpu::TextureFormat::Rgba16Float
        } else {
            wgpu::TextureFormat::Rgba8UnormSrgb
        };
        let mut g = GpuProbe {
            instance: ii,
            node: ni,
            cube: None,
            faces: Vec::new(),
            depth: None,
            format,
            size,
            custom,
            rendered: f32::NAN,
            chain: None,
        };
        match p.mode {
            1 => {
                let tex = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("vivify reflection probe"),
                    size: wgpu::Extent3d {
                        width: size,
                        height: size,
                        depth_or_array_layers: 6,
                    },
                    mip_level_count: convolve::probe_mips(size),
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::COPY_SRC
                        | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                let cube = tex.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::Cube),
                    ..Default::default()
                });
                g.faces = (0..6)
                    .map(|f| {
                        tex.create_view(&wgpu::TextureViewDescriptor {
                            dimension: Some(wgpu::TextureViewDimension::D2),
                            mip_level_count: Some(1),
                            base_array_layer: f,
                            array_layer_count: Some(1),
                            ..Default::default()
                        })
                    })
                    .collect();
                let depth = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("vivify reflection probe depth"),
                    size: wgpu::Extent3d {
                        width: size,
                        height: size,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: PROBE_DEPTH,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                });
                g.depth = Some(depth.create_view(&Default::default()));
                g.cube = Some((tex, cube));
                self.probe_conv
                    .get_or_insert_with(|| Convolution::new(device))
                    .ensure_pipelines(device, format);
            }
            2 if custom.is_some() => {}
            m => {
                self.log.push(format!("reflection probe {:?} (mode {m}, custom {:?}): no texture, the default reflection stands", self.instances[ii].nodes[ni].name, p.custom));
                return;
            }
        }
        self.probes.push(g);
    }

    /// Drawn only in Skybox-clearing probes (the game's main camera clears to a colour): a sphere
    /// of 0.9 x the far plane.
    pub(super) fn build_skies(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let Some(sphere) = self.builtin.get(&10207).copied().or_else(|| {
            let m = builtin_mesh(device, queue, 10207)?;
            self.meshes.push(m);
            self.builtin.insert(10207, self.meshes.len() - 1);
            Some(self.meshes.len() - 1)
        }) else {
            return;
        };
        for name in skybox_materials(&self.show) {
            let Some(&mat) = self.pack.tables.material_names.get(&name) else {
                self.log.push(format!("skybox {name}: not in the bundle (the probes clear to their background colour)"));
                continue;
            };
            let ii = self.sky_instance();
            let (passes, queue) = (
                self.pack.tables.materials[mat].passes.clone(),
                self.pack.tables.materials[mat].queue,
            );
            let mut draws = Vec::new();
            for (pi, pass) in passes.into_iter().enumerate() {
                let Some((program, _)) = self.pass_programs(mat, &pass, false).into_iter().next()
                else {
                    continue;
                };
                if self.programs.get(program).is_none_or(|p| p.is_none()) {
                    continue;
                }
                let (blocks, group) = self.make_draw(device, program, mat, Some(sphere));
                let state = RenderStateDesc {
                    cull: 0,
                    zwrite: false,
                    ztest: 8,
                    ..pass.state.clone()
                };
                let sk = state_key(&state);
                self.draws.push(Draw {
                    instance: ii,
                    node: 0,
                    renderer: usize::MAX,
                    mesh: sphere,
                    submesh: 0,
                    slot: 0,
                    material: mat,
                    program,
                    state,
                    state_key: sk,
                    queue,
                    sorting_order: 0,
                    blocks,
                    group,
                    particle: None,
                    pipe: None,
                    pass: pi,
                    screen: false,
                    skin: None,
                    caster: false,
                    variant: None,
                    probe: None,
                    mirror: false,
                });
                draws.push(self.draws.len() - 1);
            }
            self.skies.push((mat, ii, draws));
        }
    }

    pub(super) fn probe_view(
        &self,
        k: Option<usize>,
    ) -> Option<(&wgpu::TextureView, &wgpu::Sampler)> {
        let p = self.probes.get(k?)?;
        match (&p.cube, p.custom) {
            (Some((_, v)), _) => Some((v, &self.probe_conv.as_ref()?.trilinear)),
            (None, Some(t)) => self
                .textures
                .get(t)
                .and_then(|g| g.as_ref())
                .map(|g| (&g.view, &self.clamp_sampler)),
            _ => None,
        }
    }

    /// Unity's single-probe case: SpecCube1 repeats SpecCube0.
    pub(super) fn spec_boxes(&self, di: usize) -> SpecBoxes {
        let Some(g) = self.draws[di].probe.and_then(|k| self.probes.get(k)) else {
            return SPEC_DEFAULT;
        };
        let inst = &self.instances[g.instance];
        let Some(p) = inst.nodes[g.node].probe.as_ref() else {
            return SPEC_DEFAULT;
        };
        let pos = inst.world[g.node].w_axis.truncate();
        let c = pos + Vec3::from(p.box_offset);
        let h = Vec3::from(p.box_size).abs() * 0.5;
        let (lo, hi) = (c - h, c + h);
        let min = [lo.x, lo.y, lo.z, 1.0];
        let max = [hi.x, hi.y, hi.z, 1.0];
        let at = [
            pos.x,
            pos.y,
            pos.z,
            if p.box_projection { 1.0 } else { 0.0 },
        ];
        [min, max, at, min, max, at]
    }

    /// Off at the game's quality level until an event turns it on.
    fn realtime_probes_on(&self, t: f32) -> bool {
        matches!(self.show.value(&Target::QualitySettings, "realtimeReflectionProbes", t), Some(PropValue::V(v)) if v[0] >= 0.5)
    }

    pub(super) fn probe_live(&self, k: usize, t: f32) -> bool {
        if self.probes_off {
            return false;
        }
        let g = &self.probes[k];
        let inst = &self.instances[g.instance];
        if !self.active.get(g.instance).copied().unwrap_or(false)
            || !inst.active.get(g.node).copied().unwrap_or(false)
        {
            return false;
        }
        let Some(p) = inst.nodes[g.node].probe.as_ref().filter(|p| p.enabled) else {
            return false;
        };
        match p.mode {
            1 => self.realtime_probes_on(t),
            2 => g.custom.is_some(),
            _ => false,
        }
    }

    /// Unity renders an OnAwake probe on the first frame it is live: its prefab's spawn.
    pub(super) fn stale_awake_probes(&self, t: f32, dt: f32) -> Vec<(usize, f32)> {
        let mut out = Vec::new();
        for (k, g) in self.probes.iter().enumerate() {
            let Some(ev) = self.show.prefabs.get(g.instance) else {
                continue;
            };
            let awake = self.instances[g.instance].nodes[g.node]
                .probe
                .as_ref()
                .is_some_and(|p| p.enabled && p.mode == 1 && p.refresh == 0);
            if !awake
                || g.cube.is_none()
                || ev.time > t
                || ev.destroyed.is_some_and(|d| d <= t)
                || !self.realtime_probes_on(ev.time)
            {
                continue;
            }
            let r = g.rendered;
            if r.is_nan() || r < ev.time - 1e-4 || r > ev.time + 2.0 * dt {
                out.push((k, ev.time));
            }
        }
        out
    }
}
