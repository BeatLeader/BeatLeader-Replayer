//! What the game does not draw (the HUD, debug views, the JS player's trail styles), sorted as
//! Unity sorts the game's: the HUD canvases (orders -3, -2) before the transparent queues, trails
//! as SlashTrail (3005), flying scores (order 1) between an extension's orders below 1 and from 1.
//! Its alpha clears the bloom mask under it; colors are sRGB, linearized in the shader.

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};

mod gpu;
mod shader;
mod strokes;
#[cfg(test)]
mod tests;
mod views;

use gpu::{Gpu, Grow, TrailUniforms};
pub(crate) use shader::SHADER;
pub use strokes::Stroke;
use strokes::StrokePipelines;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct LineVertex {
    pub position: [f32; 3],
    /// sRGB rgb, alpha.
    pub color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct TriVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    /// sRGB rgb, alpha (below 1: blended, no depth write).
    pub color: [f32; 4],
}

/// From `origin` (its top-left corner) along `u` (its full width, right) and `v` (its full height,
/// down).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct HudQuad {
    /// xyz, w = kind: 0 glyph, 1 solid, 2 the multiplier ring, 3 a rounded panel, 4 an RGBA sprite
    /// of the atlas. Glyph params (0, 0, -, -): an MSDF glyph; (weight, 1, gradient scale,
    /// softness): a TextMesh Pro SDF glyph stored as 1 - alpha.
    pub origin: [f32; 4],
    /// xyz, w = opacity.
    pub u: [f32; 4],
    /// xyz, w = 1: written into the bloom mask, not cleared under it.
    pub v: [f32; 4],
    /// (u0, v0, u1, v1); its samples stay inside it.
    pub uv: [f32; 4],
    /// sRGB rgba (ring: its filled part).
    pub color: [f32; 4],
    /// sRGB rgba: a panel's border.
    pub color2: [f32; 4],
    /// Ring: (inner radius², progress, -, -); panel: (width, height, border width, corner radius)
    /// in plane units.
    pub params: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct TrailVertex {
    pub position: [f32; 3],
    /// The normalized hilt -> tip vector, w = timeDependence.
    pub data: [f32; 4],
    pub uv: [f32; 2],
}

/// `cover`: the part of the blade a style spans from the tip (slim: its ribbon's thickness); `tip`:
/// a thin ribbon along the tip's path drawn as well; `blades`: each saber's blade length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrailStyle {
    /// Per saber 0 bright, 1 dim, 2 time dependence, 3 slim; [`TrailStyle::TIP_ONLY`]: the tip
    /// trail alone.
    pub kinds: [u32; 2],
    pub cover: f32,
    pub tip: bool,
    pub blades: [f32; 2],
}

impl TrailStyle {
    pub const TIP_ONLY: u32 = 255;
}

#[derive(Default)]
pub struct Overlay {
    pub lines: Vec<LineVertex>,
    pub tris: Vec<TriVertex>,
    pub editor_grid: Vec<TriVertex>,
    /// In the side views too.
    pub strokes: Vec<Stroke>,
    pub hud: Vec<HudQuad>,
    pub scores: Vec<HudQuad>,
    /// The song view's numbers and icons (after it).
    pub song: Vec<HudQuad>,
    /// Left first, `trail_split` vertices.
    pub trails: Vec<TrailVertex>,
    pub trail_split: usize,
    /// (style, linear blade colors per saber, good / bad TD colors)
    pub trail_style: Option<(TrailStyle, [[f32; 4]; 2], [f32; 4], [f32; 4])>,
    score_runs: Vec<QuadRun>,
    mirror_runs: Vec<QuadRun>,
    atlas: Option<(u32, u32, Vec<u8>)>,
    atlas_dirty: bool,
    gpu: Option<Gpu>,
    active: bool,
    mirror: bool,
}

impl Overlay {
    /// Sampled as data (not sRGB).
    pub fn set_atlas(&mut self, width: u32, height: u32, rgba: Vec<u8>) {
        if width == 0 || height == 0 || rgba.len() != (width * height * 4) as usize {
            return;
        }
        self.atlas = Some((width, height, rgba));
        self.atlas_dirty = true;
    }

