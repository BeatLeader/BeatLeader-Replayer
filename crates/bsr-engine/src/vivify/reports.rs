use super::*;

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn clock_ms() -> f64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_secs_f64()
        * 1000.0
}

#[cfg(target_arch = "wasm32")]
pub(super) fn clock_ms() -> f64 {
    0.0
}

impl VivifyRenderer {
    pub fn frame_cost_report(&self) -> String {
        let mut s: Vec<String> = self
            .frame_cost
            .iter()
            .map(|(n, ms)| format!("{n} {ms:.3}"))
            .collect();
        s.push(format!("encode {:.3}", self.encode_ms.get()));
        let visible = self.visible.iter().filter(|v| **v).count();
        let particles: Vec<String> = self
            .particle_slots
            .iter()
            .filter(|s| s.range.1 > 0)
            .map(|s| format!("{}:{}", s.node, s.range.1 / 3))
            .collect();
        format!(
            "{} (ms); {visible} of {} draws visible, {} of {} instances active, {} event values ({} writing events); particle geometry {} vertices / {} triangles (system node:triangles {})",
            s.join(", "),
            self.draws.len(),
            self.active.iter().filter(|a| **a).count(),
            self.instances.len(),
            self.dynamic_keys.len(),
            self.dynamic_keys.iter().map(|k| k.3.len()).sum::<usize>(),
            self.particle_expander.as_ref().map_or(0, |p| p.vertex_count),
            self.particle_expander.as_ref().map_or(0, |p| p.index_count / 3),
            particles.join(" ")
        )
    }

    /// Diagnostic (bsr-shot --vivify-digest).
    pub fn state_digest(&self) -> Vec<String> {
        use std::hash::{Hash, Hasher};
        type H = std::collections::hash_map::DefaultHasher;
        let mut out = Vec::new();
        let mut h = H::new();
        for c in &self.arena.chunks {
            h.write(&c.mirror);
        }
        out.push(format!(
            "arena {:016x} ({} chunks)",
            h.finish(),
            self.arena.chunks.len()
        ));
        let mut h = H::new();
        for &di in &self.order {
            (
                di,
                self.visible.get(di).copied().unwrap_or(false),
                self.draws[di].pipe,
                self.draws[di].mirror,
                self.draws[di].probe,
            )
                .hash(&mut h);
        }
        out.push(format!(
            "order {:016x} ({} draws, {} visible)",
            h.finish(),
            self.order.len(),
            self.visible.iter().filter(|&&v| v).count()
        ));
        let mut h = H::new();
        for (ii, inst) in self.instances.iter().enumerate() {
            (ii, self.active.get(ii).copied().unwrap_or(false)).hash(&mut h);
            for w in &inst.world {
                h.write(bytemuck::cast_slice(&w.to_cols_array()));
            }
            inst.active.hash(&mut h);
        }
        out.push(format!("worlds {:016x}", h.finish()));
        if let Some(p) = &self.particle_expander {
            let (d, v, i) = p.digest();
            out.push(format!("particles {d:016x} ({v} vertices, {i} indices)"));
        }
        let mut geo: Vec<(usize, u32, u32, u64)> = self
            .geo_out
            .iter()
            .map(|(&di, o)| (di, o.prims, o.patches, o.buf.size()))
            .collect();
        geo.sort();
        out.push(format!("geometry {geo:?}"));
        let mut h = H::new();
        format!(
            "{:?} {:?} {:?} {:?}",
            self.light, self.ambient, self.shadow, self.vertex_lights
        )
        .hash(&mut h);
        out.push(format!("lights {:016x}", h.finish()));
        let mut by_mat: std::collections::BTreeMap<&str, (usize, H)> =
            std::collections::BTreeMap::new();
        for (di, d) in self
            .draws
            .iter()
            .enumerate()
            .filter(|(di, _)| self.visible.get(*di).copied().unwrap_or(false))
        {
            let e = by_mat
                .entry(self.pack.tables.materials[d.material].name.as_str())
                .or_insert_with(|| (0, H::new()));
            e.0 += 1;
            di.hash(&mut e.1);
            for b in &d.blocks {
                let c = &self.arena.chunks[b.region.chunk];
                e.1.write(
                    &c.mirror
                        [b.region.offset..(b.region.offset + b.region.size).min(c.mirror.len())],
                );
            }
        }
        for (m, (n, h)) in by_mat {
            out.push(format!("material {m:?} {n} draws {:016x}", h.finish()));
        }
        out
    }

