//! The viewer's in-world overlay, what the game does not draw: the HUD (score texts, multiplier ring, energy bar,
//! titles, panels), debug views (hitboxes, gizmos, gaze marker) and the JS player's trail styles.
//!
//! Drawn at the end of the main pass, depth-tested against the scene; only the opaque meshes write depth. Its alpha
//! clears the bloom mask under it: the overlay does not glow. Nothing is created until something is drawn. Colors are
//! sRGB, linearized in the shader.

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};

/// A debug line vertex (world space); pairs make the line list.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct LineVertex {
    pub position: [f32; 3],
    /// sRGB rgb, alpha.
    pub color: [f32; 4],
}

/// A shaded triangle vertex (the headset model, gizmo cones).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct TriVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    /// sRGB rgb, alpha (below 1: blended, no depth write).
    pub color: [f32; 4],
}

/// One HUD quad on its world plane: from `origin` (its top-left corner) along `u` (its full width, right) and `v` (its
/// full height, down).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct HudQuad {
    /// xyz, w = kind: 0 glyph, 1 solid, 2 the multiplier ring, 3 a rounded panel, 4 an RGBA sprite of the atlas.
    /// Glyph params (0, 0, -, -): an MSDF glyph; (weight, 1, gradient scale, softness): a TextMesh Pro SDF glyph stored
    /// as 1 - alpha.
    pub origin: [f32; 4],
    /// xyz, w = opacity.
    pub u: [f32; 4],
    pub v: [f32; 4],
    /// The atlas rectangle (u0, v0, u1, v1); its samples stay inside it.
    pub uv: [f32; 4],
    /// sRGB rgba: the glyph / fill color (ring: its filled part).
    pub color: [f32; 4],
    /// sRGB rgba: a panel's border.
    pub color2: [f32; 4],
    /// Ring: (inner radius², progress, -, -); panel: (width, height, border width, corner radius) in plane units.
    pub params: [f32; 4],
}

/// A trail vertex of the JS player's trail styles.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct TrailVertex {
    pub position: [f32; 3],
    /// The normalized hilt -> tip vector, w = timeDependence.
    pub data: [f32; 4],
    pub uv: [f32; 2],
}

/// The JS player's trail styles, with the viewer's own options: `cover`, the part of the blade a style spans from the
/// tip (slim: its ribbon's thickness), and `tip`, a thin ribbon along the tip's path drawn as well.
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

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    eye: [f32; 4],
    viewport: [f32; 4],
    /// The mirror's clip plane (kept where n·p + d >= 0), zero for the other views.
    clip: [f32; 4],
    /// An orthographic side view's backward axis, w = 1; zero for a perspective view.
    ortho: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct TrailUniforms {
    /// Per saber its linear blade color; params: the style kind, the left strip's vertex count, the cover, the tip
    /// trail (1 / 0).
    blade: [[f32; 4]; 2],
    good: [f32; 4],
    bad: [f32; 4],
    params: [f32; 4],
}

pub(crate) const SHADER: &str = r#"
struct Globals { view_proj: mat4x4<f32>, eye: vec4<f32>, viewport: vec4<f32>, clip: vec4<f32>, ortho: vec4<f32> };
@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + vec3(0.055)) / 1.055, vec3(2.4)), c / 12.92, c <= vec3(0.04045));
}

struct LineOut { @builtin(position) pos: vec4<f32>, @location(0) color: vec4<f32> };

@vertex fn vs_line(@location(0) p: vec3<f32>, @location(1) c: vec4<f32>) -> LineOut {
    var o: LineOut;
    o.pos = g.view_proj * vec4(p, 1.0);
    o.color = c;
    return o;
}

@fragment fn fs_line(i: LineOut) -> @location(0) vec4<f32> {
    return vec4(to_linear(i.color.rgb), i.color.a);
}

struct TriOut { @builtin(position) pos: vec4<f32>, @location(0) color: vec4<f32>, @location(1) normal: vec3<f32> };

@vertex fn vs_tri(@location(0) p: vec3<f32>, @location(1) n: vec3<f32>, @location(2) c: vec4<f32>) -> TriOut {
    var o: TriOut;
    o.pos = g.view_proj * vec4(p, 1.0);
    o.color = c;
    o.normal = n;
    return o;
}

// a fixed key light from above and behind the default camera, plus ambient (a three.js MeshStandardMaterial stand-in)
@fragment fn fs_tri(i: TriOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    var n = normalize(i.normal);
    if (!front) { n = -n; }
    let l = normalize(vec3(0.3, 0.8, -0.5));
    let k = 0.45 + 0.55 * max(dot(n, l), 0.0);
    return vec4(to_linear(i.color.rgb) * k, i.color.a);
}

struct QuadOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) local: vec2<f32>,
    @location(2) @interpolate(flat) kind: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(4) color2: vec4<f32>,
    @location(5) params: vec4<f32>,
    @location(6) world: vec3<f32>,
    // the quad's atlas rectangle (u0, v0, u1, v1)
    @location(7) @interpolate(flat) rect: vec4<f32>,
};

