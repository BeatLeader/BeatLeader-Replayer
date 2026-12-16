use super::*;

impl VivifyRenderer {
    /// Whether a vertex light can light the prefab being built: VERTEXLIGHT_ON's variants get draws
    /// only then.
    pub(in crate::vivify) fn vertex_light_reachable(&mut self) -> bool {
        if self.light_spans.is_none() {
            let has_light = |nodes: &[bsr_vivify::pack::Node]| {
                nodes.iter().any(|n| {
                    n.lights
                        .iter()
                        .any(|l| l.enabled && matches!(l.kind, 0 | 2))
                })
            };
            let mut spans: Vec<(f32, f32)> = self
                .show
                .prefabs
                .iter()
                .filter(|p| {
                    self.pack
                        .tables
                        .prefabs
                        .get(&p.asset)
                        .is_some_and(|n| has_light(n))
                })
                .map(|p| (p.time, p.destroyed.unwrap_or(f32::INFINITY)))
                .collect();
            let pooled = self
                .show
                .assigns
                .iter()
                .filter_map(|a| a.asset.as_ref())
                .any(|a| {
                    self.pack
                        .tables
                        .prefabs
                        .get(a)
                        .is_some_and(|n| has_light(n))
                });
            if pooled {
                spans.push((f32::NEG_INFINITY, f32::INFINITY));
            }
            for p in &self.show.prefabs {
                let Some(nodes) = self
                    .pack
                    .tables
                    .prefabs
                    .get(&p.asset)
                    .filter(|n| has_light(n))
                else {
                    continue;
                };
                if self.light_notes.len() >= 24 {
                    self.light_notes.push("...".into());
                    break;
                }
                let modes: Vec<String> = nodes
                    .iter()
                    .flat_map(|n| n.lights.iter())
                    .filter(|l| l.enabled && matches!(l.kind, 0 | 2))
                    .map(|l| {
                        format!(
                            "{}{}",
                            if l.kind == 0 { "spot" } else { "point" },
                            ["", "/pixel", "/vertex"]
                                .get(l.render_mode as usize)
                                .unwrap_or(&"/?")
                        )
                    })
                    .collect();
                self.light_notes.push(format!(
                    "{} [{}, {}): {}",
                    p.asset.rsplit('/').next().unwrap_or(&p.asset),
                    p.time,
                    p.destroyed.unwrap_or(f32::INFINITY),
                    modes.join(" ")
                ));
            }
            for a in self.show.assigns.iter().filter_map(|a| a.asset.as_ref()) {
                if self
                    .pack
                    .tables
                    .prefabs
                    .get(a)
                    .is_some_and(|n| has_light(n))
                    && !self
                        .light_notes
                        .iter()
                        .any(|l| l.ends_with(&format!("pooled {a}")))
                {
                    self.light_notes
                        .push(format!("AssignObjectPrefab, pooled {a}"));
                }
            }
            self.light_spans = Some(spans);
        }
        let (a, b) = self.building_span;
        self.light_spans
            .as_ref()
            .is_some_and(|spans| spans.iter().any(|&(s, e)| s < b && a < e))
    }

    pub(in crate::vivify) fn pixel_light_count(&self, t: f32) -> usize {
        match self
            .show
            .value(&Target::QualitySettings, "pixelLightCount", t)
        {
            Some(PropValue::V(v)) => v[0].max(0.0) as usize,
            _ => 0,
        }
    }

    /// The scene's per-pixel light table and whether any light can be a vertex light; each
    /// object's own lights are [`Self::update_object_lights`]'. Spot lights' cones are not drawn
    /// per pixel.
    pub(in crate::vivify) fn vertex_lights_at(&self, t: f32) -> VertexLights {
        let pixel_count = self.pixel_light_count(t);
        let mut lights: Vec<(f32, bool, Vec3, f32, [f32; 4], (usize, usize, usize))> = Vec::new();
        for (ii, inst) in self.instances.iter().enumerate() {
            if !self.active.get(ii).copied().unwrap_or(false) {
                continue;
            }
            for (ni, n) in inst.nodes.iter().enumerate() {
                if n.lights.is_empty() || !inst.active.get(ni).copied().unwrap_or(false) {
                    continue;
                }
                for (li, l) in (0..n.lights.len())
                    .map(|li| (li, inst.light(ni, li)))
                    .filter(|(_, l)| matches!(l.kind, 0 | 2) && self.realtime_light(l))
                {
                    let brightness = light_importance(&l);
                    let pos = inst.world[ni].w_axis.truncate();
                    // render mode: 0 Auto, 1 ForcePixel, 2 ForceVertex
                    lights.push((
                        brightness,
                        l.render_mode == 1,
                        pos,
                        l.range.max(1e-4),
                        linear_light_color(&l),
                        (ii, ni, li),
                    ));
                    if l.render_mode == 2 {
                        lights.last_mut().unwrap().0 = -1.0 / (1.0 + brightness);
                    }
                }
            }
        }
        lights.sort_by(|a, b| b.1.cmp(&a.1).then(b.0.total_cmp(&a.0)));
        let forced = lights.iter().filter(|l| l.1).count();
        let auto = lights.iter().filter(|l| !l.1 && l.0 >= 0.0).count();
        let skip = forced.max(pixel_count).min(forced + auto);
        let mut v = VertexLights::default();
        for l in lights.iter().take(skip.min(4)) {
            let c = l.4;
            v.pixel[v.pixel_count] = [l.2.x, l.2.y, l.2.z, l.3, c[0], c[1], c[2], c[3]];
            v.pixel_ids[v.pixel_count] = l.5;
            v.pixel_count += 1;
        }
        v.count = lights.len().saturating_sub(skip).min(4);
        v
    }

    /// IsValidRealtimeLight, for the main camera (a light no layer of it sees lights nothing).
    pub(in crate::vivify) fn realtime_light(&self, l: &bsr_vivify::pack::Light) -> bool {
        l.enabled
            && l.kind <= 2
            && l.culling_mask & self.main_layers != 0
            && l.intensity >= 0.001
            && match l.kind {
                0 => l.range >= 0.001 && l.spot_angle >= 0.001,
                2 => l.range >= 1e-8,
                _ => true,
            }
    }
}

/// The light's importance: luminance of the serialized colour times the intensity.
pub(in crate::vivify) fn light_importance(l: &bsr_vivify::pack::Light) -> f32 {
    let c = l.color;
    (0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]) * l.intensity
}

/// lightsUseLinearIntensity false: the colour times the intensity, linearized.
pub(in crate::vivify) fn linear_light_color(l: &bsr_vivify::pack::Light) -> [f32; 4] {
    let (c, k, g) = (l.color, l.intensity, crate::env::gamma_to_linear);
    [g(c[0] * k), g(c[1] * k), g(c[2] * k), 1.0]
}