    pub fn model_report(&self) -> serde_json::Value {
        let t = &self.pack.tables;
        let model = match (&t.saber, &t.note, &t.wall) {
            (Some(s), ..) => serde_json::json!(s),
            (_, Some(n), _) => serde_json::json!(n),
            (.., Some(w)) => serde_json::json!(w),
            _ => serde_json::Value::Null,
        };
        let (trails, supplies) = self
            .skins
            .as_ref()
            .map_or(([0, 0], 0), |s| (s.trail_counts(), s.supplies(&self.pack)));
        serde_json::json!({"model": model, "stats": t.stats, "warnings": t.log, "runtimeWarnings": self.log, "load": self.load_report,
            "draws": self.draws.len(), "frame": self.frame_report(), "trails": trails, "supplies": supplies})
    }

    pub fn has_model_draws(&self) -> bool {
        let Some(skins) = &self.skins else {
            return false;
        };
        let t = &self.pack.tables;
        let draws = |asset: &String| {
            skins
                .prefabs
                .iter()
                .position(|p| p == asset)
                .is_some_and(|k| {
                    self.pools.get(k).is_some_and(|pool| {
                        self.draws.iter().any(|d| {
                            pool.contains(&d.instance)
                                && self.pipelines.contains_key(&d.pipe_key(self.samples))
                        }) || self.game_slots.iter().any(|g| pool.contains(&g.instance))
                    })
                })
        };
        if let Some(info) = &t.saber {
            if info.sides.iter().all(Option::is_none) {
                return skins.trail_counts().iter().any(|&n| n > 0);
            }
            // a hand of trails alone, or one its Animators turn on later
            return info.sides.iter().enumerate().all(|(side, asset)| {
                asset.as_ref().is_none_or(|asset| {
                    draws(asset)
                        || skins
                            .custom_trails
                            .as_ref()
                            .is_some_and(|c| !c[side].is_empty())
                        || t.prefabs.get(asset).is_some_and(|nodes| {
                            nodes.iter().any(|n| n.active && n.animator.is_some())
                        })
                })
            });
        }
        let listed: Vec<&String> = t
            .note
            .iter()
            .flat_map(|n| {
                n.notes
                    .iter()
                    .chain(&n.chains)
                    .chain([&n.bomb])
                    .chain(n.debris.iter().flatten())
            })
            .chain(t.wall.iter().flat_map(|w| [&w.core, &w.frame]))
            .flatten()
            .collect();
        listed.is_empty() || listed.into_iter().any(draws)
    }

    pub fn keep_game_parts_without_draws(&mut self) {
        let Some(skins) = &self.skins else { return };
        let gone: Vec<usize> = (0..skins.prefabs.len())
            .filter(|&k| skins.custom_object_prefab(k))
            .filter(|&k| {
                !self.pools.get(k).is_some_and(|pool| {
                    self.draws.iter().any(|d| {
                        pool.contains(&d.instance)
                            && self.programs.get(d.program).is_some_and(Option::is_some)
                            && !self.failed_pipelines.contains(&d.pipe_key(self.samples))
                    }) || self.game_slots.iter().any(|g| pool.contains(&g.instance))
                })
            })
            .collect();
        for &k in &gone {
            self.log.push(format!(
                "{}: nothing of it can draw on this device, the game's object stays",
                skins.prefabs[k]
            ));
        }
        let Some(skins) = self.skins.as_mut().and_then(std::sync::Arc::get_mut) else {
            return;
        };
        let clear = |p: &mut Option<usize>| {
            if p.is_some_and(|k| gone.contains(&k)) {
                *p = None;
            }
        };
        if let Some(c) = &mut skins.custom_notes {
            c.notes
                .iter_mut()
                .chain(&mut c.chains)
                .chain([&mut c.bomb])
                .chain(c.debris.iter_mut().flatten())
                .for_each(clear);
        }
        if let Some(c) = &mut skins.custom_walls {
            [&mut c.core, &mut c.frame].into_iter().for_each(clear);
        }
    }

