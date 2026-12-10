use super::*;

#[derive(Clone, Copy)]
pub(super) struct GeoObj {
    /// u32::MAX: not drawn.
    pub(super) group: u32,
    /// While fixed (blended groups re-order their slots per frame).
    pub(super) slot: u32,
    pub(super) tube: u32,
    /// u32::MAX: none.
    pub(super) unit: u32,
    /// BillieWater: the box block's _Color goes to its own WaterLit renderer.
    pub(super) water_light: bool,
}

/// Identical primitive and material: consecutive slots, one instanced draw per pass.
pub(super) struct GeoGroup {
    pub(super) members: Vec<u32>,
    pub(super) slots: Vec<u32>,
    pub(super) by_tube: bool,
    pub(super) blended: bool,
    pub(super) shape: usize,
    pub(super) material: u32,
}

pub(super) struct GeoMat {
    pub(super) kind: primitives::GeoKind,
    pub(super) family: Family,
    pub(super) defines: BTreeSet<String>,
    pub(super) state: RenderState,
    pub(super) queue: i32,
    pub(super) group: u32,
    /// MaterialColorAnimator rewrites its _Color at offset 0.
    pub(super) ubo: Option<wgpu::Buffer>,
    pub(super) base_color: [f32; 4],
    pub(super) current: [f32; 4],
    pub(super) lightmap: bool,
}

#[derive(Default)]
pub(super) struct GeoScene {
    pub(super) objects: Vec<GeoObj>,
    pub(super) groups: Vec<GeoGroup>,
    pub(super) materials: Vec<Option<GeoMat>>,
    /// (pose, active, light color, multipliers)
    pub(super) last: Vec<Option<([f32; 10], bool, [f32; 4], [f32; 4])>>,
    pub(super) draw_payload: Vec<DrawData>,
    pub(super) tube_payload: Vec<TubeDyn>,
    pub(super) changed: Vec<bool>,
    pub(super) water_tubes: Vec<u32>,
    pub(super) draws: usize,
}

impl EnvScene {
    /// None where the game has no material or the pack lacks the source.
    pub(super) fn geometry_material(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        gm: &bsr_game::lights::environment::GeometryMaterial,
    ) -> Option<GeoMat> {
        use primitives::GeoKind;
        let (entry, kind) = match primitives::material_entry(gm, &self.chroma_sources) {
            Ok(x) => x,
            Err(e) => {
                log::warn!("chroma geometry material {:?}: {e}", gm.name);
                return None;
            }
        };
        let tex_for = |slot: &str| {
            entry["params"][format!("tex:{slot}")]["file"]
                .as_str()
                .and_then(|f| self.tex_by_file.get(f).copied())
        };
        let (family, mut fm) = match kind {
            GeoKind::Lit => (
                Family::SimpleLit,
                material::simple_lit(&entry, |s| tex_for(s).is_some()),
            ),
            GeoKind::Glowing => (Family::Glowing, material::glowing(&entry)),
            GeoKind::Water => (
                Family::WaterLit,
                material::water_lit(&entry, |s| tex_for(s).is_some()),
            ),
            GeoKind::Neon => (Family::Neon, material::neon(&entry)),
        };
        if kind == GeoKind::Neon {
            fm.defines.insert("NEON_GEOMETRY".to_string());
        }
        let textures: Vec<Option<u32>> = fm.slots.iter().map(|s| tex_for(s)).collect();
        // MaterialColorAnimator rewrites Material.color (_Color, first in the SimpleLit / Glowing
        // blocks)
        let writable = !gm.tracks.is_empty() && matches!(kind, GeoKind::Lit | GeoKind::Glowing);
        let base_color = material::param4(&entry, "_Color", [1.0; 4]);
        let render_queue = entry["renderQueue"].as_i64().unwrap_or(2000) as i32;
        let lightmap = fm.defines.contains("SL_LIGHTMAP") || fm.defines.contains("WL_LIGHTMAP");
        let label = format!("chroma {}", gm.name.as_deref().unwrap_or(&gm.shader));
        let (group, ubo) = self.make_group_ubo(device, queue, &label, &fm.params, &textures);
        Some(GeoMat {
            kind,
            family,
            defines: fm.defines,
            state: fm.state,
            queue: render_queue,
            group,
            ubo: writable.then_some(ubo),
            base_color,
            current: base_color,
            lightmap,
        })
    }

