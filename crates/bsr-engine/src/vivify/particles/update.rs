use super::expander::{MeshRange, ParticleExpander};
use super::*;

impl VivifyRenderer {
    /// ParticleSystemSyncController plays the systems on the song clock; a playOnAwake-off one
    /// never plays.
    pub(in crate::vivify) fn update_particles(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        time: f32,
        view: Mat4,
        eye: Vec3,
        focal_x: f32,
    ) {
        self.particle_cost = (0.0, 0.0);
        if self.particle_slots.is_empty() {
            return;
        }
        let expander = self.particle_expander.get_or_insert_with(|| {
            crate::vivify::particles::expander::ParticleExpander::new(device)
        });
        expander.begin();
        for s in self.particle_slots.iter_mut() {
            s.range = (0, 0);
            s.bounds = None;
        }
        let mesh_ranges = register_meshes(expander, &self.particle_slots, &self.pack);
        let mut recs: Vec<[f32; 4]> = Vec::new();
        let mut ranges = Vec::new();
        let fields = self.active_force_fields();
        self.update_collision_world();
        let mut scene_fields = Vec::new();
        for ii in 0..self.instances.len() {
            if !self.active.get(ii).copied().unwrap_or(false) {
                continue;
            }
            let Some(mut scene) = self.instances[ii].particles.take() else {
                continue;
            };
            // an empty list too: a field gone stops acting
            scene_fields.clear();
            scene_fields.extend(fields.iter().map(|(fi, f)| bsr_particles::FieldInstance {
                own_node: f.own_node.filter(|_| *fi == ii),
                ..f.clone()
            }));
            scene.set_force_fields(&scene_fields);
            if !self.collisions_off {
                scene.set_collision_world(self.collision_world.clone());
            }
            let mine = self.start_particle_clocks(&mut scene, ii, time);
            recs.clear();
            let t0 = clock_ms();
            self.simulate_particles(&mut scene, ii, time, &mut recs, &mut ranges);
            let t1 = clock_ms();
            let expander = self.particle_expander.as_mut().unwrap();
            for &k in &mine {
                let s = &self.particle_slots[k];
                let sys = &scene.systems[s.system];
                let mut bounds = None;
                let range = if s.trail {
                    let Some(&(first, count)) = scene.trail_ranges.get(s.system) else {
                        continue;
                    };
                    expander.push_trails(&scene.trail_out, first, count)
                } else {
                    let Some(&(first, count)) = ranges.get(s.system) else {
                        continue;
                    };
                    let key = match &s.mesh {
                        Some(MeshRef::Bundle(m)) => Some(*m),
                        Some(MeshRef::Builtin(b)) => Some(usize::MAX - *b as usize),
                        Some(MeshRef::Game(_)) | None => None,
                    };
                    let mesh = key.and_then(|m| mesh_ranges.get(&m).copied());
                    let data_at = sys
                        .stream_data
                        .then(|| sys.stride - bsr_particles::scene::EXTRA_VEC4S);
                    bounds = particle_bounds(&recs, first, count, sys.stride, sys.render.mode == 4);
                    let animated_size = self
                        .particle_max_sizes
                        .get(ii)
                        .and_then(|n| n.get(s.node).copied().flatten());
                    let animated_render = animated_size.map(|max_size| bsr_particles::RenderInfo {
                        max_size,
                        ..sys.render.clone()
                    });
                    expander.push(
                        &recs,
                        first,
                        count,
                        sys.stride,
                        animated_render.as_ref().unwrap_or(&sys.render),
                        mesh,
                        s.sort_by_distance,
                        eye,
                        data_at,
                    )
                };
                self.particle_slots[k].range = range;
                self.particle_slots[k].bounds = bounds;
            }
            self.particle_cost.0 += t1 - t0;
            self.particle_cost.1 += clock_ms() - t1;
            self.instances[ii].particles = Some(scene);
        }
        let t2 = clock_ms();
        let right = Vec3::new(view.x_axis.x, view.y_axis.x, view.z_axis.x);
        let up = Vec3::new(view.x_axis.y, view.y_axis.y, view.z_axis.y);
        let fwd = Vec3::new(view.x_axis.z, view.y_axis.z, view.z_axis.z);
        self.particle_expander
            .as_mut()
            .unwrap()
            .run(device, queue, right, up, fwd, eye, focal_x);
        self.particle_cost.1 += clock_ms() - t2;
    }

