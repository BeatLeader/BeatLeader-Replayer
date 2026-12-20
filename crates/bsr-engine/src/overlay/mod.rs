//! What the game does not draw (the HUD, debug views, the JS player's trail styles), sorted as
//! Unity sorts the game's: the HUD canvases (orders -3, -2) before the transparent queues, trails
//! as SlashTrail (3005), flying scores (order 1) between an extension's orders below 1 and from 1.
//! Its alpha clears the bloom mask under it; colors are sRGB, linearized in the shader.

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};

mod gpu;
mod shader;
#[cfg(test)]
mod tests;
mod views;

use gpu::{Gpu, Grow, TrailUniforms};
pub(crate) use shader::SHADER;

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
/// a thin ribbon along the tip's path drawn as well.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrailStyle {
    /// 0 bright, 1 dim, 2 time dependence, 3 slim; [`TrailStyle::TIP_ONLY`]: the tip trail alone.
    pub kind: u32,
    pub cover: f32,
    pub tip: bool,
}

impl TrailStyle {
    pub const TIP_ONLY: u32 = 255;
}

#[derive(Default)]
pub struct Overlay {
    pub lines: Vec<LineVertex>,
    pub tris: Vec<TriVertex>,
    /// Depth-tested against notes (pre-wall mask) and drawn over walls (post-wall stencil pass).
    pub editor_lines: Vec<LineVertex>,
    pub editor_tris: Vec<TriVertex>,
    pub hud: Vec<HudQuad>,
    pub scores: Vec<HudQuad>,
    /// The song view's numbers and icons (after it).
    pub song: Vec<HudQuad>,
    /// Left first, `trail_split` vertices.
    pub trails: Vec<TrailVertex>,
    pub trail_split: usize,
    /// (style, linear blade colors per saber, good / bad TD colors)
    pub trail_style: Option<(TrailStyle, [[f32; 4]; 2], [f32; 4], [f32; 4])>,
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
            && self.editor_lines.is_empty()
            && self.editor_tris.is_empty()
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
        gpu.editor_lines.write(
            device,
            queue,
            "overlay editor lines",
            bytemuck::cast_slice(&self.editor_lines),
            self.editor_lines.len(),
        );
        gpu.editor_tris.write(
            device,
            queue,
            "overlay editor tris",
            bytemuck::cast_slice(&self.editor_tris),
            self.editor_tris.len(),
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
                        style.kind as f32,
                        self.trail_split as f32,
                        style.cover,
                        if style.tip { 1.0 } else { 0.0 },
                    ],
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
        draw_quads(pass, gpu, &gpu.score_quads);
    }

    /// Pre-wall pass: marks stencil bit 0x80 where the editor grid passes depth against notes.
    pub(crate) fn encode_editor_mask<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let (true, Some(gpu)) = (self.active, &self.gpu) else {
            return;
        };
        if gpu.editor_tris.count == 0 && gpu.editor_lines.count == 0 {
            return;
        }
        pass.set_bind_group(0, &gpu.group, &[]);
        pass.set_stencil_reference(0x80);
        if gpu.editor_tris.count > 0 {
            pass.set_pipeline(&gpu.editor_tri_mask);
            pass.set_vertex_buffer(0, gpu.editor_tris.buffer.as_ref().unwrap().slice(..));
            pass.draw(0..gpu.editor_tris.count, 0..1);
        }
        if gpu.editor_lines.count > 0 {
            pass.set_pipeline(&gpu.editor_line_mask);
            pass.set_vertex_buffer(0, gpu.editor_lines.buffer.as_ref().unwrap().slice(..));
            pass.draw(0..gpu.editor_lines.count, 0..1);
        }
        pass.set_stencil_reference(0);
    }

    /// Post-wall pass: draws the editor grid over walls only where the pre-wall mask passed.
    pub(crate) fn encode_editor_draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let (true, Some(gpu)) = (self.active, &self.gpu) else {
            return;
        };
        if gpu.editor_tris.count == 0 && gpu.editor_lines.count == 0 {
            return;
        }
        pass.set_bind_group(0, &gpu.group, &[]);
        pass.set_stencil_reference(0x80);
        if gpu.editor_tris.count > 0 {
            pass.set_pipeline(&gpu.editor_tri_draw);
            pass.set_vertex_buffer(0, gpu.editor_tris.buffer.as_ref().unwrap().slice(..));
            pass.draw(0..gpu.editor_tris.count, 0..1);
        }
        if gpu.editor_lines.count > 0 {
            pass.set_pipeline(&gpu.editor_line_draw);
            pass.set_vertex_buffer(0, gpu.editor_lines.buffer.as_ref().unwrap().slice(..));
            pass.draw(0..gpu.editor_lines.count, 0..1);
        }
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

fn draw_quads<'a>(pass: &mut wgpu::RenderPass<'a>, gpu: &'a Gpu, quads: &'a Grow) {
    if quads.count > 0 {
        pass.set_pipeline(&gpu.quad_pipeline);
        pass.set_vertex_buffer(0, quads.buffer.as_ref().unwrap().slice(..));
        pass.draw(0..6, 0..quads.count);
    }
}
