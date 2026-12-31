use super::*;

pub(super) struct Draw {
    pub(super) instance: usize,
    pub(super) node: usize,
    pub(super) renderer: usize,
    pub(super) mesh: usize,
    pub(super) submesh: usize,
    /// a slot an Animator swaps has one draw per material it can show
    pub(super) slot: usize,
    pub(super) material: usize,
    pub(super) program: usize,
    pub(super) state: RenderStateDesc,
    pub(super) state_key: [i64; STATE_KEY],
    pub(super) queue: i64,
    pub(super) sorting_order: i16,
    pub(super) blocks: Vec<DrawBlock>,
    pub(super) group: wgpu::BindGroup,
    /// world-space geometry: unity_ObjectToWorld = identity
    pub(super) particle: Option<usize>,
    pub(super) pipe: Option<usize>,
    pub(super) pass: usize,
    pub(super) screen: bool,
    pub(super) skin: Option<usize>,
    pub(super) caster: bool,
    pub(super) variant: Option<(u32, Vec<u32>)>,
    /// None: the default reflection, black as GameCore's
    pub(super) probe: Option<usize>,
    /// Unity reverses the winding of a negative-determinant object matrix
    pub(super) mirror: bool,
}

pub(super) const MIRROR_BIT: i64 = 0x100;

impl Draw {
    pub(super) fn key_state(&self) -> [i64; STATE_KEY] {
        let mut s = self.state_key;
        if self.mirror {
            s[9] |= MIRROR_BIT;
        }
        s
    }

    pub(super) fn pipe_key(&self, samples: u32) -> PipeKey {
        if self.caster {
            PipeKey {
                program: self.program,
                state: self.key_state(),
                target: TargetKind::Depth,
                samples: 1,
            }
        } else {
            PipeKey {
                program: self.program,
                state: self.key_state(),
                target: TargetKind::Main,
                samples,
            }
        }
    }
}

struct SortKey {
    sorting_order: i16,
    queue: i64,
    dist: f32,
    canvas: Option<(usize, usize, u32)>,
    later_pass: bool,
    shader: u32,
    material: u32,
    pass: usize,
}

impl SortKey {
    /// Unity: sorting order before queue within the opaque (<= 2500) and the transparent draws;
    /// transparent back to front, opaque first passes first, then front to back by bucket.
    fn order(&self, other: &SortKey) -> std::cmp::Ordering {
        let transparent = self.queue > 2500;
        let ties = |a: &SortKey, b: &SortKey| {
            (a.shader, a.material, a.pass).cmp(&(b.shader, b.material, b.pass))
        };
        (transparent, self.sorting_order)
            .cmp(&(other.queue > 2500, other.sorting_order))
            .then(self.queue.cmp(&other.queue))
            .then_with(|| {
                if transparent {
                    other
                        .dist
                        .total_cmp(&self.dist)
                        .then_with(|| self.canvas.cmp(&other.canvas))
                        .then(self.later_pass.cmp(&other.later_pass))
                        .then_with(|| ties(self, other))
                } else {
                    self.later_pass
                        .cmp(&other.later_pass)
                        .then(opaque_bucket(self.dist).cmp(&opaque_bucket(other.dist)))
                        .then_with(|| ties(self, other))
                        .then(self.dist.total_cmp(&other.dist))
                        .then_with(|| self.canvas.cmp(&other.canvas))
                }
            })
    }

    fn tied(&self, other: &SortKey) -> bool {
        self.queue > 2500
            && (self.sorting_order, self.queue, &self.canvas)
                == (other.sorting_order, other.queue, &other.canvas)
            && self.dist.total_cmp(&other.dist).is_eq()
    }
}

struct SlotOf {
    mesh_renderer: Option<(usize, usize)>,
    material: usize,
    slot: usize,
}