    fn active_force_fields(&self) -> Vec<(usize, bsr_particles::FieldInstance)> {
        // every ExternalForcesModule chooses among them (its own prefab's nodes for an influence
        // list)
        let fields: Vec<(usize, bsr_particles::FieldInstance)> = self
            .field_nodes
            .iter()
            .filter(|(ii, n, _)| {
                self.active.get(*ii).copied().unwrap_or(false)
                    && self.instances[*ii].active.get(*n).copied().unwrap_or(false)
            })
            .map(|(ii, n, p)| {
                let inst = &self.instances[*ii];
                (
                    *ii,
                    bsr_particles::FieldInstance {
                        params: p.clone(),
                        world: inst.world[*n],
                        layer: inst.nodes[*n].layer,
                        own_node: Some(*n as u32),
                        id: ((*ii as u64) << 32) | *n as u64,
                    },
                )
            })
            .collect();
        fields
    }

    fn update_collision_world(&mut self) {
        if !self.collider_nodes.is_empty() {
            let colliders: Vec<bsr_particles::collide::ColliderInstance> = self
                .collider_nodes
                .iter()
                .filter(|(ii, n, _, _)| {
                    self.active.get(*ii).copied().unwrap_or(false)
                        && self.instances[*ii].active.get(*n).copied().unwrap_or(false)
                })
                .map(|(ii, n, ci, g)| {
                    let inst = &self.instances[*ii];
                    bsr_particles::collide::ColliderInstance {
                        geom: g.clone(),
                        world: bsr_particles::field::Affine::from_cols(
                            &inst.world[*n].to_cols_array_2d(),
                        ),
                        layer: inst.nodes[*n].layer,
                        id: ((*ii as u64) << 32) | ((*n as u64) << 8) | *ci as u64,
                    }
                })
                .collect();
            if !self
                .collision_world
                .as_ref()
                .is_some_and(|w| w.same(&colliders))
            {
                self.collision_world = (!colliders.is_empty()).then(|| {
                    std::rc::Rc::new(bsr_particles::collide::CollisionWorld::new(&colliders))
                });
                if let Some(w) = &self.collision_world {
                    let line = format!(
                        "particle collision world: {} colliders, {} triangles",
                        colliders.len(),
                        w.triangles()
                    );
                    if !self.log.contains(&line) {
                        self.log.push(line);
                    }
                }
            }
        }
    }

    fn start_particle_clocks(
        &self,
        scene: &mut bsr_particles::ParticleScene,
        ii: usize,
        time: f32,
    ) -> Vec<usize> {
        let inst = &self.instances[ii];
        let local_t = (time - inst.start) as f64;
        let mine: Vec<usize> = (0..self.particle_slots.len())
            .filter(|&k| self.particle_slots[k].instance == ii)
            .collect();
        for &k in &mine {
            let s = &self.particle_slots[k];
            let on = s.play_on_awake
                && inst.active.get(s.node).copied().unwrap_or(false)
                && local_t >= 0.0;
            let (clock, since, behind) = self.particle_clock(scene, ii, s.node, local_t, on);
            scene.set_control_time(s.node as u32, on.then_some(clock));
            scene.set_force_origin(s.node as u32, since);
            scene.set_animator_lag(s.node as u32, &behind);
            if self.spawn_frames.is_some() {
                let frames = self.system_run_frames(scene, ii, s.node, (clock, since), time);
                scene.set_run_frames(s.system, &frames);
            }
        }
        mine
    }

    pub(super) fn system_run_frames(
        &self,
        scene: &bsr_particles::ParticleScene,
        ii: usize,
        node: usize,
        (clock, since): (f64, f64),
        time: f32,
    ) -> Vec<f64> {
        let local_t = (time - self.instances[ii].start) as f64;
        if scene.speed_clock(node as u32, 0.0, 0.0).is_some() {
            Vec::new()
        } else if since == 0.0 {
            self.run_frames(ii, clock - local_t)
        } else {
            let own = self.instances[ii].nodes[node]
                .particle
                .as_ref()
                .and_then(|p| p.tag["simulationSpeed"].as_f64())
                .unwrap_or(1.0);
            self.activated_frames(clock, time as f64, own)
        }
    }

