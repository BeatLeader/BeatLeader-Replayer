use super::*;

pub(crate) mod expander;
mod expander_shader;
#[cfg(test)]
mod tests;
mod update;

pub(super) struct ParticleSlot {
    pub(super) instance: usize,
    pub(super) node: usize,
    pub(super) system: usize,
    pub(super) play_on_awake: bool,
    /// m_SortMode 1: far to near
    pub(super) sort_by_distance: bool,
    pub(super) mesh: Option<MeshRef>,
    pub(super) range: (u32, u32),
    /// the TrailModule trails, drawn with the renderer's second material
    pub(super) trail: bool,
    /// the live particles' world box (center, extent), padded by half their size
    pub(super) bounds: Option<(Vec3, Vec3)>,
}

pub(super) fn particle_renderer_enabled(n: &bsr_vivify::pack::Node) -> bool {
    n.particle
        .as_ref()
        .is_none_or(|p| p.tag["renderer"]["m_Enabled"].as_bool() != Some(false))
}

/// What a pose without a Renderer.enabled curve counts as.
pub(super) fn renderer_enabled_own(n: &bsr_vivify::pack::Node) -> bool {
    match n.renderers.first() {
        Some(r) => r.enabled,
        None => particle_renderer_enabled(n),
    }
}

pub(super) fn slot_options(base: Option<usize>, swapped: &[usize]) -> Vec<usize> {
    let mut o: Vec<usize> = base.into_iter().collect();
    for &m in swapped {
        if !o.contains(&m) {
            o.push(m);
        }
    }
    o
}

fn collider_shape(
    pack: &Pack,
    c: &bsr_vivify::pack::Collider,
) -> Result<bsr_particles::collide::Geom, &'static str> {
    use bsr_particles::collide::Geom;
    use bsr_vivify::pack::ColliderMesh;
    let v3 = |a: [f32; 3]| [a[0] as f64, a[1] as f64, a[2] as f64];
    match c.class {
        64 => {
            let (pos, idx): (Vec<[f64; 3]>, Vec<u32>) = match &c.mesh {
                Some(ColliderMesh::Data {
                    positions,
                    triangles,
                }) => {
                    let p = pack.floats(*positions);
                    let t: Vec<u32> = pack
                        .blob(*triangles)
                        .chunks_exact(4)
                        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                        .collect();
                    (
                        p.chunks_exact(3)
                            .map(|q| [q[0] as f64, q[1] as f64, q[2] as f64])
                            .collect(),
                        t,
                    )
                }
                Some(ColliderMesh::Builtin(b)) => {
                    let (vb, ib) = builtin_mesh_data(*b).ok_or("a built-in mesh not modelled")?;
                    (
                        vb.chunks_exact(46)
                            .map(|q| [q[0] as f64, q[1] as f64, q[2] as f64])
                            .collect(),
                        ib,
                    )
                }
                None => return Err("a MeshCollider without a mesh"),
            };
            let tris = idx
                .chunks_exact(3)
                .filter(|t| t.iter().all(|&i| (i as usize) < pos.len()))
                .map(|t| [pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]])
                .collect();
            Ok(Geom::Tris(tris))
        }
        65 => Ok(Geom::boxed(v3(c.center), v3(c.size))),
        135 => Ok(Geom::Sphere {
            center: v3(c.center),
            radius: c.radius as f64,
        }),
        136 => Err("CapsuleCollider not modelled"),
        154 => {
            let f = c
                .heightfield
                .as_ref()
                .ok_or("a TerrainCollider without terrain data")?;
            Ok(Geom::Heights {
                resolution: f.resolution as usize,
                spacing: [f.spacing[0] as f64, f.spacing[1] as f64],
                heights: pack.floats(f.heights).iter().map(|&h| h as f64).collect(),
            })
        }
        _ => Err("an unknown collider class"),
    }
}

impl VivifyRenderer {
    pub(super) fn collider_geom(
        &mut self,
        c: &bsr_vivify::pack::Collider,
        asset: &str,
    ) -> Option<std::rc::Rc<bsr_particles::collide::Geom>> {
        use bsr_vivify::pack::ColliderMesh;
        let key = match (&c.mesh, c.class) {
            (Some(ColliderMesh::Data { positions, .. }), 64) => (64, positions.offset),
            (Some(ColliderMesh::Builtin(b)), 64) => (-64, *b as u64),
            (_, 154) => (154, c.heightfield.as_ref().map_or(0, |f| f.heights.offset)),
            _ => (
                c.class as i64,
                c.center
                    .iter()
                    .chain(&c.size)
                    .chain([c.radius, c.height].iter())
                    .fold(0u64, |h, x| h.rotate_left(13) ^ x.to_bits() as u64),
            ),
        };
        if let Some(g) = self.collider_geoms.get(&key) {
            return Some(g.clone());
        }
        if c.convex {
            let line = format!(
                "convex MeshColliders of {asset} collide as their triangles (not their hull)"
            );
            if !self.log.contains(&line) {
                self.log.push(line);
            }
        }
        match collider_shape(&self.pack, c) {
            Ok(g) => {
                let g = std::rc::Rc::new(g);
                self.collider_geoms.insert(key, g.clone());
                Some(g)
            }
            Err(why) => {
                let line = format!("collider of {asset}: {why} (particles pass it)");
                if !self.log.contains(&line) {
                    self.log.push(line);
                }
                None
            }
        }
    }

