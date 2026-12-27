use super::*;
use bsr_vivify::pack::GameMaterial;

pub(super) struct GameSlot {
    pub(super) instance: usize,
    pub(super) node: usize,
    pub(super) renderer: usize,
    pub(super) mesh: usize,
    pub(super) submesh: usize,
    pub(super) slot: usize,
    pub(super) skin: Option<usize>,
    pub(super) material: usize,
    pub(super) game: GameMaterial,
}

pub struct GameMaterialDraw {
    pub material: GameMaterial,
    pub vertices: wgpu::Buffer,
    pub indices: wgpu::Buffer,
    pub first_index: u32,
    pub index_count: u32,
    pub base_vertex: i32,
    /// a skinned mesh's vertices are in its root bone's space
    pub world: Mat4,
    pub linear_color: [f32; 4],
    pub batch_key: (usize, usize, i64),
}

impl VivifyRenderer {
    pub(super) fn game_material(&self, material: usize) -> Option<GameMaterial> {
        self.pack
            .tables
            .note
            .as_ref()?
            .game_materials
            .iter()
            .find(|(m, _)| *m == material)
            .map(|&(_, g)| g)
    }

    pub fn game_material_draws(&self, out: &mut Vec<GameMaterialDraw>) {
        out.clear();
        for g in &self.game_slots {
            let inst = &self.instances[g.instance];
            if !self.active.get(g.instance).copied().unwrap_or(false)
                || !inst.active.get(g.node).copied().unwrap_or(false)
            {
                continue;
            }
            let r = &inst.nodes[g.node].renderers[g.renderer];
            // ShadowsOnly
            if r.cast_shadows == 3
                || !inst
                    .renderer_enabled
                    .get(g.node)
                    .copied()
                    .flatten()
                    .unwrap_or(r.enabled)
            {
                continue;
            }
            let shown = inst.slots[g.node]
                .iter()
                .find(|(s, _)| *s == g.slot)
                .map(|(_, m)| *m)
                .or(r.materials.get(g.slot).copied().flatten());
            if shown != Some(g.material) {
                continue;
            }
            let mesh = &self.meshes[g.mesh];
            let Some(&(first_index, index_count, base)) = mesh.submeshes.get(g.submesh) else {
                continue;
            };
            if index_count == 0 {
                continue;
            }
            let (vertices, base_vertex, world, skin_base) = match g.skin {
                None => (mesh.vertex_buffer.clone(), base, inst.world[g.node], -1),
                Some(s) => {
                    let (Some(vb), Some(b)) = (
                        self.skin_expander
                            .as_ref()
                            .and_then(|x| x.vertices.as_ref()),
                        self.skinned[s].base,
                    ) else {
                        continue;
                    };
                    (
                        vb.clone(),
                        base + b as i32,
                        inst.world[self.skinned[s].root.unwrap_or(g.node)],
                        b as i64,
                    )
                }
            };
            out.push(GameMaterialDraw {
                material: g.game,
                vertices,
                indices: mesh.index_buffer.clone(),
                first_index,
                index_count,
                base_vertex,
                world,
                linear_color: self.game_color(inst, g),
                batch_key: (g.mesh, g.submesh, skin_base),
            });
        }
    }

    fn game_color(&self, inst: &Instance, g: &GameSlot) -> [f32; 4] {
        let lin = |c: [f32; 4]| {
            [
                crate::env::gamma_to_linear(c[0]),
                crate::env::gamma_to_linear(c[1]),
                crate::env::gamma_to_linear(c[2]),
                c[3],
            ]
        };
        let mut color = self.pack.tables.materials[g.material]
            .colors
            .iter()
            .find(|(n, _)| n == "_Color")
            .map_or([0.0; 4], |(_, c)| lin(*c));
        let bound = self
            .bound
            .get(g.material)
            .is_some_and(|b| b.iter().any(|n| n == "_Color"));
        let set = inst.overrides[g.node]
            .iter()
            .chain(&inst.mpb)
            .chain(inst.values.iter().filter(|_| bound))
            .find(|o| o.0 == "_Color");
        if let Some(o) = set {
            let v = if o.3 { lin(o.1) } else { o.1 };
            for (c, x) in color.iter_mut().enumerate() {
                if o.2 & (1 << c) != 0 {
                    *x = v[c];
                }
            }
        }
        color
    }
}
