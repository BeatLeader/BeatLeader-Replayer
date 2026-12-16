use super::*;

impl VivifyRenderer {
    /// Vivify's SetKeyword: on at >= 1; the material's saved state before any.
    pub(in crate::vivify) fn update_switches(&mut self, t: f32) {
        let n = self.pack.tables.materials.len();
        self.material_masks.resize(n, 0);
        for mi in 0..n {
            let m = &self.pack.tables.materials[mi];
            if m.switches.is_empty() {
                continue;
            }
            let mut mask = 0u32;
            for (i, k) in m.switches.iter().enumerate() {
                let on = if k == "VERTEXLIGHT_ON" {
                    self.vertex_lights.count > 0
                } else if k == "SHADOWS_SCREEN" {
                    self.shadow.is_some()
                } else {
                    let event = self
                        .material_asset
                        .get(mi)
                        .cloned()
                        .flatten()
                        .and_then(|a| match self.show.value(&Target::Material(a), k, t) {
                            Some(PropValue::V(v)) => Some(v[0] >= 1.0),
                            _ => None,
                        });
                    event.unwrap_or_else(|| m.keywords.contains(k))
                };
                if on {
                    mask |= 1 << i;
                }
            }
            self.material_masks[mi] = mask;
        }
    }

    pub(in crate::vivify) fn draw_shows(&self, di: usize, culled: &[bool], exact: bool) -> bool {
        // a ForwardAdd draw shows while a per-pixel light reaches it
        if exact && self.add_draws.contains(&di) && !self.add_lit.contains_key(&di) {
            return false;
        }
        // a VertexLit camera draws the "Vertex" passes and the passes without a LightMode; other
        // cameras never draw a "Vertex" pass
        let vlit = self.vertex_lit_draws.contains(&di);
        let shows = if self.vertex_lit_now.get() {
            vlit || self.always_pass(di)
        } else {
            !vlit
        };
        if !shows {
            return false;
        }
        // a ShadowsOnly renderer draws into shadow maps only
        let d = &self.draws[di];
        if d.renderer != usize::MAX
            && self.instances[d.instance].nodes[d.node]
                .renderers
                .get(d.renderer)
                .is_some_and(|r| r.cast_shadows == 3)
        {
            return false;
        }
        self.draw_live(di, culled, exact)
    }

    pub(in crate::vivify) fn particle_slot_shows(&self, inst: &Instance, d: &Draw) -> bool {
        let base = inst.nodes[d.node].particle.as_ref().and_then(|p| {
            if d.slot == 0 {
                p.material
            } else {
                p.trail_material
            }
        });
        inst.slots[d.node]
            .iter()
            .find(|(s, _)| *s == d.slot)
            .map(|(_, m)| *m)
            .or(base)
            == Some(d.material)
    }

    /// A pass without a LightMode ("Always"): every rendering path draws it.
    pub(in crate::vivify) fn always_pass(&self, di: usize) -> bool {
        let d = &self.draws[di];
        !d.caster
            && !self.add_draws.contains(&di)
            && d.particle.is_none()
            && self.pack.tables.materials[d.material]
                .passes
                .get(d.pass)
                .is_some_and(|p| {
                    p.light_mode.is_empty() || p.light_mode.eq_ignore_ascii_case("Always")
                })
    }