@vertex fn vs_quad(@builtin(vertex_index) vi: u32, @location(0) origin: vec4<f32>, @location(1) u: vec4<f32>, @location(2) v: vec4<f32>,
                   @location(3) uv: vec4<f32>, @location(4) color: vec4<f32>, @location(5) color2: vec4<f32>, @location(6) params: vec4<f32>) -> QuadOut {
    var corners = array<vec2<f32>, 6>(vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 1.0), vec2(1.0, 0.0), vec2(1.0, 1.0), vec2(0.0, 1.0));
    let c = corners[vi];
    var o: QuadOut;
    let p = origin.xyz + u.xyz * c.x + v.xyz * c.y;
    o.pos = g.view_proj * vec4(p, 1.0);
    o.uv = mix(uv.xy, uv.zw, c);
    o.local = c;
    o.kind = vec2(origin.w, u.w);
    o.color = color;
    o.color2 = color2;
    o.params = params;
    o.world = p;
    o.rect = uv;
    return o;
}

fn median3(r: f32, g: f32, b: f32) -> f32 {
    return max(min(r, g), min(max(r, g), b));
}

@fragment fn fs_quad(i: QuadOut) -> @location(0) vec4<f32> {
    // derivatives and the atlas sample first (uniform control flow), the kind's shape after.
    // The sample stays half a texel inside the quad's rectangle: the atlas holds its parts edge to edge (text-atlas.js:
    // the MSDF font, the sprites, the TMP font), so a bilinear sample at a rectangle's edge blended in the neighbouring
    // part's texel, which each part's own texture (clamp to edge) never did: the MSDF '2' at the font's right edge read
    // the sprites' empty texels, "inside" for the negated MSDF (a bar after every '2': the FPS counter's), the
    // MissedNote sprite's left edge the font's white, TMP's bold ellipsis's top edge the empty texels again.
    let lo = min(i.rect.xy, i.rect.zw);
    let hi = max(i.rect.xy, i.rect.zw);
    let inset = min(vec2(0.5) / g.viewport.zw, (hi - lo) * 0.5);
    let texel = textureSample(atlas, samp, clamp(i.uv, lo + inset, hi - inset));
    let s = texel.rgb;
    // A-Frame's msdf shader with the text default negate: the signed distance 0.5 - median(r, g, b), alpha over a
    // screen pixel
    let sd = 0.5 - median3(s.r, s.g, s.b);
    let w = max(fwidth(sd), 1e-5);
    let glyph = clamp(sd / w + 0.5, 0.0, 1.0);
    // TextMesh Pro's SDF scale: atlas texels per screen pixel (the atlas size in viewport.zw), its length over x and y
    let texels = length(fwidth(i.uv * g.viewport.zw));
    let px = fwidth(i.local);
    let kind = i32(i.kind.x + 0.5);
    let opacity = i.kind.y;
    var col = to_linear(i.color.rgb);
    var a = i.color.a;
    if (kind == 0) {
        if (i.params.y > 0.5) {
            // TMP_SDF's vertex scale: rsqrt(dot(pixelSize, pixelSize)) · xScale · _GradientScale, pixelSize = w /
            // (P · _ScreenParams) per axis: that is 2 x the screen pixels per unit (NDC spans 2 per screen), so
            // scale = √2 · _GradientScale · pixels per texel = 2 · _GradientScale / texels (texels: √2 x texels per pixel
            // here). The factor 2 was missing (Cinema 3): the edge twice as soft, the gaps between the strokes filled.
            let scale = 2.0 * i.params.z / max(texels, 1e-6);
            let soft = scale / (1.0 + i.params.w * scale);
            a = a * clamp((sd + i.params.x) * soft + 0.5, 0.0, 1.0);
        } else {
            a = a * glyph;
        }
    } else if (kind == 4) {
        col = col * to_linear(texel.rgb);
        a = a * texel.a;
    } else if (kind == 2) {
        // multiplier-ring.js `ring` shader: radiusInner / radiusOuter on the squared uv radius; the filled part from 9
        // o'clock clockwise by the progress (the plane's v runs down)
        let p = i.local * 2.0 - vec2(1.0);
        let r2 = dot(p, p);
        let edge = max(px.x, px.y) * 2.0;
        let inside = clamp((1.0 - r2) / (2.0 * edge) + 0.5, 0.0, 1.0) * clamp((r2 - i.params.x) / (2.0 * edge) + 0.5, 0.0, 1.0);
        let ang = atan2(p.y, p.x);
        let from9 = fract((ang - 3.14159265) / 6.28318531 + 1.0);
        let filled = select(0.0, 1.0, from9 <= i.params.y || i.params.y >= 1.0);
        a = a * inside * filled;
    } else if (kind == 3) {
        // gameMenu.html's slice9 panel stand-in: a rounded rectangle, its border in color2
        let size = i.params.xy;
        let q = abs((i.local - vec2(0.5)) * size) - (size * 0.5 - vec2(i.params.w));
        let d = length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0) - i.params.w;
        let unit = max(px.x * size.x, px.y * size.y);
        let shape = clamp(-d / unit + 0.5, 0.0, 1.0);
        let border = clamp((d + i.params.z) / unit + 0.5, 0.0, 1.0);
        col = mix(col, to_linear(i.color2.rgb), border);
        a = mix(i.color.a, i.color2.a, border) * shape;
    }
    // (the mirror: nothing below its plane)
    let kept = select(1.0, 0.0, dot(g.clip.xyz, i.world) + g.clip.w < 0.0);
    return vec4(col, a * opacity * kept);
}