/// UnityPlayer RenderObjectSorter<0>: at an equal distance, one renderer's different materials go by
/// material index before the first-pass bit; pairwise only, so applied per renderer within a tie.
fn order_renderer_slots(keys: &[SortKey], order: &mut [usize], slot_of: impl Fn(usize) -> SlotOf) {
    let same_renderer = |a: usize, b: usize| {
        let (ra, rb) = (slot_of(a).mesh_renderer, slot_of(b).mesh_renderer);
        ra.is_some() && ra == rb
    };
    let slot_before = |a: usize, b: usize| {
        let (a, b) = (slot_of(a), slot_of(b));
        a.material != b.material && a.slot < b.slot
    };
    let mut start = 0;
    while start < keys.len() {
        let end = (start + 1..keys.len())
            .find(|&j| !keys[start].tied(&keys[j]))
            .unwrap_or(keys.len());
        let mut grouped = vec![false; end - start];
        for i in start..end {
            if grouped[i - start] {
                continue;
            }
            let places: Vec<usize> = (i..end)
                .filter(|&j| !grouped[j - start] && same_renderer(order[i], order[j]))
                .collect();
            for &j in &places {
                grouped[j - start] = true;
            }
            if places.len() < 2 {
                continue;
            }
            let mut members: Vec<usize> = places.iter().map(|&j| order[j]).collect();
            for a in 1..members.len() {
                let mut b = a;
                while b > 0 && slot_before(members[b], members[b - 1]) {
                    members.swap(b, b - 1);
                    b -= 1;
                }
            }
            for (&j, di) in places.iter().zip(members) {
                order[j] = di;
            }
        }
        start = end;
    }
}

pub(super) struct DrawBlock {
    pub(super) binding: u32,
    pub(super) region: Region,
    pub(super) plan: usize,
    pub(super) shared: Option<usize>,
}

impl VivifyRenderer {
    pub(super) fn draw_origin(&self, di: usize) -> Vec3 {
        let d = &self.draws[di];
        if let Some(&origin) = self.sort_origins.get(&d.instance) {
            return origin;
        }
        let canvas = self.canvas_place(di);
        // UnityPlayer sorts by the renderer's world AABB center (RenderNode +0x80)
        if canvas.is_none() {
            if let Some((center, _, _)) = self.draw_bounds(di) {
                return center;
            }
        }
        let node = canvas.map_or(d.node, |(_, root, _)| root);
        self.instances[d.instance]
            .world
            .get(node)
            .copied()
            .unwrap_or(Mat4::IDENTITY)
            .w_axis
            .truncate()
    }

    pub(super) fn sort_by_queue(&self, sel: &mut [usize], dist: impl Fn(usize) -> f32) {
        let mut keyed: Vec<(SortKey, usize)> = sel
            .iter()
            .map(|&di| (self.sort_key(di, dist(di)), di))
            .collect();
        keyed.sort_by(|a, b| a.0.order(&b.0));
        let (keys, mut order): (Vec<SortKey>, Vec<usize>) = keyed.into_iter().unzip();
        order_renderer_slots(&keys, &mut order, |di| {
            let d = &self.draws[di];
            SlotOf {
                mesh_renderer: d.particle.is_none().then_some((d.instance, d.renderer)),
                material: d.material,
                slot: d.slot,
            }
        });
        sel.copy_from_slice(&order);
    }

    fn sort_key(&self, di: usize, dist: f32) -> SortKey {
        let d = &self.draws[di];
        let m = &self.pack.tables.materials[d.material];
        SortKey {
            sorting_order: d.sorting_order,
            queue: d.queue,
            dist,
            canvas: self.canvas_place(di),
            later_pass: d.pass != 0,
            shader: m
                .shader
                .map_or(0, |s| self.pack.tables.shaders[s].load_order),
            material: m.load_order,
            pass: d.pass,
        }
    }

    pub(super) fn encode_queue(&self, di: usize) -> i32 {
        let d = &self.draws[di];
        let queue = d.queue as i32;
        match (queue > 2500, d.sorting_order.signum()) {
            (_, 0) => queue,
            (false, -1) => 0,
            (false, _) => 2500,
            (true, -1) => 2501,
            (true, _) => i32::MAX - 1,
        }
    }

