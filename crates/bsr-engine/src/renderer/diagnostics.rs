use super::*;

impl Renderer {
    /// Diagnostics: (drawn particle systems, particles drawn last frame).
    pub fn particle_stats(&self) -> (usize, u32) {
        self.env
            .as_ref()
            .and_then(|e| e.particles.as_ref())
            .map_or((0, 0), |p| (p.draws.len(), p.drawn))
    }

    /// Diagnostics: (render pipelines, shader modules).
    pub fn pipeline_counts(&self) -> (usize, usize) {
        (self.pipeline_cache.len(), self.modules.len())
    }

    /// Diagnostics: the bundles' stencil-run splits ignored.
    pub fn frame_binds(&self) -> [usize; 3] {
        let Some(env) = &self.env else { return [0; 3] };
        let variants = env_variants(env);
        let count = |list: &[crate::env::Draw]| {
            let mut cur = u8::MAX;
            list.iter()
                .filter(|d| {
                    std::mem::replace(&mut cur, variants[d.pipeline as usize])
                        != variants[d.pipeline as usize]
                })
                .count()
        };
        let lines = env
            .lines_pipelines()
            .map(|p| variants[p as usize])
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        [
            count(&env.main),
            count(&env.mirror),
            lines + count(&env.prepass_before) + count(&env.prepass_after),
        ]
    }

    /// Diagnostics: (attenuation, offset, height-fog start y, height).
    pub fn fog_params(&self) -> [f32; 4] {
        self.fog_params
    }

    pub fn read_fog(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> [(u32, u32, Vec<[f32; 3]>); 4] {
        let (main, mirror) = (&self.fog_main, &self.fog_mirror);
        [
            &main.light,
            &main.published,
            &mirror.light,
            &mirror.published,
        ]
        .map(|view| post::read_bloom(device, queue, view, self.bloom_format))
    }

    pub fn tube_debug(&self) -> Vec<(String, Vec3, Vec3, [f32; 4], u32, [f32; 4])> {
        self.env.as_ref().map_or(Vec::new(), |e| e.tube_debug())
    }

    pub fn reflection_debug(&self) -> Vec<String> {
        self.env
            .as_ref()
            .map_or(Vec::new(), |e| e.reflection_debug())
    }

    pub fn debug_set_collisions(&mut self, on: bool) {
        if let Some(e) = self.env.as_mut() {
            e.collisions_enabled = on;
        }
    }

    pub fn collision_debug(&self) -> Vec<(String, Vec3, Vec3, [f32; 4], String)> {
        self.env
            .as_ref()
            .map_or(Vec::new(), |e| e.collision_debug())
    }

    pub fn node_world(&self, node: u32) -> Option<glam::Mat4> {
        self.env.as_ref().and_then(|e| e.node_world(node))
    }

    pub fn debug_hide_nodes(&mut self, filter: &str) -> usize {
        self.env.as_mut().map_or(0, |e| e.debug_hide(filter))
    }

    pub fn fire_debug(&self, now: f32) -> Vec<String> {
        self.env.as_ref().map_or(Vec::new(), |e| e.fire_debug(now))
    }

    pub fn debug_set_local_position(&mut self, name: &str, p: Vec3) -> usize {
        self.env
            .as_mut()
            .map_or(0, |e| e.debug_set_local_position(name, p))
    }

    pub fn debug_mirror(&self) -> (Option<(Vec3, Vec3)>, bool) {
        self.env
            .as_ref()
            .map_or((None, false), |e| (e.mirror_plane(), e.mirrors_drawn()))
    }

    /// "[]" before an environment.
    pub fn env_parts_json(&self) -> String {
        self.env
            .as_ref()
            .map_or_else(|| "[]".into(), |e| e.parts_json())
    }

    /// The key of `hidden_env_parts`.
    pub fn env_name(&self) -> Option<&str> {
        self.env.as_ref().map(|e| e.name.as_str())
    }

    pub fn node_active(&self, node: u32) -> bool {
        self.env.as_ref().is_some_and(|e| e.node_active(node))
    }

    pub fn env_stats(&self) -> Option<EnvStats> {
        self.env.as_ref().map(|e| e.stats)
    }
}