struct TrailU { blade: array<vec4<f32>, 2>, good: vec4<f32>, bad: vec4<f32>, params: vec4<f32> };
@group(1) @binding(0) var<uniform> tu: TrailU;

struct TrailOut { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32>, @location(1) td: f32, @location(2) @interpolate(flat) hand: u32, @location(3) @interpolate(flat) tip: u32 };

// from `p` toward the camera: its position minus p, or an orthographic side view's backward axis (parallel rays)
fn to_cam(p: vec3<f32>) -> vec3<f32> {
    if g.ortho.w > 0.5 {
        return g.ortho.xyz;
    }
    return g.eye.xyz - p;
}

// a camera-facing ribbon of `thickness` along the blade's tip path (trail.js slim: velocity (0, 1, 0))
fn tip_ribbon(p: vec3<f32>, forward: vec3<f32>, u: f32, thickness: f32) -> vec3<f32> {
    let look_from = p + forward;
    let x_offset = (u - 0.5) * thickness;
    let look_up = to_cam(look_from);
    let look_x_axis = normalize(cross(look_up, vec3(0.0, 1.0, 0.0)));
    return look_from + look_x_axis * x_offset;
}

// trail.js TRAILS vertex shaders (three.js space there; the same vectors here in Unity space). Instances 0 / 1: the
// style's strips (left / right saber), 2 / 3: the viewer's tip trail over the same strips.
@vertex fn vs_trail(@builtin(instance_index) instance: u32, @location(0) p: vec3<f32>, @location(1) data: vec4<f32>, @location(2) uv: vec2<f32>) -> TrailOut {
    var o: TrailOut;
    let kind = i32(tu.params.x + 0.5);
    let cover = tu.params.z;
    let forward = normalize(data.xyz);
    var pos = p;
    if (instance >= 2u) {
        // the tip trail: a thin ribbon (2.5 cm) along the tip's path
        pos = tip_ribbon(p, forward, uv.x, 0.025);
    } else if (kind == 3) {
        // slim: thickness 0.06 (the viewer's width scales it)
        pos = tip_ribbon(p, forward, uv.x, 0.06 * cover);
    } else {
        var fo = 0.1 + 0.9 * uv.x;
        if (kind == 1) { fo = 0.6 + 0.4 * uv.x; }
        // the viewer's width: the style's span toward the tip by `cover`
        if (cover != 1.0) { fo = 1.0 - cover * (1.0 - fo); }
        pos = p + forward * fo;
    }
    o.pos = g.view_proj * vec4(pos, 1.0);
    o.uv = uv;
    o.td = data.w;
    o.hand = instance % 2u;
    o.tip = select(0u, 1u, instance >= 2u);
    return o;
}

fn lerp4(a: vec4<f32>, b: vec4<f32>, t: f32) -> vec4<f32> { return a + (b - a) * t; }

fn slim_fade(x: f32, y: f32) -> f32 {
    let pi = 3.1415926;
    let r0 = y / 0.1;
    let r1 = (y - 0.1) / 0.4;
    let r2 = (y - 0.5) / 0.5;
    let s0 = select(0.0, 1.0, r0 >= 0.0 && r0 <= 1.0) * pow(max(r0, 0.0), 0.6);
    let m = mix(1.0, 0.4, (cos(pi * (1.0 - r1)) + 1.0) / 2.0);
    let s1 = select(0.0, 1.0, r1 > 0.0 && r1 <= 1.0) * m;
    let e = mix(0.4, 0.0, (cos(pi * (1.0 - r2)) + 1.0) / 2.0);
    let s2 = select(0.0, 1.0, r2 > 0.0 && r2 <= 1.0) * e;
    return clamp((s0 + s1 + s2 - x) / 0.3, 0.0, 1.0);
}

