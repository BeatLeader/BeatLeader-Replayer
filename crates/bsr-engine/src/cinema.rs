//! Cinema / BeatSaberTheater's video screen.
//!
//! The mod (github.com/BeatSaberTheater/BeatSaberTheater, GPL-3.0, the successor of Kevga/BeatSaberCinema) plays a
//! video, usually a YouTube one, on a curved screen in the environment. The surface below and its constants are ported
//! from its Screen/CurvedSurface.cs and Screen/ScreenManager.cs, the vignette and colour correction from its VideoShader.
//!
//! The page plays the video and draws each frame into [`Cinema::video_texture`] (or a still before the first frame).
//! VideoShader draws in queue 3000, before ScreenDisplacementHD's GrabPass, so the note-cut ring and the wall cores
//! refract the screens. The black body behind a non-transparent screen shows only at full brightness (FadeHandlerUpdate).
//! A screen at brightness 0 draws nothing.
//! - Glow: CustomBloomPrePass draws the screen with its material's own values (DrawMeshNow ignores the property block),
//!   Kawase-double-blurs it and adds it onto _BloomPrePassTexture; only for a lone screen, not in the mirror.
//! - Light: LightManager's DirectionalLight on the mod's screen, coloured by the video's read-back mean colour.
//! - Chroma's copies of "CinemaScreen" and the config's additionalScreens draw as the screen at their own poses, each
//!   with its own automatic curvature.

use glam::{Mat4, Quat, Vec3};

// CurvedSurface (degrees, segments)
const MIN_CURVATURE: f32 = 0.0001;
const SUBSURFACE_COUNT_DEFAULT: u32 = 32;
const SUBSURFACE_COUNT_MAX: u32 = 512;
const UNIFORM_SLOT: u64 = 256;
/// The mod's MAX_BRIGHTNESS at fade 1, within float noise: the body shows from it.
const BODY_BRIGHTNESS: f32 = 0.92 - 1e-4;
/// Chroma's `duplicate` has no cap of its own: copies past this are not drawn.
pub const MAX_COPIES: usize = 64;
/// The mod's screen, its additionalScreens and Chroma's copies.
pub const MAX_SCREENS: usize = 512;
/// CreateScreenBody's body offset in its screen's frame (SetPlacement moves only the first screen's).
const NEW_BODY_Z: f32 = 0.4;
/// CurvedSurface.Update regenerates the mesh when the distance from the origin (an automatic curvature's radius) moved
/// this much.
const DISTANCE_STEP: f32 = 0.01;
/// The mod's intended glow; Theater 0.3.0 on Beat Saber 1.44.1 shows none, for a cause not established (false would
/// match those captures).
const GLOW: bool = true;
/// CustomBloomPrePass.BLOOM_BOOST_BASE_FACTOR and GetBloomBoost's attenuation threshold.
const GLOW_BASE: f64 = 0.045;
const GLOW_THRESHOLD: f32 = 0.3;
/// KawaseBlurRendererSO.GetBlurKernel: Kernel127 (the first blur) and Kernel35 (the second, added at alpha 0.5).
const KERNEL127: [i32; 10] = [0, 1, 2, 3, 4, 5, 7, 8, 9, 10];
const KERNEL35: [i32; 5] = [0, 1, 2, 2, 3];
const GLOW_SECOND_ALPHA: f32 = 0.5;

/// The main view's bloom pre-pass for the glow: its widened clip-from-world, the camera (fov_y in degrees) and the
/// pre-pass texture's size and format.
#[derive(Clone, Copy, Debug)]
pub struct GlowView {
    pub view_proj: Mat4,
    pub eye: Vec3,
    pub forward: Vec3,
    pub fov_y: f32,
    pub size: u32,
    pub format: wgpu::TextureFormat,
}

/// CustomBloomPrePass.GetBloomBoost: 0.045 / sqrt(sqrt(area) / distance) x sqrt(BloomIntensity), divided by the
/// off-centre attenuation max(0.3, angle / (fov / 2)) + 0.7, x fov / 100.
pub fn glow_boost(size: (f32, f32), center: Vec3, eye: Vec3, forward: Vec3, fov_y: f32, intensity: f32) -> f32 {
    let to = center - eye;
    let area = (size.0 * size.1) as f64;
    let mut boost = (GLOW_BASE / (area.sqrt() / to.length() as f64).sqrt()) as f32;
    boost *= (intensity as f64).sqrt() as f32;
    // Vector3.Angle: 0 for a zero vector
    let den = (to.length_squared() as f64 * forward.length_squared() as f64).sqrt();
    let angle = if den < 1e-15 { 0.0 } else { ((to.dot(forward) as f64 / den).clamp(-1.0, 1.0).acos().to_degrees()) as f32 };
    let attenuation = (angle / (fov_y / 2.0)).max(GLOW_THRESHOLD);
    boost /= attenuation + (1.0 - GLOW_THRESHOLD);
    boost * fov_y / 100.0
}

/// The screen light's direction toward the light: LightManager set its world euler to (pitch, 180, 0) while the screen
/// had the menu placement's identity rotation; it then turns with the screen.
pub fn light_direction(model: Mat4, pitch: f32) -> Vec3 {
    let (_, rot, _) = model.to_scale_rotation_translation();
    -(rot * bsr_game::umath::euler_deg(pitch, 180.0, 0.0) * Vec3::Z).normalize()
}

/// One Kawase pass (shaders/cinema.wgsl `Kawase`): the source's texel size and the offset, _Boost, _AdditiveAlpha.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct KawaseParams {
    texel: [f32; 4],
    p: [f32; 4],
}

const K_BLUR: u8 = 0;
const K_GAMMA: u8 = 1;
const K_GAMMA_ADD: u8 = 2;
const K_BLIT_ADD: u8 = 3;
// The glow's targets: the screen's buffer, the half-size ping-pong A / B, the first blur T, the result O.
const G_SRC: usize = 0;
const G_A: usize = 1;
const G_B: usize = 2;
const G_T: usize = 3;
const G_O: usize = 4;

/// One Kawase blur over `kernel`'s offsets, ping-ponging A / B, its last pass (`last_kind`) into `target`.
fn blur_chain(plan: &mut Vec<(u8, usize, usize, f32, u8)>, mut from: usize, kernel: &[i32], target: usize, last_kind: u8, boost: u8) {
    for (i, &k) in kernel.iter().enumerate() {
        let last = i + 1 == kernel.len();
        let to = if last { target } else if from == G_A { G_B } else { G_A };
        plan.push((if last { last_kind } else { K_BLUR }, from, to, k as f32 + 0.5, boost));
        from = to;
    }
}

/// CustomBloomPrePass.DoubleBlur as KawaseBlurRendererSO.Blur runs it, then the BlitAdd onto the published texture
/// (`usize::MAX`): per pass (kind, source, target, kernel offset, boost: 0 none / 1 boost0 / 2 boost1). The shared
/// start of Kernel127 and Kernel35 blurs once into T; T then blurs over Kernel127's rest into O and over Kernel35's
/// rest added onto O.
fn glow_plan() -> Vec<(u8, usize, usize, f32, u8)> {
    let shared = KERNEL127.iter().zip(KERNEL35.iter()).take_while(|(a, b)| a == b).count();
    let mut plan = Vec::new();
    blur_chain(&mut plan, G_SRC, &KERNEL127[..shared], G_T, K_GAMMA, 0);
    blur_chain(&mut plan, G_T, &KERNEL127[shared..], G_O, K_GAMMA, 1);
    blur_chain(&mut plan, G_T, &KERNEL35[shared..], G_O, K_GAMMA_ADD, 2);
    plan.push((K_BLIT_ADD, G_O, usize::MAX, 0.0, 0));
    plan
}