    pub(super) fn build_geometry(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        rig: &bsr_game::LightRig,
        draw_data: &mut Vec<DrawData>,
        base_props: &mut Vec<([f32; 4], [f32; 4], f32, f32)>,
        main: &mut Vec<Draw>,
        mirror: &mut Vec<Draw>,
    ) {
        use primitives::{self, GeoKind};
        let n = rig.geometry.len();
        if n == 0 {
            return;
        }
        let hidden = self.hidden_keys.iter().any(|k| k == "chroma");
        let mut mats = Vec::with_capacity(rig.geometry_materials.len());
        for (mi, gm) in rig.geometry_materials.iter().enumerate() {
            mats.push(if rig.geometry.iter().any(|g| g.material_index == mi) {
                self.geometry_material(device, queue, gm)
            } else {
                None
            });
        }
        self.geo.materials = mats;
        self.geo.objects = vec![
            GeoObj {
                group: u32::MAX,
                slot: u32::MAX,
                tube: u32::MAX,
                unit: u32::MAX,
                water_light: false
            };
            n
        ];
        let mut index: HashMap<(usize, usize), u32> = HashMap::new();
        for (k, g) in rig.geometry.iter().enumerate() {
            let Some(m) = self
                .geo
                .materials
                .get(g.material_index)
                .and_then(Option::as_ref)
            else {
                continue;
            };
            let shape = primitives::shape_index(&g.shape);
            let (by_tube, blended) = (
                m.kind == GeoKind::Neon,
                m.state.blended() || m.queue >= 2500,
            );
            let water_light =
                m.kind == GeoKind::Water && primitives::is_light(&rig.geometry_materials, g);
            let groups = &mut self.geo.groups;
            let gi = *index.entry((shape, g.material_index)).or_insert_with(|| {
                groups.push(GeoGroup {
                    members: Vec::new(),
                    slots: Vec::new(),
                    by_tube,
                    blended,
                    shape,
                    material: g.material_index as u32,
                });
                groups.len() as u32 - 1
            });
            groups[gi as usize].members.push(k as u32);
            let o = &mut self.geo.objects[k];
            o.group = gi;
            o.unit = rig
                .geometry_units
                .get(k)
                .copied()
                .flatten()
                .unwrap_or(u32::MAX);
            o.water_light = water_light;
        }
        for gi in 0..self.geo.groups.len() {
            if self.geo.groups[gi].by_tube {
                continue;
            }
            let members = self.geo.groups[gi].members.clone();
            let (shape, mi) = (
                self.geo.groups[gi].shape,
                self.geo.groups[gi].material as usize,
            );
            let Some(m) = self.geo.materials[mi].as_ref() else {
                continue;
            };
            let (fam, defines, state, queue, group, lightmap) = (
                m.family,
                m.defines.clone(),
                m.state,
                m.queue,
                m.group,
                m.lightmap,
            );
            let first = draw_data.len() as u32;
            let mut center = Vec3::ZERO;
            for (i, &k) in members.iter().enumerate() {
                let g = &rig.geometry[k as usize];
                let t = g.transform;
                center += t.translation;
                let mut dd = DrawData::zeroed();
                let w = Mat4::from_scale_rotation_translation(t.scale, t.rotation, t.translation);
                dd.world = w.to_cols_array_2d();
                dd.normal = trs_normal(t.scale, t.rotation);
                // CreatePrimitive's renderer: lightmapScaleOffset (1, 1, 0, 0); no _MeshPackingId
                dd.params = if lightmap {
                    [1.0, 1.0, 0.0, 0.0]
                } else {
                    [-1.0, 0.0, 0.0, 0.0]
                };
                dd.extra[0] = if g.active && !hidden { 1.0 } else { 0.0 };
                if self.geo.objects[k as usize].water_light {
                    dd.extra[1] = PROP_COLOR;
                }
                base_props.push((dd.color, dd.color2, dd.extra[1], dd.extra[2]));
                draw_data.push(dd);
                self.geo.objects[k as usize].slot = first + i as u32;
            }
            let count = members.len() as u32;
            self.geo.groups[gi].slots = (first..first + count).collect();
            let (base_vertex, first_index, index_count) = self.chroma_meshes[shape];
            let center = center / count.max(1) as f32;
            let d = |pipeline| Draw {
                pipeline,
                material: group,
                queue,
                first_index,
                index_count,
                base_vertex,
                instance: first,
                count,
                center,
                rank: (0, 0),
                indirect: None,
                layer: 14,
            };
            main.push(d(self.pipeline_id(fam, &defines, state, PassKind::Main)));
            // GeometryFactory: layer 14
            if self.mirror_quality.reflects(14) {
                mirror.push(d(self.pipeline_id(fam, &defines, state, PassKind::Mirror)));
            }
            self.geo.draws += 1;
        }
        self.geo.last = vec![None; n];
        self.geo.draw_payload = vec![DrawData::zeroed(); n];
        self.geo.tube_payload = vec![TubeDyn::zeroed(); n];
        self.geo.changed = vec![false; n];
    }

