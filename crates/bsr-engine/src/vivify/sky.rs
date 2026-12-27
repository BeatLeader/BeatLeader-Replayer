use super::*;

/// SkyboxGenerator's cubemap skybox mesh, never subdivided: TexCoord0 is the direction, the colour
/// white, its faces front-facing from inside.
const OCTAHEDRON: [[f32; 3]; 24] = [
    [0.0, 1.0, 0.0],
    [0.0, 0.0, -1.0],
    [1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0],
    [0.0, 1.0, 0.0],
    [0.0, 0.0, 1.0],
    [-1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [-1.0, 0.0, 0.0],
    [0.0, 0.0, -1.0],
    [0.0, -1.0, 0.0],
    [1.0, 0.0, 0.0],
    [0.0, 0.0, -1.0],
    [0.0, -1.0, 0.0],
    [0.0, 0.0, 1.0],
    [1.0, 0.0, 0.0],
    [0.0, -1.0, 0.0],
    [-1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0],
    [0.0, -1.0, 0.0],
    [0.0, 0.0, -1.0],
    [-1.0, 0.0, 0.0],
];

const SKYBOX_CLEAR: u32 = 1;

struct MainSky {
    material: usize,
    instance: usize,
    draws: Vec<usize>,
}

/// The main camera's skyboxes, drawn while it clears to the Skybox.
#[derive(Default)]
pub(super) struct MainSkies {
    skies: Vec<MainSky>,
    /// this frame's (draw, pipeline)
    now: Vec<(usize, usize)>,
}

/// Camera::SetupSkyboxMatrices: an infinite far plane at 1e-6 off the far depth, near / 100.
fn skybox_projection(mut p: Mat4, near: f32) -> Mat4 {
    const EPSILON: f32 = 1.0e-6;
    p.z_axis.z = EPSILON - 1.0;
    p.z_axis.w = -1.0;
    p.w_axis.z = (EPSILON - 2.0) * near * 0.01;
    p
}

fn octahedron_vertices() -> Vec<f32> {
    let mut vb = Vec::with_capacity(OCTAHEDRON.len() * 46);
    for p in OCTAHEDRON {
        let mut x = [0f32; 46];
        x[0..3].copy_from_slice(&p);
        // the default stream for the channels it lacks
        x[3..6].copy_from_slice(&[0.0, 0.0, 1.0]);
        x[6..10].copy_from_slice(&[1.0, 0.0, 0.0, 1.0]);
        x[10..14].copy_from_slice(&[1.0; 4]);
        x[14..17].copy_from_slice(&p);
        for k in 0..8 {
            x[14 + 4 * k + 3] = 1.0;
        }
        vb.extend_from_slice(&x);
    }
    vb
}

impl VivifyRenderer {
    pub(super) fn sky_instance(&mut self) -> usize {
        let node = pack::Node {
            name: "skybox".into(),
            parent: None,
            active: true,
            position: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            renderers: Vec::new(),
            animator: None,
            other: Vec::new(),
            lights: Vec::new(),
            particle: None,
            video: None,
            layer: 0,
            camera: None,
            probe: None,
            force_field: None,
            colliders: Vec::new(),
            position_only: false,
            anchor_reference: None,
        };
        self.instances.push(Instance {
            nodes: vec![node],
            start: 0.0,
            lead: None,
            parent: Mat4::IDENTITY,
            mpb: Vec::new(),
            values: Vec::new(),
            local: vec![(Vec3::ZERO, Quat::IDENTITY, Vec3::ONE)],
            active: vec![true],
            world: vec![Mat4::IDENTITY],
            rotation: vec![Quat::IDENTITY],
            overrides: vec![Vec::new()],
            slots: vec![Vec::new()],
            animators: Vec::new(),
            particles: None,
            machines: Vec::new(),
            root_now: (Vec3::ZERO, Quat::IDENTITY, Vec3::ONE),
            moving: vec![false],
            camera_values: Vec::new(),
            renderer_enabled: Vec::new(),
            light_values: Vec::new(),
            graphics: Vec::new(),
        });
        self.instances.len() - 1
    }

    pub(super) fn is_sky_instance(&self, ii: usize) -> bool {
        self.skies.iter().any(|s| s.1 == ii)
            || self.main_skies.skies.iter().any(|s| s.instance == ii)
    }

    /// Camera::RenderSkybox draws every pass of RenderSettings.skybox with its own state; its
    /// instance stays inactive, out of every other view.
    pub(super) fn build_main_skies(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let clears_to_sky = self
            .show
            .camera_props
            .iter()
            .any(|e| e.id == "_Main" && e.props.clear_flags == Some(Some(SKYBOX_CLEAR)));
        if !clears_to_sky {
            return;
        }
        let names = skybox_materials(&self.show);
        if names.is_empty() {
            return;
        }
        let indices: Vec<u32> = (0..OCTAHEDRON.len() as u32).collect();
        self.meshes.push(upload_mesh(
            device,
            queue,
            bytemuck::cast_slice(&octahedron_vertices()),
            bytemuck::cast_slice(&indices),
            vec![(0, indices.len() as u32, 0)],
        ));
        let mesh = self.meshes.len() - 1;
        for name in names {
            let Some(&mat) = self.pack.tables.material_names.get(&name) else {
                self.log.push(format!(
                    "skybox {name}: not in the bundle (the main camera clears to its background colour)"
                ));
                continue;
            };
            let instance = self.sky_instance();
            let (passes, queue_index) = (
                self.pack.tables.materials[mat].passes.clone(),
                self.pack.tables.materials[mat].queue,
            );
            let mut draws = Vec::new();
            for (pi, pass) in passes.into_iter().enumerate() {
                for (program, variant) in self.pass_programs(mat, &pass, false) {
                    if self.programs.get(program).is_none_or(|p| p.is_none()) {
                        continue;
                    }
                    let (mut blocks, group) = self.make_draw(device, program, mat, Some(mesh));
                    // its own regions: the shared frame blocks hold the main projection
                    for b in blocks.iter_mut().filter(|b| b.shared.is_some()) {
                        b.region = self.arena.alloc(device, self.plans[b.plan].size);
                        b.shared = None;
                    }
                    let state = pass.state.clone();
                    let state_key = state_key(&state);
                    self.draws.push(Draw {
                        instance,
                        node: 0,
                        renderer: usize::MAX,
                        mesh,
                        submesh: 0,
                        slot: 0,
                        material: mat,
                        program,
                        state,
                        state_key,
                        queue: queue_index,
                        sorting_order: 0,
                        blocks,
                        group,
                        particle: None,
                        pipe: None,
                        pass: pi,
                        screen: false,
                        skin: None,
                        caster: false,
                        variant,
                        probe: None,
                        mirror: false,
                    });
                    let di = self.draws.len() - 1;
                    self.regroup(device, di);
                    draws.push(di);
                }
            }
            self.main_skies.skies.push(MainSky {
                material: mat,
                instance,
                draws,
            });
        }
    }

    fn main_sky_at(&self, t: f32) -> Option<&MainSky> {
        if self.main_skies.skies.is_empty()
            || self
                .show
                .camera_props_at("_Main", t, None)
                .clear_flags
                .flatten()
                != Some(SKYBOX_CLEAR)
        {
            return None;
        }
        let Some(PropValue::Texture(name)) = self.show.value(&Target::RenderSettings, "skybox", t)
        else {
            return None;
        };
        let mat = *self.pack.tables.material_names.get(&name)?;
        self.main_skies.skies.iter().find(|s| s.material == mat)
    }

    /// The renderer-less draw: no vertex lights and no shadow receiving.
    fn sky_draws_shown(&self, sky: &MainSky) -> Vec<usize> {
        let m = sky.material;
        let state = self.material_masks.get(m).copied().unwrap_or(0)
            & !self.vertex_bits.get(m).copied().unwrap_or(0)
            & !self.shadow_bits.get(m).copied().unwrap_or(0);
        sky.draws
            .iter()
            .copied()
            .filter(|&di| match &self.draws[di].variant {
                Some((keys, masks)) => frame::variant_shows(masks, *keys, state, 0),
                None => true,
            })
            .collect()
    }

    pub(super) fn sky_keys_at(&self, t: f32) -> Vec<PipeKey> {
        self.main_sky_at(t).map_or_else(Vec::new, |sky| {
            self.sky_draws_shown(sky)
                .into_iter()
                .map(|di| self.draws[di].pipe_key(self.samples))
                .collect()
        })
    }

    /// The first times the skyboxes' pipelines are needed: at the events that change the clear, the
    /// skybox or its keywords.
    pub(super) fn sky_first_uses(&mut self, t0: f32) -> Vec<(PipeKey, f32)> {
        if self.main_skies.skies.is_empty() {
            return Vec::new();
        }
        let sky_assets: Vec<String> = self
            .main_skies
            .skies
            .iter()
            .filter_map(|s| self.material_asset.get(s.material).cloned().flatten())
            .collect();
        let mut times: Vec<f32> = self
            .show
            .camera_props
            .iter()
            .filter(|e| e.id == "_Main")
            .map(|e| e.time)
            .chain(
                self.show
                    .props
                    .iter()
                    .filter(|e| match &e.target {
                        Target::RenderSettings => true,
                        Target::Material(a) => sky_assets.contains(a),
                        _ => false,
                    })
                    .map(|e| e.time),
            )
            .chain(std::iter::once(t0))
            .collect();
        times.sort_by(f32::total_cmp);
        times.dedup();
        let mut out: Vec<(PipeKey, f32)> = Vec::new();
        for t in times {
            let at = if t >= t0 { t } else { BEFORE_START + t };
            self.update_switches(t);
            for k in self.sky_keys_at(t) {
                match out.iter_mut().find(|(o, _)| *o == k) {
                    Some((_, f)) => *f = f.min(at),
                    None => out.push((k, at)),
                }
            }
        }
        out
    }

    pub(super) fn prepare_main_sky(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        inp: &FrameInputs,
        time: f32,
        size: [u32; 2],
    ) {
        self.main_skies.now.clear();
        let Some((instance, sel)) = self
            .main_sky_at(time)
            .map(|sky| (sky.instance, self.sky_draws_shown(sky)))
        else {
            return;
        };
        self.instances[instance].world[0] = Mat4::from_scale_rotation_translation(
            Vec3::splat(10.0 * inp.far),
            Quat::IDENTITY,
            inp.eye,
        );
        let sky = FrameInputs {
            proj_gl: skybox_projection(inp.proj_gl, inp.near),
            ..*inp
        };
        let fv = FrameValues::new(&sky).with_camera(inp);
        self.fill_draws_with(queue, &sel, &sky, &fv, size);
        for di in sel {
            let k = self.draws[di].pipe_key(self.samples);
            if !self.pipelines.contains_key(&k) {
                self.note_late(&k, time);
            }
            if let Some(pi) = self.pipeline_for(device, &k) {
                self.main_skies.now.push((di, pi));
            }
        }
    }

    /// Camera::RenderSkybox, after the opaque queues.
    pub(crate) fn encode_sky<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>) {
        if self.debug_hide.sky {
            return;
        }
        let mut last = (usize::MAX, usize::MAX);
        for &(di, pi) in &self.main_skies.now {
            self.encode_draw(pass, di, pi, &mut last);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn octahedron_faces_the_inside() {
        for t in OCTAHEDRON.as_chunks::<3>().0 {
            let [a, b, c] = t.map(Vec3::from);
            // Unity's front face: cross(b - a, c - a) towards the viewer
            assert!((b - a).cross(c - a).dot(a + b + c) < 0.0);
        }
    }

    #[test]
    fn sky_depth_just_off_the_far_plane() {
        let (near, far) = (0.01, 20000.0);
        let p = d3d_projection(skybox_projection(gl_perspective(1.0, 1.0, near, far), near));
        for d in [10.0 * far, 1.0e9] {
            let c = p * Vec4::new(0.0, 0.0, -d, 1.0);
            let z = c.z / c.w;
            assert!(z > 4.0e-7 && z < 6.0e-7, "{d}: {z}");
        }
    }
}