    fn draw_blocks(
        &mut self,
        device: &wgpu::Device,
        program: usize,
        material: Option<usize>,
    ) -> Vec<DrawBlock> {
        let n = self.pack.tables.programs[program].reflection.blocks.len();
        let d3d = self.pack.tables.programs[program].reflection.d3d;
        let mut out = Vec::with_capacity(n);
        for k in 0..n {
            let binding = self.pack.tables.programs[program].reflection.blocks[k].binding;
            let plan = self.block_plan(program, k, material);
            let p = &self.plans[plan];
            if p.shared {
                let sig = format!("{d3d} {} {:?}", p.size, p.members);
                let si = match self.shared_index.get(&sig) {
                    Some(&i) => i,
                    None => {
                        let r = self.arena.alloc(device, p.size);
                        self.shared_blocks.push((r, plan, d3d));
                        self.shared_index.insert(sig, self.shared_blocks.len() - 1);
                        self.shared_blocks.len() - 1
                    }
                };
                out.push(DrawBlock {
                    binding,
                    region: self.shared_blocks[si].0,
                    plan,
                    shared: Some(si),
                });
            } else {
                let region = self.arena.alloc(device, p.size);
                out.push(DrawBlock {
                    binding,
                    region,
                    plan,
                    shared: None,
                });
            }
        }
        out
    }

    fn draw_group(&self, device: &wgpu::Device, i: usize) -> wgpu::BindGroup {
        self.draw_group_of(device, i, false)
    }

    fn draw_group_of(&self, device: &wgpu::Device, i: usize, compute: bool) -> wgpu::BindGroup {
        let d = &self.draws[i];
        let res: Vec<(u32, wgpu::BindingResource)> = d
            .blocks
            .iter()
            .map(|b| (b.binding, self.arena.binding(b.region)))
            .collect();
        self.make_group_with(
            device,
            d.program,
            Some(d.material),
            res,
            &self.frame_main,
            None,
            self.geometry_input(d),
            d.probe,
            self.geo_out.get(&i).map(|g| &g.buf),
            compute,
            Default::default(),
        )
    }

    pub(super) fn make_draw(
        &mut self,
        device: &wgpu::Device,
        program: usize,
        material: usize,
        mesh: Option<usize>,
    ) -> (Vec<DrawBlock>, wgpu::BindGroup) {
        self.make_inline_samplers(device, program);
        let blocks = self.draw_blocks(device, program, Some(material));
        let res: Vec<(u32, wgpu::BindingResource)> = blocks
            .iter()
            .map(|b| (b.binding, self.arena.binding(b.region)))
            .collect();
        let group = self.make_group_with(
            device,
            program,
            Some(material),
            res,
            &self.frame_main,
            None,
            mesh.map(|i| (&self.meshes[i].vertex_buffer, &self.meshes[i].index_buffer)),
            None,
            None,
            false,
            Default::default(),
        );
        (blocks, group)
    }

    pub(super) fn regroup(&mut self, device: &wgpu::Device, i: usize) {
        self.draws[i].group = self.draw_group(device, i);
        self.probe_own.retain(|&(di, _), _| di != i);
        let geo = self.geo_out.contains_key(&i)
            && self
                .programs
                .get(self.draws[i].program)
                .and_then(|p| p.as_ref())
                .is_some_and(|p| p.geometry.is_some());
        if geo {
            let g = self.draw_group_of(device, i, true);
            if let Some(o) = self.geo_out.get_mut(&i) {
                o.group = Some(g);
            }
        }
        for face in (0..6u8)
            .chain(SHADOW_FACE..SHADOW_FACE + 4)
            .chain(ADD_FACE..ADD_FACE + MAX_PIXEL_LIGHTS as u8)
            .chain(PROBE_ADD_FACE..PROBE_ADD_FACE + 6 * MAX_PIXEL_LIGHTS as u8)
            .chain(LOCAL_SHADOW_FACE..LOCAL_SHADOW_FACE + 6 * MAX_PIXEL_LIGHTS as u8)
        {
            if let Some(regions) = self.probe_groups.get(&(i, face)).map(|e| e.0.clone()) {
                let group = self.probe_face_group(device, i, &regions, face, false);
                if geo {
                    let g = self.probe_face_group(device, i, &regions, face, true);
                    self.geo_faces.insert((i, face), g);
                }
                self.probe_groups.insert((i, face), (regions, group));
            }
        }
    }
}

