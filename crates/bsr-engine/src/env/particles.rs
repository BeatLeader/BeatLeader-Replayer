//! Every drawn system is one indirect CustomParticles draw instanced over its live particles; one
//! buffer write per frame. Head = `[(vec4 offset of draw d's records, its DrawData slot); D] [pad
//! to 4 words] [5 words of draw_indexed_indirect args per draw]` padded to 256 bytes, then the
//! records (2 vec4s per plain billboard, 4 per stretched / World- or Local-aligned / mesh
//! particle). Indirect draws start at instance 0 (`first_instance` needs the optional
//! indirect-first-instance feature).

use bsr_particles::{NodePose, ParticleScene};
use bytemuck::{Pod, Zeroable};
use serde_json::Value;
use std::collections::HashMap;

use super::*;

/// minStorageBufferOffsetAlignment
pub const HEAD_ALIGN: u64 = 256;

/// Unity sorts transparents by sorting order before the render queue: an m_SortingOrder > 0 (the
/// smoke) draws after every order-0 transparent.
pub(crate) fn sorting_queue(queue: i32, sorting_order: i64) -> i32 {
    if sorting_order > 0 {
        queue + 100_000 * sorting_order.min(10) as i32
    } else {
        queue
    }
}

/// custom_particles.wgsl `psys_*`
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct ParticleParams {
    /// Render mode, alignment, _MinParticleSize, _MaxParticleSize (ParticleSystemRenderer).
    pub a: [f32; 4],
    /// −pivot.x, −pivot.y, lengthScale, velocityScale.
    pub b: [f32; 4],
    /// Texture sheet tiles x, y, the draw's index in the head, 0.
    pub c: [f32; 4],
    /// _SoftFactor, the record stride (vec4s), 0, 0.
    pub d: [f32; 4],
}

pub struct Geometry {
    pub vertices: Vec<u8>,
    pub indices: Vec<u16>,
    /// (base vertex, first index, index count) relative to the appended block.
    pub quad: (i32, u32, u32),
    pub meshes: HashMap<String, (i32, u32, u32)>,
}

fn vertex(out: &mut Vec<u8>, p: [f32; 3], n: [f32; 3], c: [u8; 4], uv: [f32; 2]) {
    for f in p.iter().chain(&n).chain(&[1.0f32, 0.0, 0.0, 1.0]) {
        out.extend_from_slice(&f.to_le_bytes());
    }
    out.extend_from_slice(&c);
    for f in uv.iter().chain(&[0.0f32; 4]) {
        out.extend_from_slice(&f.to_le_bytes());
    }
}

/// uv0 = the corner's Unity uv, clockwise as the camera sees it.
pub fn geometry(lighting: &Value) -> Geometry {
    let mut g = Geometry {
        vertices: Vec::new(),
        indices: Vec::new(),
        quad: (0, 0, 6),
        meshes: HashMap::new(),
    };
    let corners = [[0.0f32, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    for c in corners {
        vertex(
            &mut g.vertices,
            [c[0] - 0.5, c[1] - 0.5, 0.0],
            [0.0, 0.0, -1.0],
            [255; 4],
            c,
        );
    }
    g.indices.extend_from_slice(&[0, 2, 1, 0, 3, 2]);
    let mut base = 4i32;
    if let Some(meshes) = lighting["particleMeshes"].as_object() {
        for (key, m) in meshes {
            let fl = |k: &str| -> Vec<f32> {
                m[k].as_array()
                    .map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect())
                    .unwrap_or_default()
            };
            let (verts, normals, uv) = (fl("verts"), fl("normals"), fl("uv"));
            let colors = fl("colors");
            let tris: Vec<u32> = m["tris"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_u64())
                        .map(|x| x as u32)
                        .collect()
                })
                .unwrap_or_default();
            let vc = verts.len() / 3;
            if vc == 0 || vc > 65536 || tris.is_empty() {
                continue;
            }
            for i in 0..vc {
                let n = if normals.len() >= vc * 3 {
                    [normals[i * 3], normals[i * 3 + 1], normals[i * 3 + 2]]
                } else {
                    [0.0, 0.0, -1.0]
                };
                // the exporter wrote uv0's V in glTF space: back to Unity's
                let u = if uv.len() >= vc * 2 {
                    [uv[i * 2], 1.0 - uv[i * 2 + 1]]
                } else {
                    [0.0, 0.0]
                };
                let cc = if colors.len() >= vc * 4 {
                    [0, 1, 2, 3].map(|k| (colors[i * 4 + k].clamp(0.0, 1.0) * 255.0).round() as u8)
                } else {
                    [255; 4]
                };
                vertex(
                    &mut g.vertices,
                    [verts[i * 3], verts[i * 3 + 1], verts[i * 3 + 2]],
                    n,
                    cc,
                    u,
                );
            }
            let first = g.indices.len() as u32;
            g.indices.extend(tris.iter().map(|&t| t as u16));
            g.meshes
                .insert(key.clone(), (base, first, tris.len() as u32));
            base += vc as i32;
        }
    }
    g
}