// trail.js TRAILS fragment shaders (additive: the result is added to the frame)
@fragment fn fs_trail(i: TrailOut) -> @location(0) vec4<f32> {
    let kind = i32(tu.params.x + 0.5);
    let blade = tu.blade[i.hand];
    let tip = vec4(1.0);
    var col = vec4(0.0);
    if (i.tip == 1u) {
        // the viewer's tip trail: a white-hot core in the blade's color, fading toward the tail (uv.y 1 at the head)
        let x = abs(i.uv.x - 0.5) * 2.0;
        let across = clamp(1.0 - x * x, 0.0, 1.0);
        let along = pow(clamp(i.uv.y, 0.0, 1.0), 1.5);
        col = lerp4(blade, tip, 0.55 * (1.0 - x)) * (across * along);
    } else if (kind == 0) {
        let edge = clamp((1.0 - i.uv.x) / 0.014, 0.0, 1.0);
        let null_fade = pow(i.uv.y, 2.0) * pow(i.uv.x, 0.4);
        let tip_fade = 0.8 * pow(i.uv.x, 10.0 + 60.0 * (1.0 - i.uv.y)) * pow(i.uv.y, 0.4);
        col = lerp4(blade * null_fade, tip, tip_fade) * edge;
    } else if (kind == 1) {
        let edge = clamp((1.0 - i.uv.x) / 0.022, 0.0, 1.0);
        let null_fade = pow(i.uv.y, 0.8) * pow(i.uv.x, 0.6);
        let tip_fade = 0.2 * pow(i.uv.x, 10.0 + 60.0 * (1.0 - i.uv.y)) * pow(i.uv.y, 0.4);
        col = lerp4(blade * null_fade, tip, tip_fade) * edge;
    } else if (kind == 2) {
        let edge = clamp((1.0 - i.uv.x) / 0.022, 0.0, 1.0);
        let null_fade = i.uv.y * pow(i.uv.x, 0.2);
        let neutral = clamp(i.td / 0.15, 0.0, 1.0);
        let bad = clamp((i.td - 0.15) / 0.15, 0.0, 1.0);
        var c = lerp4(tu.good, vec4(1.0, 1.0, 0.0, 1.0), neutral);
        c = lerp4(c, tu.bad, bad);
        col = c * null_fade * edge;
    } else {
        let x = abs(i.uv.x - 0.5) * 2.0;
        let y = 1.0 - i.uv.y;
        col = lerp4(blade, tip, 0.4) * slim_fade(x, y);
    }
    // three.js AdditiveBlending (SrcAlpha, One) of a gl_FragColor in the JS player's (gamma) output: linearized here
    let a = clamp(col.a, 0.0, 1.0);
    return vec4(to_linear(max(col.rgb, vec3(0.0))), a);
}
"#;

struct Gpu {
    globals: wgpu::Buffer,
    group: wgpu::BindGroup,
    /// The side views' cameras, for the styled trails drawn into them.
    side_globals: Vec<wgpu::Buffer>,
    side_groups: Vec<wgpu::BindGroup>,
    mirror_globals: wgpu::Buffer,
    mirror_group: wgpu::BindGroup,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    atlas_view: wgpu::TextureView,
    atlas_size: (u32, u32),
    line_pipeline: wgpu::RenderPipeline,
    tri_opaque: wgpu::RenderPipeline,
    tri_blend: wgpu::RenderPipeline,
    quad_pipeline: wgpu::RenderPipeline,
    trail_pipeline: wgpu::RenderPipeline,
    trail_uniforms: wgpu::Buffer,
    trail_group: wgpu::BindGroup,
    lines: Grow,
    tris: Grow,
    quads: Grow,
    score_quads: Grow,
    /// The scores' text quads for the mirror (their sprites left out).
    mirror_scores: Grow,
    trails: Grow,
    formats: (wgpu::TextureFormat, wgpu::TextureFormat, u32),
}

/// A vertex / instance buffer that grows to what a frame needs.
#[derive(Default)]
struct Grow {
    buffer: Option<wgpu::Buffer>,
    capacity: u64,
    count: u32,
}

impl Grow {
    fn write(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, label: &str, bytes: &[u8], count: usize) {
        self.count = count as u32;
        if bytes.is_empty() {
            return;
        }
        if self.buffer.is_none() || self.capacity < bytes.len() as u64 {
            let capacity = (bytes.len() as u64).next_power_of_two().max(1024);
            self.buffer = Some(device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: capacity, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }));
            self.capacity = capacity;
        }
        queue.write_buffer(self.buffer.as_ref().unwrap(), 0, bytes);
    }
}

/// The overlay's content and (once something is drawn) its GPU objects.
#[derive(Default)]
pub struct Overlay {
    /// Debug lines (pairs), refilled per frame.
    pub lines: Vec<LineVertex>,
    pub tris: Vec<TriVertex>,
    /// The HUD quads, set when they change.
    pub hud: Vec<HudQuad>,
    /// The flying scores' quads, set per frame while any shows.
    pub scores: Vec<HudQuad>,
    /// Both sabers' styled trail strips: left first, `trail_split` vertices.
    pub trails: Vec<TrailVertex>,
    pub trail_split: usize,
    /// The trail style, the linear blade colors per saber, the good / bad TD colors.
    pub trail_style: Option<(TrailStyle, [[f32; 4]; 2], [f32; 4], [f32; 4])>,
    atlas: Option<(u32, u32, Vec<u8>)>,
    atlas_dirty: bool,
    gpu: Option<Gpu>,
    /// Draw this frame.
    active: bool,
    /// Draw the reflected texts into the mirror this frame.
    mirror: bool,
}