/// The glow's GPU state for one pre-pass size and format; uniform slot 0 is the screen's, then one per pass.
struct Glow {
    format: wgpu::TextureFormat,
    size: u32,
    screen_pipeline: wgpu::RenderPipeline,
    pipelines: [wgpu::RenderPipeline; 4],
    uniforms: wgpu::Buffer,
    screen_group: wgpu::BindGroup,
    targets: Vec<wgpu::TextureView>,
    /// Per pass: (kind, its group, target index or usize::MAX: the published texture).
    passes: Vec<(u8, wgpu::BindGroup, usize)>,
}

/// One CinemaScreen GameObject this frame: the mod's screen first, then Chroma's duplicates (moved by Heck's tracks).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenCopy {
    pub model: Mat4,
    pub active: bool,
}

/// A screen as drawn, with the distances from the origin its surface and its body's are made for.
#[derive(Clone, Copy, Debug)]
struct Placed {
    model: Mat4,
    body: Mat4,
    dist: f32,
    body_dist: f32,
    active: bool,
}

/// The main screen as the page placed it.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub position: Vec3,
    /// Unity eulerAngles in degrees.
    pub rotation: Vec3,
    pub width: f32,
    pub height: f32,
    /// screenCurvature in degrees (None: automatic, an arc around the origin through the screen).
    pub curvature: Option<f32>,
    pub subsurfaces: Option<u32>,
    pub curve_y: bool,
    /// Elliptical, radius, softness.
    pub vignette: (bool, f32, f32),
    /// The black body behind the screen (transparency off).
    pub body: bool,
    /// colorCorrection as ScreenManager clamps it: brightness, contrast, saturation, hue (degrees), exposure, gamma.
    pub cc: Option<[f32; 6]>,
    /// The config's additionalScreens: world position, world euler angles (degrees), local scale.
    pub additional: Vec<[Vec3; 3]>,
    /// CustomBloomPrePass.BloomIntensity, 0..2.
    pub bloom: f32,
    /// The environment's screen light: intensity and the world euler x (degrees) set at the menu placement.
    pub light: (f32, f32),
}

/// The screen's light in one of LightManager's directional-light slots; `color` is (color x intensity).linear.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TheaterLight {
    pub direction: Vec3,
    pub color: [f32; 3],
    pub position: Vec3,
    pub radius: f32,
}

/// LightManager.LIGHT_RADIUS and INITIAL_DOWNSCALING_SIZE.
const LIGHT_RADIUS: f32 = 250.0;
const LIGHT_DOWNSCALE: u32 = 128;

/// The light's downscale chain (sRGB targets, as ARGB32 RenderTextures in a linear project) and its readback.
struct LightGpu {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    levels: Vec<wgpu::TextureView>,
    /// Level k's group reads level k - 1 (level 0 reads the picture).
    groups: Vec<Option<wgpu::BindGroup>>,
    readback: wgpu::Buffer,
    /// 0 idle, 1 mapping, 2 mapped.
    state: std::sync::Arc<std::sync::atomic::AtomicU8>,
}

/// One CurvedSurface: its triangles' vertices (position, uv), the arc in radians and its radius.
struct Surface {
    vertices: Vec<[f32; 5]>,
    #[cfg_attr(not(test), allow(dead_code))]
    arc: f32,
    #[cfg_attr(not(test), allow(dead_code))]
    radius: f32,
}

/// CurvedSurface.Initialize + UpdateRadius + CreateSurface for a surface at `distance` from the origin.
fn surface(width: f32, height: f32, distance: f32, curvature: Option<f32>, subsurfaces: Option<u32>, curve_y: bool) -> Surface {
    let fixed = curvature.map(|c| c.clamp(MIN_CURVATURE, 360.0));
    let n = subsurfaces.unwrap_or(SUBSURFACE_COUNT_DEFAULT).clamp(1, SUBSURFACE_COUNT_MAX) as usize;
    let length = if curve_y { height } else { width };
    let (radius, degrees) = match fixed {
        // circle fraction = 360 / curvature; radius = fraction / 2π · length
        Some(c) => ((360.0 / c) / (2.0 * std::f32::consts::PI) * length, c),
        None => (distance, 360.0 / (2.0 * std::f32::consts::PI * distance / length)),
    };
    let arc = degrees.to_radians();
    let pair = |i: usize| -> ([f32; 5], [f32; 5]) {
        let seg = i as f32 / n as f32;
        let theta = -0.5 + seg;
        let z = (theta * arc).cos() * radius - radius;
        // (vertices[i], vertices[i + n + 1])
        if curve_y {
            let x = width / 2.0;
            let y = (theta * arc).sin() * radius;
            ([-x, y, z, 0.0, seg], [x, y, z, 1.0, seg])
        } else {
            let x = (theta * arc).sin() * radius;
            let y = height / 2.0;
            ([x, y, z, seg, 1.0], [x, -y, z, seg, 0.0])
        }
    };
    let mut vertices = Vec::with_capacity(n * 6);
    for i in 0..n {
        let (a0, b0) = pair(i);
        let (a1, b1) = pair(i + 1);
        // ConnectVertices: (i, i + 1, i + n + 1), (i + 1, i + n + 2, i + n + 1)
        vertices.extend_from_slice(&[a0, a1, b0, a1, b1, b0]);
    }
    Surface { vertices, arc, radius }
}

fn screen_model(position: Vec3, rotation: Vec3) -> Mat4 {
    Mat4::from_rotation_translation(bsr_game::umath::euler_deg(rotation.x, rotation.y, rotation.z), position)
}

/// ScreenManager.SetPlacement's body at local z = max(0.05, distance / 250), scale 1.01, and its distance.
fn body_model(screen: &Screen) -> (Mat4, f32) {
    let d = (screen.position.length() / 250.0).max(0.05);
    let rot: Quat = bsr_game::umath::euler_deg(screen.rotation.x, screen.rotation.y, screen.rotation.z);
    let pos = screen.position + rot * Vec3::new(0.0, 0.0, d);
    (Mat4::from_scale_rotation_translation(Vec3::splat(1.01), rot, pos), pos.length())
}

/// The screen colour's linear scale: the mod sets `brightness` through Material.color, which a linear-space project
/// linearizes (a full-white pixel over black stores 0.92 encoded).
fn color_scale(brightness: f32) -> f32 {
    crate::env::srgb_to_linear(brightness.clamp(0.0, 1.0))
}

struct Gpu {
    samples: u32,
    depth_format: wgpu::TextureFormat,
    body_pipeline: wgpu::RenderPipeline,
    screen_pipeline: wgpu::RenderPipeline,
    video_layout: wgpu::BindGroupLayout,
    video_sampler: wgpu::Sampler,
    fog_layout: wgpu::BindGroupLayout,
    fog_sampler: wgpu::Sampler,
    layout: wgpu::BindGroupLayout,
    uniforms: wgpu::Buffer,
    group: wgpu::BindGroup,
    slots: u64,
    /// Each side view writes these before its own submit.
    side_uniforms: wgpu::Buffer,
    side_group: wgpu::BindGroup,
    side_slots: u64,
}

impl Gpu {
    /// A uniform buffer of `slots` slots and its group (a dynamic offset per draw).
    fn uniforms(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, slots: u64) -> (wgpu::Buffer, wgpu::BindGroup) {
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor { label: Some("cinema uniforms"), size: slots * UNIFORM_SLOT, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cinema"),
            layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &uniforms, offset: 0, size: wgpu::BufferSize::new(UNIFORM_SIZE) }) }],
        });
        (uniforms, group)
    }

    fn grow(&mut self, device: &wgpu::Device, slots: u64) {
        let (uniforms, group) = Gpu::uniforms(device, &self.layout, slots);
        self.uniforms = uniforms;
        self.group = group;
        self.slots = slots;
    }

    fn grow_side(&mut self, device: &wgpu::Device, slots: u64) {
        let (uniforms, group) = Gpu::uniforms(device, &self.layout, slots);
        self.side_uniforms = uniforms;
        self.side_group = group;
        self.side_slots = slots;
    }
}

/// The body's fog group and the bloom pre-pass texture it binds.
struct FogGroup {
    view: wgpu::TextureView,
    group: wgpu::BindGroup,
}

