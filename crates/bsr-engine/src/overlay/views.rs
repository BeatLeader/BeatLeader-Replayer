use super::*;

impl Overlay {
    pub fn prepare_side(
        &self,
        queue: &wgpu::Queue,
        index: usize,
        view_proj: Mat4,
        eye: Vec3,
        backward: Vec3,
        viewport: [u32; 2],
    ) {
        let (true, Some(gpu)) = (self.active, &self.gpu) else {
            return;
        };
        let Some(buffer) = gpu.side_globals.get(index) else {
            return;
        };
        let globals = gpu.globals(
            view_proj,
            eye,
            [viewport[0] as f32, viewport[1] as f32],
            backward.extend(1.0).to_array(),
        );
        queue.write_buffer(buffer, 0, bytemuck::bytes_of(&globals));
    }

    /// The game's mirror reflects TextMesh Pro texts on the UI layer (the High preset's culling
    /// mask): the flying scores' texts, not their sprites, and the HUD's.
    pub fn prepare_mirror(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        view_proj: Mat4,
        eye: Vec3,
        size: u32,
    ) {
        let (true, Some(gpu)) = (self.active, self.gpu.as_mut()) else {
            return;
        };
        let globals = gpu.globals(view_proj, eye, [size as f32, size as f32], [0.0; 4]);
        queue.write_buffer(&gpu.mirror_globals, 0, bytemuck::bytes_of(&globals));
        let texts: Vec<HudQuad> = self
            .scores
            .iter()
            .filter(|q| q.origin[3] != 4.0)
            .copied()
            .collect();
        gpu.mirror_scores.write(
            device,
            queue,
            "overlay mirror scores",
            bytemuck::cast_slice(&texts),
            texts.len(),
        );
        self.mirror_runs = quad_runs(&texts);
        self.mirror = gpu.mirror_scores.count > 0 || gpu.quads.count > 0;
    }

    /// As [`Overlay::encode_hud`].
    pub(crate) fn encode_mirror_hud<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let (true, true, Some(gpu)) = (self.active, self.mirror, &self.gpu) else {
            return;
        };
        if gpu.quads.count > 0 {
            pass.set_bind_group(0, &gpu.mirror_group, &[]);
            draw_quads(pass, gpu, &gpu.quads);
        }
    }

    /// The flying scores' texts, as [`Overlay::encode`].
    pub fn encode_mirror<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let (true, true, Some(gpu)) = (self.active, self.mirror, &self.gpu) else {
            return;
        };
        if gpu.mirror_scores.count > 0 {
            pass.set_bind_group(0, &gpu.mirror_group, &[]);
            draw_quad_runs(pass, gpu, &gpu.mirror_scores, &self.mirror_runs);
        }
    }

    pub fn encode_side_trails<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, index: usize) {
        let (true, Some(gpu)) = (self.active, &self.gpu) else {
            return;
        };
        let Some(group) = gpu.side_groups.get(index) else {
            return;
        };
        pass.set_bind_group(0, group, &[]);
        self.draw_trails(pass, gpu);
    }

    pub(super) fn draw_trails<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, gpu: &'a Gpu) {
        if gpu.trails.count == 0 {
            return;
        }
        pass.set_pipeline(&gpu.trail_pipeline);
        pass.set_bind_group(1, &gpu.trail_group, &[]);
        let buffer = gpu.trails.buffer.as_ref().unwrap();
        let split = (self.trail_split as u32).min(gpu.trails.count);
        let stride = std::mem::size_of::<TrailVertex>() as u64;
        let (main, tip) = self
            .trail_style
            .as_ref()
            .map_or(([true; 2], false), |(s, ..)| {
                (s.kinds.map(|k| k <= 3), s.tip)
            });
        // the left strip as instance 0, the right as 1; the tip trail as 2 / 3
        for (draw, base) in [(main, 0u32), ([tip; 2], 2u32)] {
            if split > 0 && draw[0] {
                pass.set_vertex_buffer(0, buffer.slice(..split as u64 * stride));
                pass.draw(0..split, base..base + 1);
            }
            if gpu.trails.count > split && draw[1] {
                pass.set_vertex_buffer(
                    0,
                    buffer.slice(split as u64 * stride..gpu.trails.count as u64 * stride),
                );
                pass.draw(0..gpu.trails.count - split, base + 1..base + 2);
            }
        }
    }
}