pub struct SysDraw {
    pub system: usize,
    pub node: u32,
    pub base_vertex: i32,
    pub first_index: u32,
    pub index_count: u32,
    pub group: u32,
    pub defines: std::collections::BTreeSet<String>,
    pub state: crate::material::RenderState,
    /// Sorting order > 0: after every order-0 transparent.
    pub queue: i32,
    pub soft: bool,
    /// On a layer the High mirror preset reflects; `layer` decides per preset.
    pub reflected: bool,
    pub layer: u32,
    pub slot: u32,
    /// EnvScene's index; the group is made again from it when the material resolves anew.
    pub material: u32,
    pub params: ParticleParams,
}

pub struct EnvParticles {
    pub scene: ParticleScene,
    pub draws: Vec<SysDraw>,
    pub buffer: wgpu::Buffer,
    pub head_bytes: u64,
    /// In vec4s.
    pub capacity: u32,
    args_word: usize,
    /// The head (as u32 bits) then the records.
    upload: Vec<[f32; 4]>,
    ranges: Vec<(u32, u32)>,
    pub soft_visible: bool,
    pub drawn: u32,
    pub unit_colors: HashMap<usize, [f32; 4]>,
    pub effects: Option<bsr_particles::ParticleEffects>,
}

impl EnvParticles {
    pub fn new(device: &wgpu::Device, scene: ParticleScene, draws: Vec<SysDraw>) -> EnvParticles {
        let n = draws.len().max(1);
        let args_word = (2 * n).div_ceil(4) * 4;
        let head_bytes = ((args_word + 5 * n) as u64 * 4).div_ceil(HEAD_ALIGN) * HEAD_ALIGN;
        let capacity: u32 = draws
            .iter()
            .map(|d| scene.systems[d.system].capacity as u32 * scene.systems[d.system].stride)
            .sum::<u32>()
            .max(4);
        let size = head_bytes + capacity as u64 * 16;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("particles"),
            size,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::INDIRECT
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        EnvParticles {
            scene,
            draws,
            buffer,
            head_bytes,
            capacity,
            args_word,
            upload: Vec::new(),
            ranges: Vec::new(),
            soft_visible: false,
            drawn: 0,
            unit_colors: HashMap::new(),
            effects: None,
        }
    }

    pub fn args_offset(&self, d: usize) -> u64 {
        ((self.args_word + 5 * d) * 4) as u64
    }

    pub fn update(&mut self, queue: &wgpu::Queue, song_time: f64, pose: &dyn Fn(u32) -> NodePose) {
        if let Some(fx) = &mut self.effects {
            fx.frame(&mut self.scene, song_time);
        }
        let head_vec4 = self.head_bytes as usize / 16;
        self.upload.clear();
        self.upload.resize(head_vec4, [0.0; 4]);
        self.scene
            .frame(song_time, pose, &mut self.upload, &mut self.ranges);
        let total = ((self.upload.len() - head_vec4) as u32).min(self.capacity);
        let mut soft = false;
        let mut drawn = 0;
        let (head, _) = self.upload.split_at_mut(head_vec4);
        let head: &mut [u32] = bytemuck::cast_slice_mut(head);
        for (di, d) in self.draws.iter().enumerate() {
            let (first, count) = self.ranges.get(d.system).copied().unwrap_or((0, 0));
            let first = first.saturating_sub(head_vec4 as u32);
            let stride = self.scene.systems[d.system].stride;
            let count = count.min(total.saturating_sub(first) / stride);
            head[2 * di] = first;
            head[2 * di + 1] = d.slot;
            let a = self.args_word + 5 * di;
            head[a] = d.index_count;
            head[a + 1] = count;
            head[a + 2] = d.first_index;
            head[a + 3] = d.base_vertex as u32;
            head[a + 4] = 0;
            soft |= d.soft && count > 0;
            drawn += count;
        }
        self.soft_visible = soft;
        self.drawn = drawn;
        let bytes: &[u8] = bytemuck::cast_slice(&self.upload[..head_vec4 + total as usize]);
        queue.write_buffer(&self.buffer, 0, bytes);
    }
}