impl Gpu {
    fn globals(&self, view_proj: Mat4, eye: Vec3, viewport: [f32; 2], clip: [f32; 4], ortho: [f32; 4]) -> Globals {
        Globals { view_proj: view_proj.to_cols_array_2d(), eye: eye.extend(1.0).to_array(), viewport: [viewport[0], viewport[1], self.atlas_size.0 as f32, self.atlas_size.1 as f32], clip, ortho }
    }
}

impl Overlay {
    /// The HUD atlas as RGBA8, sampled as data (not sRGB).
    pub fn set_atlas(&mut self, width: u32, height: u32, rgba: Vec<u8>) {
        if width == 0 || height == 0 || rgba.len() != (width * height * 4) as usize {
            return;
        }
        self.atlas = Some((width, height, rgba));
        self.atlas_dirty = true;
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty() && self.tris.is_empty() && self.hud.is_empty() && self.scores.is_empty() && (self.trails.is_empty() || self.trail_style.is_none())
    }

    /// Uploads this frame's content for the main camera; `formats`: the main pass's color and depth formats and samples.
    pub fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, formats: (wgpu::TextureFormat, wgpu::TextureFormat, u32), view_proj: Mat4, eye: Vec3, viewport: [u32; 2]) {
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
        let globals = gpu.globals(view_proj, eye, [viewport[0] as f32, viewport[1] as f32], [0.0; 4], [0.0; 4]);
        queue.write_buffer(&gpu.globals, 0, bytemuck::bytes_of(&globals));
        gpu.lines.write(device, queue, "overlay lines", bytemuck::cast_slice(&self.lines), self.lines.len());
        gpu.tris.write(device, queue, "overlay tris", bytemuck::cast_slice(&self.tris), self.tris.len());
        gpu.quads.write(device, queue, "overlay hud", bytemuck::cast_slice(&self.hud), self.hud.len());
        gpu.score_quads.write(device, queue, "overlay scores", bytemuck::cast_slice(&self.scores), self.scores.len());
        match &self.trail_style {
            Some((style, blade, good, bad)) if !self.trails.is_empty() => {
                gpu.trails.write(device, queue, "overlay trails", bytemuck::cast_slice(&self.trails), self.trails.len());
                let u = TrailUniforms { blade: *blade, good: *good, bad: *bad, params: [style.kind as f32, self.trail_split as f32, style.cover, if style.tip { 1.0 } else { 0.0 }] };
                queue.write_buffer(&gpu.trail_uniforms, 0, bytemuck::bytes_of(&u));
            }
            _ => gpu.trails.count = 0,
        }
    }

    /// Draws the frame's content into the main pass, after its last segment.
    pub fn encode<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let (true, Some(gpu)) = (self.active, &self.gpu) else { return };
        pass.set_bind_group(0, &gpu.group, &[]);
        if gpu.tris.count > 0 {
            let opaque = self.tris.iter().all(|v| v.color[3] >= 1.0);
            pass.set_pipeline(if opaque { &gpu.tri_opaque } else { &gpu.tri_blend });
            pass.set_vertex_buffer(0, gpu.tris.buffer.as_ref().unwrap().slice(..));
            pass.draw(0..gpu.tris.count, 0..1);
        }
        self.draw_trails(pass, gpu);
        if gpu.lines.count > 0 {
            pass.set_pipeline(&gpu.line_pipeline);
            pass.set_vertex_buffer(0, gpu.lines.buffer.as_ref().unwrap().slice(..));
            pass.draw(0..gpu.lines.count, 0..1);
        }
        if gpu.score_quads.count > 0 {
            pass.set_pipeline(&gpu.quad_pipeline);
            pass.set_vertex_buffer(0, gpu.score_quads.buffer.as_ref().unwrap().slice(..));
            pass.draw(0..6, 0..gpu.score_quads.count);
        }
        if gpu.quads.count > 0 {
            pass.set_pipeline(&gpu.quad_pipeline);
            pass.set_vertex_buffer(0, gpu.quads.buffer.as_ref().unwrap().slice(..));
            pass.draw(0..6, 0..gpu.quads.count);
        }
    }

    /// Side view `index`'s camera for the styled trails, written before that view's pass; `backward`: its orthographic
    /// view direction.
    pub fn prepare_side(&self, queue: &wgpu::Queue, index: usize, view_proj: Mat4, eye: Vec3, backward: Vec3, viewport: [u32; 2]) {
        let (true, Some(gpu)) = (self.active, &self.gpu) else { return };
        let Some(buffer) = gpu.side_globals.get(index) else { return };
        let globals = gpu.globals(view_proj, eye, [viewport[0] as f32, viewport[1] as f32], [0.0; 4], backward.extend(1.0).to_array());
        queue.write_buffer(buffer, 0, bytemuck::bytes_of(&globals));
    }

    /// The floor mirror's camera, for the texts the game's mirror reflects: TextMesh Pro texts on the UI layer, which
    /// the High preset's culling mask holds (the flying scores' texts, not their sprites, and the HUD's).
    pub fn prepare_mirror(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, view_proj: Mat4, eye: Vec3, size: u32, clip: [f32; 4]) {
        let (true, Some(gpu)) = (self.active, self.gpu.as_mut()) else { return };
        let globals = gpu.globals(view_proj, eye, [size as f32, size as f32], clip, [0.0; 4]);
        queue.write_buffer(&gpu.mirror_globals, 0, bytemuck::bytes_of(&globals));
        let texts: Vec<HudQuad> = self.scores.iter().filter(|q| q.origin[3] != 4.0).copied().collect();
        gpu.mirror_scores.write(device, queue, "overlay mirror scores", bytemuck::cast_slice(&texts), texts.len());
        self.mirror = gpu.mirror_scores.count > 0 || gpu.quads.count > 0;
    }

    /// The reflected texts into the mirror pass, after its last segment.
    pub fn encode_mirror<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let (true, true, Some(gpu)) = (self.active, self.mirror, &self.gpu) else { return };
        pass.set_bind_group(0, &gpu.mirror_group, &[]);
        pass.set_pipeline(&gpu.quad_pipeline);
        for g in [&gpu.mirror_scores, &gpu.quads] {
            if g.count > 0 {
                pass.set_vertex_buffer(0, g.buffer.as_ref().unwrap().slice(..));
                pass.draw(0..6, 0..g.count);
            }
        }
    }

    /// The styled trails into side view `index`'s pass (the HUD, scores and gizmos stay the main view's).
    pub fn encode_side_trails<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, index: usize) {
        let (true, Some(gpu)) = (self.active, &self.gpu) else { return };
        let Some(group) = gpu.side_groups.get(index) else { return };
        pass.set_bind_group(0, group, &[]);
        self.draw_trails(pass, gpu);
    }

    fn draw_trails<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, gpu: &'a Gpu) {
        if gpu.trails.count == 0 {
            return;
        }
        pass.set_pipeline(&gpu.trail_pipeline);
        pass.set_bind_group(1, &gpu.trail_group, &[]);
        let buffer = gpu.trails.buffer.as_ref().unwrap();
        let split = (self.trail_split as u32).min(gpu.trails.count);
        let stride = std::mem::size_of::<TrailVertex>() as u64;
        let (main, tip) = self.trail_style.as_ref().map_or((true, false), |(s, ..)| (s.kind <= 3, s.tip));
        // the left strip as instance 0, the right as 1; the tip trail as 2 / 3
        for (draw, base) in [(main, 0u32), (tip, 2u32)] {
            if !draw {
                continue;
            }
            if split > 0 {
                pass.set_vertex_buffer(0, buffer.slice(..split as u64 * stride));
                pass.draw(0..split, base..base + 1);
            }
            if gpu.trails.count > split {
                pass.set_vertex_buffer(0, buffer.slice(split as u64 * stride..gpu.trails.count as u64 * stride));
                pass.draw(0..gpu.trails.count - split, base + 1..base + 2);
            }
        }
    }
}