    pub(in crate::vivify) fn draw_live(&self, di: usize, culled: &[bool], exact: bool) -> bool {
        let d = &self.draws[di];
        let inst = &self.instances[d.instance];
        if !self.active.get(d.instance).copied().unwrap_or(false)
            || !inst.active.get(d.node).copied().unwrap_or(false)
            || culled.get(d.instance).copied().unwrap_or(false)
        {
            return false;
        }
        if exact
            && self
                .only_shader
                .as_ref()
                .is_some_and(|s| self.pack.tables.programs[d.program].shader != *s)
        {
            return false;
        }
        if exact
            && !self.hide_materials.is_empty()
            && self
                .hide_materials
                .iter()
                .any(|m| *m == self.pack.tables.materials[d.material].name)
        {
            return false;
        }
        if let Some((keys, masks)) = &d.variant {
            let mut state = self.material_masks.get(d.material).copied().unwrap_or(0);
            // SHADOWS_SCREEN is per renderer: off for one not receiving shadows
            if d.renderer != usize::MAX
                && inst.nodes[d.node]
                    .renderers
                    .get(d.renderer)
                    .is_some_and(|r| !r.receive_shadows)
            {
                state &= !self.shadow_bits.get(d.material).copied().unwrap_or(0);
            }
            // VERTEXLIGHT_ON is per renderer: on while vertex lights reach it (either, predicted)
            let vb = self.vertex_bits.get(d.material).copied().unwrap_or(0);
            let mut alt = None;
            if vb != 0 && exact {
                let on = self
                    .object_lights
                    .get(di)
                    .is_some_and(|o| o.vertex.count > 0);
                state = (state & !vb) | if on { vb } else { 0 };
            } else if state & vb != 0 {
                alt = Some(state & !vb);
            }
            if !masks.contains(&(state & keys)) && !alt.is_some_and(|a| masks.contains(&(a & keys)))
            {
                return false;
            }
        }
        if d.renderer != usize::MAX || d.particle.is_some() {
            let own = if d.particle.is_some() {
                particle_renderer_enabled(&inst.nodes[d.node])
            } else {
                inst.nodes[d.node].renderers[d.renderer].enabled
            };
            if !inst
                .renderer_enabled
                .get(d.node)
                .copied()
                .flatten()
                .unwrap_or(own)
            {
                return false;
            }
        }
        if let Some(p) = d.particle {
            return (!exact || self.particle_slots[p].range.1 > 0)
                && self.particle_slot_shows(inst, d);
        }
        if exact && d.skin.is_some_and(|s| self.skinned[s].base.is_none()) {
            return false;
        }
        if d.renderer == usize::MAX {
            return true;
        }
        Self::renderer_slot_shows(inst, d)
    }

    pub(in crate::vivify) fn renderer_slot_shows(inst: &Instance, d: &Draw) -> bool {
        let base = inst.nodes[d.node].renderers[d.renderer]
            .materials
            .get(d.slot)
            .copied()
            .flatten();
        inst.slots[d.node]
            .iter()
            .find(|(s, _)| *s == d.slot)
            .map(|(_, m)| *m)
            .or(base)
            == Some(d.material)
    }

    pub(in crate::vivify) fn on_main_layers(&self, di: usize) -> bool {
        let d = &self.draws[di];
        let layer = self.instances[d.instance].nodes[d.node].layer.min(31);
        (self.main_layers >> layer) & 1 != 0
    }

    pub(super) fn update_visibility(&mut self, time: f32, dt: f32) {
        let culled = self.culled_prefabs(time);
        let mut visible: Vec<bool> = (0..self.draws.len())
            .map(|di| self.draw_shows(di, &culled, true) && self.on_main_layers(di))
            .collect();
        if self.depth_used {
            let draws = self
                .draws
                .iter()
                .zip(&visible)
                .any(|(d, &v)| v && !d.caster && self.reads_depth_texture(d.program));
            let mut active = self.show.active_blits(time, dt, BlitOrder::AfterMainEffect);
            active.extend(
                self.show
                    .active_blits(time, dt, BlitOrder::BeforeMainEffect),
            );
            let blits = active
                .iter()
                .filter_map(|b| b.asset.as_ref())
                .filter_map(|a| self.pack.tables.material_names.get(a))
                .filter_map(|m| self.blit_of_material.get(m))
                .flatten()
                .any(|&bd| self.reads_depth_texture(self.blit_draws[bd].program));
            self.depth_now = draws || blits || self.shadow.is_some();
            let casters = self.depth_now || self.env_depth;
            for (d, v) in self.draws.iter().zip(visible.iter_mut()) {
                if d.caster && !casters {
                    *v = false;
                }
            }
        }
        self.visible = visible;
    }
}