    /// The blended groups' slots are `order_geometry`'s.
    pub(super) fn apply_geometry(
        &mut self,
        queue: &wgpu::Queue,
        rig: &bsr_game::LightRig,
        f: &bsr_game::LightFrame,
    ) {
        if self.geo.objects.is_empty() {
            return;
        }
        // MaterialColorAnimator.Tick: Material.color of the shared material
        for (mi, m) in self.geo.materials.iter_mut().enumerate() {
            let Some(m) = m else { continue };
            let Some(ubo) = &m.ubo else { continue };
            let c = f
                .material_colors
                .get(mi)
                .copied()
                .flatten()
                .map_or(m.base_color, primitives::linear_color);
            if c != m.current {
                m.current = c;
                queue.write_buffer(ubo, 0, bytemuck::bytes_of(&c));
            }
        }
        let hidden = self.part_is_hidden("chroma");
        let geo = &mut self.geo;
        for k in 0..geo.objects.len() {
            let o = geo.objects[k];
            if o.group == u32::MAX {
                continue;
            }
            let g = &rig.geometry[k];
            let active = g.active && !hidden;
            let t = f.geometry.get(k).copied().unwrap_or(g.transform);
            // TubeBloomPrePassLight.color (an unregistered light keeps (0, 0, 0, 0))
            let color = if o.unit != u32::MAX {
                f.units.get(o.unit as usize).map_or([0.0; 4], |u| u.color)
            } else {
                [0.0; 4]
            };
            let (am, fm) = match f.tube_multipliers.binary_search_by_key(&o.unit, |x| x.0) {
                Ok(i) if o.unit != u32::MAX => (
                    f.tube_multipliers[i].1.unwrap_or(f32::NAN),
                    f.tube_multipliers[i].2.unwrap_or(f32::NAN),
                ),
                _ => (f32::NAN, f32::NAN),
            };
            let ovr = [
                if am.is_nan() { 1.0 } else { am },
                if am.is_nan() { 1.0 } else { am },
                if fm.is_nan() { 1.0 } else { fm },
                -1.0,
            ];
            let pose = [
                t.translation.x,
                t.translation.y,
                t.translation.z,
                t.rotation.x,
                t.rotation.y,
                t.rotation.z,
                t.rotation.w,
                t.scale.x,
                t.scale.y,
                t.scale.z,
            ];
            let key = (pose, active, color, ovr);
            if geo.last[k] == Some(key) {
                continue;
            }
            geo.last[k] = Some(key);
            let world = Mat4::from_scale_rotation_translation(t.scale, t.rotation, t.translation);
            if o.tube != u32::MAX {
                // the line is registered while active; the box block is on the primitive's renderer
                // (a water light's body is its own renderer)
                let parts = if active {
                    PART_LINE | if o.water_light { 0 } else { PART_BODY }
                } else {
                    0
                };
                geo.tube_payload[k] = TubeDyn {
                    world: world.to_cols_array_2d(),
                    color,
                    dyn_: [1.0, 1.0, 1.0, parts as f32],
                    ovr,
                    coll: [0.0; 4],
                };
            }
            if o.slot != u32::MAX || !geo.groups[o.group as usize].by_tube {
                let mut d = DrawData::zeroed();
                d.world = world.to_cols_array_2d();
                d.normal = trs_normal(t.scale, t.rotation);
                let lightmap = geo.materials[geo.groups[o.group as usize].material as usize]
                    .as_ref()
                    .is_some_and(|m| m.lightmap);
                d.params = if lightmap {
                    [1.0, 1.0, 0.0, 0.0]
                } else {
                    [-1.0, 0.0, 0.0, 0.0]
                };
                d.extra[0] = if active { 1.0 } else { 0.0 };
                if o.water_light {
                    // ParametricBoxController.Refresh: _Color = (color.rgb, max(color.a ·
                    // alphaMultiplier, minAlpha 0))
                    let a = (color[3] * ovr[0]).max(0.0);
                    d.color = [
                        gamma_to_linear(color[0]),
                        gamma_to_linear(color[1]),
                        gamma_to_linear(color[2]),
                        a,
                    ];
                    d.extra[1] = PROP_COLOR;
                }
                geo.draw_payload[k] = d;
            }
            geo.changed[k] = true;
        }
        for gr in &geo.groups {
            if gr.blended {
                continue;
            }
            for (i, &m) in gr.members.iter().enumerate() {
                if !geo.changed[m as usize] {
                    continue;
                }
                let Some(&slot) = gr.slots.get(i) else {
                    continue;
                };
                if gr.by_tube {
                    self.tube_dyn[slot as usize] = geo.tube_payload[m as usize];
                    self.tube_dirty.mark(slot);
                } else {
                    self.draw_data[slot as usize] = geo.draw_payload[m as usize];
                    self.dirty.mark(slot);
                }
            }
        }
        for (k, o) in geo.objects.iter().enumerate() {
            if o.water_light && geo.changed[k] && o.tube != u32::MAX {
                self.tube_dyn[o.tube as usize] = geo.tube_payload[k];
                self.tube_dirty.mark(o.tube);
            }
        }
        for c in geo.changed.iter_mut() {
            *c = false;
        }
    }

