use super::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(in crate::vivify) enum Stage {
    Tables,
    Textures,
    Arrays,
    Meshes,
    Programs,
    Draws,
    Prime,
    Compile,
    Done,
}

pub struct VivifyLoad {
    pub(in crate::vivify) renderer: VivifyRenderer,
    stage: Stage,
    pub(in crate::vivify) cursor: usize,
    bc_textures: bool,
    array_only: Vec<bool>,
    layer_ready: Vec<bool>,
    array_jobs: Vec<crate::vivify::arrays::ArrayJob>,
    arrays_built: HashMap<Vec<usize>, usize>,
    pub(in crate::vivify) keys: Vec<PipeKey>,
    pub(in crate::vivify) steps: Vec<(&'static str, f64, usize)>,
    stage_ms: f64,
    max_slice: f64,
    pub(super) key_kinds: Vec<&'static str>,
    prime_kinds: std::collections::BTreeMap<&'static str, (usize, f64)>,
    pub(super) key_stats: serde_json::Value,
    prime_slowest: Vec<(f64, &'static str, String, usize)>,
    /// `keys` are in first-use order from it; the browser's load waits for the first `gate`
    pub(super) start_time: f32,
    pub(super) key_first: Vec<f32>,
    pub(super) gate: usize,
    pub(super) first_use_ms: f64,
    async_handle: Option<crate::async_pipelines::AsyncPipelines>,
    pub(super) prime_all: bool,
    prime_first: bool,
}

impl VivifyLoad {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        show: VivifyShow,
        pack: Pack,
        renderer: &crate::Renderer,
    ) -> VivifyLoad {
        let bc = device
            .features()
            .contains(wgpu::Features::TEXTURE_COMPRESSION_BC);
        let mut r = VivifyRenderer::new(
            device,
            queue,
            show,
            pack,
            crate::renderer::SCENE_FORMAT,
            renderer.depth_format,
            renderer.samples(),
            renderer.format,
        );
        if r.pack.tables.wall.is_some() {
            r.game_mesh_data = renderer
                .objects
                .game_meshes()
                .iter()
                .map(|(name, v, i)| (name.to_string(), v.clone(), i.clone()))
                .collect();
        }
        VivifyLoad {
            renderer: r,
            stage: Stage::Tables,
            cursor: 0,
            bc_textures: bc,
            array_only: Vec::new(),
            layer_ready: Vec::new(),
            array_jobs: Vec::new(),
            arrays_built: HashMap::new(),
            keys: Vec::new(),
            steps: Vec::new(),
            stage_ms: 0.0,
            max_slice: 0.0,
            key_kinds: Vec::new(),
            prime_kinds: Default::default(),
            key_stats: serde_json::Value::Null,
            prime_slowest: Vec::new(),
            start_time: 0.0,
            key_first: Vec::new(),
            gate: 0,
            first_use_ms: 0.0,
            async_handle: None,
            prime_all: false,
            prime_first: false,
        }
    }

    pub fn set_time(&mut self, t: f32) {
        if t.is_finite() {
            self.start_time = t.max(0.0);
        }
    }

    pub fn prime_all(&mut self, on: bool) {
        self.prime_all = on;
    }

    pub fn prime_first_frame(&mut self, on: bool) {
        self.prime_first = on;
    }

    pub fn step(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        async_pipelines: Option<&crate::async_pipelines::AsyncPipelines>,
        now: &dyn Fn() -> f64,
        budget_ms: f64,
    ) -> bool {
        let t0 = now();
        loop {
            let item = now();
            let stage = self.stage;
            match stage {
                Stage::Tables => {
                    self.step_tables(device, queue);
                }
                Stage::Textures => {
                    self.step_textures(device, queue);
                }
                Stage::Arrays => {
                    self.step_arrays(device, queue);
                }
                Stage::Meshes => {
                    self.step_meshes(device, queue);
                }
                Stage::Programs => {
                    self.step_programs(device);
                }
                Stage::Draws => {
                    self.step_draws(device, queue, now);
                }
                Stage::Prime => {
                    self.step_prime(device, async_pipelines, now);
                }
                Stage::Compile => {
                    let a = async_pipelines.expect("asynchronous compiles");
                    if a.own_pending() > 0 {
                        self.stage_ms += now() - item;
                        self.max_slice = self.max_slice.max(now() - t0);
                        return false;
                    }
                    self.step_compile(device, a);
                }
                Stage::Done => {
                    self.max_slice = self.max_slice.max(now() - t0);
                    return true;
                }
            }
            self.stage_ms += now() - item;
            let spent = now() - t0;
            if spent >= budget_ms {
                self.max_slice = self.max_slice.max(spent);
                return false;
            }
        }
    }

    fn step_tables(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        match pack::SECTIONS.get(self.cursor) {
            Some(name) => {
                if let Err(e) = self.renderer.pack.load_section(name) {
                    self.renderer.log.push(e);
                }
                self.cursor += 1;
            }
            None => {
                self.finish_tables(device, queue);
            }
        }
    }

    fn finish_tables(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let mut material_asset = vec![None; self.renderer.pack.tables.materials.len()];
        for (name, &i) in &self.renderer.pack.tables.material_names {
            if let Some(m) = material_asset.get_mut(i) {
                *m = Some(name.clone());
            }
        }
        for f in &self.renderer.pack.tables.material_follows {
            let asset = material_asset.get(f.material).cloned().flatten();
            if let Some(m) = material_asset.get_mut(f.variant) {
                *m = asset;
            }
        }
        self.renderer.material_asset = material_asset;
        // the [Gamma] census leads the log (the native tools print its head)
        let t = &self.renderer.pack.tables;
        let mut census = Vec::new();
        for m in &t.materials {
            let Some(sh) = m.shader.and_then(|s| t.shaders.get(s)) else {
                continue;
            };
            for p in sh
                .props
                .iter()
                .filter(|p| p.flags & 32 != 0 && (1..=3).contains(&p.kind))
            {
                let saved = m.saved(p);
                census.push(format!("material {:?} ({}): [Gamma] {} saved {saved:?} default {:?}: drawn converted gamma -> linear", m.name, sh.name, p.name, p.default));
            }
        }
        census.append(&mut self.renderer.log);
        self.renderer.log = census;
        let mut names: Vec<String> = self
            .renderer
            .pack
            .tables
            .materials
            .iter()
            .flat_map(|m| {
                m.grabs
                    .iter()
                    .map(|g| grab_texture_name(&g.name).to_string())
            })
            .collect();
        names.sort();
        names.dedup();
        self.renderer.screen_names = names;
        self.renderer.depth_used = self.renderer.pack.tables.programs.iter().any(|p| {
            p.reflection
                .textures
                .iter()
                .any(|t| is_depth_texture(&t.name))
        });
        self.renderer.shadow_bits = self
            .renderer
            .pack
            .tables
            .materials
            .iter()
            .map(|m| {
                m.switches
                    .iter()
                    .position(|k| k == "SHADOWS_SCREEN")
                    .map_or(0, |i| 1u32 << i)
            })
            .collect();
        self.renderer.vertex_bits = self
            .renderer
            .pack
            .tables
            .materials
            .iter()
            .map(|m| {
                m.switches
                    .iter()
                    .position(|k| k == "VERTEXLIGHT_ON")
                    .map_or(0, |i| 1u32 << i)
            })
            .collect();
        self.renderer.shadows_used = self.renderer.shadow_bits.iter().any(|&b| b != 0);
        self.renderer.depth_used |= self.renderer.shadows_used;
        let adds: Vec<(pack::AddLight, pack::AddShadow)> = self
            .renderer
            .pack
            .tables
            .materials
            .iter()
            .flat_map(|m| m.add.iter().map(|a| (a.light, a.shadow)))
            .collect();
        let local = &mut self.renderer.local_shadows;
        local.used = adds.iter().any(|a| a.1 != pack::AddShadow::None);
        local.cube_used = adds
            .iter()
            .any(|&(l, s)| l == pack::AddLight::Point && s != pack::AddShadow::None);
        if !adds.is_empty() {
            self.renderer.falloff = Some(make_falloff(device, queue));
        }
        if adds.iter().any(|a| a.0 == pack::AddLight::Spot) {
            self.renderer.adds.soft = Some(make_soft_cookie(device, queue));
        }
        if self.renderer.pack.tables.programs.iter().any(|p| {
            p.reflection
                .textures
                .iter()
                .any(|t| t.name == AUDIO_LINK_TEXTURE)
        }) {
            self.renderer.audio_link = Some(make_audio_link(device));
            self.renderer.audio_theme_dirty = true;
        }
        let mut texture_events: Vec<(usize, String)> = Vec::new();
        let tables = &self.renderer.pack.tables;
        for e in &self.renderer.show.props {
            let Target::Material(asset) = &e.target else {
                continue;
            };
            let Some(&m) = tables.material_names.get(asset) else {
                continue;
            };
            for p in e
                .props
                .iter()
                .filter(|p| p.kind == bsr_game::vivify::PropKind::Texture)
            {
                let followers = tables
                    .material_follows
                    .iter()
                    .filter(|f| f.material == m && !f.block.contains(&p.id))
                    .map(|f| f.variant);
                for x in std::iter::once(m).chain(followers) {
                    if !texture_events.iter().any(|(y, n)| *y == x && *n == p.id) {
                        texture_events.push((x, p.id.clone()));
                    }
                }
            }
        }
        self.renderer.texture_events = texture_events;
        self.array_only =
            crate::vivify::arrays::array_only_textures(&self.renderer.pack, &self.renderer.show);
        let (count, bytes) = self
            .array_only
            .iter()
            .zip(&self.renderer.pack.tables.textures)
            .filter(|(&only, _)| only)
            .fold((0, 0), |(n, b), (_, t)| {
                (n + 1, b + t.levels.iter().map(|l| l.data.len).sum::<u64>())
            });
        if count > 0 {
            self.renderer.log.push(format!(
                "{count} textures read as array layers only: not uploaded alone ({bytes} bytes)"
            ));
        }
        self.next(Stage::Textures);
    }

    fn step_textures(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        match self.renderer.pack.tables.textures.get(self.cursor) {
            Some(t) => {
                // Unity allows 16384, WebGPU 8192 by default: the material's default texture stands
                // in
                let fits = texture_fits(t, &device.limits(), self.bc_textures);
                let fit = fits.is_ok();
                let layer_only = self.array_only.get(self.cursor).copied().unwrap_or(false);
                let g = if fit && !layer_only {
                    upload_texture(device, queue, &self.renderer.pack, t, self.bc_textures)
                } else {
                    None
                };
                if g.is_none() && !(layer_only && fit) {
                    let why = fits.err().unwrap_or_default();
                    self.renderer.log.push(format!(
                        "texture {} ({:?}) not uploaded{why}",
                        t.name, t.format
                    ));
                }
                self.layer_ready.push(g.is_some() || (layer_only && fit));
                self.renderer.textures.push(g);
                self.cursor += 1;
            }
            None => {
                self.array_jobs = crate::vivify::arrays::array_jobs(&self.renderer.pack);
                if self.array_jobs.is_empty() {
                    self.next(Stage::Meshes);
                } else {
                    self.next(Stage::Arrays);
                }
            }
        }
    }

    fn step_arrays(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        match self.array_jobs.get(self.cursor) {
            Some(job) => {
                self.renderer.build_array(
                    device,
                    queue,
                    job,
                    &self.layer_ready,
                    &mut self.arrays_built,
                );
                self.cursor += 1;
            }
            None => self.next(Stage::Meshes),
        }
    }

    fn step_meshes(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let n = self.renderer.pack.tables.meshes.len();
        if self.cursor < n {
            let m = &self.renderer.pack.tables.meshes[self.cursor];
            let g = upload_mesh(
                device,
                queue,
                self.renderer.pack.blob(m.vertices),
                self.renderer.pack.blob(m.indices),
                m.submeshes.clone(),
            );
            self.renderer.meshes.push(g);
            self.cursor += 1;
        } else {
            let ids: Vec<i64> = self
                .renderer
                .pack
                .tables
                .prefabs
                .values()
                .flatten()
                .flat_map(|n| &n.renderers)
                .filter_map(|r| match r.mesh {
                    Some(MeshRef::Builtin(id)) => Some(id),
                    _ => None,
                })
                .collect();
            for id in ids {
                if let std::collections::hash_map::Entry::Vacant(e) =
                    self.renderer.builtin.entry(id)
                {
                    if let Some(m) = builtin_mesh(device, queue, id) {
                        self.renderer.meshes.push(m);
                        e.insert(self.renderer.meshes.len() - 1);
                    }
                }
            }
            for (name, v, i) in std::mem::take(&mut self.renderer.game_mesh_data) {
                let count = (i.len() / 4) as u32;
                self.renderer
                    .meshes
                    .push(upload_mesh(device, queue, &v, &i, vec![(0, count, 0)]));
                self.renderer
                    .game_meshes
                    .insert(name, self.renderer.meshes.len() - 1);
            }
            self.next(Stage::Programs);
        }
    }

    fn step_programs(&mut self, device: &wgpu::Device) {
        if self.cursor < self.renderer.pack.tables.programs.len() {
            let (p, line) = self.renderer.make_program(device, self.cursor);
            if let Some(line) = line {
                if p.is_none() {
                    self.renderer.limit_skipped.push(line.clone());
                }
                self.renderer.log.push(line);
            }
            self.renderer.programs.push(p);
            self.cursor += 1;
        } else {
            self.next(Stage::Draws);
        }
    }

    fn step_draws(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, now: &dyn Fn() -> f64) {
        if self.cursor < self.renderer.show.prefabs.len() {
            self.renderer.build_instance(device, self.cursor);
            self.cursor += 1;
        } else {
            self.finish_draws(device, queue, now);
        }
    }

    fn finish_draws(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, now: &dyn Fn() -> f64) {
        self.renderer.skins = ObjectSkins::new(
            &self.renderer.show,
            &self.renderer.pack,
            &mut self.renderer.log,
        )
        .map(std::sync::Arc::new);
        self.renderer.bound = bound_values(&self.renderer.pack);
        self.renderer.prewarm_pools(device, queue);
        self.renderer.build_blits(device);
        if !self.renderer.probes.is_empty() {
            self.renderer.build_skies(device, queue);
        }
        self.renderer.build_main_skies(device, queue);
        let mut idx: Vec<usize> = (0..self.renderer.draws.len()).collect();
        idx.sort_by_key(|&i| self.renderer.draws[i].queue);
        self.renderer.order = idx;
        self.renderer.clip_keys = self
            .renderer
            .pack
            .tables
            .clips
            .iter()
            .map(|c| {
                c.curves
                    .iter()
                    .map(|cv| self.renderer.pack.floats(cv.keys))
                    .collect()
            })
            .collect();
        // sets the draws' mirroring, part of their keys
        let _ = self.renderer.keys_shown_at(self.start_time);
        let (keys, kinds, labels) = self.pipeline_keys();
        self.report_wgsl(&keys, &kinds, labels);
        self.order_keys(keys, kinds, now);
        self.next(Stage::Prime);
    }

    fn step_prime(
        &mut self,
        device: &wgpu::Device,
        async_pipelines: Option<&crate::async_pipelines::AsyncPipelines>,
        now: &dyn Fn() -> f64,
    ) {
        // the browser compiles the first frame's pipelines now, the rest after the load
        match async_pipelines {
            Some(a) => {
                a.forget_own();
                self.async_handle = Some(a.clone());
                // a serial browser (Firefox: its compiles hold up frames) waits for every pipeline
                // from its time on
                if a.serial() {
                    self.gate = self.key_first.iter().filter(|t| **t < BEFORE_START).count();
                }
                for k in self.keys[..self.gate].to_vec() {
                    a.prime_own(true);
                    let _stand_in = self.renderer.create_pipeline(device, &k);
                    self.renderer.prime_geo(device, k.program);
                    a.prime_own(false);
                }
                if !self.renderer.particle_slots.is_empty() {
                    a.prime_own(true);
                    let _stand_in =
                        crate::vivify::particles::expander::ParticleExpander::new(device);
                    a.prime_own(false);
                }
                if !self.renderer.skinned.is_empty() {
                    a.prime_own(true);
                    let _stand_in = crate::vivify::skinning::SkinExpander::new(device);
                    a.prime_own(false);
                }
                self.next(Stage::Compile);
            }
            None => {
                let primed = if self.prime_all {
                    self.keys.len()
                } else if self.prime_first {
                    self.gate
                } else {
                    0
                };
                if self.cursor < primed {
                    let k = self.keys[self.cursor].clone();
                    let t = now();
                    self.renderer.pipeline_for(device, &k);
                    let kind = self.key_kinds.get(self.cursor).copied().unwrap_or("main");
                    let e = self.prime_kinds.entry(kind).or_insert((0, 0.0));
                    let ms = now() - t;
                    e.0 += 1;
                    e.1 += ms;
                    let (v, f) = self
                        .renderer
                        .pack
                        .wgsl(&self.renderer.pack.tables.programs[k.program]);
                    self.prime_slowest.push((
                        ms,
                        kind,
                        self.renderer.pack.tables.programs[k.program].shader.clone(),
                        v.len() + f.len(),
                    ));
                    self.prime_slowest.sort_by(|a, b| b.0.total_cmp(&a.0));
                    self.prime_slowest.truncate(8);
                    self.cursor += 1;
                } else {
                    self.renderer.make_expanders(device);
                    self.next(Stage::Done);
                }
            }
        }
    }

    fn step_compile(&mut self, device: &wgpu::Device, a: &crate::async_pipelines::AsyncPipelines) {
        if self.cursor == 0 {
            let _ = a.take_resolved();
            let failures = a.take_own_failures();
            if !failures.is_empty() {
                let keys = self.keys[..self.gate].to_vec();
                self.renderer.fail_pipelines(&keys, &failures);
                let compute: Vec<&str> = failures
                    .lines()
                    .filter(|l| l.starts_with("compute:"))
                    .collect();
                if !compute.is_empty() {
                    self.renderer.log.push(format!(
                        "asynchronous compiles failed (created synchronously): {}",
                        compute.join("; ")
                    ));
                }
            }
        }
        if self.cursor < self.gate {
            let k = self.keys[self.cursor].clone();
            self.renderer.pipeline_for(device, &k);
            self.cursor += 1;
        } else {
            self.renderer.make_expanders(device);
            self.next(Stage::Done);
        }
    }

    pub fn finish(self) -> VivifyRenderer {
        let mut r = self.renderer;
        let rest: std::collections::VecDeque<PipeKey> = self.keys[self.gate.min(self.keys.len())..]
            .iter()
            .cloned()
            .collect();
        let serial = self.async_handle.as_ref().is_some_and(|a| a.serial());
        if let Some(a) = self.async_handle.as_ref().filter(|_| !rest.is_empty()) {
            r.background = Some(Background {
                a: a.clone(),
                queue: rest,
                inflight: HashMap::new(),
                limit: a.inflight_limit(),
                since: a.now_ms(),
                passive: serial,
            });
        }
        let first_frame = self
            .key_first
            .iter()
            .filter(|t| **t <= self.start_time)
            .count();
        let later: Vec<f32> = self.key_first[first_frame.min(self.key_first.len())..].to_vec();
        let seen = later
            .iter()
            .filter(|t| t.is_finite() && **t < BEFORE_START)
            .count();
        let first_use = serde_json::json!({
            "time": self.start_time,
            "firstFrame": first_frame,
            "gate": self.gate,
            "serial": serial,
            "later": seen,
            "before": later.iter().filter(|t| t.is_finite() && **t >= BEFORE_START).count(),
            "never": later.iter().filter(|t| !t.is_finite()).count(),
            "nextMs": later.first().filter(|t| t.is_finite() && **t < BEFORE_START).map(|t| ((t - self.start_time) * 1000.0).round()),
            "ms": (self.first_use_ms * 10.0).round() / 10.0,
            "limit": r.background.as_ref().map(|b| b.limit),
        });
        let steps: serde_json::Map<String, serde_json::Value> = self
            .steps
            .iter()
            .map(|(n, ms, c)| {
                (
                    n.to_string(),
                    serde_json::json!({"ms": (ms * 10.0).round() / 10.0, "items": c}),
                )
            })
            .collect();
        r.load_report = serde_json::json!({
            "steps": steps,
            "maxSliceMs": (self.max_slice * 10.0).round() / 10.0,
            "packBytes": r.pack.len(),
            "converter": r.pack.tables.stats.timings,
            "pipelines": self.key_kinds.iter().fold(std::collections::BTreeMap::<&str, usize>::new(), |mut m, k| {
                *m.entry(k).or_default() += 1;
                m
            }),
            "primeMs": self.prime_kinds.iter().map(|(k, (n, ms))| (k.to_string(), serde_json::json!({"n": n, "ms": (ms * 10.0).round() / 10.0}))).collect::<serde_json::Map<String, serde_json::Value>>(),
            "wgsl": self.key_stats.get("wgsl").cloned().unwrap_or_default(),
            "variantKeys": self.key_stats.get("variantKeys").cloned().unwrap_or_default(),
            "primeSlowest": self.prime_slowest.iter().map(|(ms, kind, shader, bytes)| format!("{ms:.0} ms {kind} {shader} ({bytes} B)")).collect::<Vec<_>>(),
            "vertexLights": {"prefabs": r.light_notes.clone(), "instances": {"unlit": r.light_tally[0], "lit": r.light_tally[1]}},
            "firstUse": first_use,
        });
        let pipelines = r.pipelines.len();
        r.report.push_str(&format!(
            "; {} draws, {} blit passes, {pipelines} pipelines",
            r.draws.len(),
            r.blit_draws.len()
        ));
        r
    }

    fn next(&mut self, stage: Stage) {
        let name = match self.stage {
            Stage::Tables => "tables",
            Stage::Textures => "textures",
            Stage::Arrays => "arrays",
            Stage::Meshes => "meshes",
            Stage::Programs => "programs",
            Stage::Draws => "draws",
            Stage::Prime => "prime",
            Stage::Compile => "pipelines",
            Stage::Done => "done",
        };
        self.steps.push((name, self.stage_ms, self.cursor));
        self.stage_ms = 0.0;
        self.stage = stage;
        self.cursor = 0;
    }

    pub fn stage(&self) -> String {
        format!("{:?}", self.stage).to_lowercase()
    }

    pub fn waiting(&self) -> bool {
        self.stage == Stage::Compile
    }
}
