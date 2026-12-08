use super::*;

/// Unity reverses a mirrored renderer's winding.
pub(super) struct CullDyn {
    pub(super) inst: u32,
    pub(super) pos: u32,
    pub(super) mirrored: bool,
    pub(super) slots: [u32; 2],
}

/// rotation · scale⁻¹ (a zero axis stays 0)
pub(super) fn trs_normal(scale: Vec3, rotation: Quat) -> [[f32; 4]; 4] {
    let inv = |x: f32| if x == 0.0 { 0.0 } else { 1.0 / x };
    Mat4::from_scale_rotation_translation(
        Vec3::new(inv(scale.x), inv(scale.y), inv(scale.z)),
        rotation,
        Vec3::ZERO,
    )
    .to_cols_array_2d()
}

impl EnvScene {
    pub(super) fn instance(&self, roots: &[u32], parent: Option<u32>) -> Instance {
        let mut order = Vec::new();
        let mut stack: Vec<u32> = roots.iter().rev().copied().collect();
        while let Some(i) = stack.pop() {
            order.push(i);
            stack.extend(self.nodes[i as usize].children.iter().rev().copied());
        }
        let pos: HashMap<u32, u32> = order
            .iter()
            .enumerate()
            .map(|(p, &nd)| (nd, p as u32))
            .collect();
        let len = order.len();
        let local = order
            .iter()
            .map(|&nd| self.nodes[nd as usize].rest)
            .collect();
        let parent_pos: Vec<u32> = order
            .iter()
            .map(|&nd| {
                self.nodes[nd as usize]
                    .parent
                    .and_then(|par| pos.get(&par).copied())
                    .unwrap_or(u32::MAX)
            })
            .collect();
        let mut size = vec![1u32; len];
        for p in (0..len).rev() {
            if parent_pos[p] != u32::MAX {
                size[parent_pos[p] as usize] += size[p];
            }
        }
        let end = (0..len).map(|p| p as u32 + size[p]).collect();
        Instance {
            order,
            pos,
            parent,
            local,
            world: vec![Mat4::IDENTITY; len],
            visible: vec![true; len],
            alive: vec![true; len],
            go_active: vec![true; len],
            go_toggled: vec![false; len],
            renderer_on: vec![true; len],
            slot: vec![None; len],
            parent_pos,
            end,
            parent_inst: 0,
            parent_at: None,
            child_instances: Vec::new(),
        }
    }

    pub(super) fn world_of(&self, instance: usize, node: u32) -> Option<Mat4> {
        let inst = self.instances.get(instance)?;
        inst.pos.get(&node).map(|&p| inst.world[p as usize])
    }

    pub fn node_world(&self, node: u32) -> Option<Mat4> {
        self.world_of(0, node)
    }

    /// lighting.json `node` paths: '/'-joined names from a scene root.
    pub fn find_path(&self, path: &str) -> Option<u32> {
        let parts: Vec<&str> = path.split('/').collect();
        let (first, rest) = parts.split_first()?;
        let mut n = (0..self.nodes.len() as u32).find(|&i| {
            self.nodes[i as usize].parent.is_none()
                && !self.nodes[i as usize].prefab_root
                && self.nodes[i as usize].name == *first
        })?;
        for p in rest {
            n = *self.nodes[n as usize]
                .children
                .iter()
                .find(|&&c| self.nodes[c as usize].name == *p)?;
        }
        Some(n)
    }

    /// Diagnostics: from the next build on; returns how many matched.
    pub fn debug_hide(&mut self, filter: &str) -> usize {
        let mut n = 0;
        for node in &mut self.nodes {
            if node.name.contains(filter) {
                node.hidden = true;
                node.hidden_fixed = true;
                n += 1;
            }
        }
        n
    }

    /// Unity reverses a mirrored renderer's winding every frame: the culled draws move to the other
    /// side's pipeline.
    pub(super) fn update_mirrored_culling(&mut self) {
        let mut changes: Vec<([u32; 2], bool)> = Vec::new();
        for e in &mut self.cull_dynamic {
            let Some(inst) = self.instances.get(e.inst as usize) else {
                continue;
            };
            let m = inst.world[e.pos as usize].determinant() < 0.0;
            if m != e.mirrored {
                e.mirrored = m;
                changes.push((e.slots, m));
            }
        }
        if changes.is_empty() {
            return;
        }
        let before = self.pipelines.len();
        for (slots, _) in changes {
            let mut edits: Vec<(usize, usize, PipelineKey)> = Vec::new();
            for (li, list) in [
                &self.main,
                &self.mirror,
                &self.prepass_before,
                &self.prepass_after,
                &self.soft_depth,
            ]
            .into_iter()
            .enumerate()
            {
                for (di, d) in list
                    .iter()
                    .enumerate()
                    .filter(|(_, d)| slots.contains(&d.instance) && d.indirect.is_none())
                {
                    let mut key = self.pipelines[d.pipeline as usize].clone();
                    if key.state.cull.is_some() {
                        key.state = key.state.winding_flipped();
                        edits.push((li, di, key));
                    }
                }
            }
            for (li, di, key) in edits {
                let id = self.pipeline_id(key.family, &key.defines, key.state, key.pass);
                let list = match li {
                    0 => &mut self.main,
                    1 => &mut self.mirror,
                    2 => &mut self.prepass_before,
                    3 => &mut self.prepass_after,
                    _ => &mut self.soft_depth,
                };
                list[di].pipeline = id;
            }
        }
        self.pipelines_added |= self.pipelines.len() > before;
        self.bundles_dirty = true;
    }