    pub fn frame_report(&self) -> String {
        let mut s = String::new();
        self.report_instances(&mut s);
        self.report_geometry_draws(&mut s);
        let (n, prims) = self.geo_frame.get();
        let mirrored: Vec<String> = (0..self.draws.len())
            .filter(|&di| self.visible.get(di).copied().unwrap_or(false) && self.draws[di].mirror)
            .map(|di| {
                self.pack.tables.materials[self.draws[di].material]
                    .name
                    .clone()
            })
            .collect();
        let mut seen = std::collections::HashSet::new();
        let names: Vec<&String> = mirrored
            .iter()
            .filter(|m| seen.insert(m.as_str()))
            .take(8)
            .collect();
        s.push_str(&format!(
            "mirrored draws shown: {} {names:?}\n",
            mirrored.len()
        ));
        s.push_str(&format!("geometry pre-pass: {n} draws, {prims} primitives this frame; record buffers {} draws, {} bytes\n", self.geo_out.len(), self.geo_bytes));
        s.push_str(&format!(
            "light {:?}\nambient {:?}\n",
            self.light, self.ambient
        ));
        self.report_depth_and_shadows(&mut s);
        self.report_grabs_cameras_probes(&mut s);
        self.report_object_lights(&mut s);
        s
    }

    fn report_object_lights(&self, s: &mut String) {
        for (ii, inst) in self.instances.iter().enumerate() {
            if !self.active.get(ii).copied().unwrap_or(false) {
                continue;
            }
            for (ni, n) in inst.nodes.iter().enumerate() {
                for li in 0..n.lights.len() {
                    let l = inst.light(ni, li);
                    let p = inst.world[ni].w_axis.truncate();
                    s.push_str(&format!(
                        "light {:?} kind {} at {:.1?} range {:.1} color {:.3?} intensity {:.3} mode {} mask {:x} active {} linear {:.4?}\n",
                        n.name,
                        l.kind,
                        p.to_array(),
                        l.range,
                        l.color,
                        l.intensity,
                        l.render_mode,
                        l.culling_mask,
                        inst.active.get(ni).copied().unwrap_or(false),
                        lights::linear_light_color(&l)
                    ));
                }
            }
        }
        for (di, d) in self.draws.iter().enumerate() {
            if !self.visible.get(di).copied().unwrap_or(false) || d.caster {
                continue;
            }
            let Some(o) = self.object_lights.get(di) else {
                continue;
            };
            let v = &o.vertex;
            let vertex: Vec<String> = (0..v.count)
                .map(|j| {
                    format!(
                        "({:.1},{:.1},{:.1}) r {:.1} c {:.4?}",
                        v.x[j],
                        v.y[j],
                        v.z[j],
                        5.0 / v.atten[j].max(1e-12).sqrt(),
                        &v.colors[j][..3]
                    )
                })
                .collect();
            // the SH lights' value along +y and their constant band, over the ambient
            let l0: Vec<f32> = (0..3).map(|c| o.sh[c][3]).collect();
            let up: Vec<f32> = (0..3).map(|c| o.sh[c][3] + o.sh[c][1]).collect();
            let inst = &self.instances[d.instance];
            let main = o
                .main
                .map_or("none".to_string(), |m| format!("{:.4?}", &m.1[..3]));
            s.push_str(&format!(
                "object lights draw {di} node {:?} material {:?}: main {main}, pixel {:#x}, vertex {vertex:?}, sh l0 {l0:.4?} up {up:.4?}\n",
                inst.nodes[d.node].name,
                self.pack.tables.materials[d.material].name,
                o.pixel
            ));
        }
    }

