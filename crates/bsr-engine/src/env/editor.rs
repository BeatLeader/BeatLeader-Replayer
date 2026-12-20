use super::*;

/// World matrix and the mesh's local bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EnvBox {
    pub instance: u32,
    pub node: u32,
    pub world: Mat4,
    pub min: Vec3,
    pub max: Vec3,
}

fn mesh_bounds(meshes: &[bsr_pack::Mesh], mesh: u32) -> Option<(Vec3, Vec3)> {
    let m = meshes.get(mesh as usize)?;
    let mut out: Option<(Vec3, Vec3)> = None;
    for p in &m.primitives {
        let (a, b) = (Vec3::from(p.bounds_min), Vec3::from(p.bounds_max));
        out = Some(match out {
            Some((lo, hi)) => (lo.min(a), hi.max(b)),
            None => (a, b),
        });
    }
    out
}

impl EnvScene {
    fn boxes_in(
        &self,
        meshes: &[bsr_pack::Mesh],
        k: usize,
        range: std::ops::Range<usize>,
        lights: bool,
        out: &mut Vec<EnvBox>,
    ) {
        let inst = &self.instances[k];
        if lights {
            for t in &self.tubes {
                let p = t.pos as usize;
                let def = &self.tube_defs[t.def as usize];
                if t.instance as usize != k
                    || !range.contains(&p)
                    || !inst.visible[p]
                    || !def.enabled
                {
                    continue;
                }
                // the tube's box part (neon.wgsl): y from -center to 1 - center lengths, the width across
                let hw = (if def.width > 0.0 { def.width } else { 0.5 } * 0.5).max(0.1);
                let len = def.length.max(0.01);
                out.push(EnvBox {
                    instance: k as u32,
                    node: inst.order[p],
                    world: inst.world[p],
                    min: Vec3::new(-hw, -def.center * len, -hw),
                    max: Vec3::new(hw, (1.0 - def.center) * len, hw),
                });
            }
        }
        for p in range {
            let node = inst.order[p];
            let Some(mesh) = self.nodes[node as usize].mesh else {
                continue;
            };
            if !(inst.visible[p] && (lights || inst.renderer_on[p])) {
                continue;
            }
            if let Some((min, max)) = mesh_bounds(meshes, mesh) {
                out.push(EnvBox {
                    instance: k as u32,
                    node,
                    world: inst.world[p],
                    min,
                    max,
                });
            }
        }
    }

    pub fn editor_boxes(&self, meshes: &[bsr_pack::Mesh]) -> Vec<EnvBox> {
        let mut out = Vec::new();
        for k in 0..self.instances.len() {
            self.boxes_in(meshes, k, 0..self.instances[k].order.len(), false, &mut out);
        }
        out
    }

    /// The clones parented below it included.
    pub fn editor_subtree_boxes(
        &self,
        meshes: &[bsr_pack::Mesh],
        instance: u32,
        node: u32,
    ) -> Vec<EnvBox> {
        self.subtree_boxes(meshes, instance, node, false)
    }

    /// With the renderers the light show switched off (alpha 0) and the tube lights' boxes.
    pub fn editor_subtree_light_boxes(
        &self,
        meshes: &[bsr_pack::Mesh],
        instance: u32,
        node: u32,
    ) -> Vec<EnvBox> {
        self.subtree_boxes(meshes, instance, node, true)
    }

    fn subtree_boxes(
        &self,
        meshes: &[bsr_pack::Mesh],
        instance: u32,
        node: u32,
        lights: bool,
    ) -> Vec<EnvBox> {
        let mut out = Vec::new();
        let mut stack = vec![(instance as usize, node)];
        while let Some((k, node)) = stack.pop() {
            let Some(inst) = self.instances.get(k) else {
                continue;
            };
            let Some(&p) = inst.pos.get(&node) else {
                continue;
            };
            let (start, end) = (p as usize, inst.end[p as usize] as usize);
            self.boxes_in(meshes, k, start..end, lights, &mut out);
            for &c in &inst.child_instances {
                let child = &self.instances[c as usize];
                if child
                    .parent_at
                    .is_some_and(|(_, at)| (at as usize) >= start && (at as usize) < end)
                {
                    stack.push((c as usize, child.order[0]));
                }
            }
        }
        out
    }

    /// (world, parent world)
    pub fn editor_node(&self, instance: u32, node: u32) -> Option<(Mat4, Mat4)> {
        let inst = self.instances.get(instance as usize)?;
        let p = *inst.pos.get(&node)? as usize;
        let parent = match inst.parent_pos[p] {
            u32::MAX => match inst.parent_at {
                Some((pk, at)) if instance > 0 => self.instances[pk as usize].world[at as usize],
                _ => Mat4::IDENTITY,
            },
            pp => inst.world[pp as usize],
        };
        Some((inst.world[p], parent))
    }

    /// Until the next `apply` sets it.
    pub fn editor_set_local(&mut self, instance: u32, node: u32, local: Mat4) -> bool {
        let Some(inst) = self.instances.get_mut(instance as usize) else {
            return false;
        };
        let Some(&p) = inst.pos.get(&node) else {
            return false;
        };
        inst.local[p as usize] = local;
        let end = inst.end[p as usize];
        self.refresh_range(instance as usize, p as usize, end as usize);
        let children: Vec<u32> = self.instances[instance as usize]
            .child_instances
            .iter()
            .copied()
            .filter(|&c| {
                self.instances[c as usize]
                    .parent_at
                    .is_some_and(|(_, at)| at >= p && at < end)
            })
            .collect();
        let mut stack = children;
        while let Some(c) = stack.pop() {
            let len = self.instances[c as usize].order.len();
            self.refresh_range(c as usize, 0, len);
            stack.extend(self.instances[c as usize].child_instances.iter().copied());
        }
        true
    }

    /// After this frame's `apply`.
    pub fn editor_flush(&mut self, queue: &wgpu::Queue) {
        self.sync_inst_twins();
        self.update_mirrored_culling();
        self.dirty.upload(queue, &self.draw_buffer, &self.draw_data);
        self.tube_dirty
            .upload(queue, &self.tube_dyn_buffer, &self.tube_dyn);
    }

    pub fn editor_local(&self, instance: u32, node: u32) -> Option<Mat4> {
        let inst = self.instances.get(instance as usize)?;
        inst.pos.get(&node).map(|&p| inst.local[p as usize])
    }
}
