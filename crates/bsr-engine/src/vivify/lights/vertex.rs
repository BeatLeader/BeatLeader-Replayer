use super::*;

impl VivifyRenderer {
    /// Auto lights are sure only while no event sets pixelLightCount.
    pub(in crate::vivify) fn vertex_light_reachable(&mut self) -> (bool, bool) {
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
            let pixel_events = self.show.props.iter().any(|e| {
                e.target == Target::QualitySettings
                    && e.props.iter().any(|p| p.id == "pixelLightCount")
            });
            let toggled_paths: std::collections::HashSet<u32> = self
                .pack
                .tables
                .clips
                .iter()
                .flat_map(|c| c.curves.iter())
                .filter(|c| c.target == AnimTarget::Active)
                .map(|c| c.path)
                .collect();
            let sure_light = |nodes: &[bsr_vivify::pack::Node]| {
                let toggled: std::collections::HashSet<usize> = nodes
                    .iter()
                    .filter_map(|n| n.animator.as_ref())
                    .flat_map(|a| a.paths.iter())
                    .filter(|(p, _)| toggled_paths.contains(p))
                    .map(|&(_, n)| n)
                    .collect();
                nodes.iter().enumerate().any(|(ni, n)| {
                    let lit = n.lights.iter().any(|l| {
                        l.enabled
                            && matches!(l.kind, 0 | 2)
                            && (l.render_mode == 2 || (l.render_mode == 0 && !pixel_events))
                    });
                    let mut chain = Some(ni);
                    let mut steady = true;
                    while let Some(c) = chain {
                        steady &= nodes[c].active && !toggled.contains(&c);
                        chain = nodes[c].parent;
                    }
                    lit && steady
                })
            };
            let mut sure: Vec<(f32, f32)> = self
                .show
                .prefabs
                .iter()
                .filter(|p| {
                    self.pack
                        .tables
                        .prefabs
                        .get(&p.asset)
                        .is_some_and(|n| sure_light(n))
                })
                .map(|p| (p.time, p.destroyed.unwrap_or(f32::INFINITY)))
                .collect();
            sure.sort_by(|a, b| a.0.total_cmp(&b.0));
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
                    "{} [{}, {}): {} {}",
                    p.asset.rsplit('/').next().unwrap_or(&p.asset),
                    p.time,
                    p.destroyed.unwrap_or(f32::INFINITY),
                    modes.join(" "),
                    if sure_light(nodes) {
                        "sure"
                    } else {
                        "not sure"
                    }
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
            self.light_spans = Some((spans, sure));
        }
        let (a, b) = self.building_span;
        let (spans, sure) = self.light_spans.as_ref().unwrap();
        let can = spans.iter().any(|&(s, e)| s < b && a < e);
        (can, spans_cover(sure, a, b))
    }

    /// Unity folds the lights past four into the SH: not done; spot cones ignored.
    pub(in crate::vivify) fn vertex_lights_at(&self, t: f32) -> VertexLights {
        let pixel_count = match self
            .show
            .value(&Target::QualitySettings, "pixelLightCount", t)
        {
            Some(PropValue::V(v)) => v[0].max(0.0) as usize,
            _ => 0,
        };
        let mut lights: Vec<(f32, bool, Vec3, f32, [f32; 4])> = Vec::new();
        for (ii, inst) in self.instances.iter().enumerate() {
            if !self.active.get(ii).copied().unwrap_or(false) {
                continue;
            }
            for (ni, n) in inst.nodes.iter().enumerate() {
                if n.lights.is_empty() || !inst.active.get(ni).copied().unwrap_or(false) {
                    continue;
                }
                for l in n
                    .lights
                    .iter()
                    .filter(|l| l.enabled && matches!(l.kind, 0 | 2))
                {
                    let c = l.color;
                    let brightness = l.intensity * (0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]);
                    let g = crate::env::gamma_to_linear;
                    let k = l.intensity;
                    let pos = inst.world[ni].w_axis.truncate();
                    // render mode: 0 Auto, 1 ForcePixel, 2 ForceVertex
                    lights.push((
                        brightness,
                        l.render_mode == 1,
                        pos,
                        l.range.max(1e-4),
                        [g(c[0] * k), g(c[1] * k), g(c[2] * k), 1.0],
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
        // spot lights' cones are not drawn per pixel
        for l in lights.iter().take(skip.min(4)) {
            let c = l.4;
            v.pixel[v.pixel_count] = [l.2.x, l.2.y, l.2.z, l.3, c[0], c[1], c[2], c[3]];
            v.pixel_count += 1;
        }
        for (i, l) in lights.iter().skip(skip).take(4).enumerate() {
            v.x[i] = l.2.x;
            v.y[i] = l.2.y;
            v.z[i] = l.2.z;
            v.atten[i] = 25.0 / (l.3 * l.3);
            v.colors[i] = l.4;
            v.count = i + 1;
        }
        v
    }
}
