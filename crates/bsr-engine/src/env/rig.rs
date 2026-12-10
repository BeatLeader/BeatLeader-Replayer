use super::*;

#[derive(Default)]
pub(super) struct RigBinding {
    pub(super) transforms: Vec<Option<(u32, u32)>>,
    pub(super) toggles: Vec<Option<(u32, u32, bool)>>,
    pub(super) dir_lights: Vec<Option<(u32, u32)>>,
    /// unit -> (slots it colors, property code)
    pub(super) units: Vec<(Vec<u32>, f32)>,
    /// (unit, the system node)
    pub(super) particles: Vec<(u32, u32)>,
    /// (unit, its entry in SceneUniforms.color_arrays)
    pub(super) color_arrays: Vec<(u32, u32)>,
    /// per rig.fx (None: not applied here)
    pub(super) fx: Vec<Option<FxBind>>,
}

pub(super) enum FxBind {
    Float {
        slots: Vec<u32>,
        component: usize,
        bit: u32,
    },
    /// Parametric3SliceSpriteController.widthEnd of the tubes whose baked sprite the controller
    /// draws.
    WidthEnd { tubes: Vec<u32> },
    /// SpectrogramMultiplierFloatFxEffectTarget
    SpecMul { rows: Vec<u32> },
    /// FloatSDFPointScaleEffect: the SDFPoint's sqrtRadius.
    SdfRadius { point: u32 },
    /// VertexDisplacementFloatFxGroupEffectTarget
    Vector { slots: Vec<u32>, bit: u32 },
    /// FloatTextureProcessor3DMaterialSwitchEffectTarget: per draw (list: 0 main, 1 mirror, 2 soft
    /// depth; its index there; the material group of each _materialArray entry).
    MatSwitch { draws: Vec<(u8, u32, Vec<u32>)> },
    /// CombineGroupIdToVector4FloatFxGroupEffectTarget: _MainTex_ST (DrawData.vec) or
    /// _CustomPadding (fx2.xy).
    MatVec4 { slots: Vec<u32>, padding: bool },
}

/// A BloomPrePassBackgroundNonLightInstancedGroupRenderer member: the group hands over only its
/// `_supportedProperties` (a Color through GetColor into SetVectorArray: gamma); its pre-pass draw
/// reads `twin`, a filtered copy of the slot `main`.
pub(super) struct InstTwin {
    pub(super) main: u32,
    pub(super) twin: u32,
    /// PROP_* codes
    pub(super) colors: Vec<f32>,
    pub(super) float_bits: u32,
}

impl EnvScene {
    /// GridElementController.Initialize: _LookupGridElementIndex and _LookupGridObjectSpacePivot
    /// (DrawData.params) at the rest pose.
    pub(super) fn bind_grid_elements(&mut self) {
        let Some((base, rows, cols, _)) = self.lookup else {
            return;
        };
        let anchors: HashMap<i64, u32> = self
            .extras
            .iter()
            .enumerate()
            .filter_map(|(i, e)| Some((e["gridAnchor"].as_i64()?, i as u32)))
            .collect();
        let inst = &self.instances[0];
        for (p, &node) in inst.order.iter().enumerate() {
            let ge = &self.extras[node as usize]["gridElement"];
            if !ge.is_object() {
                continue;
            }
            let id = |k: usize| ge["id"].get(k).and_then(Value::as_f64).unwrap_or(0.0) as u32;
            let cell = base + id(0) + id(1) * rows + id(2) * rows * cols;
            let pivot = ge["anchor"]
                .as_i64()
                .and_then(|a| anchors.get(&a))
                .and_then(|a| inst.pos.get(a))
                .map_or(Vec3::ZERO, |&ap| {
                    inst.world[p]
                        .inverse()
                        .transform_point3(inst.world[ap as usize].transform_point3(Vec3::ZERO))
                });
            for q in p as u32..inst.end[p] {
                if let Some(slot) = inst.slot[q as usize] {
                    self.draw_data[slot as usize].params = [cell as f32, pivot.x, pivot.y, pivot.z];
                    self.dirty.mark(slot);
                }
            }
        }
    }