impl EnvScene {
    /// `harness`: a pcref render (fixed per-run seeds), else `session_seed` stands in for the
    /// per-run randoms. Call after `load`, before the first `bind_rig` / `build`.
    pub fn setup_particles(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        harness: bool,
        session_seed: u32,
        precise: bool,
    ) {
        let views: Vec<bsr_particles::NodeView> = self
            .nodes
            .iter()
            .zip(&self.extras)
            .map(|(n, e)| bsr_particles::NodeView {
                name: &n.name,
                parent: n.parent,
                extras: e,
            })
            .collect();
        let mut scene = bsr_particles::ParticleScene::new(&views, harness, session_seed);
        scene.set_precise(precise);
        drop(views);
        let mut draws = Vec::new();
        for si in 0..scene.systems.len() {
            let s = &scene.systems[si];
            let r = s.render.clone();
            if !r.enabled || r.mode == 5 || r.prepass_only {
                continue;
            }
            let Some(mi) = r
                .material
                .as_ref()
                .and_then(|m| self.material_by_name.get(m))
                .copied()
            else {
                continue;
            };
            let Some(res) = &self.materials[mi as usize] else {
                continue;
            };
            if res.family != Family::CustomParticles {
                // SimpleLit mesh particles are not ported
                log::warn!(
                    "particles: {} ({}): material {:?} is not Custom/CustomParticles",
                    s.path,
                    r.mode,
                    r.material
                );
                continue;
            }
            let geo = if r.mode == 4 {
                match r.mesh.as_ref().and_then(|k| self.particle_meshes.get(k)) {
                    Some(&m) => m,
                    None => continue,
                }
            } else {
                self.particle_quad
            };
            let kw = material::keywords(&res.entry);
            // SOFT_PARTICLES' depth fade needs the global DEPTH_TEXTURE_ENABLED (on with the PC
            // preset's smoke)
            let soft = kw.contains("SOFT_PARTICLES");
            let mut defines = res.fm.defines.clone();
            defines.insert("CP_PARTICLE".to_string());
            if soft {
                defines.insert("CP_SOFT".to_string());
            }
            let pp = ParticleParams {
                a: [r.mode as f32, r.align as f32, r.min_size, r.max_size],
                b: [-r.pivot[0], -r.pivot[1], r.length_scale, r.velocity_scale],
                c: [
                    r.tiles[0] as f32,
                    r.tiles[1] as f32,
                    draws.len() as f32,
                    0.0,
                ],
                d: [
                    material::param(&res.entry, "_SoftFactor", 1.0),
                    s.stride as f32,
                    0.0,
                    0.0,
                ],
            };
            let mut params = res.fm.params.clone();
            params.extend_from_slice(bytemuck::bytes_of(&pp));
            let (state, render_queue, textures) = (res.fm.state, res.queue, res.textures.clone());
            let group = self.make_group(
                device,
                queue,
                &format!("{} particles", s.name),
                &params,
                &textures,
            );
            let render_queue = sorting_queue(render_queue, r.sorting_order);
            // the High preset's layers register the reflection's pipeline; the build takes the
            // current preset's
            let reflected = MirrorQuality::High.reflects(r.layer);
            draws.push(SysDraw {
                system: si,
                node: s.node,
                base_vertex: geo.0,
                first_index: geo.1,
                index_count: geo.2,
                group,
                defines,
                state,
                queue: render_queue,
                soft,
                reflected,
                layer: r.layer,
                slot: 0,
                material: mi,
                params: pp,
            });
        }
        for d in &draws {
            scene.set_drawn(d.system, true);
        }
        for d in &draws {
            self.pipeline_id(Family::CustomParticles, &d.defines, d.state, PassKind::Main);
            if d.reflected {
                self.pipeline_id(
                    Family::CustomParticles,
                    &d.defines,
                    d.state,
                    PassKind::Mirror,
                );
            }
        }
        if crate::gpu::INDIRECT_DRAWS.load(std::sync::atomic::Ordering::Relaxed) {
            self.particles = Some(EnvParticles::new(device, scene, draws));
        } else {
            log::warn!("particles: the device takes no GPU-written draw arguments (INDIRECT_EXECUTION): the particle systems are left out");
        }
        self.build(device, queue, &[], None);
    }

    /// ParticleSystem{ContinuousEvent,EmitEvent,Event}Effect; `slot(name)`: the resolved color
    /// scheme's slot.
    pub fn set_particle_events(
        &mut self,
        events: &bsr_particles::BasicEvents,
        slot: &dyn Fn(&str) -> Option<[f32; 4]>,
    ) {
        let EnvScene {
            nodes,
            extras,
            particles,
            lighting,
            ..
        } = self;
        let Some(p) = particles else { return };
        let views: Vec<bsr_particles::NodeView> = nodes
            .iter()
            .zip(extras.iter())
            .map(|(n, e)| bsr_particles::NodeView {
                name: &n.name,
                parent: n.parent,
                extras: e,
            })
            .collect();
        p.effects = Some(bsr_particles::ParticleEffects::new(
            &mut p.scene,
            &views,
            events,
            lighting,
            slot,
        ));
    }

    pub fn update_particles(&mut self, queue: &wgpu::Queue, song_time: f64) {
        let EnvScene {
            instances,
            particles,
            slot_hidden,
            ..
        } = self;
        let Some(p) = particles else { return };
        let Some(inst) = instances.first() else {
            return;
        };
        let pose = |node: u32| -> bsr_particles::NodePose {
            match inst.pos.get(&node) {
                Some(&k) => {
                    let k = k as usize;
                    let (scale, _, _) = inst.local[k].to_scale_rotation_translation();
                    let hidden = inst.slot[k]
                        .is_some_and(|s| slot_hidden.get(s as usize).copied().unwrap_or(false));
                    bsr_particles::NodePose {
                        world: inst.world[k],
                        local_scale: scale,
                        visible: inst.visible[k] && inst.renderer_on[k] && !hidden,
                    }
                }
                None => bsr_particles::NodePose {
                    world: Mat4::IDENTITY,
                    local_scale: Vec3::ONE,
                    visible: false,
                },
            }
        };
        p.update(queue, song_time, &pose);
    }
}