    /// Off: the particles' fast noise (bsr_particles::Sim::set_precise).
    pub fn set_precise_particles(&mut self, on: bool) {
        self.precise_particles = on;
        for instance in &mut self.instances {
            if let Some(scene) = instance.particles.as_mut() {
                scene.set_precise(on);
            }
        }
    }

    pub(super) fn build_particles(
        &mut self,
        device: &wgpu::Device,
        instance: usize,
        nodes: &[bsr_vivify::pack::Node],
        asset: &str,
        slot_materials: &HashMap<(usize, usize), Vec<usize>>,
        rend_nodes: &std::collections::HashSet<usize>,
    ) -> Option<bsr_particles::ParticleScene> {
        if nodes.iter().all(|n| n.particle.is_none()) {
            return None;
        }
        let mut scene = particle_scene(nodes, asset, instance);
        scene.set_precise(self.precise_particles);
        for (ni, n) in nodes.iter().enumerate() {
            let Some(p) = &n.particle else { continue };
            let r = &p.tag["renderer"];
            if r["m_Enabled"].as_bool() == Some(false) && !rend_nodes.contains(&ni) {
                continue;
            }
            let mesh = match p.meshes.first() {
                Some(MeshRef::Builtin(b)) if builtin_mesh_data(*b).is_none() => None,
                Some(MeshRef::Game(_)) => None,
                m => m.cloned(),
            };
            let Some(&system) = scene.systems_of(ni as u32).first() else {
                continue;
            };
            // the particles (none in render mode None (5), nor Mesh (4) without a mesh) with the
            // first material, the TrailModule's trails with the second
            let mode = r["m_RenderMode"].as_i64();
            let draws_particles = mode != Some(5) && !(mode == Some(4) && mesh.is_none());
            let has_trails = scene.systems[system].trail.is_some();
            let options = |base: Option<usize>, k: usize| {
                slot_options(
                    base,
                    slot_materials.get(&(ni, k)).map_or(&[][..], Vec::as_slice),
                )
            };
            let kinds = [
                (
                    false,
                    if draws_particles {
                        options(p.material, 0)
                    } else {
                        Vec::new()
                    },
                ),
                (
                    true,
                    if has_trails {
                        options(p.trail_material, 1)
                    } else {
                        Vec::new()
                    },
                ),
            ];
            for (trail, mats) in kinds {
                if mats.is_empty() {
                    continue;
                }
                scene.set_drawn(system, true);
                if trail {
                    scene.set_trails(system, true);
                } else if scene.systems[system].render.custom_streams.is_some() {
                    scene.set_stream_data(system, true);
                }
                let slot = self.particle_slots.len();
                self.particle_slots.push(ParticleSlot {
                    instance,
                    node: ni,
                    system,
                    play_on_awake: p.tag["playOnAwake"].as_bool() != Some(false),
                    sort_by_distance: r["m_SortMode"].as_i64() == Some(1),
                    mesh: if trail { None } else { mesh.clone() },
                    range: (0, 0),
                    trail,
                    bounds: None,
                });
                let sorting_order =
                    p.tag["renderer"]["m_SortingOrder"].as_i64().unwrap_or(0) as i16;
                self.push_particle_draws(device, slot, mats, sorting_order);
            }
        }
        Some(scene)
    }

    fn push_particle_draws(
        &mut self,
        device: &wgpu::Device,
        slot: usize,
        mats: Vec<usize>,
        sorting_order: i16,
    ) {
        let ParticleSlot {
            instance,
            node: ni,
            trail,
            ..
        } = self.particle_slots[slot];
        for mat in mats {
            let m = &self.pack.tables.materials[mat];
            for (pi, pass) in m.passes.clone().into_iter().enumerate() {
                let vl = !pass.variants.is_empty() && self.vertex_light_reachable();
                for (program, variant) in self.pass_programs(mat, &pass, vl) {
                    if self.programs.get(program).is_none_or(|p| p.is_none()) {
                        continue;
                    }
                    // a geometry program on a particle system draws nothing
                    if self.pack.tables.programs[program]
                        .reflection
                        .geometry
                        .is_some()
                    {
                        continue;
                    }
                    let (blocks, group) = self.make_draw(device, program, mat, None);
                    let queue = self.pack.tables.materials[mat].queue;
                    let sk = state_key(&pass.state);
                    let screen = self.uses_screen(program);
                    self.draws.push(Draw {
                        instance,
                        node: ni,
                        renderer: usize::MAX,
                        mesh: 0,
                        submesh: 0,
                        slot: trail as usize,
                        material: mat,
                        program,
                        state: pass.state.clone(),
                        state_key: sk,
                        queue,
                        sorting_order,
                        blocks,
                        group,
                        particle: Some(slot),
                        pipe: None,
                        pass: pi,
                        screen,
                        skin: None,
                        caster: false,
                        variant,
                        probe: None,
                        mirror: false,
                    });
                }
            }
        }
    }