    /// MaterialPropertyBlockPositionUpdater.SetProperty: _TargetPoint; the SimpleLightning bolt
    /// reads it in object space and seeds its phase with its own world x + z: both into
    /// DrawData.params.
    pub(super) fn update_target_points(&mut self) {
        let EnvScene {
            instances,
            draw_data,
            dirty,
            target_points,
            ..
        } = self;
        let Some(inst) = instances.first() else {
            return;
        };
        for &(slot, p, src) in target_points.iter() {
            let w = inst.world[p as usize];
            let target = w
                .inverse()
                .transform_point3(inst.world[src as usize].transform_point3(Vec3::ZERO));
            let params = [target.x, target.y, target.z, w.w_axis.x + w.w_axis.z];
            let d = &mut draw_data[slot as usize];
            if d.params != params {
                d.params = params;
                dirty.mark(slot);
            }
        }
    }

    /// Supported block Colors as GetColor returns them (gamma); a supported float the block lacks
    /// is 0, not the material's (GetFloat into SetFloatArray).
    pub(super) fn sync_inst_twins(&mut self) {
        for t in &self.inst_twins {
            let m = self.draw_data[t.main as usize];
            let mut d = m;
            let keep = |c: [f32; 4], code: f32| {
                if code != 0.0 && t.colors.contains(&code) {
                    (
                        [
                            linear_to_gamma(c[0]),
                            linear_to_gamma(c[1]),
                            linear_to_gamma(c[2]),
                            c[3],
                        ],
                        code,
                    )
                } else {
                    ([0.0; 4], 0.0)
                }
            };
            (d.color, d.extra[1]) = keep(m.color, m.extra[1]);
            (d.color2, d.extra[2]) = keep(m.color2, m.extra[2]);
            let missing = t.float_bits & !(m.extra[3] as u32);
            for &(_, component, bit) in &FX_PROPERTIES {
                if missing & bit != 0 {
                    if component < 4 {
                        d.fx[component] = 0.0;
                    } else {
                        d.fx2[component - 4] = 0.0;
                    }
                }
            }
            for &(_, component, bit) in &SPEC_PROPERTIES {
                if missing & bit != 0 {
                    d.fx2[component] = 0.0;
                }
            }
            if missing & FX_START_TIME != 0 {
                d.fx2[3] = 0.0;
            }
            // GetVector's zero
            if missing & FX_DISPLACEMENT_AXES != 0 {
                d.vec = [0.0; 4];
            }
            d.extra[3] = t.float_bits as f32;
            if bytemuck::bytes_of(&d) != bytemuck::bytes_of(&self.draw_data[t.twin as usize]) {
                self.draw_data[t.twin as usize] = d;
                self.dirty.mark(t.twin);
            }
        }
    }