    /// Diagnostics: before binding a light show; returns how many matched.
    pub fn debug_set_local_position(&mut self, name: &str, p: Vec3) -> usize {
        let mut n = 0;
        for node in &mut self.nodes {
            if node.name == name {
                node.rest.w_axis = p.extend(1.0);
                n += 1;
            }
        }
        n
    }

    pub fn node_active(&self, node: u32) -> bool {
        self.instances
            .first()
            .and_then(|i| i.pos.get(&node).map(|&p| i.alive[p as usize]))
            .unwrap_or(false)
    }

    pub(super) fn update_worlds(&mut self) {
        for k in 0..self.instances.len() {
            let len = self.instances[k].order.len();
            self.refresh_range(k, 0, len);
        }
    }

    /// A whole subtree in preorder (its root's parent current), or a renderer's own position.
    pub(super) fn refresh_range(&mut self, k: usize, start: usize, end: usize) {
        let EnvScene {
            instances,
            nodes,
            draw_data,
            slot_hidden,
            dirty,
            mirror_quality,
            part_hidden,
            ..
        } = self;
        Self::refresh_worlds(
            instances,
            nodes,
            k,
            start,
            end,
            mirror_quality.renders(),
            part_hidden,
            draw_data,
            slot_hidden,
            dirty,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn refresh_worlds(
        instances: &mut [Instance],
        nodes: &[NodeInfo],
        k: usize,
        start: usize,
        end: usize,
        mirror_renders: bool,
        part_hidden: &[bool],
        draw_data: &mut [DrawData],
        slot_hidden: &[bool],
        dirty: &mut DirtySet,
    ) {
        let (before, after) = instances.split_at_mut(k);
        let inst = &mut after[0];
        for p in start..end {
            let node = &nodes[inst.order[p] as usize];
            let pp = inst.parent_pos[p];
            // a toggled GameObject's activeSelf is the toggle's; DisableWhenMirrorIsEnabled objects
            // are inactive while the mirror renders
            let mirror_hidden = node.disable_when_mirror && mirror_renders;
            let own_hidden = if inst.go_toggled[p] {
                node.hidden_fixed
            } else {
                node.hidden
            };
            let (pw, pv, hidden) = if pp != u32::MAX {
                (
                    inst.world[pp as usize],
                    inst.alive[pp as usize],
                    own_hidden || mirror_hidden,
                )
            } else if k > 0 {
                // the template's prefab-source tag does not hide a live copy
                let (pw, pv) = match inst.parent_at {
                    Some((pk, at)) => (
                        before[pk as usize].world[at as usize],
                        pk == 0 || before[pk as usize].alive[at as usize],
                    ),
                    None => (Mat4::IDENTITY, true),
                };
                (pw, pv, (own_hidden && !node.prefab_root) || mirror_hidden)
            } else {
                (Mat4::IDENTITY, true, own_hidden || mirror_hidden)
            };
            inst.world[p] = pw * inst.local[p];
            inst.alive[p] = pv && !hidden && inst.go_active[p];
            // a hidden part hides the node's own renderers; its children keep their own parts
            inst.visible[p] = inst.alive[p]
                && !part_hidden
                    .get(node.part as usize)
                    .copied()
                    .unwrap_or(false);
            if let Some(slot) = inst.slot[p] {
                let w = inst.world[p];
                let d = &mut draw_data[slot as usize];
                d.world = w.to_cols_array_2d();
                d.normal = w.inverse().transpose().to_cols_array_2d();
                d.extra[0] =
                    if inst.visible[p] && inst.renderer_on[p] && !slot_hidden[slot as usize] {
                        1.0
                    } else {
                        0.0
                    };
                dirty.mark(slot);
            }
        }
    }

    /// An asset serialized next to the scene, never instantiated as such (no physics).
    pub(super) fn under_prefab_root(&self, node: u32) -> bool {
        let mut n = Some(node);
        while let Some(i) = n {
            if self.nodes[i as usize].prefab_root {
                return true;
            }
            n = self.nodes[i as usize].parent;
        }
        false
    }
}