    fn report_instances(&self, s: &mut String) {
        for (ii, inst) in self.instances.iter().enumerate() {
            if !self.active.get(ii).copied().unwrap_or(false) {
                continue;
            }
            let draws = self
                .draws
                .iter()
                .enumerate()
                .filter(|(di, d)| {
                    d.instance == ii && self.visible.get(*di).copied().unwrap_or(false)
                })
                .count();
            let name = inst.nodes.first().map_or("", |n| n.name.as_str());
            s.push_str(&format!(
                "instance {ii} {name:?}: {draws} draws, start {:.2}\n",
                inst.start
            ));
            for (di, d) in self
                .draws
                .iter()
                .enumerate()
                .filter(|(di, d)| {
                    d.instance == ii && self.visible.get(*di).copied().unwrap_or(false)
                })
                .take(64)
            {
                let w = inst
                    .world
                    .get(d.node)
                    .map_or(Vec3::ZERO, |w| w.w_axis.truncate());
                s.push_str(&format!(
                    "  draw {di} node {:?} material {:?} shader {:?} queue {} pipe {:?} stencil {:?} at {:.2?} layer {} mirror {}\n",
                    inst.nodes[d.node].name,
                    self.pack.tables.materials[d.material].name,
                    self.pack.tables.programs[d.program].shader,
                    d.queue,
                    d.pipe,
                    d.state.stencil.as_ref().map(|st| (st.reference, st.front)),
                    w.to_array(),
                    inst.nodes[d.node].layer,
                    d.mirror
                ));
            }
            for (di, d) in self
                .draws
                .iter()
                .enumerate()
                .filter(|(di, d)| {
                    d.instance == ii
                        && !d.caster
                        && !self.add_draws.contains(di)
                        && !self.vertex_lit_draws.contains(di)
                        && !self.visible.get(*di).copied().unwrap_or(false)
                })
                .take(8)
            {
                let node_on = inst.active.get(d.node).copied().unwrap_or(false);
                let slot_ok = if d.particle.is_some() {
                    self.particle_slot_shows(inst, d)
                } else {
                    d.renderer == usize::MAX || Self::renderer_slot_shows(inst, d)
                };
                let variant_ok = d.variant.as_ref().is_none_or(|(keys, masks)| {
                    masks.contains(
                        &(self.material_masks.get(d.material).copied().unwrap_or(0) & keys),
                    )
                });
                let particles = d.particle.map(|p| self.particle_slots[p].range.1);
                let rend = inst.renderer_enabled.get(d.node).copied().flatten();
                s.push_str(&format!("  hidden draw {di} node {:?} material {:?}: node active {node_on}, slot shows it {slot_ok}, variant picked {variant_ok}, particles {particles:?}, renderer enabled (animated) {rend:?}\n", inst.nodes[d.node].name, self.pack.tables.materials[d.material].name));
            }
        }
    }

    fn report_geometry_draws(&self, s: &mut String) {
        for (di, d) in self
            .draws
            .iter()
            .enumerate()
            .filter(|(di, _)| self.visible.get(*di).copied().unwrap_or(false))
        {
            let Some(g) = &self.pack.tables.programs[d.program].reflection.geometry else {
                continue;
            };
            let prims = match d.particle {
                Some(_) => self.geo_out.get(&di).map_or(0, |o| o.prims),
                None => self
                    .meshes
                    .get(d.mesh)
                    .and_then(|m| m.submeshes.get(d.submesh))
                    .map_or(0, |s| s.1 / g.primitive_vertices.max(1)),
            };
            if let Some(o) = self.geo_out.get(&di).filter(|o| o.tess) {
                s.push_str(&format!(
                    "tessellation draw {di} instance {} material {:?} queue {} pass {}: {} patches, {} triangle slots, drawn up to {} vertices, buffer {} bytes{}\n",
                    d.instance,
                    self.pack.tables.materials[d.material].name,
                    d.queue,
                    d.pass,
                    o.patches,
                    o.prims,
                    o.prims as u64 * g.vertices_per_triangle as u64,
                    o.buf.size(),
                    if o.sizing.is_some() { " (first count on its way)" } else { "" }
                ));
                continue;
            }
            s.push_str(&format!(
                "geometry draw {di} instance {} material {:?} queue {} pass {}: {prims} primitives of {} vertices, drawn {} vertices, records {:?} bytes{}\n",
                d.instance,
                self.pack.tables.materials[d.material].name,
                d.queue,
                d.pass,
                g.primitive_vertices,
                prims as u64 * g.vertices_per_triangle as u64,
                self.geo_out.get(&di).map(|o| o.buf.size()),
                if g.inline { " (vertex stage: the header only)" } else { "" }
            ));
        }
    }

