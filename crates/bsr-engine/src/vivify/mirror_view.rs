use super::*;

/// The floor mirror's copy of the draws: their constant buffers filled for MirrorRendererSO's
/// camera, in an arena laid out as the main one.
#[derive(Default)]
pub(super) struct MirrorView {
    arena: Arena,
    frame: Option<wgpu::Buffer>,
    /// per draw: the main bind group it was made from, and its mirror copy
    groups: Vec<Option<(wgpu::BindGroup, wgpu::BindGroup)>>,
    /// this frame's (draw, pipeline), in queue order
    order: Vec<(usize, usize)>,
    warmed: bool,
}

impl VivifyRenderer {
    /// After [`Self::finish_samples`]: the main view's draws as the mirror camera sees them.
    /// `view` is its reflected view in the engine's form, `proj_gl` its oblique projection;
    /// `eye` is the camera's transform position, which MirrorRendererSO leaves unreflected
    /// (`_WorldSpaceCameraPos`), `view_eye` the reflected one.
    /// Not reflected: draws reading the depth or a grab texture, geometry programs and
    /// ForwardAdd passes; particles keep the main view's billboards.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_mirror(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        view: Mat4,
        proj_gl: Mat4,
        eye: Vec3,
        view_eye: Vec3,
        size: u32,
    ) {
        self.mirror_view.order.clear();
        let Some(main) = self.inputs else { return };
        let t0 = clock_ms();
        if !std::mem::replace(&mut self.mirror_view.warmed, true) {
            let mut keys: Vec<PipeKey> = (0..self.draws.len())
                .filter(|&di| self.reflected(di))
                .map(|di| self.mirror_key(di))
                .collect();
            keys.sort_by_key(|k| (k.program, k.state));
            keys.dedup();
            for k in keys {
                self.pipeline_for(device, &k);
            }
        }
        let mut sel: Vec<usize> = (0..self.draws.len())
            .filter(|&di| {
                self.visible.get(di).copied().unwrap_or(false)
                    && self.draws[di].pipe.is_some()
                    && self.reflected(di)
            })
            .collect();
        if sel.is_empty() {
            return;
        }
        let fwd = Vec3::new(view.x_axis.z, view.y_axis.z, view.z_axis.z);
        self.sort_by_queue(&mut sel, |di| (self.draw_origin(di) - view_eye).dot(fwd));
        let time = self.last_time;
        let mut order = Vec::with_capacity(sel.len());
        for di in sel {
            let k = self.mirror_key(di);
            if !self.pipelines.contains_key(&k) {
                self.note_late(&k, time);
            }
            if let Some(pi) = self.pipeline_for(device, &k) {
                order.push((di, pi));
            }
        }
        let inp = FrameInputs {
            view_rh: Mat4::from_scale(Vec3::new(1.0, 1.0, -1.0)) * view,
            proj_gl,
            eye,
            ortho: [0.0; 4],
            ..main
        };
        if self.mirror_view.arena.match_layout(device, &self.arena) {
            self.mirror_view.groups.clear();
        }
        let frame = self.mirror_view.frame.get_or_insert_with(|| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("vivify frame mirror"),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        queue.write_buffer(
            frame,
            0,
            bytemuck::cast_slice(&[size as f32, 1.0, 0.0, 0.0]),
        );
        let draws: Vec<usize> = order.iter().map(|&(di, _)| di).collect();
        std::mem::swap(&mut self.arena, &mut self.mirror_view.arena);
        self.fill_draws(queue, &draws, &inp, [size, size]);
        std::mem::swap(&mut self.arena, &mut self.mirror_view.arena);
        if self.mirror_view.groups.len() < self.draws.len() {
            self.mirror_view.groups.resize(self.draws.len(), None);
        }
        for &di in &draws {
            let main_group = &self.draws[di].group;
            if matches!(&self.mirror_view.groups[di], Some((g, _)) if g == main_group) {
                continue;
            }
            let group = self.mirror_group(device, di);
            self.mirror_view.groups[di] = Some((self.draws[di].group.clone(), group));
        }
        self.mirror_view.order = order;
        self.frame_cost.push(("mirror view", clock_ms() - t0));
    }

    fn reflected(&self, di: usize) -> bool {
        let d = &self.draws[di];
        !d.caster
            && !d.screen
            && !self.add_draws.contains(&di)
            && !self.reads_depth_texture(d.program)
            && self.pack.tables.materials[d.material].grabs.is_empty()
            && self.pack.tables.programs[d.program]
                .reflection
                .geometry
                .is_none()
    }

    fn mirror_key(&self, di: usize) -> PipeKey {
        let mut k = self.draws[di].pipe_key(self.samples);
        // GL.invertCulling
        k.state[9] ^= MIRROR_BIT;
        k
    }

    fn mirror_group(&self, device: &wgpu::Device, di: usize) -> wgpu::BindGroup {
        let d = &self.draws[di];
        let mv = &self.mirror_view;
        let res: Vec<(u32, wgpu::BindingResource)> = d
            .blocks
            .iter()
            .map(|b| (b.binding, mv.arena.binding(b.region)))
            .collect();
        self.make_group_with(
            device,
            d.program,
            Some(d.material),
            res,
            mv.frame.as_ref().unwrap(),
            None,
            d.particle.is_none().then_some(d.mesh),
            d.probe,
            None,
            false,
            Default::default(),
        )
    }

    pub fn clear_mirror(&mut self) {
        self.mirror_view.order.clear();
    }

    pub fn encode_mirror_queues<'p>(
        &'p self,
        pass: &mut wgpu::RenderPass<'p>,
        queues: std::ops::Range<i32>,
    ) {
        let mut last = (usize::MAX, usize::MAX);
        for &(di, pi) in &self.mirror_view.order {
            let q = self.encode_queue(di);
            if q < queues.start || q >= queues.end {
                continue;
            }
            if let Some(Some((_, group))) = self.mirror_view.groups.get(di) {
                self.encode_draw_with(pass, di, pi, &mut last, group);
            }
        }
    }
}