impl Gpu {
    fn new(device: &wgpu::Device, formats: (wgpu::TextureFormat, wgpu::TextureFormat, u32)) -> Gpu {
        let (color_format, depth_format, samples) = formats;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("overlay"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("overlay"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let trail_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("overlay trails"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let uniform = |label: &str, size: usize| device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: size as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let globals = uniform("overlay globals", std::mem::size_of::<Globals>());
        let trail_uniforms = uniform("overlay trail uniforms", std::mem::size_of::<TrailUniforms>());
        let trail_group = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("overlay trails"), layout: &trail_layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: trail_uniforms.as_entire_binding() }] });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("overlay atlas"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        let (atlas_view, atlas_size) = atlas_texture(device, None, 1, 1);
        let group = bind_group(device, &layout, &globals, &atlas_view, &sampler);
        let side_globals: Vec<wgpu::Buffer> = (0..crate::side_views::VIEW_COUNT).map(|_| uniform("overlay side globals", std::mem::size_of::<Globals>())).collect();
        let side_groups = side_globals.iter().map(|b| bind_group(device, &layout, b, &atlas_view, &sampler)).collect();
        let mirror_globals = uniform("overlay mirror globals", std::mem::size_of::<Globals>());
        let mirror_group = bind_group(device, &layout, &mirror_globals, &atlas_view, &sampler);
        let pipeline_layout =device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("overlay"), bind_group_layouts: &[Some(&layout)], ..Default::default() });
        let trail_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("overlay trails"), bind_group_layouts: &[Some(&layout), Some(&trail_layout)], ..Default::default() });
        // over the scene: color by alpha, the bloom mask cleared under it
        let over = wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::SrcAlpha, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
        };
        // three.js AdditiveBlending (SrcAlpha, One), the bloom mask kept
        let additive = wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::SrcAlpha, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
        };
        let depth = |write: bool| wgpu::DepthStencilState {
            format: depth_format,
            depth_write_enabled: Some(write),
            // reversed Z
            depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        };
        let attrs = |list: &'static [wgpu::VertexAttribute], stride: usize, step: wgpu::VertexStepMode| wgpu::VertexBufferLayout { array_stride: stride as u64, step_mode: step, attributes: list };
        const LINE_ATTRS: [wgpu::VertexAttribute; 2] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4];
        const TRI_ATTRS: [wgpu::VertexAttribute; 3] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4];
        const QUAD_ATTRS: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4];
        const TRAIL_ATTRS: [wgpu::VertexAttribute; 3] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4, 2 => Float32x2];
        let make = |label: &str, layout: &wgpu::PipelineLayout, vs: &str, fs: &str, buffer: wgpu::VertexBufferLayout, topology: wgpu::PrimitiveTopology, blend: wgpu::BlendState, depth_write: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState { module: &module, entry_point: Some(vs), compilation_options: Default::default(), buffers: &[Some(buffer)] },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format: color_format, blend: Some(blend), write_mask: wgpu::ColorWrites::ALL })],
                }),
                primitive: wgpu::PrimitiveState { topology, cull_mode: None, ..Default::default() },
                depth_stencil: Some(depth(depth_write)),
                multisample: wgpu::MultisampleState { count: samples, ..Default::default() },
                multiview_mask: None,
                cache: None,
            })
        };
        let line_pipeline = make("overlay lines", &pipeline_layout, "vs_line", "fs_line", attrs(&LINE_ATTRS, 28, wgpu::VertexStepMode::Vertex), wgpu::PrimitiveTopology::LineList, over, false);
        let tri_opaque = make("overlay tris", &pipeline_layout, "vs_tri", "fs_tri", attrs(&TRI_ATTRS, 40, wgpu::VertexStepMode::Vertex), wgpu::PrimitiveTopology::TriangleList, over, true);
        let tri_blend = make("overlay tris blended", &pipeline_layout, "vs_tri", "fs_tri", attrs(&TRI_ATTRS, 40, wgpu::VertexStepMode::Vertex), wgpu::PrimitiveTopology::TriangleList, over, false);
        let quad_pipeline = make("overlay hud", &pipeline_layout, "vs_quad", "fs_quad", attrs(&QUAD_ATTRS, std::mem::size_of::<HudQuad>(), wgpu::VertexStepMode::Instance), wgpu::PrimitiveTopology::TriangleList, over, false);
        let trail_pipeline = make("overlay trails", &trail_pipeline_layout, "vs_trail", "fs_trail", attrs(&TRAIL_ATTRS, std::mem::size_of::<TrailVertex>(), wgpu::VertexStepMode::Vertex), wgpu::PrimitiveTopology::TriangleList, additive, false);
        Gpu {
            globals,
            group,
            side_globals,
            side_groups,
            mirror_globals,
            mirror_group,
            layout,
            sampler,
            atlas_view,
            atlas_size,
            line_pipeline,
            tri_opaque,
            tri_blend,
            quad_pipeline,
            trail_pipeline,
            trail_uniforms,
            trail_group,
            lines: Grow::default(),
            tris: Grow::default(),
            quads: Grow::default(),
            score_quads: Grow::default(),
            mirror_scores: Grow::default(),
            trails: Grow::default(),
            formats,
        }
    }

    fn set_atlas(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, w: u32, h: u32, rgba: &[u8]) {
        let (view, size) = atlas_texture(device, Some((queue, rgba)), w, h);
        self.atlas_view = view;
        self.atlas_size = size;
        self.group = bind_group(device, &self.layout, &self.globals, &self.atlas_view, &self.sampler);
        self.side_groups = self.side_globals.iter().map(|b| bind_group(device, &self.layout, b, &self.atlas_view, &self.sampler)).collect();
        self.mirror_group = bind_group(device, &self.layout, &self.mirror_globals, &self.atlas_view, &self.sampler);
    }
}

