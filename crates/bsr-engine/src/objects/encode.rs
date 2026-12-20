use super::*;

impl ObjectRenderer {
    pub(super) fn grab_bind_group(
        &self,
        device: &wgpu::Device,
        view: &wgpu::TextureView,
        label: &str,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout: &self.grab_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.grab_sampler),
                },
            ],
        })
    }

    /// None: the blend-unit stand-in (no displacement). Call again when the texture is recreated.
    pub fn set_grab_texture(&mut self, device: &wgpu::Device, view: Option<&wgpu::TextureView>) {
        self.grab_group = view.map(|v| self.grab_bind_group(device, v, "objects grab"));
    }

    pub fn ready(&self) -> bool {
        self.gpu.is_some() && self.group.is_some()
    }

    pub fn grab_group_for(
        &self,
        device: &wgpu::Device,
        view: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        self.grab_bind_group(device, view, "objects grab warm-up")
    }

    pub(super) fn bind_objects<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) -> Option<&'a Gpu> {
        let (Some(gpu), Some(group)) = (&self.gpu, &self.group) else {
            return None;
        };
        pass.set_bind_group(1, group, &[]);
        pass.set_vertex_buffer(0, gpu.vertex_buffer.slice(..));
        pass.set_index_buffer(gpu.index_buffer.slice(..), wgpu::IndexFormat::Uint16);
        Some(gpu)
    }

    /// The browser compiles a pipeline at its first draw, which would stall a kind's first
    /// appearance mid-song.
    pub fn warm_up<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, grab: &'a wgpu::BindGroup) {
        let Some(gpu) = self.bind_objects(pass) else {
            return;
        };
        let quad = gpu.meshes[&MeshId::Quad];
        for (kind, p) in ALL_KINDS
            .iter()
            .map(|k| (*k, &self.pipelines[k]))
            .chain(self.mirror_pipelines.iter().map(|(k, p)| (*k, p)))
        {
            pass.set_pipeline(p);
            if grabs(kind) {
                pass.set_bind_group(2, grab, &[]);
            }
            if pipeline_desc(kind).5 {
                pass.draw_indexed(
                    quad.first_index..quad.first_index + 3,
                    quad.base_vertex,
                    0..1,
                );
            } else {
                pass.draw(0..3, 0..1);
            }
        }
        for p in self.classic.iter().flat_map(|c| c.values()).flatten() {
            pass.set_pipeline(p);
            pass.draw_indexed(
                quad.first_index..quad.first_index + 3,
                quad.base_vertex,
                0..1,
            );
        }
    }

    pub fn warm_up_soft<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let Some(gpu) = self.bind_objects(pass) else {
            return;
        };
        let quad = gpu.meshes[&MeshId::Quad];
        for p in self.soft_pipelines.values() {
            pass.set_pipeline(p);
            pass.draw_indexed(
                quad.first_index..quad.first_index + 3,
                quad.base_vertex,
                0..1,
            );
        }
    }

    /// DEPTH_AWARE_DISTORTION: the renderer then runs the soft-depth pass.
    pub fn needs_depth_texture(&self) -> bool {
        self.ring.is_some() && !self.hidden.contains(&Kind::Shockwave)
    }

    pub fn reads_grab(&self) -> bool {
        self.draws
            .iter()
            .any(|d| grabs(d.kind) && !d.instances.is_empty())
    }

    pub fn encode<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        self.encode_queues(pass, i32::MIN..i32::MAX);
    }

    pub fn encode_queues<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, queues: Range<i32>) {
        self.encode_list(
            pass,
            &self.draws,
            queues,
            self.grab_group.as_ref(),
            u32::MAX,
        );
    }

    /// The grab is the main view's: the wall cores draw their blend stand-in, the shockwave ring
    /// nothing.
    pub fn encode_queues_no_grab<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        queues: Range<i32>,
    ) {
        self.encode_list(pass, &self.draws, queues, None, u32::MAX);
    }

    pub fn encode_queues_layers<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        queues: Range<i32>,
        mask: u32,
    ) {
        self.encode_list(pass, &self.draws, queues, None, mask);
    }

    pub fn layers(&self) -> u32 {
        ALL_KINDS
            .iter()
            .filter_map(|&k| unity_layer(k))
            .fold(0, |m, l| m | 1 << l)
    }

    pub fn encode_layer<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, k: usize) {
        if let Some(draws) = self.layer_draws.get(k) {
            self.encode_list(pass, draws, i32::MIN..i32::MAX, None, u32::MAX);
        }
    }

    pub fn encode_layer_depth<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, k: usize) {
        if let Some(draws) = self.layer_draws.get(k) {
            self.encode_soft_list(pass, draws);
        }
    }

    pub(super) fn encode_list<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        draws: &'a [DrawCmd],
        queues: Range<i32>,
        grab_group: Option<&'a wgpu::BindGroup>,
        mask: u32,
    ) {
        let Some(gpu) = self.bind_objects(pass) else {
            return;
        };
        let mut current = None;
        for d in draws {
            if !queues.contains(&d.kind.queue()) {
                continue;
            }
            if !drawn_in(
                d.kind,
                effect_layer(&self.ext_hide, d.kind),
                mask,
                self.camera_layers,
            ) {
                continue;
            }
            let kinds: &[Kind] = match (d.kind, grab_group) {
                (Kind::WallCoreGrab, None) => &[Kind::WallCoreMul, Kind::WallCoreAdd],
                (Kind::Shockwave, None) => &[],
                // the DepthWrite box's forward pass always discards
                (Kind::WallDepth, _) => &[],
                _ => std::slice::from_ref(&d.kind),
            };
            for &kind in kinds {
                let wf = self.wireframe_wall.as_ref().and_then(|p| match kind {
                    Kind::WallCoreGrab | Kind::WallCoreAdd | Kind::WallCoreLW => Some(Some(p)),
                    Kind::WallFrame | Kind::WallCoreMul | Kind::WallFakeGlow => Some(None),
                    _ => None,
                });
                let classic = wf.or_else(|| self.classic.as_ref().and_then(|c| c.get(&kind).map(|o| o.as_ref())));
                let pipeline = match classic {
                    Some(Some(p)) => p,
                    Some(None) => continue,
                    None => &self.pipelines[&kind],
                };
                if current != Some(kind) {
                    pass.set_pipeline(pipeline);
                    current = Some(kind);
                    if let (true, None, Some(g)) = (grabs(kind), classic, grab_group) {
                        pass.set_bind_group(2, g, &[]);
                    }
                    if kind == Kind::SaberTrailLW {
                        pass.set_stencil_reference(SLASH_TRAIL_LW_STENCIL_REF);
                    }
                }
                Self::draw_cmd(pass, gpu, d);
            }
        }
        if !self.ghost_wall_range.is_empty() && queues.contains(&3003) {
            if let Some(wf) = self.ghost_wall_pipeline.as_ref() {
                pass.set_pipeline(wf);
                Self::draw_cmd(
                    pass,
                    gpu,
                    &DrawCmd {
                        kind: Kind::WallCoreGrab,
                        mesh: Some(MeshId::WallCore),
                        vertices: 0,
                        instances: self.ghost_wall_range.clone(),
                    },
                );
            }
        }
    }

    /// Draws the translucent editor cursor ghost note/bomb on top of the editor placement grid.
    pub fn encode_ghost_note<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let Some((idx, is_bomb, is_dot)) = self.ghost_note else {
            return;
        };
        let Some([cube_p, bomb_p, arrow_p]) = self.ghost_note_pipelines.as_ref() else {
            return;
        };
        let Some(gpu) = self.bind_objects(pass) else {
            return;
        };
        let range = idx..idx + 1;
        pass.set_pipeline(if is_bomb { bomb_p } else { cube_p });
        Self::draw_cmd(
            pass,
            gpu,
            &DrawCmd {
                kind: if is_bomb { Kind::Bomb } else { Kind::NoteCube },
                mesh: Some(if is_bomb { MeshId::Bomb } else { MeshId::NoteCube }),
                vertices: 0,
                instances: range.clone(),
            },
        );
        if !is_bomb {
            if !is_dot {
                pass.set_pipeline(arrow_p);
                Self::draw_cmd(
                    pass,
                    gpu,
                    &DrawCmd {
                        kind: Kind::Arrow,
                        mesh: Some(MeshId::Arrow),
                        vertices: 0,
                        instances: range.clone(),
                    },
                );
            }
            let glow_kind = if is_dot {
                Kind::CircleGlow
            } else {
                Kind::ArrowGlow
            };
            pass.set_pipeline(&self.pipelines[&glow_kind]);
            Self::draw_cmd(
                pass,
                gpu,
                &DrawCmd {
                    kind: glow_kind,
                    mesh: Some(MeshId::Quad),
                    vertices: 0,
                    instances: range,
                },
            );
        }
    }

    /// Draws notes that have passed the cursor beat transparently after the editor placement grid.
    pub fn encode_passed_notes<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        if self.passed_draws.is_empty() {
            return;
        }
        let Some([cube_p, bomb_p, arrow_p]) = self.ghost_note_pipelines.as_ref() else {
            return;
        };
        let Some(gpu) = self.bind_objects(pass) else {
            return;
        };
        for d in &self.passed_draws {
            if self.hidden.contains(&d.kind) {
                continue;
            }
            let pipeline = match d.kind {
                Kind::NoteCube | Kind::NoteCubeLW => cube_p,
                Kind::Bomb | Kind::BombLW => bomb_p,
                Kind::Arrow | Kind::ArrowLW => arrow_p,
                Kind::ArrowGlow | Kind::CircleGlow => &self.pipelines[&d.kind],
                _ => continue,
            };
            pass.set_pipeline(pipeline);
            Self::draw_cmd(pass, gpu, d);
        }
    }

    pub fn encode_mirror_queues<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, queues: Range<i32>) {
        let Some(gpu) = self.bind_objects(pass) else {
            return;
        };
        let mut current = None;
        // the classic style's kinds are not reflected (its environment has no mirror)
        let layers = self.mirror_layers;
        for d in self.draws.iter().filter(|d| {
            mirrored(d.kind)
                && (layers >> kind_layer(d.kind)) & 1 == 1
                && queues.contains(&d.kind.queue())
                && !self
                    .classic
                    .as_ref()
                    .is_some_and(|c| c.contains_key(&d.kind))
        }) {
            if current != Some(d.kind) {
                pass.set_pipeline(
                    self.mirror_pipelines
                        .get(&d.kind)
                        .unwrap_or(&self.pipelines[&d.kind]),
                );
                current = Some(d.kind);
                if d.kind == Kind::SaberTrailLW {
                    pass.set_stencil_reference(SLASH_TRAIL_LW_STENCIL_REF);
                }
            }
            Self::draw_cmd(pass, gpu, d);
        }
    }

    pub fn encode_soft_depth<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        self.encode_soft_list(pass, &self.draws);
    }

    pub(super) fn encode_soft_list<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        draws: &'a [DrawCmd],
    ) {
        let Some(gpu) = self.bind_objects(pass) else {
            return;
        };
        let mut current = None;
        for d in draws {
            let Some(p) = self.soft_pipelines.get(&d.kind) else {
                continue;
            };
            if d.kind == Kind::SaberBlade && self.ab & AB_BLADE_CASTER != 0 {
                continue;
            }
            if current != Some(d.kind) {
                pass.set_pipeline(p);
                current = Some(d.kind);
            }
            Self::draw_cmd(pass, gpu, d);
        }
    }

    pub(super) fn draw_cmd(pass: &mut wgpu::RenderPass<'_>, gpu: &Gpu, d: &DrawCmd) {
        match d.mesh {
            Some(mesh) => {
                let m = gpu.meshes[&mesh];
                pass.draw_indexed(
                    m.first_index..m.first_index + m.index_count,
                    m.base_vertex,
                    d.instances.clone(),
                );
            }
            None => pass.draw(0..d.vertices, d.instances.clone()),
        }
    }
}
