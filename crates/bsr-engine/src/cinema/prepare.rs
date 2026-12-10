use super::*;

impl Cinema {
    /// False when the frame draws no screen.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        view_proj: Mat4,
        mirror_view_proj: Option<Mat4>,
        samples: u32,
        depth_format: wgpu::TextureFormat,
        fog: BodyFog,
        size: (u32, u32),
        glow: Option<GlowView>,
    ) -> bool {
        self.on = false;
        self.mirror_on = false;
        self.glow_on = false;
        self.light = None;
        if !self.active() {
            return false;
        }
        let screen = self.screen.clone().unwrap();
        let placed = self.placed();
        self.drawn = placed.iter().map(|p| p.active).collect();
        if !self.drawn.iter().any(|&a| a) {
            return false;
        }
        if self
            .gpu
            .as_ref()
            .is_none_or(|g| g.samples != samples || g.depth_format != depth_format)
        {
            self.gpu = Some(Self::create_gpu(device, samples, depth_format));
            self.video = None;
            self.video_ready = false;
            self.still = None;
            self.still_ready = false;
            self.fog = None;
        }
        if self.fog.as_ref().is_none_or(|f| f.view != *fog.texture) {
            let g = self.gpu.as_ref().unwrap();
            let group = texture_sampler_group(
                device,
                "cinema body fog",
                &g.fog_layout,
                (3, 4),
                fog.texture,
                &g.fog_sampler,
            );
            self.fog = Some(FogGroup {
                view: fog.texture.clone(),
                group,
            });
        }
        // automatic curvatures follow the distance (CurvedSurface.Update)
        let auto = screen.curvature.is_none();
        let stale = |m: &Mesh| {
            m.built.len() != placed.len()
                || (auto
                    && m.built.iter().zip(&placed).any(|(b, p)| {
                        (b.0 - p.dist).abs() >= DISTANCE_STEP
                            || (screen.body && (b.1 - p.body_dist).abs() >= DISTANCE_STEP)
                    }))
        };
        if self.mesh_dirty || self.mesh.as_ref().is_none_or(stale) {
            let mut vertices: Vec<[f32; 5]> = Vec::new();
            let mut ranges = Vec::with_capacity(placed.len());
            for p in &placed {
                let first = vertices.len() as u32;
                vertices.extend(
                    surface(
                        screen.width,
                        screen.height,
                        p.dist,
                        screen.curvature,
                        screen.subsurfaces,
                        screen.curve_y,
                    )
                    .vertices,
                );
                let first_body = vertices.len() as u32;
                let body = screen.body.then(|| {
                    let b = surface(
                        screen.width,
                        screen.height,
                        p.body_dist,
                        screen.curvature,
                        screen.subsurfaces,
                        screen.curve_y,
                    );
                    vertices.extend(b.vertices.iter());
                    (first_body, b.vertices.len() as u32)
                });
                ranges.push(((first, first_body - first), body));
            }
            let bytes: &[u8] = bytemuck::cast_slice(&vertices);
            let built = placed.iter().map(|p| (p.dist, p.body_dist)).collect();
            match &mut self.mesh {
                Some(m) if !self.mesh_dirty && m.buffer.size() == bytes.len() as u64 => {
                    queue.write_buffer(&m.buffer, 0, bytes);
                    m.ranges = ranges;
                    m.built = built;
                }
                _ => {
                    let buffer = crate::gpu::create_buffer_init(
                        device,
                        queue,
                        &wgpu::util::BufferInitDescriptor {
                            label: Some("cinema screen"),
                            contents: bytes,
                            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                        },
                    );
                    self.mesh = Some(Mesh {
                        buffer,
                        ranges,
                        built,
                    });
                }
            }
            self.mesh_dirty = false;
        }
        let (e, r, s) = screen.vignette;
        let k = color_scale(self.brightness);
        let [bri, con, sat, hue, exp, gam] = screen.cc.unwrap_or([1.0, 1.0, 1.0, 0.0, 1.0, 1.0]);
        let cc = (
            [exp, 1.0 / gam.max(1e-4), con, bri - 1.0],
            [sat, hue.to_radians().cos(), hue.to_radians().sin(), 0.0],
        );
        let vig = [if e { 1.0 } else { 0.0 }, r, s, k];
        let want = placed.len() as u64 * SLOTS;
        if self.gpu.as_ref().is_some_and(|g| g.slots < want) {
            self.gpu
                .as_mut()
                .unwrap()
                .grow(device, want.next_power_of_two());
        }
        let mut bytes = vec![0u8; (want * UNIFORM_SLOT) as usize];
        let body_fog = [fog.params[0], fog.params[1], fog.fog_tex[0], fog.fog_tex[1]];
        let body_cam = (
            [fog.eye.x, fog.eye.y, fog.eye.z, fog.fog_tex[2]],
            [
                1.0 / size.0.max(1) as f32,
                1.0 / size.1.max(1) as f32,
                0.0,
                0.0,
            ],
        );
        self.prepared.clear();
        for (i, p) in placed.iter().enumerate() {
            let base = i * SLOTS as usize;
            let (model, body) = (p.model, p.body);
            slot_bytes(
                &mut bytes,
                base + SLOT_SCREEN,
                view_proj * model,
                vig,
                cc,
                model,
            );
            slot_bytes(
                &mut bytes,
                base + SLOT_BODY,
                view_proj * body,
                body_fog,
                body_cam,
                body,
            );
            if let Some(mvp) = mirror_view_proj {
                slot_bytes(
                    &mut bytes,
                    base + SLOT_MIRROR_SCREEN,
                    mvp * model,
                    vig,
                    cc,
                    model,
                );
                // no fog: the main view's fog buffer does not map onto the reflection
                slot_bytes(
                    &mut bytes,
                    base + SLOT_MIRROR_BODY,
                    mvp * body,
                    [0.0; 4],
                    ([0.0; 4], [0.0; 4]),
                    body,
                );
            }
            self.prepared.push(Prepared {
                model,
                body,
                vig,
                cc,
            });
        }
        self.mirror_on = mirror_view_proj.is_some();
        queue.write_buffer(&self.gpu.as_ref().unwrap().uniforms, 0, &bytes);
        self.on = true;
        // PrepareClonedScreens disables the glow once the mod's root holds more than one screen
        if let (Some(view), [p], true) = (glow, placed.as_slice(), GLOW) {
            if p.active && screen.bloom > 0.0 && self.shows().is_some() {
                let center = p.model.w_axis.truncate();
                let boost = glow_boost(
                    (screen.width, screen.height),
                    center,
                    view.eye,
                    view.forward,
                    view.fov_y,
                    screen.bloom.min(2.0),
                );
                if self
                    .glow
                    .as_ref()
                    .is_none_or(|g| g.format != view.format || g.size != view.size)
                {
                    let g = self.gpu.as_ref().unwrap();
                    self.glow = Some(Self::create_glow(device, g, view.format, view.size));
                }
                let gl = self.glow.as_ref().unwrap();
                let mut bytes = vec![0u8; (1 + gl.passes.len()) * UNIFORM_SLOT as usize];
                slot_bytes(
                    &mut bytes,
                    0,
                    view.view_proj * p.model,
                    [0.0, 1.0, 0.0, k],
                    ([1.0, 1.0, 1.0, 0.0], [1.0, 1.0, 0.0, 0.0]),
                    p.model,
                );
                for (i, (kind, from, _, offset, which)) in glow_plan().into_iter().enumerate() {
                    let src = if from == GLOW_SOURCE {
                        view.size
                    } else {
                        (view.size >> 1).max(1)
                    };
                    let b = match which {
                        1 | 2 => boost,
                        _ => 0.0,
                    };
                    let alpha = if kind == PASS_KAWASE_GAMMA_ADD {
                        GLOW_SECOND_ALPHA
                    } else {
                        1.0
                    };
                    let kp = KawaseParams {
                        texel: [1.0 / src as f32, 1.0 / src as f32, offset, 0.0],
                        p: [b, alpha, 0.0, 0.0],
                    };
                    let o = (1 + i) * UNIFORM_SLOT as usize;
                    bytes[o..o + std::mem::size_of::<KawaseParams>()]
                        .copy_from_slice(bytemuck::bytes_of(&kp));
                }
                queue.write_buffer(&gl.uniforms, 0, &bytes);
                self.glow_on = true;
            }
        }
        // the light: a child of the mod's screen; black without a playing video (the still is the
        // page's, not the mod's)
        if let Some(p) = placed.first().filter(|p| p.active) {
            let video =
                !self.still_on && self.video_ready && self.video.is_some() && self.brightness > 0.0;
            if video {
                self.read_light(device, queue);
            }
            let position = p.model.w_axis.truncate();
            let (intensity, pitch) = screen.light;
            let c =
                |b: u8| crate::env::gamma_to_linear(b as f32 / 255.0 * self.brightness * intensity);
            let color = match (video, self.light_rgb) {
                (true, Some(b)) => [c(b[0]), c(b[1]), c(b[2])],
                _ => [0.0; 3],
            };
            self.light = Some(TheaterLight {
                direction: light_direction(p.model, pitch),
                color,
                position,
                radius: LIGHT_RADIUS,
            });
        }
        true
    }

    /// The bodies without fog: the side views' fog is black.
    pub fn prepare_side(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, view_proj: Mat4) {
        if !self.on {
            return;
        }
        let want = self.prepared.len() as u64 * SIDE_SLOTS;
        if self.gpu.as_ref().is_some_and(|g| g.side_slots < want) {
            self.gpu
                .as_mut()
                .unwrap()
                .grow_side(device, want.next_power_of_two());
        }
        let mut bytes = vec![0u8; (want * UNIFORM_SLOT) as usize];
        for (i, p) in self.prepared.iter().enumerate() {
            let base = i * SIDE_SLOTS as usize;
            slot_bytes(&mut bytes, base, view_proj * p.model, p.vig, p.cc, p.model);
            slot_bytes(
                &mut bytes,
                base + 1,
                view_proj * p.body,
                [0.0; 4],
                ([0.0; 4], [0.0; 4]),
                p.body,
            );
        }
        queue.write_buffer(&self.gpu.as_ref().unwrap().side_uniforms, 0, &bytes);
    }
}