    pub fn atlas_size(&self) -> Option<(u32, u32)> {
        self.atlas.as_ref().map(|(w, h, _)| (*w, *h))
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
            && self.tris.is_empty()
            && self.editor_grid.is_empty()
            && self.strokes.is_empty()
            && self.hud.is_empty()
            && self.scores.is_empty()
            && self.song.is_empty()
            && (self.trails.is_empty() || self.trail_style.is_none())
    }

    /// `formats`: the main pass's color and depth formats and samples.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        formats: (wgpu::TextureFormat, wgpu::TextureFormat, u32),
        view_proj: Mat4,
        eye: Vec3,
        viewport: [u32; 2],
    ) {
        self.mirror = false;
        self.active = !self.is_empty();
        if !self.active {
            return;
        }
        if self.gpu.as_ref().is_none_or(|g| g.formats != formats) {
            self.gpu = Some(Gpu::new(device, formats));
            self.atlas_dirty = true;
        }
        let gpu = self.gpu.as_mut().unwrap();
        if std::mem::take(&mut self.atlas_dirty) {
            if let Some((w, h, rgba)) = &self.atlas {
                gpu.set_atlas(device, queue, *w, *h, rgba);
            }
        }
        let globals = gpu.globals(
            view_proj,
            eye,
            [viewport[0] as f32, viewport[1] as f32],
            [0.0; 4],
        );
        queue.write_buffer(&gpu.globals, 0, bytemuck::bytes_of(&globals));
        gpu.lines.write(
            device,
            queue,
            "overlay lines",
            bytemuck::cast_slice(&self.lines),
            self.lines.len(),
        );
        gpu.tris.write(
            device,
            queue,
            "overlay tris",
            bytemuck::cast_slice(&self.tris),
            self.tris.len(),
        );
        gpu.editor_grid.write(
            device,
            queue,
            "overlay editor grid",
            bytemuck::cast_slice(&self.editor_grid),
            self.editor_grid.len(),
        );
        gpu.strokes.write(
            device,
            queue,
            "overlay strokes",
            bytemuck::cast_slice(&self.strokes),
            self.strokes.len(),
        );
        gpu.quads.write(
            device,
            queue,
            "overlay hud",
            bytemuck::cast_slice(&self.hud),
            self.hud.len(),
        );
        gpu.score_quads.write(
            device,
            queue,
            "overlay scores",
            bytemuck::cast_slice(&self.scores),
            self.scores.len(),
        );
        self.score_runs = quad_runs(&self.scores);
        gpu.song_quads.write(
            device,
            queue,
            "overlay song view",
            bytemuck::cast_slice(&self.song),
            self.song.len(),
        );
        match &self.trail_style {
            Some((style, blade, good, bad)) if !self.trails.is_empty() => {
                gpu.trails.write(
                    device,
                    queue,
                    "overlay trails",
                    bytemuck::cast_slice(&self.trails),
                    self.trails.len(),
                );
                let u = TrailUniforms {
                    blade: *blade,
                    good: *good,
                    bad: *bad,
                    params: [
                        style.kinds[0] as f32,
                        style.kinds[1] as f32,
                        style.cover,
                        if style.tip { 1.0 } else { 0.0 },
                    ],
                    lengths: [style.blades[0], style.blades[1], 0.0, 0.0],
                };
                queue.write_buffer(&gpu.trail_uniforms, 0, bytemuck::bytes_of(&u));
            }
            _ => gpu.trails.count = 0,
        }
    }

    /// At the first transparent queue.
    pub(crate) fn encode_hud<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let (true, Some(gpu)) = (self.active, &self.gpu) else {
            return;
        };
        if gpu.quads.count > 0 {
            pass.set_bind_group(0, &gpu.group, &[]);
            draw_quads(pass, gpu, &gpu.quads);
        }
    }

    /// After the game's draws of queue 3005.
    pub(crate) fn encode_trails<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let (true, Some(gpu)) = (self.active, &self.gpu) else {
            return;
        };
        pass.set_bind_group(0, &gpu.group, &[]);
        self.draw_trails(pass, gpu);
    }

    /// After the game's draws.
    pub fn encode<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let (true, Some(gpu)) = (self.active, &self.gpu) else {
            return;
        };
        pass.set_bind_group(0, &gpu.group, &[]);
        if gpu.tris.count > 0 {
            let opaque = self.tris.iter().all(|v| v.color[3] >= 1.0);
            pass.set_pipeline(if opaque {
                &gpu.tri_opaque
            } else {
                &gpu.tri_blend
            });
            pass.set_vertex_buffer(0, gpu.tris.buffer.as_ref().unwrap().slice(..));
            pass.draw(0..gpu.tris.count, 0..1);
        }
        if gpu.lines.count > 0 {
            pass.set_pipeline(&gpu.line_pipeline);
            pass.set_vertex_buffer(0, gpu.lines.buffer.as_ref().unwrap().slice(..));
            pass.draw(0..gpu.lines.count, 0..1);
        }
        self.draw_strokes(pass, gpu);
        draw_quad_runs(pass, gpu, &gpu.score_quads, &self.score_runs);
    }

    pub(crate) fn encode_editor_grid_mask<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        self.encode_editor_grid_pass(pass, true);
    }

    pub(crate) fn encode_editor_grid<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        self.encode_editor_grid_pass(pass, false);
    }

    fn encode_editor_grid_pass<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, mask: bool) {
        let (true, Some(gpu)) = (self.active, &self.gpu) else {
            return;
        };
        let pipeline = if mask {
            &gpu.editor_grid_mask
        } else {
            &gpu.editor_grid_draw
        };
        let (Some(pipeline), Some(buffer), 1..) =
            (pipeline, &gpu.editor_grid.buffer, gpu.editor_grid.count)
        else {
            return;
        };
        pass.set_bind_group(0, &gpu.group, &[]);
        pass.set_stencil_reference(gpu::EDITOR_GRID_STENCIL);
        pass.set_pipeline(pipeline);
        pass.set_vertex_buffer(0, buffer.slice(..));
        pass.draw(0..gpu.editor_grid.count, 0..1);
        pass.set_stencil_reference(0);
    }

    /// After the song view.
    pub fn encode_song<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let (true, Some(gpu)) = (self.active, &self.gpu) else {
            return;
        };
        if gpu.song_quads.count > 0 {
            pass.set_bind_group(0, &gpu.group, &[]);
            draw_quads(pass, gpu, &gpu.song_quads);
        }
    }
}