/// The main view's fog for the body (OpaqueNeonLight's): the bloom pre-pass's published texture, BloomFog's params,
/// the frame's fog_tex and the camera position.
pub struct BodyFog<'a> {
    pub texture: &'a wgpu::TextureView,
    pub params: [f32; 4],
    pub fog_tex: [f32; 4],
    pub eye: Vec3,
}

/// A picture the screens are drawn from: the video's frame or its still.
struct VideoTexture {
    size: (u32, u32),
    texture: wgpu::Texture,
    group: wgpu::BindGroup,
}

// Uniform slots per drawn screen: the main view's screen and body, then the mirror's; the side views' own buffer has
// SIDE_SLOTS per screen (screen, body).
const SLOT_SCREEN: usize = 0;
const SLOT_BODY: usize = 1;
const SLOT_MIRROR_SCREEN: usize = 2;
const SLOT_MIRROR_BODY: usize = 3;
const SLOTS: u64 = 4;
const SIDE_SLOTS: u64 = 2;
const UNIFORM_SIZE: u64 = 176;

/// The dynamic offset of screen `k`'s uniform slot `slot` (`per` slots per screen).
fn slot_offset(k: usize, slot: usize, per: u64) -> u32 {
    ((k as u64 * per + slot as u64) * UNIFORM_SLOT) as u32
}

/// One uniform slot: clip from the mesh, the vignette (+ k), the colour correction (or the body's fog), the model.
fn slot_bytes(bytes: &mut [u8], slot: usize, mvp: Mat4, vig: [f32; 4], cc: ([f32; 4], [f32; 4]), model: Mat4) {
    let o = slot * UNIFORM_SLOT as usize;
    bytes[o..o + 64].copy_from_slice(bytemuck::bytes_of(&mvp.to_cols_array()));
    bytes[o + 64..o + 80].copy_from_slice(bytemuck::bytes_of(&vig));
    bytes[o + 80..o + 96].copy_from_slice(bytemuck::bytes_of(&cc.0));
    bytes[o + 96..o + 112].copy_from_slice(bytemuck::bytes_of(&cc.1));
    bytes[o + 112..o + 176].copy_from_slice(bytemuck::bytes_of(&model.to_cols_array()));
}

struct Mesh {
    buffer: wgpu::Buffer,
    /// Per drawn screen: (first vertex, count) of the screen and of the body.
    ranges: Vec<((u32, u32), Option<(u32, u32)>)>,
    /// The distances each screen's surfaces were made for (screen, body).
    built: Vec<(f32, f32)>,
}

/// One drawn screen's uniforms as prepared, for the side views.
#[derive(Clone, Copy)]
struct Prepared {
    model: Mat4,
    body: Mat4,
    vig: [f32; 4],
    cc: ([f32; 4], [f32; 4]),
}

#[derive(Default)]
pub struct Cinema {
    screen: Option<Screen>,
    /// Chroma's copies this frame (empty: the screen alone at its placement).
    copies: Vec<ScreenCopy>,
    /// The mod's screen colour: MAX_BRIGHTNESS x its fades.
    pub brightness: f32,
    gpu: Option<Gpu>,
    mesh: Option<Mesh>,
    mesh_dirty: bool,
    /// This frame draws the screens.
    on: bool,
    /// Per placed screen this frame: active.
    drawn: Vec<bool>,
    prepared: Vec<Prepared>,
    mirror_on: bool,
    video: Option<VideoTexture>,
    /// The video texture holds a frame of the current source.
    pub video_ready: bool,
    fog: Option<FogGroup>,
    /// The video's thumbnail, cropped by the page to the screen's aspect.
    still: Option<VideoTexture>,
    pub still_ready: bool,
    /// The screens are drawn from the still.
    still_on: bool,
    glow: Option<Glow>,
    glow_on: bool,
    light_gpu: Option<LightGpu>,
    /// The video's last read-back mean colour (sRGB bytes).
    light_rgb: Option<[u8; 3]>,
    light: Option<TheaterLight>,
    /// A new video frame since the last prepare.
    new_frame: bool,
}

/// A fragment-stage texture and filtering sampler binding pair.
fn texture_sampler_entries(texture: u32, sampler: u32) -> [wgpu::BindGroupLayoutEntry; 2] {
    [
        wgpu::BindGroupLayoutEntry {
            binding: texture,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        },
        wgpu::BindGroupLayoutEntry { binding: sampler, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
    ]
}

/// A bind group of a texture view and a sampler at bindings `at.0` / `at.1`.
fn texture_sampler_group(device: &wgpu::Device, label: &str, layout: &wgpu::BindGroupLayout, at: (u32, u32), view: &wgpu::TextureView, sampler: &wgpu::Sampler) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[wgpu::BindGroupEntry { binding: at.0, resource: wgpu::BindingResource::TextureView(view) }, wgpu::BindGroupEntry { binding: at.1, resource: wgpu::BindingResource::Sampler(sampler) }],
    })
}

/// The screens' vertices: position, uv.
const SCREEN_ATTRS: [wgpu::VertexAttribute; 2] = [wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 }, wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 12, shader_location: 1 }];
const SCREEN_LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout { array_stride: 20, step_mode: wgpu::VertexStepMode::Vertex, attributes: &SCREEN_ATTRS };

impl Cinema {
    /// The main screen (None: off).
    pub fn set_screen(&mut self, screen: Option<Screen>) {
        if self.screen != screen {
            self.screen = screen;
            self.mesh_dirty = true;
        }
    }

    pub fn screen(&self) -> Option<&Screen> {
        self.screen.as_ref()
    }

    /// Each CinemaScreen's world pose and active state this frame, the mod's own first; empty: the screen alone, as
    /// placed.
    pub fn set_copies(&mut self, screens: &[(bsr_game::Trs, bool)]) {
        self.copies.clear();
        self.copies.extend(screens.iter().take(MAX_COPIES).map(|(t, active)| ScreenCopy { model: Mat4::from_scale_rotation_translation(t.scale, t.rotation, t.translation), active: *active && t.is_finite() }));
    }

    /// The screens to draw in ScreenManager.ScreenGroups' order: the mod's (Chroma's copy 0, else at its placement), the
    /// config's additionalScreens (bodies at CreateScreenBody's offset), Chroma's other copies (bodies at the offset
    /// SetPlacement gave the mod's body, which Instantiate copied).
    fn placed(&self) -> Vec<Placed> {
        let Some(s) = self.screen.as_ref() else { return Vec::new() };
        let at = |model: Mat4, body_z: f32, active: bool| {
            let body = model * Mat4::from_scale_rotation_translation(Vec3::splat(1.01), Quat::IDENTITY, Vec3::new(0.0, 0.0, body_z));
            Placed { model, body, dist: model.w_axis.truncate().length(), body_dist: body.w_axis.truncate().length(), active }
        };
        let d = (s.position.length() / 250.0).max(0.05);
        let mut out = Vec::with_capacity(1 + s.additional.len() + self.copies.len().saturating_sub(1));
        match self.copies.first() {
            None => {
                let (body, body_dist) = body_model(s);
                out.push(Placed { model: screen_model(s.position, s.rotation), body, dist: s.position.length(), body_dist, active: true });
            }
            Some(c) => out.push(at(c.model, d, c.active)),
        }
        for [position, rotation, scale] in &s.additional {
            let model = Mat4::from_scale_rotation_translation(*scale, bsr_game::umath::euler_deg(rotation.x, rotation.y, rotation.z), *position);
            out.push(at(model, NEW_BODY_Z, model.is_finite()));
        }
        out.extend(self.copies.iter().skip(1).map(|c| at(c.model, d, c.active)));
        out.truncate(MAX_SCREENS);
        out
    }

    pub fn active(&self) -> bool {
        self.screen.is_some()
    }