    fn report_depth_and_shadows(&self, s: &mut String) {
        let casters = self
            .draws
            .iter()
            .enumerate()
            .filter(|(i, d)| d.caster && self.visible.get(*i).copied().unwrap_or(false))
            .count();
        let samplers: Vec<&str> = self
            .draws
            .iter()
            .enumerate()
            .filter(|(i, d)| !d.caster && self.visible.get(*i).copied().unwrap_or(false))
            .map(|(_, d)| d.program)
            .filter(|&p| self.reads_depth_texture(p))
            .map(|p| self.pack.tables.programs[p].shader.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        s.push_str(&format!("depth texture: used {} now {} (env {}), {casters} casters shown, sampled by {samplers:?}\n", self.depth_used, self.depth_now, self.env_depth));
        match &self.shadow {
            Some(f) => s.push_str(&format!(
                "shadows: atlas {}x{} tile {} cascades {} (spheres {:?}) strength {} data {:?} bias {:?} soft {}; {} casters drawn, {:.2} ms\n",
                f.atlas[0],
                f.atlas[1],
                f.tile,
                f.cascades.len(),
                f.cascades.iter().map(|c| [c.sphere[0], c.sphere[1], c.sphere[2], c.sphere[3].sqrt()]).collect::<Vec<_>>(),
                f.strength,
                f.data,
                f.cascades.first().map(|c| c.bias),
                f.soft,
                self.shadow_stats.0,
                self.shadow_stats.1
            )),
            None => s.push_str(&format!("shadows: none (used {})\n", self.shadows_used)),
        }
    }

    fn report_grabs_cameras_probes(&self, s: &mut String) {
        for &(pos, k) in &self.grabs {
            let d = &self.draws[self.order[pos]];
            s.push_str(&format!(
                "grab {} before draw {pos} (queue {}, material {:?}, pass {})\n",
                self.screen_names[k], d.queue, self.pack.tables.materials[d.material].name, d.pass
            ));
        }
        s.push_str(&format!(
            "cameras: {} in the pack's instances\n",
            self.cameras.len()
        ));
        for &(ii, ni, draws, ms) in &self.camera_frames {
            let n = &self.instances[ii].nodes[ni];
            let cam = self.camera_now(ii, ni);
            let c = cam.as_ref();
            let target = c
                .and_then(|c| c.target)
                .map(|t| self.pack.tables.textures[t].name.clone());
            s.push_str(&format!("camera {ii}/{ni} {:?} -> {:?}: {draws} draws, {ms:.3} ms, clear {:?} mask {:#x} ortho {:?}\n", n.name, target, c.map(|c| c.clear), c.map_or(0, |c| c.culling_mask), c.map(|c| c.orthographic)));
            let (rot, pos) = (
                self.instances[ii].world_rotation(ni),
                self.instances[ii].world[ni].w_axis.truncate(),
            );
            let e = euler_of(rot);
            s.push_str(&format!("  at [{:.3}, {:.3}, {:.3}] euler [{:.2}, {:.2}, {:.2}] fov {:?} size {:?} near / far {:?}, game layers {}\n", pos.x, pos.y, pos.z, e[0], e[1], e[2], c.map(|c| c.fov), c.map(|c| c.ortho_size), c.map(|c| (c.near, c.far)), self.camera_takes_game(ii, ni)));
        }
        s.push_str(&format!(
            "reflection probes: {} in the pack's instances, {} draws sample unity_SpecCube0\n",
            self.probes.len(),
            self.cube_draws.len()
        ));
        for (k, g) in self.probes.iter().enumerate() {
            let n = &self.instances[g.instance].nodes[g.node];
            let bound = self
                .cube_draws
                .iter()
                .filter(|&&di| {
                    self.draws[di].probe == Some(k)
                        && self.visible.get(di).copied().unwrap_or(false)
                })
                .count();
            let frame = self.probe_frames.iter().find(|f| f.0 == k);
            let p = n.probe.as_ref();
            s.push_str(&format!(
                "probe {k} {}/{} {:?}: mode {:?} {}x{} {:?} at {:.3?}, mask {:#x}, {bound} shown draws bound, {}\n",
                g.instance,
                g.node,
                n.name,
                p.map(|p| p.mode),
                g.size,
                g.size,
                g.format,
                self.instances[g.instance].world.get(g.node).map(|w| w.w_axis.truncate().to_array()),
                p.map_or(0, |p| p.culling_mask),
                frame.map_or("not rendered this frame".to_string(), |f| format!("rendered: {} draws, {:.3} ms (fills {:.3})", f.1, f.2, f.3))
            ));
        }
    }

    pub fn shader_names(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .draws
            .iter()
            .map(|d| d.program)
            .chain(self.blit_draws.iter().map(|b| b.program))
            .map(|p| self.pack.tables.programs[p].shader.clone())
            .collect();
        v.sort();
        v.dedup();
        v
    }
}