    /// Rebuilds the draw buffers (the renderer must rebuild its frame bind groups).
    pub fn bind_rig(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        rig: &bsr_game::LightRig,
    ) {
        let clones: Vec<(u32, Option<u32>, u32)> = rig
            .instances
            .iter()
            .map(|r| (r.template, r.parent, r.parent_instance))
            .collect();
        self.build(device, queue, &clones, Some(rig));
        self.bind_legacy_animations(rig);
        let at = |r: &bsr_game::NodeRef| -> Option<(u32, u32)> {
            let inst = self.instances.get(r.instance as usize)?;
            inst.pos.get(&r.node).map(|&p| (r.instance, p))
        };
        let mut b = RigBinding::default();
        b.transforms = rig.transforms.iter().map(&at).collect();
        b.toggles = rig
            .toggles
            .iter()
            .map(|t| {
                at(&t.target).map(|(i, p)| {
                    (
                        i,
                        p,
                        matches!(t.kind, bsr_game::lights::ToggleKind::GameObject),
                    )
                })
            })
            .collect();
        b.dir_lights = rig.dir_lights.iter().map(|d| at(&d.target)).collect();
        use bsr_game::lights::UnitKind;
        for u in &rig.units {
            let code = match (&u.kind, u.property.as_deref()) {
                (UnitKind::InstancedMaterial | UnitKind::Material | UnitKind::Mixed, Some(p)) => {
                    prop_code(p)
                }
                (UnitKind::Sprite, _) => PROP_SPRITE_COLOR,
                (UnitKind::FakeGlow, _) => PROP_COLOR,
                _ => 0.0,
            };
            let mut slots = Vec::new();
            if code != 0.0 {
                if let Some((i, p)) = at(&u.target) {
                    let inst = &self.instances[i as usize];
                    // InstancedMaterialLightWithId / the mixed setters drive the node's subtree's
                    // renderers, the others their own
                    let subtree = matches!(u.kind, UnitKind::InstancedMaterial | UnitKind::Mixed);
                    let mut stack = vec![inst.order[p as usize]];
                    while let Some(nd) = stack.pop() {
                        if let Some(&pp) = inst.pos.get(&nd) {
                            if let Some(s) = inst.slot[pp as usize] {
                                slots.push(s);
                            }
                        }
                        if subtree {
                            stack.extend(self.nodes[nd as usize].children.iter().copied());
                        }
                    }
                }
            }
            b.units.push((slots, code));
        }
        // ParticleSystemLightWithId[s]: main.startColor of the node's particle systems
        b.particles = rig
            .units
            .iter()
            .enumerate()
            .filter(|(_, u)| u.kind == UnitKind::Particles && u.target.instance == 0)
            .map(|(i, u)| (i as u32, u.target.node))
            .collect();
        // ColorArrayLightWithIds: the array of the component's node, or the first tagged node of
        // its subtree
        for (i, u) in rig.units.iter().enumerate() {
            if u.kind != UnitKind::ColorArray || u.target.instance != 0 {
                continue;
            }
            let mut stack = vec![u.target.node];
            while let Some(nd) = stack.pop() {
                if let Some(&(base, count, _)) = self.color_array_of.get(&nd) {
                    if u.array_index < count {
                        b.color_arrays.push((i as u32, base + u.array_index));
                    }
                    break;
                }
                stack.extend(self.nodes[nd as usize].children.iter().rev().copied());
            }
        }
        self.spec_rows.clear();
        for (k, inst) in self.instances.iter().enumerate() {
            for (p, &node) in inst.order.iter().enumerate() {
                let ex = &self.extras[node as usize];
                let rows: Vec<&Value> = ex["specRow"]
                    .as_array()
                    .map(|a| a.iter().collect())
                    .unwrap_or_default();
                let flat = ex["specFlat"].is_object().then_some(&ex["specFlat"]);
                if rows.is_empty() && flat.is_none() {
                    continue;
                }
                let slots: Vec<u32> = (p as u32..inst.end[p])
                    .filter_map(|q| inst.slot[q as usize])
                    .collect();
                let mut push =
                    |property: &str, band: i64, multiplier: f32, curve: Option<Vec<[f32; 4]>>| {
                        if let Some(&(_, component, bit)) =
                            SPEC_PROPERTIES.iter().find(|s| s.0 == property)
                        {
                            self.spec_rows.push(SpecRow {
                                band: band.clamp(0, 63) as usize,
                                component,
                                bit,
                                multiplier,
                                curve,
                                slots: slots.clone(),
                                target: (k as u32, p as u32),
                                property: property.to_string(),
                                last: f32::NAN,
                            });
                        }
                    };
                for r in rows {
                    // a null slope is the exporter's infinite (stepped) tangent; no curve:
                    // AnimationCurve.Linear(0, 0, 1, 1)
                    let curve = r["curve"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|k| {
                                    k.as_array().map(|k| {
                                        [0, 1, 2, 3].map(|i| {
                                            k.get(i)
                                                .and_then(Value::as_f64)
                                                .map_or(f32::INFINITY, |v| v as f32)
                                        })
                                    })
                                })
                                .collect()
                        })
                        .unwrap_or_else(|| vec![[0.0, 0.0, 1.0, 1.0], [1.0, 1.0, 1.0, 1.0]]);
                    push(
                        r["property"].as_str().unwrap_or(""),
                        r["band"].as_i64().unwrap_or(0),
                        r["multiplier"].as_f64().unwrap_or(5.0) as f32,
                        Some(curve),
                    );
                }
                if let Some(f) = flat {
                    push(
                        "_SpectrogramData",
                        f["band"].as_i64().unwrap_or(0),
                        1.0,
                        None,
                    );
                }
            }
        }
        let mut switch_picks: Vec<[Vec<(u32, u32, usize)>; 2]> = Vec::new();
        for sw in &rig.tex_switches {
            let mut lists: [Vec<(u32, u32, usize)>; 2] = [Vec::new(), Vec::new()];
            if let Some((k, p)) = at(&sw.target) {
                let inst = &self.instances[k as usize];
                let slots: Vec<u32> = (p..inst.end[p as usize])
                    .filter_map(|q| inst.slot[q as usize])
                    .collect();
                for (li, list) in [&self.main, &self.mirror].into_iter().enumerate() {
                    for (i, d) in list.iter().enumerate() {
                        if d.indirect.is_some() || !slots.contains(&d.instance) {
                            continue;
                        }
                        if let Some(mi) = self
                            .materials
                            .iter()
                            .position(|m| m.as_ref().is_some_and(|m| m.group == d.material))
                        {
                            lists[li].push((i as u32, d.material, mi));
                        }
                    }
                }
            }
            switch_picks.push(lists);
        }
        use bsr_game::lights::FxKind;
        // FloatFx targets: widthEnd on the tube whose baked sprite the controller is, else the tube
        // of the target's parent
        for fx in &rig.fx {
            let bind = match (&fx.kind, fx.property.as_deref()) {
                (FxKind::MatFloat | FxKind::MatStep, Some(p)) => FX_PROPERTIES
                    .iter()
                    .find(|f| f.0 == p)
                    .and_then(|&(_, component, bit)| {
                        let (i, p) = at(&fx.target)?;
                        let inst = &self.instances[i as usize];
                        let slots = (p..inst.end[p as usize])
                            .filter_map(|q| inst.slot[q as usize])
                            .collect();
                        Some(FxBind::Float {
                            slots,
                            component,
                            bit,
                        })
                    }),
                (FxKind::WidthEnd, _) => at(&fx.target).map(|(i, p)| {
                    let own: Vec<u32> = self
                        .tubes
                        .iter()
                        .enumerate()
                        .filter(|(_, t)| t.instance == i && t.sprite_pos == Some(p))
                        .map(|(k, _)| k as u32)
                        .collect();
                    let parent = self.instances[i as usize].parent_pos[p as usize];
                    let tubes = if own.is_empty() && parent != u32::MAX {
                        self.tubes
                            .iter()
                            .enumerate()
                            .filter(|(_, t)| t.instance == i && t.pos == parent)
                            .map(|(k, _)| k as u32)
                            .collect()
                    } else {
                        own
                    };
                    FxBind::WidthEnd { tubes }
                }),
                (FxKind::Displace, _) => at(&fx.target).map(|(i, p)| FxBind::Vector {
                    slots: self.instances[i as usize].slot[p as usize]
                        .into_iter()
                        .collect(),
                    bit: FX_DISPLACEMENT_AXES,
                }),
                (FxKind::MatVec4, Some(prop))
                    if (prop == "_MainTex_ST" || prop == "_CustomPadding")
                        && !material::engine_ab(material::AB_CP_VISOR) =>
                {
                    at(&fx.target).map(|(i, p)| FxBind::MatVec4 {
                        slots: self.instances[i as usize].slot[p as usize]
                            .into_iter()
                            .collect(),
                        padding: prop == "_CustomPadding",
                    })
                }
                (FxKind::SpecMul, Some(prop)) => at(&fx.target).map(|t| FxBind::SpecMul {
                    rows: self
                        .spec_rows
                        .iter()
                        .enumerate()
                        .filter(|(_, r)| r.target == t && r.property == prop)
                        .map(|(i, _)| i as u32)
                        .collect(),
                }),
                (FxKind::SdfRadius, _) => self.extras[fx.target.node as usize]["sdfPoint"]
                    .as_u64()
                    .filter(|&p| (p as usize) < SDF_POINTS)
                    .map(|p| FxBind::SdfRadius { point: p as u32 }),
                (FxKind::TextureProcessor(t), _) if t == "tpMatSwitch" => {
                    at(&fx.target).map(|(i, p)| {
                        let tag = self.extras[fx.target.node as usize]["fx"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .find(|t| {
                                t["type"] == "tpMatSwitch"
                                    && t["groupId"].as_i64() == Some(fx.group_id as i64)
                                    && t["elementId"].as_i64() == Some(fx.element_id as i64)
                            });
                        let groups: Vec<Option<u32>> = tag
                            .and_then(|t| t["materials"].as_array())
                            .into_iter()
                            .flatten()
                            .map(|n| {
                                n.as_str()
                                    .and_then(|n| self.material_by_name.get(n))
                                    .and_then(|&mi| self.materials[mi as usize].as_ref())
                                    .map(|r| r.group)
                            })
                            .collect();
                        let inst = &self.instances[i as usize];
                        let slots: Vec<u32> = (p..inst.end[p as usize])
                            .filter_map(|q| inst.slot[q as usize])
                            .collect();
                        let mut draws = Vec::new();
                        for (li, list) in [&self.main, &self.mirror, &self.soft_depth]
                            .into_iter()
                            .enumerate()
                        {
                            for (k, d) in list.iter().enumerate() {
                                if d.indirect.is_none() && slots.contains(&d.instance) {
                                    draws.push((
                                        li as u8,
                                        k as u32,
                                        groups.iter().map(|g| g.unwrap_or(d.material)).collect(),
                                    ));
                                }
                            }
                        }
                        FxBind::MatSwitch { draws }
                    })
                }
                _ => None,
            };
            b.fx.push(bind);
        }
        self.fx_prev = vec![f32::NAN; rig.fx.len()];
        // SDFArrayManager's points; their radius starts at FloatFx's Start write
        self.sdf_nodes = self.instances[0]
            .order
            .iter()
            .enumerate()
            .filter_map(|(p, &n)| {
                Some((
                    p as u32,
                    self.extras[n as usize]["sdfPoint"]
                        .as_u64()
                        .filter(|&i| (i as usize) < SDF_POINTS)? as u32,
                ))
            })
            .collect();
        self.sdf_radius = [0.0; SDF_POINTS];
        // MaterialPropertyBlockColorSetter._alphaProperty _EmissionGradientIntensity: the block's
        // tint alpha
        for (u, unit) in rig.units.iter().enumerate() {
            if unit.alpha_property.as_deref() == Some("_EmissionGradientIntensity") {
                for &s in &b.units[u].0 {
                    let d = &mut self.draw_data[s as usize];
                    d.extra[3] = ((d.extra[3] as u32) | FX_ALPHA_GRADIENT_INTENSITY) as f32;
                }
            }
        }
        self.tex_switch_draws.clear();
        for (sw, lists) in rig.tex_switches.iter().zip(switch_picks) {
            let mut out: [Vec<(u32, Vec<Option<u32>>, u32)>; 2] = [Vec::new(), Vec::new()];
            for (li, picks) in lists.into_iter().enumerate() {
                for (i, group, mi) in picks {
                    let Some(res) = self.materials[mi].as_ref() else {
                        continue;
                    };
                    let Some(slot) = res.fm.slots.iter().position(|s| *s == sw.property) else {
                        continue;
                    };
                    let (params, mut textures) = (res.fm.params.clone(), res.textures.clone());
                    let mut groups = Vec::new();
                    for file in &sw.textures {
                        let Some(&t) = self.tex_by_file.get(file) else {
                            groups.push(None);
                            continue;
                        };
                        textures[slot] = Some(t);
                        groups.push(Some(self.make_group(
                            device,
                            queue,
                            "texswitch",
                            &params,
                            &textures,
                        )));
                    }
                    out[li].push((i, groups, group));
                }
            }
            let [main, mirror] = out;
            self.tex_switch_draws.push((main, mirror, -1));
        }
        self.tube_end_width = vec![-1.0; self.tubes.len()];
        self.scene.color_arrays = [[0.0; 4]; COLOR_ARRAY_CAPACITY];
        if let Some(p) = &mut self.particles {
            p.unit_colors.clear();
        }
        // the units of every slot (CSR, in unit order: their property-block writes replay in that
        // order)
        let n = self.draw_data.len();
        let mut count = vec![0u32; n + 1];
        for (slots, code) in &b.units {
            if *code != 0.0 {
                for &s in slots {
                    count[s as usize + 1] += 1;
                }
            }
        }
        for k in 0..n {
            count[k + 1] += count[k];
        }
        let mut fill = count.clone();
        self.slot_unit_list = vec![0; count[n] as usize];
        for (u, (slots, code)) in b.units.iter().enumerate() {
            if *code != 0.0 {
                for &s in slots {
                    self.slot_unit_list[fill[s as usize] as usize] = u as u32;
                    fill[s as usize] += 1;
                }
            }
        }
        self.slot_unit_off = count;
        self.unit_prev = vec![([f32::NAN; 4], true); b.units.len()];
        self.unit_lin = vec![[0.0; 4]; b.units.len()];
        self.slot_flag = vec![false; n];
        self.slot_pos = vec![(0, 0); self.draw_data.len()];
        for (k, inst) in self.instances.iter().enumerate() {
            for (p, s) in inst.slot.iter().enumerate() {
                if let Some(s) = s {
                    self.slot_pos[*s as usize] = (k as u32, p as u32);
                }
            }
        }
        // a light-show SetActive overrides the serialized state
        for &(k, p, game_object) in b.toggles.iter().flatten() {
            let inst = &mut self.instances[k as usize];
            if game_object && !inst.go_toggled[p as usize] {
                inst.go_toggled[p as usize] = true;
                let end = inst.end[p as usize] as usize;
                self.refresh_range(k as usize, p as usize, end);
            }
        }
        self.binding = b;
        self.bind_collisions(rig);
    }
}