    /// A system's clock at `local_t` song seconds after its prefab's event, and the Animator time
    /// that activated it (0: active at the spawn).
    pub(super) fn particle_clock(
        &self,
        scene: &bsr_particles::ParticleScene,
        ii: usize,
        node: usize,
        local_t: f64,
        on: bool,
    ) -> (f64, f64, Vec<(f64, f64)>) {
        let inst = &self.instances[ii];
        let lead = inst.lead.unwrap_or(0.0) as f64;
        let anim_t = local_t + lead;
        // Vivify syncs only the systems active at the spawn; one under a node the Animator
        // switches on later plays from that moment
        let keys = |ci: usize, k: usize| self.clip_keys[ci][k].as_slice();
        let since = if on {
            clip::activation(
                &inst.nodes,
                &inst.animators,
                &self.pack.tables,
                &keys,
                node,
                anim_t as f32,
            ) as f64
        } else {
            0.0
        };
        let tag = inst.nodes[node].particle.as_ref().map(|p| &p.tag);
        let own = tag
            .and_then(|t| t["simulationSpeed"].as_f64())
            .unwrap_or(1.0);
        let unscaled = tag.and_then(|t| t["useUnscaledTime"].as_bool()) == Some(true);
        // a synced system runs at the song's rate (ParticleSystemSyncController sets
        // simulationSpeed) after the spawn frame at its own, a late-activated one at its own
        let anim_zero = inst.start as f64 - lead;
        let (key, to) = (anim_zero + since, anim_zero + anim_t);
        let frames = self.spawn_frames.as_ref().map(|f| {
            let from = match f.after_delivery(inst.start as f64) {
                Some(first) if lead == 0.0 => key.max(first),
                _ => key,
            };
            (f, from)
        });
        let speed = |t: f64| scene.speed_at(node as u32, t - anim_zero).unwrap_or(0.0);
        let (clock, behind) = match scene.speed_clock(node as u32, anim_t, since) {
            // each frame steps Time.deltaTime at the speed the Animator wrote that frame
            Some(c) if since > 0.0 => frames
                .and_then(|(f, from)| {
                    let run = f.run_weighted(from, to, &speed)?;
                    Some((run, f.lag_weighted(from, to, key, &speed)))
                })
                .unwrap_or((c, Vec::new())),
            // each frame at the speed of its song time, not the Animator's spawn lead (inferred)
            Some(c) => self
                .spawn_frames
                .as_ref()
                .and_then(|f| {
                    let at = |t: f64| {
                        scene
                            .speed_at(node as u32, t - inst.start as f64)
                            .unwrap_or(0.0)
                    };
                    let run = f.run_spawned(inst.start as f64, to, unscaled, &at)?;
                    Some((
                        run,
                        f.lag_spawned(inst.start as f64, to, unscaled, key, &at),
                    ))
                })
                .unwrap_or((c, Vec::new())),
            None if since > 0.0 => {
                let ran = frames.and_then(|(f, from)| {
                    let run = f.run_time(from, to)?;
                    Some((run, f.lag_weighted(from, to, key, &|_| 1.0)))
                });
                match ran {
                    Some((run, behind)) => (
                        run * own,
                        behind
                            .into_iter()
                            .map(|(c, b)| (c * own, b + c * (1.0 - own)))
                            .collect(),
                    ),
                    None => ((anim_t - since) * own, Vec::new()),
                }
            }
            None => (local_t + lead * own, Vec::new()),
        };
        (clock, since, behind)
    }