    /// The texture the page draws the video's frame into (sRGB; its rgba8unorm view is the page's render target); None
    /// before the first prepared frame.
    pub fn video_texture(&mut self, device: &wgpu::Device, width: u32, height: u32) -> Option<&wgpu::Texture> {
        let g = self.gpu.as_ref()?;
        let size = (width.max(1), height.max(1));
        if self.video.as_ref().is_none_or(|v| v.size != size) {
            self.video = Some(Self::image_texture(device, g, "cinema video", size, &[wgpu::TextureFormat::Rgba8Unorm]));
            self.video_ready = false;
        }
        self.video.as_ref().map(|v| &v.texture)
    }

    /// The texture the page copies the video's still into (sRGB); None before the first prepared frame.
    pub fn still_texture(&mut self, device: &wgpu::Device, width: u32, height: u32) -> Option<&wgpu::Texture> {
        let g = self.gpu.as_ref()?;
        let size = (width.max(1), height.max(1));
        if self.still.as_ref().is_none_or(|v| v.size != size) {
            self.still = Some(Self::image_texture(device, g, "cinema still", size, &[]));
            self.still_ready = false;
        }
        self.still.as_ref().map(|v| &v.texture)
    }

    /// No still (a new source).
    pub fn clear_still(&mut self) {
        self.still_ready = false;
    }

    /// The screens drawn from the still (true) or from the video's frames (false).
    pub fn set_still_shown(&mut self, on: bool) {
        self.still_on = on;
    }

