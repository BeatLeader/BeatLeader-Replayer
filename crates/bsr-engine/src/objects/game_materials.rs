use super::*;
use bsr_vivify::pack::GameMaterial;

pub(super) struct CustomMesh {
    pub(super) vertices: wgpu::Buffer,
    pub(super) indices: wgpu::Buffer,
    pub(super) first_index: u32,
    pub(super) index_count: u32,
    pub(super) base_vertex: i32,
}

impl ObjectRenderer {
    pub(super) fn mark_custom_base(&mut self) {
        self.custom_base = (self.instances.len(), self.draws.len());
    }

    /// After `update` and the custom notes' Vivify frame.
    pub fn set_game_material_draws(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        notes: &[&crate::vivify::VivifyRenderer],
    ) {
        let (base_instances, base_draws) = self.custom_base;
        self.instances.truncate(base_instances);
        self.draws.truncate(base_draws);
        self.custom_meshes.clear();
        let mut draws = std::mem::take(&mut self.game_draws);
        draws.clear();
        for (i, v) in notes.iter().enumerate() {
            let from = draws.len();
            v.game_material_draws(&mut draws);
            for d in &mut draws[from..] {
                d.batch_key.0 = i;
            }
        }
        if draws.is_empty() {
            self.game_draws = draws;
            return;
        }
        if !self.custom_pipelines {
            self.make_custom_pipelines(device);
        }
        let kind_of = |d: &crate::vivify::GameMaterialDraw| {
            custom_kind(d.material, d.world.determinant() < 0.0)
        };
        draws.sort_by_key(|d| (kind_of(d), d.batch_key));
        let bomb = self.viewer.bomb_color.unwrap_or([BOMB_SIMPLE_COLOR; 3]);
        let mut last = None;
        for d in &draws {
            let kind = kind_of(d);
            let at = self.instances.len() as u32;
            if last != Some((kind, d.batch_key)) {
                last = Some((kind, d.batch_key));
                self.custom_meshes.push(CustomMesh {
                    vertices: d.vertices.clone(),
                    indices: d.indices.clone(),
                    first_index: d.first_index,
                    index_count: d.index_count,
                    base_vertex: d.base_vertex,
                });
                self.draws.push(DrawCmd {
                    kind,
                    mesh: Some(MeshId::Custom(self.custom_meshes.len() as u32 - 1)),
                    vertices: 0,
                    instances: at..at,
                });
            }
            let mut p = [[0.0; 4]; 9];
            match d.material {
                GameMaterial::NoteHD => {
                    p[0] = d.linear_color;
                    p[3][1] = FLAG_CUBE as f32;
                }
                GameMaterial::NoteArrowHD => {
                    p[0] = d.linear_color;
                    p[3][1] = FLAG_DECALS as f32;
                }
                // _EnableColorInstancing 0: _SimpleColor
                GameMaterial::BombNoteHD => {
                    p[0] = linear([bomb[0], bomb[1], bomb[2], 1.0]);
                    p[3][1] = FLAG_CUBE as f32;
                }
                GameMaterial::TrackMirror => {}
            }
            self.instances.push(Instance {
                model: d.world.to_cols_array_2d(),
                p,
            });
            if let Some(cmd) = self.draws.last_mut() {
                cmd.instances.end = at + 1;
            }
        }
        self.game_draws = draws;
        let size = std::mem::size_of::<Instance>();
        if self.instances.len() > self.instance_capacity {
            self.instance_capacity = self.instances.len().next_power_of_two();
            self.instance_buffer =
                Self::buffer(device, "object instances", self.instance_capacity * size);
            self.rebuild_group(device);
            queue.write_buffer(
                &self.instance_buffer,
                0,
                bytemuck::cast_slice(&self.instances),
            );
        } else {
            queue.write_buffer(
                &self.instance_buffer,
                (base_instances * size) as u64,
                bytemuck::cast_slice(&self.instances[base_instances..]),
            );
        }
    }

    pub(super) fn make_custom_pipelines(&mut self, device: &wgpu::Device) {
        for kind in CUSTOM_KINDS {
            let (src, defines, ..) = pipeline_desc(kind);
            self.pipeline_source
                .modules
                .entry((src.as_ptr() as usize, defines.to_vec()))
                .or_insert_with(|| shader_module(device, kind, src, defines, ""));
        }
        for kind in CUSTOM_KINDS {
            let source = &self.pipeline_source;
            self.pipelines
                .insert(kind, source.make(device, kind, wgpu::FrontFace::Cw, false));
            self.mirror_pipelines
                .insert(kind, source.make(device, kind, wgpu::FrontFace::Ccw, false));
            self.soft_pipelines
                .insert(kind, source.make(device, kind, wgpu::FrontFace::Cw, true));
        }
        self.custom_pipelines = true;
    }
}