    /// Comparisons only: anchors the active systems on a game capture's dump at `t`.
    pub fn anchor_particle_dumps(
        &mut self,
        t: f32,
        dumps: &[(String, u32, Vec<bsr_particles::sim::DumpParticle>)],
    ) -> Vec<String> {
        let mut log = Vec::new();
        for (ii, si) in std::mem::take(&mut self.particle_anchored) {
            if let Some(scene) = self.instances[ii].particles.as_mut() {
                scene.anchor_dump(si, None);
            }
        }
        let mut used = vec![false; dumps.len()];
        let active: Vec<usize> = self
            .show
            .active_prefabs(t)
            .filter(|&i| i < self.instances.len())
            .collect();
        for ii in active {
            let Some(mut scene) = self.instances[ii].particles.take() else {
                continue;
            };
            let local_t = (t - self.instances[ii].start) as f64;
            let mut seen = Vec::new();
            for s in self.particle_slots.iter().filter(|s| s.instance == ii) {
                if seen.contains(&s.system) {
                    continue;
                }
                seen.push(s.system);
                let path = &scene.systems[s.system].path;
                let want = match path.split_once('/') {
                    Some((root, rest)) => format!("{root}(Clone)/{rest}"),
                    None => format!("{path}(Clone)"),
                };
                let Some(d) = (0..dumps.len()).find(|&k| !used[k] && dumps[k].0 == want) else {
                    continue;
                };
                used[d] = true;
                let (clock, since, behind) = self.particle_clock(&scene, ii, s.node, local_t, true);
                scene.set_force_origin(s.node as u32, since);
                scene.set_animator_lag(s.node as u32, &behind);
                let frames = self.system_run_frames(&scene, ii, s.node, (clock, since), t);
                log.push(format!(
                    "instance {ii} clock {clock:.4} {}",
                    scene.anchor_dump(
                        s.system,
                        Some(bsr_particles::scene::DumpAnchor {
                            seed: dumps[d].1,
                            clock,
                            origin: since,
                            particles: &dumps[d].2,
                            frames: &frames,
                        })
                    )
                ));
                scene.set_run_frames(s.system, &frames);
                self.particle_anchored.push((ii, s.system));
            }
            self.instances[ii].particles = Some(scene);
        }
        for (d, _) in dumps.iter().zip(&used).filter(|(_, u)| !**u) {
            log.push(format!(
                "dump {} (seed {}, {} listed): no drawn system matched",
                d.0,
                d.1,
                d.2.len()
            ));
        }
        log
    }
}

fn particle_scene(
    nodes: &[bsr_vivify::pack::Node],
    asset: &str,
    instance: usize,
) -> bsr_particles::ParticleScene {
    let extras: Vec<serde_json::Value> = nodes
        .iter()
        .map(|n| {
            n.particle.as_ref().map_or(
                serde_json::Value::Null,
                |p| serde_json::json!({"psys": p.tag}),
            )
        })
        .collect();
    let views: Vec<bsr_particles::NodeView> = nodes
        .iter()
        .zip(&extras)
        .map(|(n, e)| bsr_particles::NodeView {
            name: &n.name,
            parent: n.parent.map(|p| p as u32),
            extras: e,
        })
        .collect();
    // the per-run random seeds (autoRandomSeed) of a map's systems: a stable stand-in per prefab
    // and instance
    let seed = bsr_vivify::crc32(format!("{asset}#{instance}").as_bytes());
    let mut scene = bsr_particles::ParticleScene::new(&views, false, seed);
    // unlike the environments': Death sub-emitters, orbital / radial velocity, Limit Velocity and
    // dead particles' trail slots on
    scene.set_death_subemitters(true);
    scene.set_orbital(true);
    scene.set_limit_velocity(true);
    scene.set_trail_slot_holds(true);
    // a prewarm with sub-emitters lasts their lifetimes longer (ComputePrewarmStartParameters);
    // stepped noise
    scene.set_subemitter_prewarm();
    scene.set_noise_stepped(true);
    scene
}