    fn simulate_particles(
        &mut self,
        scene: &mut bsr_particles::ParticleScene,
        ii: usize,
        time: f32,
        recs: &mut Vec<[f32; 4]>,
        ranges: &mut Vec<(u32, u32)>,
    ) {
        let inst = &self.instances[ii];
        let pose = |n: u32| {
            let n = n as usize;
            bsr_particles::NodePose {
                world: inst.world[n],
                local_scale: inst.local[n].2,
                visible: inst.active[n],
            }
        };
        let history = |n: u32, t: f64| {
            let (world, visible) = self.node_world_at(ii, n as usize, t as f32)?;
            Some(bsr_particles::NodePose {
                world,
                local_scale: inst.local[n as usize].2,
                visible,
            })
        };
        if self.particle_debug.is_some() {
            scene.debug = Some(Vec::new());
        }
        scene.frame_history(time as f64, &pose, Some(&history), recs, ranges);
        if let (Some((part, lines)), Some(d)) = (self.particle_debug.as_mut(), scene.debug.take()) {
            for (i, a, st, w) in d {
                let path = &scene.systems[i].path;
                if path.contains(part.as_str()) {
                    lines.push(format!(
                        "instance {ii} {path} k {} birth {:.4} age {:.4} life {:.4} local {:.3?} world {:.3?} vel {:.3?} size {:.4?} rot3 {:.4?} rot {:.4} color8 {:?}",
                        a.index, a.birth, a.age, a.life, st.position, w, st.velocity, st.size, st.rotation_3d, st.rotation, st.color32
                    ));
                }
            }
        }
        for w in scene.warnings.drain(..) {
            log::warn!("Vivify: {w}");
            self.log.push(w);
        }
    }
}

/// Records: (center, packed colour), then a billboard's (width, height, ..) or a mesh's three
/// scaled axes.
fn particle_bounds(
    recs: &[[f32; 4]],
    first: u32,
    count: u32,
    stride: u32,
    mesh: bool,
) -> Option<(Vec3, Vec3)> {
    let (mut lo, mut hi) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    for k in 0..count {
        let s = (first + k * stride) as usize;
        let Some(r) = recs.get(s..s + stride as usize) else {
            break;
        };
        let at = |i: usize| r.get(i).map_or(Vec3::ZERO, |v| Vec3::new(v[0], v[1], v[2]));
        let half = if mesh {
            0.5 * (at(1).abs() + at(2).abs() + at(3).abs())
        } else {
            Vec3::splat(0.5 * r[1][0].abs().max(r[1][1].abs()) * std::f32::consts::SQRT_2)
        };
        let c = at(0);
        if c.is_finite() && half.is_finite() {
            lo = lo.min(c - half);
            hi = hi.max(c + half);
        }
    }
    lo.cmple(hi)
        .all()
        .then(|| ((lo + hi) * 0.5, (hi - lo) * 0.5))
}

fn register_meshes(
    expander: &mut ParticleExpander,
    slots: &[ParticleSlot],
    pack: &Pack,
) -> HashMap<usize, MeshRange> {
    let mut mesh_ranges = HashMap::new();
    for s in slots {
        let key = match &s.mesh {
            Some(MeshRef::Bundle(m)) => *m,
            Some(MeshRef::Builtin(b)) => usize::MAX - *b as usize,
            Some(MeshRef::Game(_)) | None => continue,
        };
        let mesh = s.mesh.clone();
        let r = expander.mesh(key, || match mesh {
            Some(MeshRef::Bundle(m)) => {
                let mt = &pack.tables.meshes[m];
                let idx: Vec<u32> = pack
                    .blob(mt.indices)
                    .chunks_exact(4)
                    .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                    .collect();
                let (first, count, base) = mt
                    .submeshes
                    .iter()
                    .enumerate()
                    .find(|(k, _)| !mt.points.get(*k).copied().unwrap_or(false))
                    .map(|(_, s)| *s)
                    .unwrap_or((0, idx.len() as u32, 0));
                let sub = idx
                    .get(first as usize..(first + count) as usize)
                    .unwrap_or(&[])
                    .iter()
                    .map(|&i| (i as i32 + base) as u32)
                    .collect();
                (pack.floats(mt.vertices), sub)
            }
            Some(MeshRef::Builtin(b)) => builtin_mesh_data(b).unwrap_or_default(),
            Some(MeshRef::Game(_)) | None => Default::default(),
        });
        mesh_ranges.insert(key, r);
    }
    mesh_ranges
}