/// UnityPlayer's opaque sorter compares the top byte of `-distance²`'s bits.
fn opaque_bucket(dist: f32) -> u32 {
    (-dist).to_bits() >> 24
}

#[cfg(test)]
mod tests {
    use super::{opaque_bucket, order_renderer_slots, SlotOf, SortKey};
    use std::cmp::Ordering;

    fn key(queue: i64, dist: f32, material: u32, pass: usize) -> SortKey {
        SortKey {
            sorting_order: 0,
            queue,
            dist,
            canvas: None,
            later_pass: pass != 0,
            shader: 7,
            material,
            pass,
        }
    }

    #[test]
    fn one_renderers_materials_go_by_slot_at_a_tie() {
        // Nhelv "Terrain (4)": [0] Terrain (DissolveVRReady), [1] Wireframe (QuadFrame, loaded first, 2 passes)
        let draws = [
            (Some((0, 6)), 2, 0, 9, 0),
            (Some((0, 6)), 3, 1, 4, 0),
            (Some((0, 6)), 3, 1, 4, 1),
            (Some((0, 9)), 5, 0, 1, 0),
        ];
        let key_of = |&(_, material, _, shader, pass): &(
            Option<(usize, usize)>,
            usize,
            usize,
            u32,
            usize,
        )| SortKey {
            shader,
            ..key(3000, 4.0, material as u32, pass)
        };
        let mut keyed: Vec<(SortKey, usize)> = draws.iter().map(key_of).zip(0..).collect();
        keyed.sort_by(|a, b| a.0.order(&b.0));
        let (keys, mut order): (Vec<SortKey>, Vec<usize>) = keyed.into_iter().unzip();
        assert_eq!(order, [3, 1, 0, 2]);
        order_renderer_slots(&keys, &mut order, |di| {
            let (mesh_renderer, material, slot, _, _) = draws[di];
            SlotOf {
                mesh_renderer,
                material,
                slot,
            }
        });
        assert_eq!(order, [3, 0, 1, 2]);
    }

    #[test]
    fn equal_distances_go_by_material() {
        let (fog_black, fog_purple) = (key(3000, 4.0, 2, 0), key(3000, 4.0, 5, 0));
        assert_eq!(fog_black.order(&fog_purple), Ordering::Less);
        assert_eq!(key(3000, 9.0, 5, 0).order(&fog_black), Ordering::Less);
        assert_eq!(key(3000, 4.0, 1, 1).order(&fog_black), Ordering::Greater);
    }

    #[test]
    fn opaque_first_passes_come_first() {
        let outline_near = key(2000, 1.0, 1, 1);
        let base_far = key(2000, 400.0, 9, 0);
        assert_eq!(base_far.order(&outline_near), Ordering::Less);
        assert_eq!(key(2000, 1.0, 9, 0).order(&base_far), Ordering::Less);
        assert_eq!(
            key(2000, 1.5, 1, 0).order(&key(2000, 1.2, 9, 0)),
            Ordering::Less
        );
    }

    #[test]
    fn opaque_buckets_go_front_to_back() {
        let squared = |d: f32| d * d;
        assert!(opaque_bucket(squared(1.85)) < opaque_bucket(squared(25.4)));
        assert_eq!(opaque_bucket(squared(1.5)), opaque_bucket(squared(1.9)));
        assert!(opaque_bucket(0.0) < opaque_bucket(squared(0.5)));
    }
}
