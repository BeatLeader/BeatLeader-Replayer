use super::*;

impl VivifyRenderer {
    /// The first match wins: the Animators', the object's MaterialPropertyBlock, the bound material
    /// values.
    pub(in crate::vivify) fn object_values<'a>(&'a self, d: &Draw, out: &mut Vec<&'a Override>) {
        let inst = &self.instances[d.instance];
        out.extend(inst.overrides[d.node].iter());
        out.extend(inst.mpb.iter());
        if let Some(bound) = self.bound.get(d.material).filter(|b| !b.is_empty()) {
            out.extend(inst.values.iter().filter(|v| bound.contains(&v.0)));
        }
        if let Some(tints) = self.tints.get(&d.material) {
            out.extend(tints);
        }
    }

    pub(in crate::vivify) fn block_plan(
        &mut self,
        program: usize,
        block: usize,
        material: Option<usize>,
    ) -> usize {
        let key = (program, block, material);
        if let Some(&i) = self.plan_index.get(&key) {
            return i;
        }
        let refl = &self.pack.tables.programs[program].reflection;
        let b = refl.blocks[block].clone();
        let tex_names: Vec<String> = refl.textures.iter().map(|t| t.name.clone()).collect();
        let size = (b.size.max(16) as usize).div_ceil(16) * 16;
        let mut plan = BlockPlan {
            size,
            template: vec![0; size],
            ..Default::default()
        };
        for m in &b.members {
            if m.name == "vivify_frame" {
                continue;
            }
            let mp = |write, src| MemberPlan {
                offset: m.offset,
                kind: m.kind,
                comps: m.components.min(16) as u8,
                count: m.count,
                stride: m.stride,
                write,
                src,
            };
            // HLSLcc's matrices: `hlslcc_mtx4x4<name>` vec4[4] = the columns
            if let Some(name) = m.name.strip_prefix("hlslcc_mtx4x4") {
                if let Some(src) = ValueSource::matrix(name) {
                    plan.members.push(mp(Write::Columns, src));
                }
                continue;
            }
            if m.components == 16 {
                if let Some(src) = ValueSource::matrix(&m.name) {
                    plan.members.push(mp(Write::Matrix, src));
                }
                continue;
            }
            // a shader declaring a game global as a property reads the material's value
            if let Some(src) = ValueSource::vector(&m.name).filter(|s| {
                !matches!(s, ValueSource::BloomFog(_))
                    || material
                        .is_none_or(|mi| !self.pack.props(mi).iter().any(|p| p.name == m.name))
            }) {
                plan.members.push(mp(Write::Vector, src));
                continue;
            }
            if m.name
                .strip_suffix("_TexelSize")
                .is_some_and(|t| self.screen_names.iter().any(|n| n == t) || is_depth_texture(t))
            {
                plan.members
                    .push(mp(Write::Vector, ValueSource::ScreenTexel));
                continue;
            }
            if let Some(i) = m
                .name
                .strip_suffix("_TexelSize")
                .and_then(|t| self.show.screen_textures.iter().position(|s| s.id == t))
            {
                plan.members
                    .push(mp(Write::Vector, ValueSource::NamedTexel(i as u16)));
                continue;
            }
            // `<texture>_HDR`: Unity's decode instructions of a sampled texture ((1, 1, 0, 0):
            // DecodeHDR returns its rgb)
            if m.name
                .strip_suffix("_HDR")
                .is_some_and(|t| tex_names.iter().any(|x| x == t))
            {
                plan.members.push(mp(Write::Vector, ValueSource::SpecHdr));
                continue;
            }
            let slot = self.material_slot(material, m);
            if !slot.dynamic() {
                if let Some(v) = slot.value(&[]) {
                    write_member(
                        &mut plan.template,
                        slot.offset,
                        slot.count,
                        slot.stride,
                        slot.comps,
                        slot.kind,
                        &v,
                    );
                }
            }
            plan.slots.push(slot);
        }
        plan.by_name = plan
            .slots
            .iter()
            .enumerate()
            .map(|(i, s)| (s.name.clone(), i as u16))
            .collect();
        plan.by_name.sort();
        plan.shared = plan.slots.is_empty() && plan.members.iter().all(|m| !m.src.per_object());
        self.plans.push(plan);
        let i = self.plans.len() - 1;
        self.plan_index.insert(key, i);
        i
    }

    fn dynamic_key(&mut self, target: Target, name: &str, lin: bool) -> u16 {
        if let Some(&k) = self.dynamic_index.get(&(target.clone(), name.to_string())) {
            return k;
        }
        let k = self.dynamic_keys.len() as u16;
        let events = self
            .prop_index
            .as_ref()
            .and_then(|ix| ix.written.get(&(target.clone(), name.to_string())))
            .cloned()
            .unwrap_or_default();
        let writers = self.show.writers_of(events);
        self.dynamic_keys
            .push((target.clone(), name.to_string(), lin, writers));
        self.dynamic_index.insert((target, name.to_string()), k);
        k
    }

    /// SetMaterialProperty first, SetGlobalProperty only without a material value.
    fn material_slot(&mut self, material: Option<usize>, m: &Member) -> MatSlot {
        let lin = |c: [f32; 4]| {
            [
                crate::env::gamma_to_linear(c[0]),
                crate::env::gamma_to_linear(c[1]),
                crate::env::gamma_to_linear(c[2]),
                c[3],
            ]
        };
        let name = m.name.as_str();
        let mut slot = MatSlot {
            name: m.name.clone(),
            offset: m.offset,
            kind: m.kind,
            comps: m.components.clamp(1, 4) as u8,
            count: m.count,
            stride: m.stride,
            event: None,
            base: None,
            global: None,
            fallback: None,
            hdr: false,
        };
        // once: a map can have tens of thousands of them
        let idx = self.prop_index.get_or_insert_with(|| {
            let mut ix = PropIndex {
                written: self.show.writer_index(),
                ..Default::default()
            };
            for e in &self.show.props {
                for p in &e.props {
                    if p.kind == bsr_game::vivify::PropKind::Color {
                        ix.colors.insert(p.id.clone());
                    }
                }
            }
            ix
        });
        // Material.SetColor converts gamma -> linear; vectors and floats are raw.
        // Shader.SetGlobalColor stores the color as given (checked against the game).
        let (lin_event, lin_global) = (idx.colors.contains(name), false);
        let has_global = idx
            .written
            .contains_key(&(Target::Global, name.to_string()));
        if let Some(mi) = material {
            let prop = self.pack.props(mi).iter().find(|p| p.name == name).cloned();
            let is_color = prop.as_ref().is_some_and(|p| p.kind == 0);
            slot.hdr = prop.as_ref().is_some_and(|p| p.flags & 16 != 0);
            // a [Gamma] float / vector (SerializedPropertyFlags 32, e.g. Standard's _Metallic) is
            // sRGB like a colour: Unity's material sheet holds it converted gamma -> linear (saved
            // values, defaults and SetFloat / SetVector)
            let gamma = prop
                .as_ref()
                .is_some_and(|p| p.flags & 32 != 0 && (1..=3).contains(&p.kind));
            let blocked = self
                .pack
                .tables
                .material_follows
                .iter()
                .any(|f| f.variant == mi && f.block.iter().any(|b| b == name));
            if let Some(asset) = self.material_asset[mi].clone().filter(|_| !blocked) {
                let target = Target::Material(asset);
                if self
                    .prop_index
                    .as_ref()
                    .is_some_and(|ix| ix.written.contains_key(&(target.clone(), name.to_string())))
                {
                    slot.event = Some(self.dynamic_key(target, name, lin_event || gamma));
                }
            }
            let entry = &self.pack.tables.materials[mi];
            // a saved float / color counts only for a property the shader declares: Unity builds
            // the sheet from the shader's Properties, so a leftover saved value is inert and the
            // global (or 0) is read
            slot.base = prop
                .as_ref()
                .and_then(|p| entry.saved(p))
                // [HDR] colors are serialized linear; other colors gamma (and [Gamma] values)
                .map(|v| {
                    if (is_color && !slot.hdr) || gamma {
                        lin(v)
                    } else {
                        v
                    }
                })
                .or_else(|| {
                    name.strip_suffix("_ST")
                        .and_then(|tex| entry.textures.iter().find(|x| x.name == tex))
                        .map(|tv| [tv.scale[0], tv.scale[1], tv.offset[0], tv.offset[1]])
                })
                .or_else(|| {
                    let ti = name
                        .strip_suffix("_TexelSize")
                        .and_then(|tex| entry.textures.iter().find(|x| x.name == tex))
                        .and_then(|x| x.texture)?;
                    let g = self.textures.get(ti)?.as_ref()?;
                    let (w, h) = (g.size[0] as f32, g.size[1] as f32);
                    Some([1.0 / w, 1.0 / h, w, h])
                });
            slot.fallback = prop.map(|p| sheet_value(p.kind, p.flags, p.default));
        }
        if has_global {
            slot.global = Some(self.dynamic_key(Target::Global, name, lin_global));
        }
        slot
    }

    pub(in crate::vivify) fn evaluate_dynamic_values(&mut self, t: f32) {
        let lin = |c: [f32; 4]| {
            [
                crate::env::gamma_to_linear(c[0]),
                crate::env::gamma_to_linear(c[1]),
                crate::env::gamma_to_linear(c[2]),
                c[3],
            ]
        };
        self.dynamic_values.clear();
        for (target, name, l, writers) in &self.dynamic_keys {
            self.dynamic_values
                .push(match self.show.value_in(writers, target, name, t) {
                    Some(PropValue::V(v)) => Some(if *l { lin(v) } else { v }),
                    _ => None,
                });
        }
    }
}