fn atlas_texture(device: &wgpu::Device, data: Option<(&wgpu::Queue, &[u8])>, w: u32, h: u32) -> (wgpu::TextureView, (u32, u32)) {
    let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("overlay atlas"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    if let Some((queue, rgba)) = data {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
            size,
        );
    }
    (texture.create_view(&wgpu::TextureViewDescriptor::default()), (w, h))
}

fn bind_group(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, globals: &wgpu::Buffer, atlas: &wgpu::TextureView, sampler: &wgpu::Sampler) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("overlay"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(atlas) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(sampler) },
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: u32 = 64;

    /// The HUD quads drawn alone into a SIZE x SIZE main-pass-like target (scene format, 4x MSAA, reversed-Z depth),
    /// clip space = world; the resolved pixels, rows top first.
    fn draw(device: &wgpu::Device, queue: &wgpu::Queue, atlas: (u32, u32, Vec<u8>), quads: Vec<HudQuad>) -> Vec<[u8; 4]> {
        let samples = 4;
        let formats = (crate::renderer::SCENE_FORMAT, wgpu::TextureFormat::Depth32Float, samples);
        let mut overlay = Overlay::default();
        overlay.set_atlas(atlas.0, atlas.1, atlas.2);
        overlay.hud = quads;
        overlay.prepare(device, queue, formats, Mat4::IDENTITY, Vec3::ZERO, [SIZE, SIZE]);
        let texture = |label, format, samples, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: SIZE, height: SIZE, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let msaa = texture("msaa", formats.0, samples, wgpu::TextureUsages::RENDER_ATTACHMENT).create_view(&Default::default());
        let resolved = texture("resolved", formats.0, 1, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
        let resolved_view = resolved.create_view(&Default::default());
        let depth = texture("depth", formats.1, samples, wgpu::TextureUsages::RENDER_ATTACHMENT).create_view(&Default::default());
        let row = SIZE * 4;
        let buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("readback"), size: (row * SIZE) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut enc = device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("overlay test"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &msaa,
                    depth_slice: None,
                    resolve_target: Some(&resolved_view),
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Discard },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &depth, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }), stencil_ops: None }),
                ..Default::default()
            });
            overlay.encode(&mut pass);
        }
        enc.copy_texture_to_buffer(resolved.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(SIZE) } }, resolved.size());
        queue.submit(Some(enc.finish()));
        let slice = buf.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        let data = slice.get_mapped_range().expect("mapped");
        data.chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]]).collect()
    }

    /// A white quad from clip (x0, y0) (top-left) to (x1, y1) sampling the atlas texel rectangle `rect` of a 12 x 12
    /// atlas: `kind` 0 = an MSDF glyph, 4 = an RGBA sprite.
    fn quad(x0: f32, y0: f32, x1: f32, y1: f32, kind: f32, rect: [f32; 4]) -> HudQuad {
        HudQuad {
            origin: [x0, y0, 0.5, kind],
            u: [x1 - x0, 0.0, 0.0, 1.0],
            v: [0.0, y1 - y0, 0.0, 0.0],
            uv: rect.map(|t| t / 12.0),
            color: [1.0, 1.0, 1.0, 1.0],
            color2: [0.0; 4],
            params: [0.0; 4],
        }
    }

    /// A 12 x 12 atlas: the 4 x 4 rectangle (4..8, 4..8) filled with `inner`, every texel around it with `outer`.
    fn atlas(inner: [u8; 4], outer: [u8; 4]) -> (u32, u32, Vec<u8>) {
        let px = (0..144).flat_map(|i| if (4..8).contains(&(i % 12)) && (4..8).contains(&(i / 12)) { inner } else { outer }).collect();
        (12, 12, px)
    }

    /// A quad samples its own atlas rectangle only: the atlas holds its parts edge to edge, and at a quad's edges the
    /// MSAA samples and derivative helpers interpolate a uv past the rectangle, where bilinear filtering would read the
    /// neighbour. The neighbours here decode as the opposite (an "inside" MSDF ring around an "outside" cell; an opaque
    /// ring around a transparent sprite) at fractional pixel edges: nothing of the ring may show.
    #[test]
    fn quads_sample_their_own_atlas_rectangle() {
        let Ok(gpu) = pollster::block_on(crate::Gpu::with_limits(crate::gpu::instance(), None, crate::gpu::LimitsChoice::SpecDefault)) else {
            eprintln!("no adapter: skipped");
            return;
        };
        let (device, queue) = (&gpu.device, &gpu.queue);
        let rect = [4.0, 4.0, 8.0, 8.0];
        // several placements: edges at different pixel fractions (a 4-texel quad over ~10.3 pixels)
        let placements: Vec<(f32, f32)> = (0..6).map(|k| (-0.83 + k as f32 * 0.29, 0.79 - k as f32 * 0.27)).collect();
        let quads = |kind: f32, rect: [f32; 4]| placements.iter().map(|&(x, y)| quad(x, y, x + 0.3217, y - 0.3217, kind, rect)).collect::<Vec<_>>();
        let lit = |px: &[[u8; 4]]| px.iter().filter(|p| p[0] > 0).count();
        // MSDF: the cell all "outside" (median 1), the ring "inside" (0, the atlas's empty texels)
        let msdf = draw(device, queue, atlas([255; 4], [0, 0, 0, 0]), quads(0.0, rect));
        assert_eq!(lit(&msdf), 0, "MSDF glyph: pixels lit by the ring around its cell");
        // sprite: transparent, the ring opaque white (the font's texels next to the MissedNote sprite)
        let sprite = draw(device, queue, atlas([0, 0, 0, 0], [255; 4]), quads(4.0, rect));
        assert_eq!(lit(&sprite), 0, "sprite: pixels lit by the ring around its rectangle");
        // the control: a cell all "inside" draws (6 quads of 10.3² pixels, 11-12 pixel columns / rows touched each)
        let control = draw(device, queue, atlas([0, 0, 0, 255], [255; 4]), quads(0.0, rect));
        let n = lit(&control);
        assert!((6 * 100..=6 * 144).contains(&n), "the inside cells drew {n} pixels");
    }
}
