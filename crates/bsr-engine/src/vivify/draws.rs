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

pub(super) struct DrawBlock {
    pub(super) binding: u32,
    pub(super) region: Region,
    pub(super) plan: usize,
    pub(super) shared: Option<usize>,
}

impl VivifyRenderer {
    pub(super) fn draw_origin(&self, di: usize) -> Vec3 {
        let d = &self.draws[di];
        self.instances[d.instance]
            .world
            .get(d.node)
            .copied()
            .unwrap_or(Mat4::IDENTITY)
            .w_axis
            .truncate()
    }

    /// Unity: the transparent queues (> 2500) back to front.
    pub(super) fn sort_by_queue(&self, sel: &mut [usize], dist: impl Fn(usize) -> f32) {
        sel.sort_by(|&a, &b| {
            let (qa, qb) = (self.draws[a].queue, self.draws[b].queue);
            qa.cmp(&qb).then_with(|| {
                if qa > 2500 {
                    dist(b).total_cmp(&dist(a))
                } else {
                    std::cmp::Ordering::Equal
                }
            })
        });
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
            d.particle.is_none().then_some(d.mesh),
            d.probe,
            self.geo_out.get(&i).map(|g| &g.buf),
            compute,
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
            mesh,
            None,
            None,
            false,
        );
        (blocks, group)
    }

    pub(super) fn regroup(&mut self, device: &wgpu::Device, i: usize) {
        self.draws[i].group = self.draw_group(device, i);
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
            .chain(ADD_FACE..ADD_FACE + 4)
        {
            if let Some(regions) = self.probe_groups.get(&(i, face)).map(|e| e.0.clone()) {
                let group = self.probe_face_group(device, i, &regions, false);
                if geo {
                    let g = self.probe_face_group(device, i, &regions, true);
                    self.geo_faces.insert((i, face), g);
                }
                self.probe_groups.insert((i, face), (regions, group));
            }
        }
    }
}
