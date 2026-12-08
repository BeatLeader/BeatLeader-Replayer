use super::*;

impl EnvScene {
    pub fn encode<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        list: &'a [Draw],
        pipelines: &'a [wgpu::RenderPipeline],
        frame: &'a [wgpu::BindGroup],
        variants: &[u8],
    ) {
        self.encode_masked(pass, list, pipelines, frame, variants, u32::MAX);
    }

    /// `u32::MAX`: every layer.
    pub fn encode_masked<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        list: &'a [Draw],
        pipelines: &'a [wgpu::RenderPipeline],
        frame: &'a [wgpu::BindGroup],
        variants: &[u8],
        mask: u32,
    ) {
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint16);
        let mut current_pipeline = u32::MAX;
        let mut current_material = u32::MAX;
        let mut current_stencil = None;
        let mut current_frame = u8::MAX;
        for d in list {
            if mask != u32::MAX && (mask >> d.layer) & 1 == 0 {
                continue;
            }
            if d.pipeline != current_pipeline {
                let v = variants[d.pipeline as usize];
                if v != current_frame {
                    pass.set_bind_group(0, &frame[v as usize], &[]);
                    current_frame = v;
                }
                pass.set_pipeline(&pipelines[d.pipeline as usize]);
                current_pipeline = d.pipeline;
                if let Some(st) = self.pipelines[d.pipeline as usize].state.stencil {
                    if current_stencil != Some(st.reference) {
                        pass.set_stencil_reference(st.reference);
                        current_stencil = Some(st.reference);
                    }
                }
            }
            if d.material != current_material {
                pass.set_bind_group(1, &self.material_groups[d.material as usize], &[]);
                current_material = d.material;
            }
            match (d.indirect, &self.particles) {
                (Some(i), Some(p)) => {
                    pass.draw_indexed_indirect(&p.buffer, p.args_offset(i as usize))
                }
                _ => pass.draw_indexed(
                    d.first_index..d.first_index + d.index_count,
                    d.base_vertex,
                    d.instance..d.instance + d.count,
                ),
            }
        }
    }

    pub fn layers(&self) -> u32 {
        self.main.iter().fold(0, |m, d| m | 1 << d.layer)
    }

    /// Render bundles cannot set the stencil reference; a draw without a stencil test joins any
    /// run.
    pub fn stencil_runs(&self, list: &[Draw]) -> Vec<(u32, std::ops::Range<usize>)> {
        let mut runs: Vec<(Option<u32>, std::ops::Range<usize>)> = Vec::new();
        for (i, d) in list.iter().enumerate() {
            let r = self.pipelines[d.pipeline as usize]
                .state
                .stencil
                .map(|s| s.reference);
            match runs.last_mut() {
                Some((cur, range)) if r.is_none() || *cur == r || cur.is_none() => {
                    if cur.is_none() {
                        *cur = r;
                    }
                    range.end = i + 1;
                }
                _ => runs.push((r, i..i + 1)),
            }
        }
        runs.into_iter()
            .map(|(r, range)| (r.unwrap_or(0), range))
            .collect()
    }

    /// `frame`: the pass's frame group in each FRAME_VARIANTS layout, `variants`: each pipeline's
    /// layout index.
    pub fn encode_into<'a, E: wgpu::util::RenderEncoder<'a>>(
        &'a self,
        enc: &mut E,
        list: &'a [Draw],
        pipelines: &'a [wgpu::RenderPipeline],
        frame: &'a [wgpu::BindGroup],
        variants: &[u8],
    ) {
        if list.is_empty() {
            return;
        }
        enc.set_vertex_buffer(0, Some(self.vertex_buffer.slice(..)));
        enc.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint16);
        let mut current_pipeline = u32::MAX;
        let mut current_material = u32::MAX;
        let mut current_frame = u8::MAX;
        for d in list {
            if d.pipeline != current_pipeline {
                let v = variants[d.pipeline as usize];
                if v != current_frame {
                    enc.set_bind_group(0, Some(&frame[v as usize]), &[]);
                    current_frame = v;
                }
                enc.set_pipeline(&pipelines[d.pipeline as usize]);
                current_pipeline = d.pipeline;
            }
            if d.material != current_material {
                enc.set_bind_group(1, Some(&self.material_groups[d.material as usize]), &[]);
                current_material = d.material;
            }
            match (d.indirect, &self.particles) {
                (Some(i), Some(p)) => {
                    enc.draw_indexed_indirect(&p.buffer, p.args_offset(i as usize))
                }
                _ => enc.draw_indexed(
                    d.first_index..d.first_index + d.index_count,
                    d.base_vertex,
                    d.instance..d.instance + d.count,
                ),
            }
        }
    }

    pub fn encode_lines_into<'a, E: wgpu::util::RenderEncoder<'a>>(
        &'a self,
        enc: &mut E,
        pipelines: &'a [wgpu::RenderPipeline],
        frame: &'a [wgpu::BindGroup],
        variants: &[u8],
    ) {
        let mut current_frame = u8::MAX;
        for &(p, first, count) in &self.lines {
            let v = variants[p as usize];
            if v != current_frame {
                enc.set_bind_group(0, Some(&frame[v as usize]), &[]);
                current_frame = v;
            }
            enc.set_pipeline(&pipelines[p as usize]);
            enc.draw(0..6, first..first + count);
        }
    }

    pub fn lines_pipelines(&self) -> impl Iterator<Item = u32> + '_ {
        self.lines.iter().map(|l| l.0)
    }

    /// `frame_only_group`: group 1 for the families without a material.
    pub fn warm_up<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        pipelines: &'a [wgpu::RenderPipeline],
        which: &[usize],
        frame_only_group: &'a wgpu::BindGroup,
        frame: &'a [wgpu::BindGroup],
        variants: &[u8],
    ) {
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint16);
        for &i in which {
            pass.set_bind_group(0, &frame[variants[i] as usize], &[]);
            let key = &self.pipelines[i];
            let group = if key.family.vertex_buffer() {
                let drawn = self
                    .main
                    .iter()
                    .chain(&self.mirror)
                    .chain(&self.prepass_before)
                    .chain(&self.prepass_after)
                    .find(|d| d.pipeline as usize == i)
                    .map(|d| d.material);
                match drawn.or_else(|| {
                    self.materials
                        .iter()
                        .flatten()
                        .find(|m| m.family == key.family && m.fm.defines == key.defines)
                        .map(|m| m.group)
                }) {
                    Some(g) => &self.material_groups[g as usize],
                    None => continue,
                }
            } else {
                frame_only_group
            };
            pass.set_bind_group(1, group, &[]);
            pass.set_pipeline(&pipelines[i]);
            if self.pipelines[i].family.vertex_buffer() {
                pass.draw_indexed(self.box_mesh.1..self.box_mesh.1 + 3, self.box_mesh.0, 0..1);
            } else {
                pass.draw(0..3, 0..1);
            }
        }
    }
}