    /// An sRGB image texture the page writes (copyExternalImageToTexture needs RENDER_ATTACHMENT too), bound with the
    /// video's sampler.
    fn image_texture(device: &wgpu::Device, g: &Gpu, label: &str, size: (u32, u32), view_formats: &[wgpu::TextureFormat]) -> VideoTexture {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor { format: Some(wgpu::TextureFormat::Rgba8UnormSrgb), ..Default::default() });
        let group = texture_sampler_group(device, label, &g.video_layout, (1, 2), &view, &g.video_sampler);
        VideoTexture { size, texture, group }
    }

    /// No video frame (a new source).
    pub fn clear_video(&mut self) {
        self.video_ready = false;
    }

    /// The page drew a new frame of the video (VideoPlayer.frameReady: the light's readback may start).
    pub fn video_frame(&mut self) {
        self.video_ready = true;
        self.new_frame = true;
    }

    fn picture(&self) -> Option<&VideoTexture> {
        if self.still_on {
            self.still.as_ref().filter(|_| self.still_ready)
        } else {
            self.video.as_ref().filter(|_| self.video_ready)
        }
    }

    /// Before the frame's passes: the pipelines, the mesh, the uniforms of this camera and of the mirror's view, the
    /// glow and the light. False when the frame draws no screen.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, view_proj: Mat4, mirror_view_proj: Option<Mat4>, samples: u32, depth_format: wgpu::TextureFormat, fog: BodyFog, size: (u32, u32), glow: Option<GlowView>) -> bool {
        self.on = false;
        self.mirror_on = false;
        self.glow_on = false;
        self.light = None;
        if !self.active() {
            return false;
        }
        let screen = self.screen.clone().unwrap();
        let placed = self.placed();
        self.drawn = placed.iter().map(|p| p.active).collect();
        if !self.drawn.iter().any(|&a| a) {
            return false;
        }
        if self.gpu.as_ref().is_none_or(|g| g.samples != samples || g.depth_format != depth_format) {
            self.gpu = Some(Self::create_gpu(device, samples, depth_format));
            self.video = None;
            self.video_ready = false;
            self.still = None;
            self.still_ready = false;
            self.fog = None;
        }
        if self.fog.as_ref().is_none_or(|f| f.view != *fog.texture) {
            let g = self.gpu.as_ref().unwrap();
            let group = texture_sampler_group(device, "cinema body fog", &g.fog_layout, (3, 4), fog.texture, &g.fog_sampler);
            self.fog = Some(FogGroup { view: fog.texture.clone(), group });
        }
        // per screen its surface, then its body's; automatic curvatures follow the distance (CurvedSurface.Update)
        let auto = screen.curvature.is_none();
        let stale = |m: &Mesh| {
            m.built.len() != placed.len() || (auto && m.built.iter().zip(&placed).any(|(b, p)| (b.0 - p.dist).abs() >= DISTANCE_STEP || (screen.body && (b.1 - p.body_dist).abs() >= DISTANCE_STEP)))
        };
        if self.mesh_dirty || self.mesh.as_ref().is_none_or(stale) {
            let mut vertices: Vec<[f32; 5]> = Vec::new();
            let mut ranges = Vec::with_capacity(placed.len());
            for p in &placed {
                let first = vertices.len() as u32;
                vertices.extend(surface(screen.width, screen.height, p.dist, screen.curvature, screen.subsurfaces, screen.curve_y).vertices);
                let first_body = vertices.len() as u32;
                let body = screen.body.then(|| {
                    let b = surface(screen.width, screen.height, p.body_dist, screen.curvature, screen.subsurfaces, screen.curve_y);
                    vertices.extend(b.vertices.iter());
                    (first_body, b.vertices.len() as u32)
                });
                ranges.push(((first, first_body - first), body));
            }
            let bytes: &[u8] = bytemuck::cast_slice(&vertices);
            let built = placed.iter().map(|p| (p.dist, p.body_dist)).collect();
            match &mut self.mesh {
                // a moving copy's new curvature: the same size, written in place
                Some(m) if !self.mesh_dirty && m.buffer.size() == bytes.len() as u64 => {
                    queue.write_buffer(&m.buffer, 0, bytes);
                    m.ranges = ranges;
                    m.built = built;
                }
                _ => {
                    use wgpu::util::DeviceExt;
                    let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("cinema screen"), contents: bytes, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST });
                    self.mesh = Some(Mesh { buffer, ranges, built });
                }
            }
            self.mesh_dirty = false;
        }
        let (e, r, s) = screen.vignette;
        let k = color_scale(self.brightness);
        let [bri, con, sat, hue, exp, gam] = screen.cc.unwrap_or([1.0, 1.0, 1.0, 0.0, 1.0, 1.0]);
        let cc = ([exp, 1.0 / gam.max(1e-4), con, bri - 1.0], [sat, hue.to_radians().cos(), hue.to_radians().sin(), 0.0]);
        let vig = [if e { 1.0 } else { 0.0 }, r, s, k];
        let want = placed.len() as u64 * SLOTS;
        if self.gpu.as_ref().is_some_and(|g| g.slots < want) {
            self.gpu.as_mut().unwrap().grow(device, want.next_power_of_two());
        }
        let mut bytes = vec![0u8; (want * UNIFORM_SLOT) as usize];
        // fs_body: BloomFog's attenuation and offset, the fog texture's ratio; the camera, fog on; 1 / size
        let body_fog = [fog.params[0], fog.params[1], fog.fog_tex[0], fog.fog_tex[1]];
        let body_cam = ([fog.eye.x, fog.eye.y, fog.eye.z, fog.fog_tex[2]], [1.0 / size.0.max(1) as f32, 1.0 / size.1.max(1) as f32, 0.0, 0.0]);
        self.prepared.clear();
        for (i, p) in placed.iter().enumerate() {
            let base = i * SLOTS as usize;
            let (model, body) = (p.model, p.body);
            slot_bytes(&mut bytes, base + SLOT_SCREEN, view_proj * model, vig, cc, model);
            slot_bytes(&mut bytes, base + SLOT_BODY, view_proj * body, body_fog, body_cam, body);
            if let Some(mvp) = mirror_view_proj {
                slot_bytes(&mut bytes, base + SLOT_MIRROR_SCREEN, mvp * model, vig, cc, model);
                // no fog: the main view's fog buffer does not map onto the reflection
                slot_bytes(&mut bytes, base + SLOT_MIRROR_BODY, mvp * body, [0.0; 4], ([0.0; 4], [0.0; 4]), body);
            }
            self.prepared.push(Prepared { model, body, vig, cc });
        }
        self.mirror_on = mirror_view_proj.is_some();
        queue.write_buffer(&self.gpu.as_ref().unwrap().uniforms, 0, &bytes);
        self.on = true;
        // the glow: PrepareClonedScreens disables it once the mod's root holds more than one screen
        if let (Some(view), [p], true) = (glow, placed.as_slice(), GLOW) {
            if p.active && screen.bloom > 0.0 && self.shows().is_some() {
                let center = p.model.w_axis.truncate();
                let boost = glow_boost((screen.width, screen.height), center, view.eye, view.forward, view.fov_y, screen.bloom.min(2.0));
                if self.glow.as_ref().is_none_or(|g| g.format != view.format || g.size != view.size) {
                    let g = self.gpu.as_ref().unwrap();
                    self.glow = Some(Self::create_glow(device, g, view.format, view.size));
                }
                let gl = self.glow.as_ref().unwrap();
                // slot 0: the material's own values (no vignette, neutral colour correction), the screen colour k
                let mut bytes = vec![0u8; (1 + gl.passes.len()) * UNIFORM_SLOT as usize];
                slot_bytes(&mut bytes, 0, view.view_proj * p.model, [0.0, 1.0, 0.0, k], ([1.0, 1.0, 1.0, 0.0], [1.0, 1.0, 0.0, 0.0]), p.model);
                for (i, (kind, from, _, offset, which)) in glow_plan().into_iter().enumerate() {
                    let src = if from == G_SRC { view.size } else { (view.size >> 1).max(1) };
                    let b = match which {
                        1 | 2 => boost,
                        _ => 0.0,
                    };
                    let alpha = if kind == K_GAMMA_ADD { GLOW_SECOND_ALPHA } else { 1.0 };
                    let kp = KawaseParams { texel: [1.0 / src as f32, 1.0 / src as f32, offset, 0.0], p: [b, alpha, 0.0, 0.0] };
                    let o = (1 + i) * UNIFORM_SLOT as usize;
                    bytes[o..o + std::mem::size_of::<KawaseParams>()].copy_from_slice(bytemuck::bytes_of(&kp));
                }
                queue.write_buffer(&gl.uniforms, 0, &bytes);
                self.glow_on = true;
            }
        }
        // the light: a child of the mod's own screen, coloured by the video's mean x the screen colour (black without a
        // playing video: the still is the page's stand-in, not the mod's)
        if let Some(p) = placed.first().filter(|p| p.active) {
            let video = !self.still_on && self.video_ready && self.video.is_some() && self.brightness > 0.0;
            if video {
                self.read_light(device, queue);
            }
            let position = p.model.w_axis.truncate();
            let (intensity, pitch) = screen.light;
            let c = |b: u8| crate::env::gamma_to_linear(b as f32 / 255.0 * self.brightness * intensity);
            let color = match (video, self.light_rgb) {
                (true, Some(b)) => [c(b[0]), c(b[1]), c(b[2])],
                _ => [0.0; 3],
            };
            self.light = Some(TheaterLight { direction: light_direction(p.model, pitch), color, position, radius: LIGHT_RADIUS });
        }
        true
    }

    /// This frame's screen light: it takes the first slot the light show leaves free (it registers after the
    /// environment's lights).
    pub fn light(&self) -> Option<TheaterLight> {
        self.light
    }

    /// LightManager.ProcessFrame: the picture blitted to 128² and halved to 1² (sRGB targets filter decoded values), the
    /// texel read back without stalling, one readback at a time as the mod waits for the running request.
    fn read_light(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        use std::sync::atomic::Ordering;
        if self.light_gpu.is_none() {
            self.light_gpu = Some(Self::create_light(device));
        }
        let lg = self.light_gpu.as_mut().unwrap();
        if lg.state.load(Ordering::Acquire) == 2 {
            if let Ok(data) = lg.readback.slice(..).get_mapped_range() {
                self.light_rgb = Some([data[0], data[1], data[2]]);
            }
            lg.readback.unmap();
            lg.state.store(0, Ordering::Release);
        }
        // a new readback only for a new frame, and none while one runs (the frames meanwhile are skipped)
        let fresh = std::mem::take(&mut self.new_frame);
        if !fresh || lg.state.load(Ordering::Acquire) != 0 {
            return;
        }
        let Some(v) = self.video.as_ref() else { return };
        let view = v.texture.create_view(&wgpu::TextureViewDescriptor { format: Some(wgpu::TextureFormat::Rgba8UnormSrgb), ..Default::default() });
        let first = texture_sampler_group(device, "cinema light", &lg.layout, (6, 7), &view, &lg.sampler);
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("cinema light") });
        for (k, target) in lg.levels.iter().enumerate() {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("cinema light downscale"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: target, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                ..Default::default()
            });
            pass.set_pipeline(&lg.pipeline);
            pass.set_bind_group(0, if k == 0 { &first } else { lg.groups[k].as_ref().unwrap() }, &[]);
            pass.draw(0..3, 0..1);
        }
        let last = lg.levels.last().unwrap().texture();
        enc.copy_texture_to_buffer(last.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &lg.readback, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(256), rows_per_image: Some(1) } }, wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 });
        queue.submit(Some(enc.finish()));
        lg.state.store(1, Ordering::Release);
        let state = lg.state.clone();
        lg.readback.slice(..).map_async(wgpu::MapMode::Read, move |r| state.store(if r.is_ok() { 2 } else { 0 }, Ordering::Release));
    }

    fn create_light(device: &wgpu::Device) -> LightGpu {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("cinema light"), source: wgpu::ShaderSource::Wgsl(include_str!("shaders/cinema.wgsl").into()) });
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("cinema light"), entries: &texture_sampler_entries(6, 7) });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("cinema light"), bind_group_layouts: &[Some(&layout)], ..Default::default() });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("cinema light downscale"),
            layout: Some(&pl),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_full"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs_blit_add"), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })] }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("cinema light"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        let mut levels = Vec::new();
        let mut size = LIGHT_DOWNSCALE;
        loop {
            levels.push(crate::post::target(device, "cinema light level", size, size, format));
            if size == 1 {
                break;
            }
            size >>= 1;
        }
        let groups = (0..levels.len()).map(|k| (k > 0).then(|| texture_sampler_group(device, "cinema light level", &layout, (6, 7), &levels[k - 1], &sampler))).collect();
        let readback = device.create_buffer(&wgpu::BufferDescriptor { label: Some("cinema light readback"), size: 256, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        LightGpu { pipeline, layout, sampler, levels, groups, readback, state: Default::default() }
    }

    /// The glow's GPU state for a pre-pass texture of `size`² in `format`.
    fn create_glow(device: &wgpu::Device, g: &Gpu, format: wgpu::TextureFormat, size: u32) -> Glow {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("cinema glow"), source: wgpu::ShaderSource::Wgsl(include_str!("shaders/cinema.wgsl").into()) });
        let buffers = [Some(SCREEN_LAYOUT)];
        let pl_screen = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("cinema glow screen"), bind_group_layouts: &[Some(&g.layout), Some(&g.video_layout)], ..Default::default() });
        // the material's blend (soft additive) onto the cleared buffer; no depth (GetTemporary depth 0)
        let soft = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::OneMinusDst, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
        let screen_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("cinema glow screen"),
            layout: Some(&pl_screen),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &buffers },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs_screen"), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState { color: soft, alpha: soft }), write_mask: wgpu::ColorWrites::ALL })] }),
            multiview_mask: None,
            cache: None,
        });
        let [texture_entry, sampler_entry] = texture_sampler_entries(6, 7);
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cinema glow pass"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 5, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: wgpu::BufferSize::new(std::mem::size_of::<KawaseParams>() as u64) }, count: None },
                texture_entry,
                sampler_entry,
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("cinema glow pass"), bind_group_layouts: &[Some(&layout)], ..Default::default() });
        // Blend One Zero (KawaseBlur, KawaseBlurGamma), SrcAlpha One (KawaseBlurAddGamma, BlitAdd)
        let add = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::SrcAlpha, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
        let make = |entry: &str, blend: Option<wgpu::BlendState>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(&pl),
                vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_full"), compilation_options: Default::default(), buffers: &[] },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some(entry), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })] }),
                multiview_mask: None,
                cache: None,
            })
        };
        let added = Some(wgpu::BlendState { color: add, alpha: add });
        let pipelines = [make("fs_kawase", None), make("fs_kawase_gamma", None), make("fs_kawase_gamma", added), make("fs_blit_add", added)];
        // the render textures' bilinear clamp
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("cinema glow"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        let half = (size >> 1).max(1);
        let targets: Vec<wgpu::TextureView> = [size, half, half, half, half].iter().enumerate().map(|(i, &s)| crate::post::target(device, ["cinema glow screen", "cinema glow a", "cinema glow b", "cinema glow t", "cinema glow o"][i], s, s, format)).collect();
        let plan = glow_plan();
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor { label: Some("cinema glow uniforms"), size: (1 + plan.len() as u64) * UNIFORM_SLOT, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let screen_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cinema glow screen"),
            layout: &g.layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &uniforms, offset: 0, size: wgpu::BufferSize::new(UNIFORM_SIZE) }) }],
        });
        let passes = plan
            .iter()
            .enumerate()
            .map(|(i, &(kind, from, to, _, _))| {
                let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("cinema glow pass"),
                    layout: &layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &uniforms, offset: (1 + i as u64) * UNIFORM_SLOT, size: wgpu::BufferSize::new(std::mem::size_of::<KawaseParams>() as u64) }) },
                        wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&targets[from]) },
                        wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::Sampler(&sampler) },
                    ],
                });
                (kind, group, to)
            })
            .collect();
        Glow { format, size, screen_pipeline, pipelines, uniforms, screen_group, targets, passes }
    }

    /// CustomBloomPrePass.ApplyBloomEffect after the main view's bloom pre-pass: the screen into its buffer, the double
    /// blur, the result added onto `published` (_BloomPrePassTexture).
    pub fn encode_glow(&self, encoder: &mut wgpu::CommandEncoder, published: &wgpu::TextureView) {
        let (Some(gl), true) = (&self.glow, self.glow_on) else { return };
        let Some((_, m, v)) = self.shows() else { return };
        let Some(((first, count), _)) = m.ranges.first().copied() else { return };
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("cinema glow screen"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &gl.targets[G_SRC], depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                ..Default::default()
            });
            pass.set_pipeline(&gl.screen_pipeline);
            pass.set_bind_group(0, &gl.screen_group, &[0]);
            pass.set_bind_group(1, &v.group, &[]);
            pass.set_vertex_buffer(0, m.buffer.slice(..));
            pass.draw(first..first + count, 0..1);
        }
        for (kind, group, to) in &gl.passes {
            let view = if *to == usize::MAX { published } else { &gl.targets[*to] };
            let load = if *kind == K_GAMMA_ADD || *kind == K_BLIT_ADD { wgpu::LoadOp::Load } else { wgpu::LoadOp::Clear(wgpu::Color::BLACK) };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("cinema glow blur"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load, store: wgpu::StoreOp::Store } })],
                ..Default::default()
            });
            pass.set_pipeline(&gl.pipelines[*kind as usize]);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    /// A side view's uniforms, written before that view's submit; the bodies without fog (the side views' fog is black).
    pub fn prepare_side(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, view_proj: Mat4) {
        if !self.on {
            return;
        }
        let want = self.prepared.len() as u64 * SIDE_SLOTS;
        if self.gpu.as_ref().is_some_and(|g| g.side_slots < want) {
            self.gpu.as_mut().unwrap().grow_side(device, want.next_power_of_two());
        }
        let mut bytes = vec![0u8; (want * UNIFORM_SLOT) as usize];
        for (i, p) in self.prepared.iter().enumerate() {
            let base = i * SIDE_SLOTS as usize;
            slot_bytes(&mut bytes, base, view_proj * p.model, p.vig, p.cc, p.model);
            slot_bytes(&mut bytes, base + 1, view_proj * p.body, [0.0; 4], ([0.0; 4], [0.0; 4]), p.body);
        }
        queue.write_buffer(&self.gpu.as_ref().unwrap().side_uniforms, 0, &bytes);
    }

    fn create_gpu(device: &wgpu::Device, samples: u32, depth_format: wgpu::TextureFormat) -> Gpu {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("cinema"), source: wgpu::ShaderSource::Wgsl(include_str!("shaders/cinema.wgsl").into()) });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cinema"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: true, min_binding_size: wgpu::BufferSize::new(UNIFORM_SIZE) },
                count: None,
            }],
        });
        let video_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("cinema video"), entries: &texture_sampler_entries(1, 2) });
        // CustomVideoPlayer's render texture: bilinear, TextureWrapMode.Mirror
        let video_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("cinema video"),
            address_mode_u: wgpu::AddressMode::MirrorRepeat,
            address_mode_v: wgpu::AddressMode::MirrorRepeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let pl_screen = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("cinema screen"), bind_group_layouts: &[Some(&layout), Some(&video_layout)], ..Default::default() });
        let fog_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("cinema body fog"), entries: &texture_sampler_entries(3, 4) });
        let fog_sampler = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("cinema body fog"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        let pl_body = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("cinema body"), bind_group_layouts: &[Some(&layout), Some(&fog_layout)], ..Default::default() });
        let buffers = [Some(SCREEN_LAYOUT)];
        let make = |label: &str, layout: &wgpu::PipelineLayout, entry: &str, blend: Option<wgpu::BlendState>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &buffers },
                primitive: wgpu::PrimitiveState::default(),
                // VideoShader ZWrite On, ZTest LEqual on a reversed-Z target
                depth_stencil: Some(wgpu::DepthStencilState { format: depth_format, depth_write_enabled: Some(true), depth_compare: Some(wgpu::CompareFunction::GreaterEqual), stencil: Default::default(), bias: Default::default() }),
                multisample: wgpu::MultisampleState { count: samples, ..Default::default() },
                fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some(entry), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format: crate::renderer::SCENE_FORMAT, blend, write_mask: wgpu::ColorWrites::ALL })] }),
                multiview_mask: None,
                cache: None,
            })
        };
        let body_pipeline = make("cinema body", &pl_body, "fs_body", None);
        // VideoShader's soft additive (ColorBlendingEnabled): OneMinusDstColor One; its alpha 0 keeps the target's
        let soft = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::OneMinusDst, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
        let soft_alpha = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::OneMinusDstAlpha, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
        let screen_pipeline = make("cinema screen", &pl_screen, "fs_screen", Some(wgpu::BlendState { color: soft, alpha: soft_alpha }));
        let (uniforms, group) = Gpu::uniforms(device, &layout, SLOTS);
        let (side_uniforms, side_group) = Gpu::uniforms(device, &layout, SIDE_SLOTS);
        Gpu { samples, depth_format, body_pipeline, screen_pipeline, video_layout, video_sampler, fog_layout, fog_sampler, layout, uniforms, group, slots: SLOTS, side_uniforms, side_group, side_slots: SIDE_SLOTS }
    }

    /// The bodies at the start of the main pass, only at full brightness (FadeHandlerUpdate activates them only at fade
    /// 1). Their colour is OpaqueNeonLight's at black: the fog.
    pub fn encode_body<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>) {
        let (Some(g), Some(m), Some(f), true) = (&self.gpu, &self.mesh, &self.fog, self.on) else { return };
        if self.brightness < BODY_BRIGHTNESS {
            return;
        }
        self.draw_bodies(pass, g, m, f, &g.group, SLOT_BODY, SLOTS);
    }

    /// Every shown screen's body (uniform slot `slot` of each in `group`, `per` slots per screen).
    #[allow(clippy::too_many_arguments)]
    fn draw_bodies<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>, g: &'p Gpu, m: &'p Mesh, f: &'p FogGroup, group: &'p wgpu::BindGroup, slot: usize, per: u64) {
        let mut set = false;
        for (k, (_, body)) in m.ranges.iter().enumerate() {
            let (Some((first, count)), true) = (body, self.drawn.get(k).copied().unwrap_or(false)) else { continue };
            if !set {
                pass.set_pipeline(&g.body_pipeline);
                pass.set_bind_group(1, &f.group, &[]);
                pass.set_vertex_buffer(0, m.buffer.slice(..));
                set = true;
            }
            pass.set_bind_group(0, group, &[slot_offset(k, slot, per)]);
            pass.draw(*first..*first + *count, 0..1);
        }
    }

    /// Every shown screen's surface from the picture `v`.
    #[allow(clippy::too_many_arguments)]
    fn draw_screens<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>, g: &'p Gpu, m: &'p Mesh, v: &'p VideoTexture, group: &'p wgpu::BindGroup, slot: usize, per: u64) {
        let mut set = false;
        for (k, ((first, count), _)) in m.ranges.iter().enumerate() {
            if !self.drawn.get(k).copied().unwrap_or(false) {
                continue;
            }
            if !set {
                pass.set_pipeline(&g.screen_pipeline);
                pass.set_bind_group(1, &v.group, &[]);
                pass.set_vertex_buffer(0, m.buffer.slice(..));
                set = true;
            }
            pass.set_bind_group(0, group, &[slot_offset(k, slot, per)]);
            pass.draw(*first..*first + *count, 0..1);
        }
    }

    /// Prepared, a picture to draw from, not dark.
    fn shows(&self) -> Option<(&Gpu, &Mesh, &VideoTexture)> {
        let (Some(g), Some(m), true) = (&self.gpu, &self.mesh, self.on) else { return None };
        if self.brightness <= 0.0 {
            return None;
        }
        self.picture().map(|v| (g, m, v))
    }

    /// The screens at the end of the queues < 3003, before the frame's grab: what refracts the grab (the note-cut ring,
    /// the wall cores) shows them through it.
    pub fn encode_before_grab<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>) {
        if let Some((g, m, v)) = self.shows() {
            self.draw_screens(pass, g, m, v, &g.group, SLOT_SCREEN, SLOTS);
        }
    }

    /// The bodies in the mirror's reflection, at the start of the mirror pass.
    pub fn encode_mirror_body<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>) {
        let (Some(g), Some(m), Some(f), true, true) = (&self.gpu, &self.mesh, &self.fog, self.on, self.mirror_on) else { return };
        if self.brightness < BODY_BRIGHTNESS {
            return;
        }
        self.draw_bodies(pass, g, m, f, &g.group, SLOT_MIRROR_BODY, SLOTS);
    }

    /// The screens in the mirror's reflection, after its queues < 3003.
    pub fn encode_mirror<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>) {
        if !self.mirror_on {
            return;
        }
        if let Some((g, m, v)) = self.shows() {
            self.draw_screens(pass, g, m, v, &g.group, SLOT_MIRROR_SCREEN, SLOTS);
        }
    }

    /// A side view's bodies and screens (after [`Cinema::prepare_side`]), after its queues < 3003.
    pub fn encode_side<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>) {
        let Some((g, m, v)) = self.shows() else { return };
        if let (Some(f), true) = (&self.fog, self.brightness >= BODY_BRIGHTNESS) {
            self.draw_bodies(pass, g, m, f, &g.side_group, 1, SIDE_SLOTS);
        }
        self.draw_screens(pass, g, m, v, &g.side_group, 0, SIDE_SLOTS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_screen() -> Screen {
        // Theater's default placement: (0, 12.4, 67.8), height 25, 16:9, automatic curvature (radius = distance)
        Screen { position: Vec3::new(0.0, 12.4, 67.8), rotation: Vec3::new(-7.0, 0.0, 0.0), width: 25.0 * 16.0 / 9.0, height: 25.0, curvature: None, subsurfaces: None, curve_y: false, vignette: (false, 1.0, 0.005), body: false, cc: None, additional: Vec::new(), bloom: 1.0, light: (2.0, 15.0) }
    }

    #[test]
    fn screen_light_direction() {
        // the default screen (euler (-7, 0, 0)) and pitch 15: forward = Rx(-7) Ry(180) Rx(15) z = (0, -0.375, -0.927)
        // (down toward the player), the slot's direction its negation (the light comes from above the screen's side)
        let s = default_screen();
        let d = light_direction(screen_model(s.position, s.rotation), 15.0);
        assert!((d - Vec3::new(0.0, 0.375, 0.927)).length() < 2e-3, "{d:?}");
        // a screen turned to the side (yaw 90): the light turns with it
        let side = light_direction(screen_model(Vec3::new(50.0, 0.0, 0.0), Vec3::new(0.0, 90.0, 0.0)), 55.0);
        assert!((side - Vec3::new(55f32.to_radians().cos(), 55f32.to_radians().sin(), 0.0)).length() < 2e-3, "{side:?}");
    }

    #[test]
    fn glow_blur_plan() {
        // CustomBloomPrePass.DoubleBlur: Kernel127 and Kernel35 share 0, 1, 2; blur 1 (boost 0) to half size ending in
        // the gamma pass into T, blur 2 (boost0) T -> O ending in gamma, blur 3 (boost1) T -> O added at 0.5, BlitAdd
        let plan = glow_plan();
        let kinds: Vec<u8> = plan.iter().map(|p| p.0).collect();
        assert_eq!(kinds, vec![K_BLUR, K_BLUR, K_GAMMA, K_BLUR, K_BLUR, K_BLUR, K_BLUR, K_BLUR, K_BLUR, K_GAMMA, K_BLUR, K_GAMMA_ADD, K_BLIT_ADD]);
        let offsets: Vec<f32> = plan.iter().map(|p| p.3).collect();
        assert_eq!(offsets, vec![0.5, 1.5, 2.5, 3.5, 4.5, 5.5, 7.5, 8.5, 9.5, 10.5, 2.5, 3.5, 0.0]);
        assert_eq!((plan[0].1, plan[2].2, plan[3].1, plan[9].2, plan[10].1, plan[11].2, plan[12].1, plan[12].2), (G_SRC, G_T, G_T, G_O, G_T, G_O, G_O, usize::MAX));
        assert!(plan[..3].iter().all(|p| p.4 == 0) && plan[3..10].iter().all(|p| p.4 == 1) && plan[10..12].iter().all(|p| p.4 == 2));
        // ping-pong: no pass reads its own target
        assert!(plan.iter().all(|p| p.1 != p.2));
    }

    #[test]
    fn glow_boost_formula() {
        // the default screen (44.4 x 25 at (0, 12.4, 67.8)) seen straight on from (0, 1.7, 0) at fov 60, 100 %:
        // 0.045 / sqrt(sqrt(1111.1) / 68.64) = 0.06457, attenuation max(0.3, 0) + 0.7 = 1, x 0.6
        let (eye, center) = (Vec3::new(0.0, 1.7, 0.0), Vec3::new(0.0, 12.4, 67.8));
        let fwd = (center - eye).normalize();
        let b = glow_boost((25.0 * 16.0 / 9.0, 25.0), center, eye, fwd, 60.0, 1.0);
        assert!((b - 0.03874).abs() < 2e-5, "{b}");
        // 30 degrees off the axis at fov 60: attenuation 1 + 0.7; BloomIntensity 2: x sqrt(2)
        let off = glow_boost((25.0 * 16.0 / 9.0, 25.0), center, eye, Quat::from_rotation_x(30f32.to_radians()) * fwd, 60.0, 2.0);
        assert!((off - b * 2f32.sqrt() / 1.7).abs() < 2e-5, "{off}");
        // 10 degrees off: inside the threshold (10 / 30 = 0.33 > 0.3: 0.333 + 0.7)
        let near = glow_boost((25.0 * 16.0 / 9.0, 25.0), center, eye, Quat::from_rotation_x(-10f32.to_radians()) * fwd, 60.0, 1.0);
        assert!((near - b / (1.0 / 3.0 + 0.7)).abs() < 2e-5, "{near}");
    }

    #[test]
    fn default_screen_arc() {
        let s = default_screen();
        let surf = surface(s.width, s.height, s.position.length(), s.curvature, s.subsurfaces, s.curve_y);
        assert_eq!(surf.vertices.len(), 32 * 6);
        // the arc length = the width
        assert!((surf.arc * surf.radius - s.width).abs() < 1e-3);
        // the apex column at z 0, the ends bent toward the viewer (negative local z)
        let ends: Vec<f32> = surf.vertices.iter().filter(|v| v[3] == 0.0 || v[3] == 1.0).map(|v| v[2]).collect();
        assert!(ends.iter().all(|&z| z < -1.0));
        // the screen at its placement, its body behind it
        let c = Cinema { screen: Some(s.clone()), ..Default::default() };
        let p = c.placed();
        assert_eq!(p.len(), 1);
        assert!(p[0].model.abs_diff_eq(screen_model(s.position, s.rotation), 0.0));
        assert!((p[0].body.w_axis.truncate() - body_model(&s).0.w_axis.truncate()).length() < 1e-6);
        // flat: no curvature
        let flat = surface(10.0, 5.0, 20.0, Some(0.0), None, false);
        assert!(flat.vertices.iter().all(|v| v[2].abs() < 1e-3));
    }

    #[test]
    fn chroma_copies_placed() {
        // Chroma's copies: the mod's screen where it was placed, an inactive copy, one 200 m away at scale 10
        let s = Screen { body: true, ..default_screen() };
        let mut c = Cinema { screen: Some(s.clone()), ..Default::default() };
        let single = c.placed();
        assert_eq!(single.len(), 1);
        let placed = bsr_game::Trs { translation: s.position, rotation: bsr_game::umath::euler_deg(-7.0, 0.0, 0.0), scale: Vec3::ONE };
        let far = bsr_game::Trs { translation: Vec3::new(200.0, 5.0, 0.0), rotation: bsr_game::umath::euler_deg(0.0, 90.0, 0.0), scale: Vec3::splat(10.0) };
        c.set_copies(&[(placed, true), (placed, false), (far, true)]);
        let p = c.placed();
        assert_eq!(p.len(), 3);
        assert!(!p[1].active && p[0].active && p[2].active);
        // the mod's screen as before
        assert!(p[0].model.abs_diff_eq(single[0].model, 1e-4), "{:?} vs {:?}", p[0].model, single[0].model);
        // the far copy: its own radius (CurvedSurface.Update: its distance), scaled 10, centred on its position
        assert!((p[2].dist - far.translation.length()).abs() < 1e-3);
        assert!((p[2].model.w_axis.truncate() - far.translation).length() < 1e-3);
        assert!((p[2].model.x_axis.truncate().length() - 10.0).abs() < 1e-4);
        // the bodies: the mod's placement offset (max(0.05, distance / 250)) in each copy's frame
        let d = (s.position.length() / 250.0).max(0.05);
        assert!((p[2].body.w_axis.truncate() - (far.translation + far.rotation * Vec3::new(0.0, 0.0, d * 10.0))).length() < 1e-3);
        assert!((p[0].body.w_axis.truncate() - body_model(&s).0.w_axis.truncate()).length() < 1e-4);
        // the slots: four per screen, the side views' two
        assert_eq!(slot_offset(2, SLOT_MIRROR_BODY, SLOTS), ((2 * SLOTS + 3) * UNIFORM_SLOT) as u32);
        assert_eq!(slot_offset(3, 1, SIDE_SLOTS), ((3 * SIDE_SLOTS + 1) * UNIFORM_SLOT) as u32);
    }

    #[test]
    fn additional_screens_placed() {
        // a flat screen at (0, 50, 0.5) facing back, and two additionalScreens: a tunnel wall and the end wall's centre
        let wall = [Vec3::new(-6.0, 1.5, -3.86), Vec3::new(0.0, 270.0, 0.0), Vec3::splat(0.2)];
        let end = [Vec3::new(0.0, 1.5, 151.2), Vec3::ZERO, Vec3::new(0.2, 0.2, 0.48)];
        let s = Screen { position: Vec3::new(0.0, 50.0, 0.5), rotation: Vec3::new(0.0, 180.0, 0.0), curvature: Some(0.0), vignette: (false, 1.0, 0.0), body: true, additional: vec![wall, end], ..default_screen() };
        let c = Cinema { screen: Some(s.clone()), ..Default::default() };
        let p = c.placed();
        assert_eq!(p.len(), 3);
        // the mod's screen as without them
        let alone = Cinema { screen: Some(Screen { additional: Vec::new(), ..s.clone() }), ..Default::default() };
        assert!(p[0].model.abs_diff_eq(alone.placed()[0].model, 0.0) && p[0].body.abs_diff_eq(alone.placed()[0].body, 0.0));
        // the wall (yaw 270: the screen's +x along world +z, facing +x): centred on its position, 8.89 m along z, 5 m up
        assert!((p[1].model.w_axis.truncate() - wall[0]).length() < 1e-4);
        let along = p[1].model.transform_vector3(Vec3::X * s.width);
        assert!((along.z.abs() - 25.0 * 16.0 / 9.0 * 0.2).abs() < 1e-3 && along.x.abs() < 1e-3, "{along:?}");
        let up = p[1].model.transform_vector3(Vec3::Y * s.height);
        assert!((up - Vec3::new(0.0, 25.0 * 0.2, 0.0)).length() < 1e-3, "{up:?}");
        // its body: CreateScreenBody's local (0, 0, 0.4) x the screen's scale (not the first screen's offset), behind
        // the screen (local +z: world -x at yaw 270)
        let b = p[1].body.w_axis.truncate();
        assert!((b - (wall[0] + Vec3::new(-0.4 * 0.2, 0.0, 0.0))).length() < 1e-4, "{b:?}");
        // the end wall's body: local z scaled 0.48
        assert!((p[2].body.w_axis.truncate() - (end[0] + Vec3::new(0.0, 0.0, 0.4 * 0.48))).length() < 1e-4);
        // each screen its own distance
        assert!((p[2].dist - end[0].length()).abs() < 1e-3);
        // Chroma's copies after them: copy 0 replaces the mod's screen, the rest follow the additional ones
        let mut c = c;
        let far = bsr_game::Trs { translation: Vec3::new(200.0, 5.0, 0.0), rotation: Quat::IDENTITY, scale: Vec3::ONE };
        c.set_copies(&[(far, true), (far, false)]);
        let p = c.placed();
        assert_eq!(p.len(), 4);
        assert!((p[0].model.w_axis.truncate() - far.translation).length() < 1e-4 && !p[3].active && p[1].active && p[2].active);
        // the cap
        let many = Cinema { screen: Some(Screen { additional: vec![wall; MAX_SCREENS + 5], ..s }), ..Default::default() };
        assert_eq!(many.placed().len(), MAX_SCREENS);
    }

    #[test]
    fn picture_choice() {
        // the still while the page shows it (its image copied), else the video's frame once the page drew one; nothing
        // drawn at brightness 0 or without a picture
        let mut c = Cinema::default();
        assert!(c.picture().is_none() && c.shows().is_none());
        c.set_still_shown(true);
        assert!(c.picture().is_none());
        c.set_still_shown(false);
        c.video_ready = true;
        // (no texture made yet: prepare makes them)
        assert!(c.picture().is_none());
        c.clear_still();
        assert!(!c.still_ready);
    }

    #[test]
    fn color_scale_is_the_linearized_screen_colour() {
        // Material.color linearizes 0.92: the game's full-white pixel over black stores 0.92 encoded (235)
        let k = color_scale(0.92);
        assert!((k - 0.8277).abs() < 1e-3);
        let enc = |l: f32| if l <= 0.0031308 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
        assert!((enc(k) * 255.0 - 234.6).abs() < 0.1);
        assert_eq!(color_scale(0.0), 0.0);
    }
}