    /// Unity's transparent sort; call after `apply` each frame.
    pub fn order_geometry(&mut self, queue: &wgpu::Queue, eye: Vec3) {
        let geo = &self.geo;
        let mut any = false;
        for gr in &geo.groups {
            if !gr.blended || gr.members.is_empty() {
                continue;
            }
            let mut order: Vec<(f32, u32)> = gr
                .members
                .iter()
                .map(|&m| {
                    let p = geo.last[m as usize]
                        .map_or(Vec3::ZERO, |l| Vec3::new(l.0[0], l.0[1], l.0[2]));
                    (p.distance_squared(eye), m)
                })
                .collect();
            order.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
            for (i, &(_, m)) in order.iter().enumerate() {
                let slot = gr.slots[i];
                if gr.by_tube {
                    let p = &geo.tube_payload[m as usize];
                    if bytemuck::bytes_of(&self.tube_dyn[slot as usize]) != bytemuck::bytes_of(p) {
                        self.tube_dyn[slot as usize] = *p;
                        self.tube_dirty.mark(slot);
                        any = true;
                    }
                } else {
                    let p = &geo.draw_payload[m as usize];
                    if bytemuck::bytes_of(&self.draw_data[slot as usize]) != bytemuck::bytes_of(p) {
                        self.draw_data[slot as usize] = *p;
                        self.dirty.mark(slot);
                        any = true;
                    }
                }
            }
        }
        if any {
            self.dirty.upload(queue, &self.draw_buffer, &self.draw_data);
            self.tube_dirty
                .upload(queue, &self.tube_dyn_buffer, &self.tube_dyn);
        }
    }
}