/// Instances `start..end`, glowing or not.
type QuadRun = (u32, u32, bool);

fn quad_runs(quads: &[HudQuad]) -> Vec<QuadRun> {
    let mut runs: Vec<QuadRun> = Vec::new();
    for (i, quad) in (0u32..).zip(quads) {
        let glow = quad.v[3] > 0.5;
        match runs.last_mut() {
            Some((_, end, run_glow)) if *run_glow == glow => *end = i + 1,
            _ => runs.push((i, i + 1, glow)),
        }
    }
    runs
}

fn draw_quad_runs<'a>(
    pass: &mut wgpu::RenderPass<'a>,
    gpu: &'a Gpu,
    quads: &'a Grow,
    runs: &[QuadRun],
) {
    let Some(buffer) = quads.buffer.as_ref().filter(|_| quads.count > 0) else {
        return;
    };
    pass.set_vertex_buffer(0, buffer.slice(..));
    for &(start, end, glow) in runs {
        pass.set_pipeline(if glow {
            &gpu.quad_glow_pipeline
        } else {
            &gpu.quad_pipeline
        });
        pass.draw(0..6, start..end.min(quads.count));
    }
}

fn draw_quads<'a>(pass: &mut wgpu::RenderPass<'a>, gpu: &'a Gpu, quads: &'a Grow) {
    if quads.count > 0 {
        pass.set_pipeline(&gpu.quad_pipeline);
        pass.set_vertex_buffer(0, quads.buffer.as_ref().unwrap().slice(..));
        pass.draw(0..6, 0..quads.count);
    }
}
