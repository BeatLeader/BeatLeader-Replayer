//! Vivify: a map's prefabs, materials, Animators, particles, cameras and post effects, drawn from a Vivify pack.
//!
//! The converted programs keep GL conventions: the matrices fed here are what Unity feeds a GL device (unity_MatrixV
//! right-handed, glstate_matrix_projection = the OpenGL projection, no reversed Z); each vertex stage maps its clip z
//! to this engine's reversed-Z range itself. Render textures are GL-oriented (row 0 = bottom): the post chain flips
//! the frame into that orientation, runs the Blits there with `vivify_frame.y = -1`, and flips the result back.
//!
//! Animators are song-synced (AnimatorSyncController): a state plays `song time - activation time` in, evaluated from
//! the song time each frame (seek-pure). Material values win over globals; the Animator's property block wins over
//! material event values. A Blit without a pass draws every pass (Graphics.Blit pass -1).
//!
//! Loading ([`VivifyLoad`]) runs in slices so no single browser task carries the whole map.

use std::collections::HashMap;

use bsr_game::vivify::{BlitOrder, PrefabSlot, PropValue, Target, VivifyShow};
use bsr_vivify::pack::{self, AnimTarget, Member, MeshRef, RenderStateDesc, TexDim, TexFormat};
pub use bsr_vivify::pack::{Pack, Request};
use glam::{Mat4, Quat, Vec3, Vec4};
use wgpu::util::DeviceExt;

// a child module: it reads the instances directly
#[path = "vivify_anim.rs"]
mod anim;
#[path = "vivify_shadows.rs"]
mod shadows;

const STRIDE: u64 = pack::VERTEX_STRIDE;
const OFF_COLOR: u64 = 40;

fn attr_offset(location: u32) -> u64 {
    match location {
        0 => 0,
        1 => 12,
        2 => 24,
        3 => OFF_COLOR,
        4..=11 => 56 + 16 * (location as u64 - 4),
        _ => OFF_COLOR,
    }
}

/// Runs `f` inside error scopes and returns the first error it raised. In the browser the scopes resolve later and
/// this returns None (the scopes only keep the error from the uncaptured handler).
pub(crate) fn scoped<T>(device: &wgpu::Device, f: impl FnOnce() -> T) -> (T, Option<String>) {
    use std::future::Future;
    let oom = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
    let v = f();
    let errors = [internal.pop(), validation.pop(), oom.pop()];
    let mut first = None;
    for e in errors {
        let mut e = std::pin::pin!(e);
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        if let std::task::Poll::Ready(Some(err)) = e.as_mut().poll(&mut cx) {
            first.get_or_insert_with(|| err.to_string());
        }
    }
    (v, first)
}

/// A device error on one line for the load log: the causes joined without headings; a D3D compiler's output reduced to
/// its `error X....` lines. At most 600 characters.
pub(crate) fn one_line(s: &str) -> String {
    let parts: Vec<&str> = s.lines().map(str::trim).filter(|l| !l.is_empty() && *l != "Caused by:" && *l != "Validation Error" && !l.starts_with("In Device::")).collect();
    let codes: Vec<&str> = parts.iter().filter_map(|l| l.find("error X").map(|i| &l[i..])).collect();
    let text = match (codes.is_empty(), parts.first()) {
        (false, Some(first)) => format!("{}: {}", first.split(':').next().unwrap_or(""), codes.join(" / ")),
        _ => parts.join(" / "),
    };
    text.chars().take(600).collect()
}

/// Diagnostic (bsr-shot `--vivify-full-layout`): AB_FULL_LAYOUT puts every binding of the reflection in both stages.
pub static PROGRAM_LAYOUT_AB: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub const AB_FULL_LAYOUT: u32 = 1;
/// Diagnostic (bsr-shot `--vivify-max-textures N`): a per-stage sampled texture limit below the device's (0: the
/// device's).
pub static PROGRAM_TEXTURE_LIMIT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// Diagnostic (bsr-shot `--vivify-anim-colors raw|hdr`): Animator colour curves as the clip holds them (1: all; 2:
/// only [HDR] properties converted gamma -> linear) instead of all converted (0).
pub static ANIM_COLOR_AB: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn declared_bindings(wgsl: &str) -> std::collections::BTreeSet<u32> {
    let mut out = std::collections::BTreeSet::new();
    let mut rest = wgsl;
    while let Some(i) = rest.find("@binding(") {
        rest = &rest[i + "@binding(".len()..];
        if let Some(n) = rest.find(')').and_then(|j| rest[..j].trim().parse().ok()) {
            out.insert(n);
        }
    }
    out
}

/// The layout entry type of each binding of a program's reflection (binding 0: the frame block).
fn program_binding_types(refl: &pack::Reflection) ->Vec<(u32, wgpu::BindingType)> {
    let uniform = wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None };
    let mut out = vec![(0, uniform)];
    out.extend(refl.blocks.iter().map(|b| (b.binding, uniform)));
    let depth_samplers = depth_samplers(refl);
    let sampler = |comparison: bool, binding: u32| {
        wgpu::BindingType::Sampler(if comparison {
            wgpu::SamplerBindingType::Comparison
        } else if depth_samplers.contains(&binding) {
            wgpu::SamplerBindingType::NonFiltering
        } else {
            wgpu::SamplerBindingType::Filtering
        })
    };
    for t in &refl.textures {
        let view_dimension = match t.dim {
            TexDim::D2 => wgpu::TextureViewDimension::D2,
            TexDim::D2Array => wgpu::TextureViewDimension::D2Array,
            TexDim::D3 => wgpu::TextureViewDimension::D3,
            TexDim::Cube => wgpu::TextureViewDimension::Cube,
            TexDim::CubeArray => wgpu::TextureViewDimension::CubeArray,
        };
        let sample_type = if t.shadow {
            wgpu::TextureSampleType::Depth
        } else {
            match t.kind {
                'i' => wgpu::TextureSampleType::Sint,
                'u' => wgpu::TextureSampleType::Uint,
                // the camera's depth texture is R32Float: unfilterable
                _ => wgpu::TextureSampleType::Float { filterable: !is_depth_texture(&t.name) },
            }
        };
        out.push((t.texture_binding, wgpu::BindingType::Texture { sample_type, view_dimension, multisampled: false }));
        out.push((t.sampler_binding, sampler(t.shadow, t.sampler_binding)));
    }
    for s in &refl.samplers {
        out.push((s.binding, sampler(s.comparison, s.binding)));
    }
    // a geometry program's compute pre-pass reads the mesh and writes the draw's records
    if let Some(g) = &refl.geometry {
        for (b, read_only) in [(g.vertex_binding, true), (g.index_binding, true), (g.out_binding, false), (g.draw_binding, true)] {
            out.push((b, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only }, has_dynamic_offset: false, min_binding_size: None }));
        }
    }
    out
}

/// A geometry program's compute pre-pass layout: the reflection's bindings the compute module declares.
pub fn compute_entries(refl: &pack::Reflection, compute: &str) -> Vec<wgpu::BindGroupLayoutEntry> {
    let cs = declared_bindings(compute);
    let mut out: Vec<wgpu::BindGroupLayoutEntry> = Vec::new();
    for (binding, ty) in program_binding_types(refl) {
        if cs.contains(&binding) && !out.iter().any(|e| e.binding == binding) {
            out.push(wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::COMPUTE, ty, count: None });
        }
    }
    out
}

/// A program's bind group layout: each reflection binding in the stages whose module declares it (WebGPU's limits are
/// per stage), none when neither does (the translator binds a D3D11 sampler register once).
pub fn program_entries(refl: &pack::Reflection,vertex: &str, fragment: &str) -> Vec<wgpu::BindGroupLayoutEntry> {
    let (vs, fs) = (declared_bindings(vertex), declared_bindings(fragment));
    let mut out: Vec<wgpu::BindGroupLayoutEntry> = Vec::new();
    for (binding, ty) in program_binding_types(refl) {
        let mut visibility = wgpu::ShaderStages::NONE;
        if vs.contains(&binding) {
            visibility |= wgpu::ShaderStages::VERTEX;
        }
        if fs.contains(&binding) {
            visibility |= wgpu::ShaderStages::FRAGMENT;
        }
        if !visibility.is_empty() && !out.iter().any(|e| e.binding == binding) {
            out.push(wgpu::BindGroupLayoutEntry { binding, visibility, ty, count: None });
        }
    }
    out
}

/// Diagnostic layout ([`AB_FULL_LAYOUT`]): every reflection binding in both stages, storage in the vertex stage only.
pub fn program_entries_full(refl: &pack::Reflection) ->Vec<wgpu::BindGroupLayoutEntry> {
    let storage = |ty: &wgpu::BindingType| matches!(ty, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { .. }, .. });
    // the writable record buffer is the compute pre-pass's alone
    program_binding_types(refl)
        .into_iter()
        .filter(|(_, ty)| !matches!(ty, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: false }, .. }))
        .map(|(binding, ty)| wgpu::BindGroupLayoutEntry { binding, visibility: if storage(&ty) { wgpu::ShaderStages::VERTEX } else { wgpu::ShaderStages::VERTEX_FRAGMENT }, ty, count: None })
        .collect()
}

/// `s` split at the commas outside parentheses and angle brackets.
fn split_top(s: &str) -> Vec<&str> {
    let (mut level, mut start, mut out) = (0i32, 0, Vec::new());
    for (k, c) in s.char_indices() {
        match c {
            '(' | '<' => level += 1,
            ')' | '>' => level -= 1,
            ',' if level == 0 => {
                out.push(&s[start..k]);
                start = k + 1;
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}

/// One member's or parameter's inter-stage count: (user location + 1, 1 for a built-in WebGPU counts with them).
fn varying_of(item: &str) -> (u32, u32) {
    if let Some(i) = item.find("@location(") {
        let rest = &item[i + "@location(".len()..];
        if let Some(n) = rest.find(')').and_then(|j| rest[..j].trim().parse::<u32>().ok()) {
            return (n + 1, 0);
        }
    }
    if let Some(i) = item.find("@builtin(") {
        let rest = &item[i + "@builtin(".len()..];
        if let Some(j) = rest.find(')') {
            return (0, u32::from(["front_facing", "sample_index", "sample_mask", "primitive_index"].contains(&rest[..j].trim())));
        }
    }
    (0, 0)
}

/// The (highest location + 1, counted built-ins) of `struct <name> { ... }`'s members in a WGSL module.
fn struct_varyings(wgsl: &str, name: &str) -> Option<(u32, u32)> {
    let mut at = 0;
    while let Some(i) = wgsl[at..].find("struct ") {
        let rest = &wgsl[at + i + "struct ".len()..];
        let end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(rest.len());
        if &rest[..end] == name {
            let open = rest.find('{')?;
            let close = open + rest[open..].find('}')?;
            return Some(split_top(&rest[open + 1..close]).into_iter().map(varying_of).fold((0, 0), |a, v| (a.0.max(v.0), a.1 + v.1)));
        }
        at += i + "struct ".len();
    }
    None
}

/// The inter-stage variables a program uses (the max of the vertex outputs and the fragment inputs, each the highest
/// location + 1 plus counted built-ins). None when the text is not of the translators' shape.
pub fn program_varyings(vertex: &str, fragment: &str) -> Option<u32> {
    // `@vertex fn main(...) -> VOut {`
    let v = &vertex[vertex.find("@vertex")?..];
    let ret = &v[v.find("->")? + 2..];
    let ret = ret[..ret.find('{')?].trim();
    let vout = if ret.contains('@') { varying_of(ret) } else { struct_varyings(vertex, ret)? };
    // `@fragment fn main(params) -> ... {`
    let f = &fragment[fragment.find("@fragment")?..];
    let open = f.find('(')?;
    let mut depth = 0i32;
    let mut close = None;
    for (k, c) in f[open..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(open + k);
                    break;
                }
            }
            _ => {}
        }
    }
    let mut fin = (0u32, 0u32);
    for item in split_top(&f[open + 1..close?]).into_iter().map(str::trim).filter(|s| !s.is_empty()) {
        let (l, b) = if item.contains('@') { varying_of(item) } else { struct_varyings(fragment, item.split(':').nth(1)?.trim())? };
        fin = (fin.0.max(l), fin.1 + b);
    }
    Some((vout.0 + vout.1).max(fin.0 + fin.1))
}

/// Whether a program fits `limits` with the layout `entries`. Err: what it exceeds.
pub fn program_fits(refl: &pack::Reflection,entries: &[wgpu::BindGroupLayoutEntry], vertex: &str, fragment: &str, limits: &wgpu::Limits) -> Result<(), String> {
    if let Some(why) = crate::limits::exceeded(&[entries], limits) {
        return Err(why);
    }
    if refl.geometry.is_none() {
        if let Some(l) = refl.inputs.iter().map(|i| i.location).max() {
            if l >= limits.max_vertex_attributes || refl.inputs.len() as u32 > limits.max_vertex_attributes {
                return Err(format!("vertex attribute location {l} ({} attributes), limit {}", refl.inputs.len(), limits.max_vertex_attributes));
            }
        }
    }
    if let Some(n) = refl.outputs.iter().map(|(l, _)| l + 1).max() {
        if n > limits.max_color_attachments {
            return Err(format!("{n} color outputs, limit {}", limits.max_color_attachments));
        }
    }
    if let Some(n) = program_varyings(vertex, fragment) {
        if n > limits.max_inter_stage_shader_variables {
            return Err(format!("{n} inter-stage variables, limit {}", limits.max_inter_stage_shader_variables));
        }
    }
    Ok(())
}

struct GpuMesh {
    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
    submeshes: Vec<(u32, u32, i32)>,
    /// the largest vertex distance from the origin (the per-pixel lights' reach)
    radius: f32,
    /// 0 for an empty mesh's placeholder: a submesh past it is not drawn
    index_count: u32,
}

struct GpuTexture {
    view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    size: [u32; 2],
    dim: TexDim,
    /// a RenderTexture asset's buffers
    target: Option<crate::vivify_video::RenderTarget>,
}

struct GpuProgram {
    vs: wgpu::ShaderModule,
    fs: wgpu::ShaderModule,
    bgl: wgpu::BindGroupLayout,
    layout: wgpu::PipelineLayout,
    /// the layout's bindings, sorted: a draw's bind group holds only these
    bindings: Vec<u32>,
    geo: Option<GeoProgram>,
}

/// A geometry program's compute pre-pass; its pipelines are made with the render pipelines.
struct GeoProgram {
    cs: wgpu::ShaderModule,
    bgl: wgpu::BindGroupLayout,
    layout: wgpu::PipelineLayout,
    bindings: Vec<u32>,
}

/// A geometry draw's record buffer (made at its first frame): a header, then a record per input primitive. For a
/// tessellation draw `prims` is the buffer's triangle capacity and `sizing` the first count's readback in flight.
struct GeoOut {
    buf: wgpu::Buffer,
    prims: u32,
    group: Option<wgpu::BindGroup>,
    tess: bool,
    patches: u32,
    sizing: Option<Readback>,
}

/// The tessellation draws' needed slot counts read back to grow their buffers: `state` 0 idle, 1 copied into
/// `staging` this frame (mapped at the next), 2 mapping (`read`).
#[derive(Default)]
struct TessCheck {
    state: u8,
    draws: Vec<usize>,
    staging: Option<wgpu::Buffer>,
    read: Option<Readback>,
}

const TESS_ENTRIES: [&str; 3] = ["count", "scan", "emit"];

/// A small GPU -> CPU readback of u32 words. In the browser it uses the GPUBuffer's own mapAsync through a page
/// script: wgpu's web map_async callback never came back in the page.
struct Readback {
    buf: wgpu::Buffer,
    #[cfg(not(target_arch = "wasm32"))]
    done: std::sync::Arc<std::sync::atomic::AtomicU32>,
}

impl Readback {
    /// Call after the submit that writes `buf`.
    fn start(buf: wgpu::Buffer) -> Readback {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let done = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
            let flag = done.clone();
            buf.slice(..).map_async(wgpu::MapMode::Read, move |r| flag.store(if r.is_ok() { 1 } else { 2 }, std::sync::atomic::Ordering::Release));
            Readback { buf, done }
        }
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(b) = buf.as_webgpu() {
                web_read::bsr_read_start(b.as_ref());
            }
            Readback { buf }
        }
    }

    /// None: still on its way; Some(None): failed; Some(Some(words)).
    fn poll(&self) -> Option<Option<Vec<u32>>> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            match self.done.load(std::sync::atomic::Ordering::Acquire) {
                0 => None,
                1 => {
                    let words = self.buf.slice(..).get_mapped_range().ok().map(|v| bytemuck::cast_slice::<u8, u32>(&v).to_vec());
                    self.buf.unmap();
                    Some(words)
                }
                _ => Some(None),
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let b = self.buf.as_webgpu()?;
            match web_read::bsr_read_state(b.as_ref()) {
                0 => None,
                1 => Some(Some((0..(self.buf.size() / 4) as u32).map(|i| web_read::bsr_read_word(b.as_ref(), i)).collect())),
                _ => Some(None),
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod web_read {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(inline_js = r#"
export function bsr_read_start(buf) {
    buf.__bsrRead = {state: 0, words: null};
    const r = buf.__bsrRead;
    buf.mapAsync(GPUMapMode.READ).then(
        () => {
            r.words = new Uint32Array(buf.getMappedRange().slice(0));
            buf.unmap();
            r.state = 1;
        },
        () => {
            r.state = 2;
        });
}
export function bsr_read_state(buf) {
    return buf.__bsrRead ? buf.__bsrRead.state : 2;
}
export function bsr_read_word(buf, i) {
    const r = buf.__bsrRead;
    return r && r.words && i < r.words.length ? r.words[i] : 0;
}
"#)]
    extern "C" {
        pub fn bsr_read_start(buf: &JsValue);
        pub fn bsr_read_state(buf: &JsValue) -> u32;
        pub fn bsr_read_word(buf: &JsValue, i: u32) -> u32;
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum TargetKind {
    Main,
    /// a Blit into a texture of this format
    Blit(wgpu::TextureFormat),
    /// the camera depth texture's pass: depth only, one sample
    Depth,
    /// a prefab camera's RenderTexture (colour, optional depth), one sample, GL-oriented (rows bottom-up)
    Camera(wgpu::TextureFormat, Option<wgpu::TextureFormat>),
    /// a prefab camera's depth-only RenderTexture, one sample, GL-oriented
    CameraDepth(wgpu::TextureFormat),
    /// a reflection probe's cube face: [`PROBE_DEPTH`], one sample, the main pass's orientation (the faces are sampled
    /// as D3D / WebGPU cubemaps)
    Probe(wgpu::TextureFormat),
    /// the main light's shadow map: depth only, one sample, the main pass's orientation
    Shadow,
}

/// Unity's probe render textures have 24 depth bits; the stencil keeps the passes' stencil state.
const PROBE_DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;

/// A reflection probe of an instance: a Realtime probe's cubemap and face views (rendered each frame while live,
/// `rendered` the song time of the last render, NaN: never), or a Custom probe's cubemap asset (`custom`).
struct GpuProbe {
    instance: usize,
    node: usize,
    cube: Option<(wgpu::Texture, wgpu::TextureView)>,
    faces: Vec<wgpu::TextureView>,
    depth: Option<wgpu::TextureView>,
    format: wgpu::TextureFormat,
    size: u32,
    custom: Option<usize>,
    rendered: f32,
}

/// Unity's (and D3D's / WebGPU's) cubemap faces in layer order: (forward, up) of the view that fills each. Row 0 is the
/// view's top, column 0 its left, its right `up x forward` (left-handed), as the cube addressing reads them.
const CUBE_FACES: [([f32; 3], [f32; 3]); 6] = [
    ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ([0.0, 1.0, 0.0], [0.0, 0.0, -1.0]),
    ([0.0, -1.0, 0.0], [0.0, 0.0, 1.0]),
    ([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
    ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
];

/// Unity's reflection probe for a renderer at `pos` among `live` (probe, box min, box max, importance, box volume):
/// the highest importance among the boxes holding it, then the smaller box, then the lower index.
fn pick_probe(pos: Vec3, live: &[(usize, Vec3, Vec3, i64, f32)]) -> Option<usize> {
    live.iter().filter(|(_, lo, hi, _, _)| pos.cmpge(*lo).all() && pos.cmple(*hi).all()).max_by(|a, b| a.3.cmp(&b.3).then(b.4.total_cmp(&a.4)).then(b.0.cmp(&a.0))).map(|l| l.0)
}

/// The filled byte ranges in order, those closer than `gap` merged.
fn merged_ranges(dirty: &mut [(usize, usize)], gap: usize) -> Vec<(usize, usize)> {
    dirty.sort_unstable();
    let mut out: Vec<(usize, usize)> = Vec::new();
    for &(a, b) in dirty.iter() {
        match out.last_mut() {
            Some(cur) if a <= cur.1 + gap => cur.1 = cur.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// The left-handed view matrix (world -> camera, Unity space) of cube face `face` seen from `pos`.
fn cube_face_view(face: usize, pos: Vec3) -> Mat4 {
    let (f, u) = CUBE_FACES[face];
    let (f, u) = (Vec3::from(f), Vec3::from(u));
    let r = u.cross(f);
    Mat4::from_cols(r.extend(0.0), u.extend(0.0), f.extend(0.0), pos.extend(1.0)).inverse()
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct PipeKey {
    program: usize,
    state: [i64; STATE_KEY],
    target: TargetKind,
    samples: u32,
}

/// [`state_key`]'s length: blend (6), color mask, ZWrite, ZTest, cull, offset (2), stencil (on, ref, read / write mask,
/// front / back (comp, pass, fail, zFail)).
const STATE_KEY: usize = 24;

struct Draw {
    instance: usize,
    node: usize,
    renderer: usize,
    mesh: usize,
    submesh: usize,
    /// a slot an Animator swaps has one draw per material it can show
    slot: usize,
    material: usize,
    program: usize,
    state: RenderStateDesc,
    state_key: [i64; STATE_KEY],
    queue: i64,
    blocks: Vec<DrawBlock>,
    group: wgpu::BindGroup,
    /// a ParticleSystemRenderer's slot in `psys_slots` (world-space geometry: unity_ObjectToWorld = identity)
    particle: Option<usize>,
    /// index into `pipeline_list`, resolved while visible for `pipe_samples`
    pipe: Option<usize>,
    /// index into the material's `passes` (its GrabPasses come before a pass index)
    pass: usize,
    /// samples a frame-sized texture: the bind group is made again when the frame's size changes
    screen: bool,
    /// a SkinnedMeshRenderer's index into `skinned` (vertices in the root bone's space)
    skin: Option<usize>,
    /// a ShadowCaster pass: drawn only into the camera's depth texture
    caster: bool,
    /// a keyword variant: (the material `switches` bits the pass varies on, the on-states that pick this program)
    variant: Option<(u32, Vec<u32>)>,
    /// the probe bound as `unity_SpecCube0` (None: the default reflection, black as GameCore's)
    probe: Option<usize>,
    /// the object matrix has a negative determinant: Unity reverses the triangle winding
    mirror: bool,
}

/// The front face flipped (a mirrored object), in the cull entry `state[9]` of a pipeline key.
const MIRROR_BIT: i64 = 0x100;

impl Draw {
    fn key_state(&self) -> [i64; STATE_KEY] {
        let mut s = self.state_key;
        if self.mirror {
            s[9] |= MIRROR_BIT;
        }
        s
    }

    /// The main pass at its sample count, a caster's depth pass at one.
    fn pipe_key(&self, samples: u32) -> PipeKey {
        if self.caster {
            PipeKey { program: self.program, state: self.key_state(), target: TargetKind::Depth, samples: 1 }
        } else {
            PipeKey { program: self.program, state: self.key_state(), target: TargetKind::Main, samples }
        }
    }
}

/// One SkinnedMeshRenderer of an instance.
struct SkinnedSlot {
    instance: usize,
    node: usize,
    mesh: usize,
    /// None: outside the prefab (identity)
    bones: Vec<Option<usize>>,
    root: Option<usize>,
    /// this frame's first vertex in the skinner's buffer (None: not skinned this frame)
    base: Option<u32>,
}

/// The frame-sized textures the shaders sample by name, rows bottom-up as Unity's D3D render textures store them.
struct ScreenTextures {
    size: [u32; 2],
    /// GrabPass textures (an unnamed one is `_GrabTexture`), in [`VivifyRenderer::screen_names`]' order
    tex: Vec<(String, wgpu::Texture, wgpu::TextureView)>,
    /// `_CameraDepthTexture` (R32Float)
    depth: Option<(wgpu::Texture, wgpu::TextureView)>,
    /// the screen-space shadow mask `_ShadowMapTexture` (R8Unorm)
    shadow: Option<(wgpu::Texture, wgpu::TextureView)>,
}

/// One uniform block of a draw: its region of the arena (`shared`: shared by every draw of the same layout, index into
/// `shared_blocks`) and its fill plan (index into `plans`).
struct DrawBlock {
    binding: u32,
    region: Region,
    plan: usize,
    shared: Option<usize>,
}

/// One drawn ParticleSystem (`system`: index into the instance's ParticleScene) and this frame's index range in the
/// shared particle index buffer.
struct PsysSlot {
    instance: usize,
    node: usize,
    system: usize,
    play_on_awake: bool,
    /// m_SortMode 1: far to near
    sort_by_distance: bool,
    /// Mesh render mode's mesh
    mesh: Option<MeshRef>,
    range: (u32, u32),
    /// the TrailModule trails, drawn with the renderer's second material
    trail: bool,
}

struct BlitDraw {
    material: usize,
    pass: usize,
    program: usize,
    state: RenderStateDesc,
    /// indices into `plans`
    plans: Vec<usize>,
}

impl BlitDraw {
    fn key(&self, format: wgpu::TextureFormat) -> PipeKey {
        PipeKey { program: self.program, state: state_key(&self.state), target: TargetKind::Blit(format), samples: 1 }
    }
}

/// One Blit of this frame's chain (Vivify's MaterialData): its material's draws, or a plain copy without a material
/// (CommandBuffer.Blit(src, dst)). `_Main` is the camera's image, other names CreateScreenTexture textures.
#[derive(Clone, Debug)]
struct BlitStep {
    draws: Vec<usize>,
    copy: bool,
    source: String,
    targets: Vec<String>,
}

/// A CreateScreenTexture texture, kept until destroyed; rows bottom-up as the chain's. `content`: the song time of the
/// frame that last wrote it (NaN: never; a seek past a one-frame Blit into it re-renders that frame).
struct NamedTexture {
    event: usize,
    size: [u32; 2],
    format: wgpu::TextureFormat,
    _tex: wgpu::Texture,
    view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    content: f32,
    /// a blit of the texture into itself goes through this copy (Vivify: a temporary render texture)
    scratch: Option<(wgpu::Texture, wgpu::TextureView)>,
}

struct Chain {
    size: [u32; 2],
    _tex: [wgpu::Texture; 2],
    view: [wgpu::TextureView; 2],
}

/// A CreateCamera camera's textures (SecondaryCameraController: the main camera's view, its own culling). Its notes
/// draw into `out` / `depth_pass`; `finish_layer` flips them into `color` and `depth` (R16Float: Unity's RFloat).
struct LayerCam {
    k: usize,
    size: [u32; 2],
    texture: Option<String>,
    depth_texture: Option<String>,
    clear: wgpu::Color,
    _out_tex: wgpu::Texture,
    out: wgpu::TextureView,
    _color_tex: wgpu::Texture,
    color: wgpu::TextureView,
    depth_pass: Option<(wgpu::Texture, wgpu::TextureView)>,
    depth: Option<(wgpu::Texture, wgpu::TextureView)>,
}

/// The browser's pipeline compiles after the load, in first-shown order, at most `limit` at once (0: all). A draw shown
/// before its compile finished gets its pipeline synchronously that frame.
struct Background {
    a: crate::async_pipelines::AsyncPipelines,
    /// not started yet, in first-use order
    queue: std::collections::VecDeque<PipeKey>,
    /// label -> key
    inflight: HashMap<String, PipeKey>,
    limit: usize,
    /// the page's clock at the load's end (ms)
    since: f64,
    /// a serial browser (Firefox: its compiles hold up frames): nothing starts in the background, the queue only feeds
    /// [`VivifyRenderer::hold`] after a seek
    passive: bool,
}

/// What the background compiles did (the load report's `background`).
#[derive(Default)]
struct PipelineEvents {
    started: usize,
    resolved: usize,
    failed: usize,
    /// keys a shown draw needed before their compile finished: (song time, shader, "queued" | "compiling")
    late: Vec<(f32, String, &'static str)>,
    /// ms from the load's end to the last compile's resolution
    done_ms: Option<f64>,
    /// seeks whose frames waited for their pipelines, and the ms they waited
    holds: usize,
    held_ms: f64,
}

/// The longest a seek's frame waits for its asynchronous compiles (then it makes the rest synchronously).
const HOLD_LIMIT_MS: f64 = 5000.0;

struct Defaults {
    white: GpuTexture,
    black: GpuTexture,
    gray: GpuTexture,
    bump: GpuTexture,
    cube: GpuTexture,
    d3: GpuTexture,
    array: GpuTexture,
    depth: wgpu::TextureView,
    shadow_sampler: wgpu::Sampler,
}

#[derive(Clone, Copy)]
struct FrameInputs {
    view_rh: Mat4,
    proj_gl: Mat4,
    eye: Vec3,
    /// Unity's `_Time.y` (Time.timeSinceLevelLoad)
    shader_time: f32,
    dt: f32,
    near: f32,
    far: f32,
    /// unity_OrthoParams: (half width, half height, 0, 1) for an orthographic camera, zero for a perspective one
    ortho: [f32; 4],
}

/// An animated material property of one renderer: (name, value, components written, a color: gamma -> linear).
type Override = (String, [f32; 4], u8, bool);

// Fill plans: each uniform member is resolved once to its source, the static part written into a template; per frame
// the template is copied into the draw's arena region and only the dynamic members are written.

/// Where a uniform member's value comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Src {
    Object,
    ObjectInv,
    View,
    ViewInv,
    ViewProj,
    ViewProjInv,
    /// the projection the device sees (GL: the OpenGL projection; D3D: the GPU projection, flipped, reversed Z)
    Proj,
    ProjInv,
    /// unity_CameraProjection: OpenGL-style on every device
    CamProj,
    CamProjInv,
    /// unity_WorldToCamera: Unity's camera space, +z forward, unlike the view matrix's -z
    CamView,
    CamViewInv,
    ModelView,
    ModelViewProj,
    Time,
    SinTime,
    CosTime,
    DeltaTime,
    CameraPos,
    ProjectionParams,
    ScreenParams,
    ZBufferParams,
    Zero,
    One,
    WorldTransform,
    LodFade,
    SpecHdr,
    LightColor,
    LightPos,
    AmbientSky,
    AmbientEquator,
    AmbientGround,
    Sh(u8),
    StereoScaleOffset,
    RenderingLayer,
    /// `<name>_TexelSize` of a GrabPass texture: (1 / w, 1 / h, w, h)
    ScreenTexel,
    /// unity_4LightPosX0 / Y0 / Z0 / unity_4LightAtten0 (0..3)
    Vertex4(u8),
    /// unity_LightColor[8]
    LightColors,
    /// `<name>_TexelSize` of a CreateScreenTexture texture (the id's first event)
    NamedTexel(u16),
    /// unity_SpecCube0_BoxMin / BoxMax / ProbePosition, unity_SpecCube1_* (0..5)
    SpecBox(u8),
    /// unity_OcclusionMaskSelector: (1, 0, 0, 0)
    OcclusionSelector,
    /// unity_LightShadowBias, _LightShadowData, unity_ShadowFadeCenterAndType
    Shadow(u8),
    OrthoParams,
    WorldToLight,
}

/// Unity's per-renderer probe data: unity_SpecCube0_BoxMin / BoxMax / ProbePosition, unity_SpecCube1_* (BoxMin.w = the
/// probe's blend weight, ProbePosition.w > 0 = box projection).
type SpecBoxes = [[f32; 4]; 6];

/// No probe bound: the default reflection alone (weight 1, no box projection).
const SPEC_DEFAULT: SpecBoxes = [[0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0, 1.0], [0.0; 4], [0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0, 1.0], [0.0; 4]];

impl Src {
    fn matrix(name: &str) -> Option<Src> {
        Some(match name {
            "unity_ObjectToWorld" | "unity_MatrixPreviousM" => Src::Object,
            "unity_WorldToObject" | "unity_MatrixPreviousMI" => Src::ObjectInv,
            "unity_MatrixV" | "unity_StereoMatrixV" => Src::View,
            "unity_MatrixInvV" | "unity_StereoMatrixInvV" => Src::ViewInv,
            "unity_WorldToCamera" | "unity_StereoWorldToCamera" => Src::CamView,
            "unity_CameraToWorld" | "unity_StereoCameraToWorld" => Src::CamViewInv,
            "unity_MatrixVP" | "unity_StereoMatrixVP" | "unity_MatrixPreviousVP" | "unity_MatrixNonJitteredVP" => Src::ViewProj,
            "unity_MatrixInvVP" => Src::ViewProjInv,
            "glstate_matrix_projection" | "unity_StereoMatrixP" => Src::Proj,
            "unity_MatrixInvP" => Src::ProjInv,
            "unity_CameraProjection" => Src::CamProj,
            "unity_CameraInvProjection" => Src::CamProjInv,
            "unity_WorldToLight" => Src::WorldToLight,
            "unity_MatrixMV" | "glstate_matrix_modelview0" => Src::ModelView,
            "unity_MatrixMVP" | "glstate_matrix_mvp" => Src::ModelViewProj,
            _ => return None,
        })
    }

    fn vector(name: &str) -> Option<Src> {
        Some(match name {
            "_Time" => Src::Time,
            "_SinTime" => Src::SinTime,
            "_CosTime" => Src::CosTime,
            "unity_DeltaTime" => Src::DeltaTime,
            "_WorldSpaceCameraPos" | "unity_StereoWorldSpaceCameraPos" => Src::CameraPos,
            "_ProjectionParams" => Src::ProjectionParams,
            "_ScreenParams" => Src::ScreenParams,
            "_ZBufferParams" => Src::ZBufferParams,
            "unity_OrthoParams" => Src::OrthoParams,
            "glstate_lightmodel_ambient" | "unity_FogColor" | "unity_FogParams" | "unity_StereoEyeIndex" | "_StereoActiveEye" | "unity_BaseInstanceID" => Src::Zero,
            "unity_WorldTransformParams" => Src::WorldTransform,
            "unity_LODFade" => Src::LodFade,
            "unity_SpecCube0_HDR" | "unity_SpecCube1_HDR" | "unity_Lightmap_HDR" | "unity_DynamicLightmap_HDR" => Src::SpecHdr,
            "_LightColor0" => Src::LightColor,
            "_WorldSpaceLightPos0" => Src::LightPos,
            "unity_AmbientSky" => Src::AmbientSky,
            "unity_AmbientEquator" => Src::AmbientEquator,
            "unity_AmbientGround" => Src::AmbientGround,
            "unity_SHAr" => Src::Sh(0),
            "unity_SHAg" => Src::Sh(1),
            "unity_SHAb" => Src::Sh(2),
            "unity_SHBr" => Src::Sh(3),
            "unity_SHBg" => Src::Sh(4),
            "unity_SHBb" => Src::Sh(5),
            "unity_SHC" => Src::Sh(6),
            "unity_StereoScaleOffset" => Src::StereoScaleOffset,
            "unity_RenderingLayer" => Src::RenderingLayer,
            "unity_ProbesOcclusion" => Src::One,
            // a realtime light selects x, so UnitySampleBakedOcclusion = 1 (UNITY_LIGHT_ATTENUATION without shadows
            // returns it: zero would black out ForwardBase)
            "unity_OcclusionMaskSelector" => Src::OcclusionSelector,
            "unity_4LightPosX0" => Src::Vertex4(0),
            "unity_4LightPosY0" => Src::Vertex4(1),
            "unity_4LightPosZ0" => Src::Vertex4(2),
            "unity_4LightAtten0" => Src::Vertex4(3),
            "unity_LightColor" => Src::LightColors,
            "unity_SpecCube0_BoxMin" => Src::SpecBox(0),
            "unity_SpecCube0_BoxMax" => Src::SpecBox(1),
            "unity_SpecCube0_ProbePosition" => Src::SpecBox(2),
            "unity_SpecCube1_BoxMin" => Src::SpecBox(3),
            "unity_SpecCube1_BoxMax" => Src::SpecBox(4),
            "unity_SpecCube1_ProbePosition" => Src::SpecBox(5),
            "unity_LightShadowBias" => Src::Shadow(0),
            "_LightShadowData" => Src::Shadow(1),
            "unity_ShadowFadeCenterAndType" => Src::Shadow(2),
            _ => return None,
        })
    }

    /// Depends on the drawn object (not shareable between draws).
    fn per_object(self) -> bool {
        matches!(self, Src::Object | Src::ObjectInv | Src::ModelView | Src::ModelViewProj | Src::WorldTransform | Src::SpecBox(_))
    }
}

/// How a member is written: `Columns` for `hlslcc_mtx4x4` vec4 arrays (element e = column e % 4).
#[derive(Clone, Copy, Debug)]
enum Write {
    Columns,
    Matrix,
    Vector,
}

#[derive(Clone, Debug)]
struct MemberPlan {
    offset: u32,
    kind: char,
    comps: u8,
    count: u32,
    stride: u32,
    write: Write,
    src: Src,
}

/// A material / global property member: the material's value (`base`), the event keys that can replace it
/// (SetMaterialProperty first, SetGlobalProperty only without a material value) and the shader default.
#[derive(Clone, Debug)]
struct MatSlot {
    name: String,
    offset: u32,
    kind: char,
    comps: u8,
    count: u32,
    stride: u32,
    event: Option<u16>,
    base: Option<[f32; 4]>,
    global: Option<u16>,
    fallback: Option<[f32; 4]>,
    hdr: bool,
}

impl MatSlot {
    fn dynamic(&self) -> bool {
        self.event.is_some() || (self.base.is_none() && self.global.is_some())
    }

    fn value(&self, dyn_vals: &[Option<[f32; 4]>]) -> Option<[f32; 4]> {
        self.event.and_then(|k| dyn_vals[k as usize]).or(self.base).or_else(|| self.global.and_then(|k| dyn_vals[k as usize])).or(self.fallback)
    }
}

#[derive(Clone, Debug, Default)]
struct BlockPlan {
    size: usize,
    template: Vec<u8>,
    members: Vec<MemberPlan>,
    slots: Vec<MatSlot>,
    /// the slots by name (sorted), for the animated values
    by_name: Vec<(String, u16)>,
    /// no member depends on the object or the material: one region shared by every draw with this layout
    shared: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Region {
    chunk: usize,
    offset: usize,
    size: usize,
}

const ARENA_CHUNK: usize = 1 << 20;
const ARENA_ALIGN: usize = 256;

/// The shared uniform buffers every draw's blocks live in (CPU mirrors uploaded once per frame per chunk).
#[derive(Default)]
struct Arena {
    chunks: Vec<ArenaChunk>,
}

struct ArenaChunk {
    buffer: wgpu::Buffer,
    mirror: Vec<u8>,
    /// the byte ranges filled since the last upload
    dirty: Vec<(usize, usize)>,
}

/// Filled ranges closer than this upload as one: a write_buffer call costs more than copying a few KB along.
const ARENA_MERGE_GAP: usize = 16 << 10;

impl Arena {
    fn alloc(&mut self, device: &wgpu::Device, size: usize) -> Region {
        let size = size.max(16).div_ceil(16) * 16;
        let fits = |c: &ArenaChunk| c.mirror.len().div_ceil(ARENA_ALIGN) * ARENA_ALIGN + size <= ARENA_CHUNK;
        if self.chunks.last().is_none_or(|c| !fits(c)) {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor { label: Some("vivify uniforms"), size: ARENA_CHUNK.max(size) as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            self.chunks.push(ArenaChunk { buffer, mirror: Vec::new(), dirty: Vec::new() });
        }
        let chunk = self.chunks.len() - 1;
        let c = &mut self.chunks[chunk];
        let offset = c.mirror.len().div_ceil(ARENA_ALIGN) * ARENA_ALIGN;
        c.mirror.resize(offset + size, 0);
        Region { chunk, offset, size }
    }

    fn bytes(&mut self, r: Region) -> &mut [u8] {
        let c = &mut self.chunks[r.chunk];
        c.dirty.push((r.offset, r.offset + r.size));
        &mut c.mirror[r.offset..r.offset + r.size]
    }

    fn binding(&self, r: Region) -> wgpu::BindingResource<'_> {
        wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &self.chunks[r.chunk].buffer, offset: r.offset as u64, size: std::num::NonZeroU64::new(r.size as u64) })
    }

    fn upload(&mut self, queue: &wgpu::Queue) {
        for c in self.chunks.iter_mut() {
            for (a, b) in merged_ranges(&mut c.dirty, ARENA_MERGE_GAP) {
                queue.write_buffer(&c.buffer, a as u64, &c.mirror[a..b]);
            }
            c.dirty.clear();
        }
    }
}

/// The (target, property) pairs the show's property events write, and the property names any event writes as a color.
#[derive(Default)]
struct PropIndex {
    /// (target, property) -> the events writing it
    written: HashMap<(Target, String), Vec<usize>>,
    colors: std::collections::HashSet<String>,
}

/// The frame's matrices and vectors for both conventions ([0] GL: the GLSL path, [1] D3D: the DXBC path).
struct FrameValues {
    view: Mat4,
    view_inv: Mat4,
    proj: [Mat4; 2],
    proj_inv: [Mat4; 2],
    vp: [Mat4; 2],
    vp_inv: [Mat4; 2],
    cam_proj: Mat4,
    cam_proj_inv: Mat4,
    /// unity_WorldToCamera: the view matrix with z negated (+z forward)
    cam_view: Mat4,
    cam_view_inv: Mat4,
}

/// Unity's GPU projection for D3D11 when the camera renders into a render texture (GL.GetGPUProjectionMatrix(p,
/// true)): y flipped, clip z mapped to reversed [0, w] (`z' = (w - z) / 2`).
fn d3d_projection(gl: Mat4) -> Mat4 {
    let f = Mat4::from_cols(Vec4::new(1.0, 0.0, 0.0, 0.0), Vec4::new(0.0, -1.0, 0.0, 0.0), Vec4::new(0.0, 0.0, -0.5, 0.0), Vec4::new(0.0, 0.0, 0.5, 1.0));
    f * gl
}

/// OpenGL's perspective projection (right-handed view, clip z in [-w, w]) with focal scales `sx`, `sy`.
fn gl_perspective(sx: f32, sy: f32, near: f32, far: f32) -> Mat4 {
    Mat4::from_cols(Vec4::new(sx, 0.0, 0.0, 0.0), Vec4::new(0.0, sy, 0.0, 0.0), Vec4::new(0.0, 0.0, -(far + near) / (far - near), -1.0), Vec4::new(0.0, 0.0, -2.0 * far * near / (far - near), 0.0))
}

/// OpenGL's orthographic projection with half extents `hw` x `hh`.
fn gl_ortho(hw: f32, hh: f32, near: f32, far: f32) -> Mat4 {
    Mat4::from_cols(Vec4::new(1.0 / hw, 0.0, 0.0, 0.0), Vec4::new(0.0, 1.0 / hh, 0.0, 0.0), Vec4::new(0.0, 0.0, -2.0 / (far - near), 0.0), Vec4::new(0.0, 0.0, -(far + near) / (far - near), 1.0))
}

impl FrameValues {
    fn new(inp: &FrameInputs) -> FrameValues {
        let p_gl = inp.proj_gl;
        let p_d3d = d3d_projection(p_gl);
        let vp = [p_gl * inp.view_rh, p_d3d * inp.view_rh];
        let cam_view = Mat4::from_scale(Vec3::new(1.0, 1.0, -1.0)) * inp.view_rh;
        FrameValues {
            view: inp.view_rh,
            view_inv: inp.view_rh.inverse(),
            proj: [p_gl, p_d3d],
            proj_inv: [p_gl.inverse(), p_d3d.inverse()],
            vp_inv: [vp[0].inverse(), vp[1].inverse()],
            vp,
            cam_proj: p_gl,
            cam_proj_inv: p_gl.inverse(),
            cam_view,
            cam_view_inv: cam_view.inverse(),
        }
    }

    /// With `camera`'s own UnityPerCameraRare matrices: Unity sets them per camera and Graphics.Blit's GL.LoadOrtho
    /// keeps them (it replaces only the view and projection); image effects rebuild their view rays from them.
    fn with_camera(self, camera: &FrameInputs) -> FrameValues {
        let c = FrameValues::new(camera);
        FrameValues { cam_proj: c.cam_proj, cam_proj_inv: c.cam_proj_inv, cam_view: c.cam_view, cam_view_inv: c.cam_view_inv, ..self }
    }
}

fn write_values(out: &mut [u8], at: usize, v: &[f32], kind: char) {
    for (k, x) in v.iter().enumerate() {
        let o = at + 4 * k;
        if o + 4 > out.len() {
            break;
        }
        let bytes = match kind {
            'i' => (*x as i32).to_le_bytes(),
            'u' => (*x as u32).to_le_bytes(),
            _ => x.to_le_bytes(),
        };
        out[o..o + 4].copy_from_slice(&bytes);
    }
}

fn write_member(out: &mut [u8], offset: u32, count: u32, stride: u32, comps: u8, kind: char, v: &[f32; 4]) {
    let c = (comps as usize).clamp(1, 4);
    let stride = if stride > 0 { stride as usize } else { 16 };
    for e in 0..count.max(1) as usize {
        write_values(out, offset as usize + e * stride, &v[..c], kind);
    }
}

/// The frame's lights and ambient, as the plans' lighting members read them.
struct Lighting {
    light: Option<([f32; 4], [f32; 4])>,
    ambient: Ambient,
    vertex: VertexLights,
    /// per CreateScreenTexture id (its first event) the live texture's (1 / w, 1 / h, w, h)
    named: Vec<[f32; 4]>,
    /// unity_LightShadowBias (the shadow map pass's, zero elsewhere), _LightShadowData, unity_ShadowFadeCenterAndType
    shadow: [[f32; 4]; 3],
    /// unity_WorldToLight: a ForwardAdd point light's world -> light space (scaled by 1 / range); identity elsewhere
    world_to_light: Mat4,
}

/// ForwardBase's four "not important" lights (Shade4PointLights: unity_4LightAtten0 = 25 / range², colours linear x
/// intensity); `count` 0: VERTEXLIGHT_ON off.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct VertexLights {
    count: usize,
    x: [f32; 4],
    y: [f32; 4],
    z: [f32; 4],
    atten: [f32; 4],
    colors: [[f32; 4]; 4],
    /// the per-pixel point lights (ForwardAdd), brightest first: (x, y, z, range, linear color x intensity)
    pixel_count: usize,
    pixel: [[f32; 8]; 4],
}

/// A frame-level vector (`size`: the target's pixels; `d3d`: the DXBC path's conventions).
fn vector_value(src: Src, inp: &FrameInputs, d3d: bool, size: [u32; 2], object: Mat4, l: &Lighting) -> [f32; 4] {
    let st = inp.shader_time;
    let (w, h) = (size[0] as f32, size[1] as f32);
    let (n, f) = (inp.near, inp.far);
    match src {
        Src::Time => [st / 20.0, st, 2.0 * st, 3.0 * st],
        Src::SinTime => [(st / 8.0).sin(), (st / 4.0).sin(), (st / 2.0).sin(), st.sin()],
        Src::CosTime => [(st / 8.0).cos(), (st / 4.0).cos(), (st / 2.0).cos(), st.cos()],
        Src::DeltaTime => [inp.dt, 1.0 / inp.dt.max(1e-4), inp.dt, 1.0 / inp.dt.max(1e-4)],
        Src::CameraPos => [inp.eye.x, inp.eye.y, inp.eye.z, 0.0],
        // x = -1: the projection is flipped (a render texture on D3D)
        Src::ProjectionParams => [if d3d { -1.0 } else { 1.0 }, n, f, 1.0 / f],
        Src::ScreenParams => [w, h, 1.0 + 1.0 / w, 1.0 + 1.0 / h],
        Src::ScreenTexel => [1.0 / w, 1.0 / h, w, h],
        // OpenGL's depth / D3D's reversed depth (UNITY_REVERSED_Z)
        Src::ZBufferParams if d3d => [-1.0 + f / n, 1.0, (-1.0 + f / n) / f, 1.0 / f],
        Src::ZBufferParams => [1.0 - f / n, f / n, (1.0 - f / n) / f, (f / n) / f],
        Src::Zero => [0.0; 4],
        Src::One => [1.0; 4],
        Src::OcclusionSelector => [1.0, 0.0, 0.0, 0.0],
        Src::WorldTransform => [0.0, 0.0, 0.0, if object.determinant() < 0.0 { -1.0 } else { 1.0 }],
        Src::LodFade | Src::SpecHdr | Src::StereoScaleOffset => [1.0, 1.0, 0.0, 0.0],
        Src::LightColor => l.light.map_or([0.0; 4], |l| l.1),
        Src::LightPos => l.light.map_or([0.0; 4], |l| l.0),
        Src::AmbientSky => l.ambient.sky,
        Src::AmbientEquator => l.ambient.equator,
        Src::AmbientGround => l.ambient.ground,
        Src::Sh(k) => l.ambient.sh[k as usize],
        Src::NamedTexel(i) => l.named.get(i as usize).copied().unwrap_or([0.0; 4]),
        Src::Vertex4(k) => match k {
            0 => l.vertex.x,
            1 => l.vertex.y,
            2 => l.vertex.z,
            _ => l.vertex.atten,
        },
        Src::RenderingLayer => [1.0, 0.0, 0.0, 0.0],
        Src::Shadow(k) => l.shadow[k as usize],
        Src::OrthoParams => inp.ortho,
        _ => [0.0; 4],
    }
}

/// One block's bytes for a draw: the template, the frame / object members, the event-driven material values, then the
/// animated values (`overrides`, the first per name wins).
#[allow(clippy::too_many_arguments)]
fn fill_plan(plan: &BlockPlan, out: &mut [u8], fv: &FrameValues, inp: &FrameInputs, d3d: bool, size: [u32; 2], object: Mat4, object_inv: &mut Option<Mat4>, l: &Lighting, dyn_vals: &[Option<[f32; 4]>], overrides: &[&Override], spec: &SpecBoxes) {
    out[..plan.template.len()].copy_from_slice(&plan.template);
    let c = d3d as usize;
    for m in &plan.members {
        match m.write {
            Write::Columns | Write::Matrix => {
                let mm = match m.src {
                    Src::Object => object,
                    Src::ObjectInv => *object_inv.get_or_insert_with(|| object.inverse()),
                    Src::View => fv.view,
                    Src::ViewInv => fv.view_inv,
                    Src::ViewProj => fv.vp[c],
                    Src::ViewProjInv => fv.vp_inv[c],
                    Src::Proj => fv.proj[c],
                    Src::ProjInv => fv.proj_inv[c],
                    Src::CamProj => fv.cam_proj,
                    Src::CamProjInv => fv.cam_proj_inv,
                    Src::CamView => fv.cam_view,
                    Src::CamViewInv => fv.cam_view_inv,
                    Src::ModelView => fv.view * object,
                    Src::ModelViewProj => fv.vp[c] * object,
                    Src::WorldToLight => l.world_to_light,
                    _ => continue,
                };
                let cols = mm.to_cols_array();
                if matches!(m.write, Write::Columns) {
                    let stride = if m.stride > 0 { m.stride as usize } else { 16 };
                    for e in 0..m.count.max(1) as usize {
                        let col = e % 4;
                        write_values(out, m.offset as usize + e * stride, &cols[col * 4..col * 4 + 4], m.kind);
                    }
                } else {
                    let stride = if m.stride > 0 { m.stride as usize } else { 64 };
                    for e in 0..m.count.max(1) as usize {
                        write_values(out, m.offset as usize + e * stride, &cols, m.kind);
                    }
                }
            }
            // unity_LightColor[8]: the vertex lights' colours in its first four
            Write::Vector if m.src == Src::LightColors => {
                let stride = if m.stride > 0 { m.stride as usize } else { 16 };
                for e in 0..m.count.max(1) as usize {
                    let v = if e < 4 { l.vertex.colors[e] } else { [0.0; 4] };
                    write_values(out, m.offset as usize + e * stride, &v[..(m.comps as usize).clamp(1, 4)], m.kind);
                }
            }
            Write::Vector if matches!(m.src, Src::SpecBox(_)) => {
                let Src::SpecBox(k) = m.src else { continue };
                write_member(out, m.offset, m.count, m.stride, m.comps, m.kind, &spec[k as usize]);
            }
            Write::Vector => {
                let v = vector_value(m.src, inp, d3d, size, object, l);
                write_member(out, m.offset, m.count, m.stride, m.comps, m.kind, &v);
            }
        }
    }
    for s in plan.slots.iter().filter(|s| s.dynamic()) {
        if let Some(v) = s.value(dyn_vals) {
            write_member(out, s.offset, s.count, s.stride, s.comps, s.kind, &v);
        }
    }
    let lin = |c: [f32; 4]| [crate::env::gamma_to_linear(c[0]), crate::env::gamma_to_linear(c[1]), crate::env::gamma_to_linear(c[2]), c[3]];
    for (i, o) in overrides.iter().enumerate() {
        if overrides[..i].iter().any(|p| p.0 == o.0) {
            continue;
        }
        let Ok(k) = plan.by_name.binary_search_by(|(n, _)| n.as_str().cmp(o.0.as_str())) else { continue };
        let s = &plan.slots[plan.by_name[k].1 as usize];
        // an animated colour is converted gamma -> linear like Material.SetColor, [HDR] or not (serialized [HDR]
        // material values stay linear as stored)
        let v = if o.3 && ANIM_COLOR_AB.load(std::sync::atomic::Ordering::Relaxed) == 0 { lin(o.1) } else { o.1 };
        let mut val = s.value(dyn_vals).unwrap_or([0.0; 4]);
        for (c, x) in val.iter_mut().enumerate() {
            if o.2 & (1 << c) != 0 {
                *x = v[c];
            }
        }
        write_member(out, s.offset, s.count, s.stride, s.comps, s.kind, &val);
    }
}

/// A prefab instance's nodes this frame.
struct Instance {
    nodes: Vec<bsr_vivify::pack::NodeT>,
    /// the activation time an Animator plays from
    start: f32,
    /// the transform the root hangs under (an AssignObjectPrefab object's; identity for InstantiatePrefab) and the
    /// MaterialPropertyBlock that object's controller writes on every renderer (below the Animators' values)
    parent: Mat4,
    mpb: Vec<Override>,
    /// [`SkinnedObject::values`], for the materials [`VivifyRenderer::bound`] lists
    values: Vec<Override>,
    local: Vec<(Vec3, Quat, Vec3)>,
    active: Vec<bool>,
    world: Vec<Mat4>,
    overrides: Vec<Vec<Override>>,
    slots: Vec<Vec<(usize, usize)>>,
    /// (node, controller index, the binding paths) of the enabled Animators
    animators: Vec<(usize, usize, HashMap<u32, usize>)>,
    psys: Option<bsr_particles::ParticleScene>,
    /// per entry of `animators`: its state machine's plan
    machines: Vec<Option<std::sync::Arc<bsr_vivify::animator::Plan>>>,
    /// the root's local pose of the last animate, for the particles' history
    root_now: (Vec3, Quat, Vec3),
    /// per node: an Animator's transform curve moves it or a parent (the particles' history is evaluated only for these)
    moving: Vec<bool>,
    /// per node its Camera's animated projection values
    cams: Vec<[Option<f32>; 4]>,
    /// per node its renderer's animated enabled flag (empty / None: the renderer's own)
    rend: Vec<Option<bool>>,
}

// AssignObjectPrefab

/// A beatmap object a map's prefab draws in place of (or beside) its own renderers this frame: one pooled instance
/// under the object's transform, with the object's MaterialPropertyBlock (Vivify's PrefabPool).
#[derive(Clone, Debug)]
pub struct SkinnedObject {
    /// index into [`ObjectSkins::prefabs`]
    pub prefab: usize,
    /// the note's first child (NoteCube), the debris' mesh child, the saber
    pub parent: Mat4,
    /// (name, linear value)
    pub mpb: Vec<(&'static str, [f32; 4])>,
    /// a custom model's material values (Material.SetColor / SetVector): only the materials its mod sets them on read
    /// them, below the MaterialPropertyBlock
    pub values: Vec<(&'static str, [f32; 4])>,
    /// the song time its Animators start from
    pub start: f32,
}

/// A custom model's kind: the index of its renderer and skins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CustomKind {
    Saber = 0,
    Note = 1,
    Wall = 2,
}

impl CustomKind {
    pub fn parse(s: &str) -> Option<CustomKind> {
        match s {
            "saber" => Some(CustomKind::Saber),
            "note" => Some(CustomKind::Note),
            "wall" => Some(CustomKind::Wall),
            _ => None,
        }
    }

    pub fn noun(self) -> &'static str {
        match self {
            CustomKind::Saber => "saber",
            CustomKind::Note => "note",
            CustomKind::Wall => "wall",
        }
    }
}

/// CustomModels' note prefabs (indices into [`ObjectSkins::prefabs`]); None keeps the game's object.
#[derive(Clone, Debug, Default)]
pub struct CustomNotes {
    /// LeftArrow, RightArrow, LeftDot, RightDot
    pub notes: [Option<usize>; 4],
    /// LeftHead, RightHead, LeftLink, RightLink
    pub chains: [Option<usize>; 4],
    pub bomb: Option<usize>,
    /// per note / chain head / chain link debris, per color
    pub debris: [[Option<usize>; 2]; 3],
    pub show_arrows: bool,
}

/// CustomModels' wall: its part prefabs (indices into [`ObjectSkins::prefabs`]) and the game parts it hides.
#[derive(Clone, Debug, Default)]
pub struct CustomWalls {
    pub core: Option<usize>,
    pub frame: Option<usize>,
    pub disable_core: bool,
    pub disable_frame: bool,
    pub disable_fake_glow: bool,
}

/// StretchableObstacle's _coreOffset and the frame's _SizeParams.w (edgeSize / 2).
const WALL_CORE_OFFSET: f32 = 0.01;
const WALL_FRAME_EDGE: f32 = 0.025;

/// A live wall's StretchableObstacle and CutoutEffect values (colors linear).
pub struct WallValues {
    /// the wall transform: the bottom centre of its near face
    pub world: Mat4,
    pub frame_dims: [f32; 3],
    pub core_dims: [f32; 3],
    pub color: [f32; 4],
    pub tint: [f32; 4],
    pub add: [f32; 4],
    pub cutout: f32,
    pub frame_offset: [f32; 4],
    pub core_offset: [f32; 4],
    /// _UVManualOffset.x: the song time at Init
    pub uv_offset: f32,
    /// the frame's ConditionalActivation (PostProcessEnabled)
    pub frame_active: bool,
}

/// AssignObjectPrefab resolved against the pack: which prefab pools a note / debris piece / saber has at a time and
/// whether its own renderers hide (a set without the null pool).
pub struct ObjectSkins {
    show: VivifyShow,
    /// the prefab assets the events name that the pack holds (lower-case)
    pub prefabs: Vec<String>,
    index: HashMap<String, usize>,
    /// (slot, track) -> indices into `show.assigns` in event order; the lists' under the track ""
    keyed: HashMap<(PrefabSlot, String), Vec<usize>>,
    /// trail material asset -> material index, for those with a drawable pass
    trail_materials: HashMap<String, usize>,
    /// CreateCamera cameras with a colour or depth texture, in event order; bit k of [`Self::layer_cameras`] is camera k
    pub cameras: Vec<bsr_game::vivify::CameraEvent>,
    /// A custom saber's trails per hand: they replace the game's trail on both hands, none drawing none.
    pub custom_trails: Option<[Vec<CustomTrail>; 2]>,
    pub custom_notes: Option<CustomNotes>,
    pub custom_walls: Option<CustomWalls>,
    /// a custom model's pack: the object colors are material values
    custom: bool,
}

pub const MAX_LAYER_CAMERAS: usize = 4;

/// A custom saber's trail ([`bsr_vivify::pack::SaberTrail`]) with its material's index; None: the game's trail
/// material.
#[derive(Clone, Debug)]
pub struct CustomTrail {
    pub material: Option<usize>,
    pub bottom: Vec3,
    pub top: Vec3,
    pub kind: bsr_vivify::pack::SaberTrailKind,
    /// CustomModels sets the material's _OtherColor too
    pub other_color: bool,
}

/// The rows a custom saber trail's mesh holds.
pub fn custom_trail_rows(kind: &bsr_vivify::pack::SaberTrailKind) -> usize {
    match kind {
        bsr_vivify::pack::SaberTrailKind::Frames { granularity, .. } => *granularity as usize,
        bsr_vivify::pack::SaberTrailKind::Timed { .. } => bsr_game::saber_trail::GRANULARITY,
    }
}

/// A saber trail drawn with a pack's material: Vivify's FollowedSaberTrail or a custom saber's.
#[derive(Clone, Debug)]
pub struct SkinnedTrail {
    pub hand: usize,
    /// the trail's position in its hand's list: trails sharing a material keep their own meshes
    pub slot: usize,
    /// index into the pack's materials
    pub material: usize,
    pub granularity: usize,
    pub rows: Vec<bsr_game::saber_trail::TrailVertex>,
    /// the trail's MaterialPropertyBlock (linear values)
    pub mpb: Vec<(&'static str, [f32; 4])>,
}

/// Per material, the properties a custom model's mod sets on it: ColorVisuals' colors, DebrisVisuals' slice.
fn bound_values(pack: &Pack) -> Vec<Vec<String>> {
    let t = &pack.tables;
    let mut out = vec![Vec::new(); t.materials.len()];
    let colors = t.saber.iter().flat_map(|s| &s.color_bindings).chain(t.note.iter().flat_map(|n| &n.color_bindings)).chain(t.wall.iter().flat_map(|w| &w.color_bindings));
    for (m, p) in colors {
        if let Some(list) = out.get_mut(*m) {
            list.push(p.clone());
        }
    }
    for &m in t.note.iter().flat_map(|n| &n.slice_materials) {
        if let Some(list) = out.get_mut(m) {
            list.extend(["_SlicePos".to_owned(), "_CutPlane".to_owned()]);
        }
    }
    out
}

/// Why a prefab cannot draw: none of its renderers' materials has a converted pass. None when anything of it draws,
/// or when it has nothing to draw (an empty prefab hides the object in the game too).
fn undrawable(pack: &Pack, nodes: &[bsr_vivify::pack::NodeT]) -> Option<String> {
    let mut materials: Vec<usize> = nodes.iter().flat_map(|n| n.renderers.iter().filter(|r| r.enabled && (r.mesh.is_some() || r.skinned.is_some())).flat_map(|r| r.materials.iter().flatten().copied())).collect();
    materials.extend(nodes.iter().filter_map(|n| n.particle.as_ref().and_then(|p| p.material)));
    materials.sort();
    materials.dedup();
    if materials.is_empty() || materials.iter().any(|&m| !pack.tables.materials[m].passes.is_empty()) {
        return None;
    }
    let why: Vec<String> = materials.iter().map(|&m| {
        let e = &pack.tables.materials[m];
        format!("{} ({}): {}", e.name, pack.shader_name(m), e.problem.as_deref().unwrap_or("no forward pass"))
    }).collect();
    Some(why.join("; "))
}

impl ObjectSkins {
    /// A prefab nothing of which can draw is left out (logged): its assignments act as the default model.
    fn new(show: &VivifyShow, pack: &Pack, log: &mut Vec<String>) -> Option<ObjectSkins> {
        // the main camera's culling acts on the notes too
        let main_culling = show.camera_props.iter().any(|e| e.id == "_Main" && e.props.culling.is_some());
        // the CreateCamera cameras' culling draws the tracks' notes into their textures
        let cameras: Vec<bsr_game::vivify::CameraEvent> = show.cameras.iter().filter(|c| c.texture.is_some() || c.depth_texture.is_some()).take(MAX_LAYER_CAMERAS).cloned().collect();
        let t = &pack.tables;
        if show.assigns.is_empty() && !main_culling && cameras.is_empty() && t.note.is_none() && t.wall.is_none() {
            return None;
        }
        let mut prefabs: Vec<String> = show.assigns.iter().filter(|a| !matches!(a.slot, PrefabSlot::TrailA | PrefabSlot::TrailB)).filter_map(|a| a.asset.clone()).collect();
        prefabs.extend(t.note.iter().flat_map(|n| n.notes.iter().chain(&n.chains).chain([&n.bomb]).chain(n.debris.iter().flatten())).flatten().cloned());
        prefabs.extend(t.wall.iter().flat_map(|w| [&w.core, &w.frame]).flatten().cloned());
        prefabs.retain(|a| t.prefabs.contains_key(a));
        prefabs.sort();
        prefabs.dedup();
        prefabs.retain(|p| match undrawable(pack, &t.prefabs[p]) {
            Some(why) => {
                log.push(format!("{p}: nothing of it can draw, the standard object stays ({why})"));
                false
            }
            None => true,
        });
        let index: HashMap<String, usize> = prefabs.iter().enumerate().map(|(i, p)| (p.clone(), i)).collect();
        let at = |a: &Option<String>| a.as_ref().and_then(|a| index.get(a).copied());
        let custom_notes = t.note.as_ref().map(|n| CustomNotes {
            notes: n.notes.each_ref().map(at),
            chains: n.chains.each_ref().map(at),
            bomb: at(&n.bomb),
            debris: n.debris.each_ref().map(|d| d.each_ref().map(at)),
            show_arrows: n.show_arrows,
        });
        let custom_walls = t.wall.as_ref().map(|w| CustomWalls { core: at(&w.core), frame: at(&w.frame), disable_core: w.disable_core, disable_frame: w.disable_frame, disable_fake_glow: w.disable_fake_glow });
        let custom = t.saber.is_some() || t.note.is_some() || t.wall.is_some();
        let mut keyed: HashMap<(PrefabSlot, String), Vec<usize>> = HashMap::new();
        for (i, a) in show.assigns.iter().enumerate() {
            if a.slot.is_list() {
                keyed.entry((a.slot, String::new())).or_default().push(i);
            } else {
                for t in &a.tracks {
                    keyed.entry((a.slot, t.clone())).or_default().push(i);
                }
            }
        }
        let mut trail_materials = HashMap::new();
        for a in show.assigns.iter().filter(|a| matches!(a.slot, PrefabSlot::TrailA | PrefabSlot::TrailB)) {
            let Some(asset) = &a.asset else { continue };
            match pack.tables.material_names.get(asset) {
                Some(&m) if !pack.tables.materials[m].passes.is_empty() => {
                    trail_materials.insert(asset.clone(), m);
                }
                Some(&m) => {
                    let line = format!("saber trail {asset}: nothing of it can draw, the saber's own trail stays ({})", pack.tables.materials[m].problem.as_deref().unwrap_or("no forward pass"));
                    if !log.contains(&line) {
                        log.push(line);
                    }
                }
                None => {}
            }
        }
        let ids: Vec<&str> = cameras.iter().map(|c| c.id.as_str()).collect();
        let show = VivifyShow { assigns: show.assigns.clone(), camera_props: show.camera_props.iter().filter(|e| e.id == "_Main" || ids.contains(&e.id.as_str())).cloned().collect(), ..Default::default() };
        let custom_trails = pack.tables.saber.as_ref().map(|info| {
            info.trails.clone().map(|trails| {
                trails
                    .into_iter()
                    .filter_map(|t| {
                        let material = match &t.material {
                            Some(asset) => match pack.tables.material_names.get(asset) {
                                Some(&m) if !pack.tables.materials[m].passes.is_empty() => Some(m),
                                found => {
                                    let why = found.and_then(|&m| pack.tables.materials[m].problem.clone()).unwrap_or_else(|| "no forward pass".into());
                                    log.push(format!("saber trail {asset}: nothing of it can draw ({why})"));
                                    return None;
                                }
                            },
                            None => None,
                        };
                        let other_color = material.is_some_and(|m| info.color_bindings.iter().any(|(b, p)| *b == m && p == "_OtherColor"));
                        Some(CustomTrail { material, bottom: Vec3::from(t.bottom), top: Vec3::from(t.top), kind: t.kind, other_color })
                    })
                    .collect()
            })
        });
        Some(ObjectSkins { show, prefabs, index, keyed, trail_materials, cameras, custom_trails, custom_notes, custom_walls, custom })
    }

    /// The cameras live at `t` (bits of [`Self::cameras`]) whose whitelist culling draws an object on `tracks`. A camera
    /// without culling or with a blacklist would draw the whole scene: not drawn.
    pub fn layer_cameras(&self, tracks: &[&str], t: f32) -> u32 {
        let mut bits = 0u32;
        for (k, c) in self.cameras.iter().enumerate() {
            if c.time > t || c.destroyed.is_some_and(|d| t >= d) {
                continue;
            }
            if let Some(cull) = self.show.camera_props_at(&c.id, t, Some(&c.props)).culling.flatten() {
                if cull.whitelist && tracks.iter().any(|tr| cull.tracks.iter().any(|x| x == tr)) {
                    bits |= 1 << k;
                }
            }
        }
        bits
    }

    /// [`Self::layer_cameras`] of a note; 0 when its own renderers are off (a prefab draws instead).
    pub fn note_layers(&self, level: &bsr_game::Level, n: &bsr_game::NoteState, t: f32) -> u32 {
        if self.cameras.is_empty() {
            return 0;
        }
        let tracks: Vec<&str> = Self::track_names(level, n.note as usize).collect();
        let bits = self.layer_cameras(&tracks, t);
        if bits == 0 || self.resolve(Self::note_slot(n), tracks.iter().copied(), t).1 {
            return 0;
        }
        bits
    }

    fn note_slot(n: &bsr_game::NoteState) -> PrefabSlot {
        use bsr_game::GameplayType as G;
        match n.gameplay {
            G::Normal if n.cut_direction == 8 => PrefabSlot::AnyDirectionNote,
            G::Normal => PrefabSlot::ColorNote,
            G::Bomb => PrefabSlot::BombNote,
            G::BurstSliderHead => PrefabSlot::BurstSlider,
            G::BurstSliderElement => PrefabSlot::BurstSliderElement,
        }
    }

    /// Whether the main camera's culling (`_Main`) leaves out an object on `tracks` at `t`: a blacklist leaves them
    /// out, a whitelist draws only them.
    pub fn main_culls<'a>(&self, mut tracks: impl Iterator<Item = &'a str>, t: f32) -> bool {
        if self.show.camera_props.is_empty() {
            return false;
        }
        match self.show.camera_props_at("_Main", t, None).culling.flatten() {
            Some(c) => {
                let on = tracks.any(|tr| c.tracks.iter().any(|x| x == tr));
                on != c.whitelist
            }
            None => false,
        }
    }

    /// Whether the map's events set the saber trails: Vivify's trail lists then decide what trails draw, not the
    /// viewer's settings.
    pub fn sets_trails(&self) -> bool {
        self.keyed.keys().any(|(s, _)| matches!(s, PrefabSlot::TrailA | PrefabSlot::TrailB))
    }

    /// What the map's events set that the viewer's own settings would otherwise change: (the saber trails, the sabers,
    /// the notes).
    pub fn overrides(&self) -> (bool, bool, bool) {
        let drawn = |slots: &[PrefabSlot]| self.show.assigns.iter().any(|a| slots.contains(&a.slot) && a.asset.as_ref().is_some_and(|p| self.index.contains_key(p)));
        let notes = [PrefabSlot::ColorNote, PrefabSlot::AnyDirectionNote, PrefabSlot::BombNote, PrefabSlot::BurstSlider, PrefabSlot::BurstSliderElement];
        (self.sets_trails(), drawn(&[PrefabSlot::SaberA, PrefabSlot::SaberB]), drawn(&notes))
    }

    /// Saber `hand`'s trail list at `t` (SaberTrailHijacker): a trail per material pool of the set with the newest
    /// assignment's TrailProperties, and whether the saber's own trail hides (a set without the null pool).
    pub fn trails(&self, hand: usize, t: f32) -> (Vec<(usize, bsr_game::saber_trail::TrailParams)>, bool) {
        let slot = if hand == 0 { PrefabSlot::TrailA } else { PrefabSlot::TrailB };
        let Some(list) = self.keyed.get(&(slot, String::new())) else { return (Vec::new(), false) };
        // PrefabList: {null} from the start, Single clears, the pool joins the set
        let mut set: Vec<Option<&str>> = vec![None];
        for &i in list {
            let a = &self.show.assigns[i];
            if a.time > t {
                break;
            }
            if a.single {
                set.clear();
            }
            let pool = a.asset.as_deref().filter(|n| self.trail_materials.contains_key(*n));
            if !set.contains(&pool) {
                set.push(pool);
            }
        }
        let hide = !set.contains(&None);
        let out = set
            .into_iter()
            .flatten()
            .map(|asset| {
                let p = self.show.trail_props(slot, asset, t).cloned().unwrap_or(bsr_game::vivify::TrailProps { top: [0.0, 0.0, 1.0], bottom: [0.0; 3], duration: 0.4, sampling_frequency: 50, granularity: 60 });
                let params = bsr_game::saber_trail::TrailParams {
                    duration: p.duration,
                    sampling_frequency: p.sampling_frequency as f32,
                    granularity: p.granularity.max(0) as usize,
                    white_section: 0.1,
                    bottom: Vec3::new(0.0, 0.0, p.bottom[2]),
                    top: Vec3::new(0.0, 0.0, p.top[2]),
                };
                (self.trail_materials[asset], params)
            })
            .collect();
        (out, hide)
    }

    /// The prefab pools the slot gives an object on `tracks` at `t`, whether its own renderers hide, and the time of the
    /// newest assignment that applied.
    fn resolve<'a>(&self, slot: PrefabSlot, tracks: impl Iterator<Item = &'a str>, t: f32) -> (Vec<usize>, bool, f32) {
        let (mut out, mut hide, mut at) = (Vec::new(), false, 0.0f32);
        for track in tracks {
            let Some(list) = self.keyed.get(&(slot, track.to_string())) else { continue };
            // PrefabDictionary.AddPrefabPool / PrefabList.AddPool: {null} at the first assignment (the lists from the
            // start), Single clears, then the pool joins the set
            let mut set: Vec<Option<&str>> = vec![None];
            let mut touched = slot.is_list();
            for &i in list {
                let a = &self.show.assigns[i];
                if a.time > t {
                    break;
                }
                touched = true;
                at = at.max(a.time);
                if a.single {
                    set.clear();
                }
                // GetGameObjectPrefabPool: an asset the bundle lacks is the null pool
                let pool = a.asset.as_deref().filter(|n| self.index.contains_key(*n));
                if !set.contains(&pool) {
                    set.push(pool);
                }
            }
            if !touched || set.is_empty() {
                continue;
            }
            let mut has_null = false;
            for p in set {
                match p.and_then(|n| self.index.get(n)) {
                    Some(&k) if !out.contains(&k) => out.push(k),
                    Some(_) => {}
                    None => has_null = true,
                }
            }
            if !has_null {
                hide = true;
            }
        }
        (out, hide, at)
    }

    /// Whether the CutoutEffect never wrote its MPB values (the prefab reads its materials'): Noodle's patches skip a
    /// SetCutout equal to the current value (0 from creation). Objects are taken as fresh (pooled values not tracked).
    fn cutout_unset(level: &bsr_game::Level, cutout: f32) -> bool {
        level.mods.noodle && cutout.abs() < 1e-6
    }

    fn track_names<'a>(level: &'a bsr_game::Level, note: usize) -> impl Iterator<Item = &'a str> + 'a {
        let ids = level.notes.get(note).map_or(&[][..], |n| n.overrides.tracks());
        ids.iter().filter_map(move |&id| level.heck.as_ref().and_then(|h| h.tracks.get(id as usize)).map(|t| t.name.as_str()))
    }

    /// NotePrefabManager.HandleNoteWasSpawned for a live note (`color` its linear _Color, `cutout` (_CutoutTexOffset
    /// xyz, _Cutout)); true when its own renderers are off.
    pub fn note(&self, level: &bsr_game::Level, n: &bsr_game::NoteState, color: [f32; 4], cutout: [f32; 4], t: f32, out: &mut Vec<SkinnedObject>) -> bool {
        if self.main_culls(Self::track_names(level, n.note as usize), t) {
            return true;
        }
        let (prefabs, hide, _) = self.resolve(Self::note_slot(n), Self::track_names(level, n.note as usize), t);
        if !prefabs.is_empty() {
            let start = level.notes.get(n.note as usize).map_or(t, |d| d.spawn_time);
            let mut mpb = vec![("_Color", color)];
            if !Self::cutout_unset(level, cutout[3]) {
                mpb.push(("_Cutout", [cutout[3], 0.0, 0.0, 0.0]));
                mpb.push(("_CutoutTexOffset", [cutout[0], cutout[1], cutout[2], 0.0]));
            }
            for prefab in prefabs {
                out.push(SkinnedObject { prefab, parent: n.world, mpb: mpb.clone(), values: Vec::new(), start });
            }
        }
        hide
    }

    /// Whether prefab `k` is a custom note or wall model's part: in use from the start, with no assignment.
    fn custom_object_prefab(&self, k: usize) -> bool {
        let notes = self.custom_notes.iter().flat_map(|c| c.notes.iter().chain(&c.chains).chain([&c.bomb]).chain(c.debris.iter().flatten()));
        let walls = self.custom_walls.iter().flat_map(|c| [&c.core, &c.frame]);
        notes.chain(walls).any(|&p| p == Some(k))
    }

    /// CustomModels' InitNote + NoteVisuals for a live note: the child its color and kind show, under the note's cube
    /// (`parent`), ColorVisuals' SetSidedColor from the scheme's saber colors `sides` (linear). True when the note's
    /// own cube mesh is gone.
    pub fn custom_note(&self, level: &bsr_game::Level, n: &bsr_game::NoteState, parent: Mat4, sides: [[f32; 4]; 2], out: &mut Vec<SkinnedObject>) -> bool {
        use bsr_game::GameplayType as G;
        let Some(c) = &self.custom_notes else { return false };
        let side = usize::from(n.color == bsr_format::beatmap::ColorType::B);
        let (prefab, colored) = match n.gameplay {
            G::Normal => (c.notes[side + if n.cut_direction == 8 { 2 } else { 0 }], true),
            G::BurstSliderHead => (c.chains[side], true),
            G::BurstSliderElement => (c.chains[side + 2], true),
            G::Bomb => (c.bomb, false),
        };
        let Some(prefab) = prefab else { return false };
        let values = if colored { vec![("_Color", sides[side]), ("_OtherColor", sides[1 - side])] } else { Vec::new() };
        let start = level.notes.get(n.note as usize).map_or(0.0, |d| d.spawn_time);
        out.push(SkinnedObject { prefab, parent, mpb: Vec::new(), values, start });
        true
    }

    /// CustomModels' debris (DebrisVisuals.ShowDebris): the color's child under the half's mesh (`parent`), its slicable
    /// materials given the world cut point (pulled in past 0.04 m) and the half's cut normal.
    pub fn custom_debris(&self, level: &bsr_game::Level, s: &bsr_game::debris::DebrisState, parent: Mat4, sides: [[f32; 4]; 2], t: f32, out: &mut Vec<SkinnedObject>) -> bool {
        use bsr_game::GameplayType as G;
        let Some(c) = &self.custom_notes else { return false };
        let group = match s.gameplay {
            G::Normal => 0,
            G::BurstSliderHead => 1,
            G::BurstSliderElement => 2,
            G::Bomb => return false,
        };
        let side = usize::from(s.color == bsr_format::beatmap::ColorType::B);
        let Some(prefab) = c.debris[group][side] else { return false };
        let mut p = s.cut_point;
        let magnitude = p.length();
        if magnitude > 0.04 {
            p = p * 0.2 / magnitude.sqrt();
        }
        let n = s.cut_normal;
        let values = vec![("_Color", sides[side]), ("_OtherColor", sides[1 - side]), ("_SlicePos", [p.x, p.y, p.z, 0.0]), ("_CutPlane", [n.x, n.y, n.z, 0.0])];
        let start = level.notes.get(s.note as usize).map_or(t, |d| d.cut_at.min(t));
        out.push(SkinnedObject { prefab, parent, mpb: Vec::new(), values, start });
        true
    }

    /// DebrisPrefabManager.SpawnPrefab for a live debris piece.
    pub fn debris(&self, level: &bsr_game::Level, s: &bsr_game::debris::DebrisState, color: [f32; 4], t: f32, out: &mut Vec<SkinnedObject>) -> bool {
        use bsr_game::GameplayType as G;
        let slot = match s.gameplay {
            G::Normal => PrefabSlot::ColorNoteDebris,
            G::BurstSliderHead => PrefabSlot::BurstSliderDebris,
            G::BurstSliderElement => PrefabSlot::BurstSliderElementDebris,
            G::Bomb => return false,
        };
        let (prefabs, hide, _) = self.resolve(slot, Self::track_names(level, s.note as usize), t);
        if !prefabs.is_empty() {
            let start = level.notes.get(s.note as usize).map_or(t, |d| d.cut_at.min(t));
            let o = s.cutout_offset;
            let mut mpb = vec![("_Color", color), ("_CutPlane", s.cut_plane.to_array())];
            if !Self::cutout_unset(level, s.cutout) {
                mpb.push(("_Cutout", [s.cutout, 0.0, 0.0, 0.0]));
                mpb.push(("_CutoutTexOffset", [o.x, o.y, o.z, 0.0]));
            }
            for prefab in prefabs {
                out.push(SkinnedObject { prefab, parent: s.world, mpb: mpb.clone(), values: Vec::new(), start });
            }
        }
        hide
    }

    /// CustomModels' InitWall parts of a live wall: its Core and Frame on the game's part transforms with their
    /// MaterialPropertyBlocks, ColorVisuals' scheme color `scheme` (linear) and black _OtherColor as material values.
    pub fn custom_wall(&self, level: &bsr_game::Level, w: &WallValues, scheme: [f32; 4], start: f32, out: &mut Vec<SkinnedObject>) {
        let Some(c) = &self.custom_walls else { return };
        let values = vec![("_Color", scheme), ("_OtherColor", [0.0, 0.0, 0.0, 1.0])];
        let cutout = |offset: [f32; 4]| {
            if Self::cutout_unset(level, w.cutout) {
                Vec::new()
            } else {
                vec![("_Cutout", [w.cutout, 0.0, 0.0, 0.0]), ("_CutoutTexOffset", [offset[0], offset[1], offset[2], 0.0])]
            }
        };
        if let Some(prefab) = c.core {
            let size = Vec3::from(w.core_dims);
            let scale = size - Vec3::splat(WALL_CORE_OFFSET);
            let parent = w.world * Mat4::from_scale_rotation_translation(scale, Quat::IDENTITY, Vec3::new(0.0, size.y * 0.5, size.z * 0.5));
            let mut mpb = vec![("_Color", w.color), ("_AddColor", w.add), ("_UVScale", [scale.x, scale.y, scale.z, 0.0]), ("_UVManualOffset", [w.uv_offset, 0.0, 0.0, 0.0]), ("_TintColor", w.tint)];
            mpb.extend(cutout(w.core_offset));
            out.push(SkinnedObject { prefab, parent, mpb, values: values.clone(), start });
        }
        if let Some(prefab) = c.frame.filter(|_| w.frame_active) {
            let half = Vec3::from(w.frame_dims) * 0.5;
            let parent = w.world * Mat4::from_scale_rotation_translation(half, Quat::IDENTITY, Vec3::new(0.0, half.y, half.z));
            let mut mpb = vec![("_Color", w.color), ("_SizeParams", [half.x, half.y, half.z, WALL_FRAME_EDGE])];
            mpb.extend(cutout(w.frame_offset));
            out.push(SkinnedObject { prefab, parent, mpb, values, start });
        }
    }

    /// SaberPrefabManager for saber `hand` (0: SaberA); `color` the SetSaberManyColor _Color (linear), a custom saber's
    /// ColorVisuals color with `other` its _OtherColor. True when the saber model's renderers are off.
    pub fn saber(&self, hand: usize, saber: Mat4, color: [f32; 4], other: [f32; 4], t: f32, out: &mut Vec<SkinnedObject>) -> bool {
        let slot = if hand == 0 { PrefabSlot::SaberA } else { PrefabSlot::SaberB };
        let (prefabs, hide, at) = self.resolve(slot, std::iter::once(""), t);
        for prefab in prefabs {
            let (mpb, values) = if self.custom { (Vec::new(), vec![("_Color", color), ("_OtherColor", other)]) } else { (vec![("_Color", color)], Vec::new()) };
            out.push(SkinnedObject { prefab, parent: saber, mpb, values, start: at });
        }
        hide
    }

    /// Map-owned visuals win over a viewer's replacement of the default model, including additive assignments.
    pub fn owns_saber(&self, hand: usize, t: f32) -> bool {
        let (prefabs, hide, _) = self.resolve(if hand == 0 { PrefabSlot::SaberA } else { PrefabSlot::SaberB }, std::iter::once(""), t);
        hide || !prefabs.is_empty()
    }

    pub fn owns_trail(&self, hand: usize, t: f32) -> bool {
        let (materials, hide) = self.trails(hand, t);
        hide || !materials.is_empty()
    }

    /// Whether saber `hand`'s model renderers are off at `t` (the fake glows follow the model).
    pub fn hides_saber(&self, hand: usize, t: f32) -> bool {
        self.resolve(if hand == 0 { PrefabSlot::SaberA } else { PrefabSlot::SaberB }, std::iter::once(""), t).1
    }
}

pub struct VivifyRenderer {
    show: VivifyShow,
    pack: Pack,
    /// material index -> its container name (the events' `asset`)
    material_asset: Vec<Option<String>>,
    meshes: Vec<GpuMesh>,
    builtin: HashMap<i64, usize>,
    /// a game mesh a custom model draws ([`MeshRef::Game`]) -> index into `meshes`
    game_meshes: HashMap<String, usize>,
    /// the game meshes' Vivify vertex and index bytes, uploaded with the pack's meshes
    game_mesh_data: Vec<(String, Vec<u8>, Vec<u8>)>,
    /// per material, the properties a custom model's mod sets on it: [`SkinnedObject::values`] reach only these
    bound: Vec<Vec<String>>,
    textures: Vec<Option<GpuTexture>>,
    defaults: Defaults,
    programs: Vec<Option<GpuProgram>>,
    /// key -> index into `pipeline_list`
    pipelines: HashMap<PipeKey, usize>,
    pipeline_list: Vec<wgpu::RenderPipeline>,
    pipeline_ids: HashMap<PipeKey, u32>,
    /// their draws are skipped
    failed_pipelines: std::collections::HashSet<PipeKey>,
    /// the sample count the draws' `pipe` were resolved for
    pipe_samples: u32,
    plans: Vec<BlockPlan>,
    /// (program, block, material) -> index into `plans`
    plan_index: HashMap<(usize, usize, Option<usize>), usize>,
    arena: Arena,
    shared_blocks: Vec<(Region, usize, bool)>,
    shared_index: HashMap<String, usize>,
    /// the event values the plans read: (target, property, a color, the events writing it), evaluated once per frame
    dyn_keys: Vec<(Target, String, bool, bsr_game::vivify::Writers)>,
    dyn_index: HashMap<(Target, String), u16>,
    dyn_vals: Vec<Option<[f32; 4]>>,
    /// DXBC inline sampler states by Unity's packed value
    inline_samplers: HashMap<u32, wgpu::Sampler>,
    /// made with the first plan
    prop_index: Option<PropIndex>,
    instances: Vec<Instance>,
    clip_keys: Vec<Vec<Vec<f32>>>,
    draws: Vec<Draw>,
    blit_draws: Vec<BlitDraw>,
    blit_of_material: HashMap<usize, Vec<usize>>,
    frame_main: wgpu::Buffer,
    frame_blit: wgpu::Buffer,
    quad: GpuMesh,
    chain: Option<Chain>,
    flip_pipeline: wgpu::RenderPipeline,
    /// the flip back into the frame's target (alpha 1)
    flip_opaque: wgpu::RenderPipeline,
    flip_bgl: wgpu::BindGroupLayout,
    clamp_sampler: wgpu::Sampler,
    scene_format: wgpu::TextureFormat,
    depth_format: wgpu::TextureFormat,
    samples: u32,
    out_format: wgpu::TextureFormat,
    active: Vec<bool>,
    visible: Vec<bool>,
    order: Vec<usize>,
    /// this frame's Blits: BeforeMainEffect, AfterMainEffect
    steps: [Vec<BlitStep>; 2],
    named: Vec<NamedTexture>,
    /// target format -> (flip, copy)
    chain_pipes: HashMap<wgpu::TextureFormat, (wgpu::RenderPipeline, wgpu::RenderPipeline)>,
    /// the time [`Self::pending_capture`] was last asked for and the frames it answered
    captures: (f32, Vec<f32>),
    /// SetMaterialProperty `Texture`: the (material, property) pairs events set, and the textures they hold now
    tex_events: Vec<(usize, String)>,
    tex_overrides: HashMap<(usize, String), usize>,
    inputs: Option<FrameInputs>,
    last_time: f32,
    pub log: Vec<String>,
    /// the programs left out for exceeding the device's limits: the page warns once per program
    pub limit_skipped: Vec<String>,
    pub report: String,
    pub load_report: serde_json::Value,
    /// The game's `_TimeHelperOffset.y`: Beat Saber's shaders read `_Time.y + _TimeHelperOffset.y` (the renderer's
    /// shader clock), a map's shaders the raw `_Time.y`. 0 when unknown (the page).
    pub time_helper_offset: f32,
    /// AssignObjectPrefab, shared with the objects renderer
    pub skins: Option<std::sync::Arc<ObjectSkins>>,
    /// per skin prefab: its pooled instances
    pools: Vec<Vec<usize>>,
    /// this frame's ForwardBase main light: (_WorldSpaceLightPos0, _LightColor0 linear)
    light: Option<([f32; 4], [f32; 4])>,
    ambient: Ambient,
    psys_slots: Vec<PsysSlot>,
    /// (instance, node, parameters) of every enabled ParticleSystemForceField
    field_nodes: Vec<(usize, usize, std::rc::Rc<bsr_particles::field::FieldParams>)>,
    /// (instance, node, collider index, shape in the node's space) of every enabled non-trigger collider; the shapes by
    /// their pack data; the collision world (rebuilt when the active set or a pose changes)
    collider_nodes: Vec<(usize, usize, usize, std::rc::Rc<bsr_particles::collide::Geom>)>,
    collider_geoms: HashMap<(i64, u64), std::rc::Rc<bsr_particles::collide::Geom>>,
    collision_world: Option<std::rc::Rc<bsr_particles::collide::CollisionWorld>>,
    /// diagnostic (bsr-shot --vivify-no-collisions)
    pub collisions_off: bool,
    /// diagnostic (bsr-shot --vivify-dump-before): keep the image after the BeforeMainEffect Blits, GL-oriented
    pub dump_before: bool,
    before_dump: Option<wgpu::Texture>,
    /// comparisons (bsr-shot --vivify-harness-play): the size the CreateScreenTexture textures derive from instead of
    /// the frame's (Vivify sizes them from the camera's first frame once)
    pub screen_base: Option<[u32; 2]>,
    /// diagnostic (bsr-shot --vivify-particle-states <path part>): the matching systems' particles after the next frame
    pub particle_debug: Option<(String, Vec<String>)>,
    /// comparisons: (instance, system) anchored on the game's random sequence
    particle_anchored: Vec<(usize, usize)>,
    video_frames: Vec<crate::vivify_video::VideoFrame>,
    psys: Option<crate::vivify_particles::ParticleExpander>,
    /// the last frame's CPU ms per part (native only: wasm has no clock here)
    pub frame_cost: Vec<(&'static str, f64)>,
    encode_ms: std::cell::Cell<f64>,
    /// this frame's particle simulation / expansion (ms)
    psys_cost: (f64, f64),
    /// diagnostic (bsr-shot --vivify-ab): only the draws and Blits of programs of this shader
    pub only_shader: Option<String>,
    /// diagnostic (bsr-shot --vivify-mpb): AssignObjectPrefab MaterialPropertyBlock values replaced by name
    pub mpb_override: Vec<(String, [f32; 4])>,
    /// diagnostic (bsr-shot --vivify-ambient r,g,b): a flat linear ambient
    pub ambient_override: Option<[f32; 3]>,
    /// per prefab event its tracks' ids, for the Heck at that address
    track_ids: Option<(usize, Vec<Vec<u32>>)>,
    /// the last [`Self::set_tracks`]'s song time and per event (parent world matrix, root local pose)
    track_roots: (f32, Vec<Option<(Mat4, (Vec3, Quat, Vec3))>>),
    /// GrabPass texture names ("" as `_GrabTexture`)
    screen_names: Vec<String>,
    screen: Option<ScreenTextures>,
    scene_flip: Option<wgpu::RenderPipeline>,
    /// this frame's grabs in draw order: (position in `order`, index into `screen_names`)
    grabs: Vec<(usize, usize)>,
    skinned: Vec<SkinnedSlot>,
    skinner: Option<crate::vivify_skin::SkinExpander>,
    /// (saber, material, rows) -> (instance, mesh): one node at the origin (the trail mesh is world space)
    /// (hand, slot, material, granularity) -> (instance, mesh)
    trail_slots: HashMap<(usize, usize, usize, usize), (usize, usize)>,
    /// a program samples `_CameraDepthTexture` (the ShadowCaster draws exist then)
    depth_used: bool,
    /// a draw or Blit sampling it shows this frame
    depth_now: bool,
    /// the renderer's own depth pass runs this frame (the casters draw into it too)
    pub env_depth: bool,
    depth_copy: Option<(wgpu::RenderPipeline, wgpu::BindGroupLayout)>,
    depth_sampler: wgpu::Sampler,
    vertex_lights: VertexLights,
    /// per material its switchable-keyword states (bits of its `switches`)
    material_masks: Vec<u32>,
    /// the light lifetimes in which a vertex light can / surely shines, deciding which VERTEXLIGHT_ON variants an
    /// instance gets draws for
    light_spans: Option<(Vec<(f32, f32)>, Vec<(f32, f32)>)>,
    /// for the load report's "vertexLights"
    light_notes: Vec<String>,
    light_tally: [usize; 3],
    building_span: (f32, f32),
    background: Option<Background>,
    pipe_events: PipelineEvents,
    /// the prefab cameras (instance, node) rendering into a RenderTexture
    cameras: Vec<(usize, usize)>,
    /// the last frame's: (instance, node, draws, ms)
    camera_frames: Vec<(usize, usize, usize, f64)>,
    /// per camera RenderTexture the song time of the frame that last rendered into it
    camera_content: HashMap<usize, f32>,
    /// per camera its active spans (made when a seek first needs them)
    camera_spans: HashMap<(usize, usize), Vec<(f32, f32)>>,
    /// (instance, texture) of the materials' own slots holding a RenderTexture
    rt_reads: Option<Vec<(usize, usize)>>,
    /// a depth-only RenderTexture's depth into its half-float colour texture
    camera_depth_copy: Option<(wgpu::RenderPipeline, wgpu::BindGroupLayout)>,
    blit_pool: BlitPool,
    probes: Vec<GpuProbe>,
    /// the draws sampling `unity_SpecCube0` (their bind groups follow the probe picked each frame)
    cube_draws: Vec<usize>,
    /// the last frame's: (probe, draws, ms, the six fills' ms)
    probe_frames: Vec<(usize, usize, f64, f64)>,
    /// per (draw, cube face) the draw's uniform regions and bind group in a probe's pass
    probe_groups: HashMap<(usize, u8), (Vec<Region>, wgpu::BindGroup)>,
    /// the RenderSettings.skybox materials a probe's Skybox clear draws: (material, sky instance, its pass draws)
    skies: Vec<(usize, usize, Vec<usize>)>,
    /// diagnostic (bsr-shot --vivify-no-probes)
    pub probes_off: bool,
    /// diagnostic (bsr-shot --vivify-no-stencil, set before the first frame)
    pub stencil_off: bool,
    /// diagnostic (bsr-shot --vivify-hide-materials a,b)
    pub hide_materials: Vec<String>,
    /// [`Self::hold`]: the song time it last saw, and the keys a held frame waits for (since that clock ms)
    hold_last: f32,
    hold_keys: Option<(Vec<PipeKey>, f64)>,
    /// per geometry program its pre-pass pipelines (a tessellation program's three: [`TESS_ENTRIES`])
    geo_pipes: HashMap<usize, Vec<wgpu::ComputePipeline>>,
    /// programs whose asynchronous pre-pass compile started
    geo_primed: std::collections::HashSet<usize>,
    geo_out: HashMap<usize, GeoOut>,
    /// per (draw, probe face) the pre-pass's bind group
    geo_faces: HashMap<(usize, u8), wgpu::BindGroup>,
    /// stands in for a draw's record buffer until its first frame
    geo_placeholder: wgpu::Buffer,
    geo_bytes: u64,
    tess_check: std::cell::RefCell<TessCheck>,
    last_active: Vec<f32>,
    /// this frame's pre-passed (draws, primitives)
    geo_frame: std::cell::Cell<(usize, u64)>,
    /// (the draw count when listed, the geometry draws)
    geo_list: (usize, Vec<usize>),
    /// the geometry draws the main pass shows now
    geo_main: Vec<usize>,
    /// a material switches SHADOWS_SCREEN (the casters and the depth texture exist then)
    shadows_used: bool,
    /// per material the bit of SHADOWS_SCREEN in its `switches` (0: none)
    shadow_bits: Vec<u32>,
    /// None: the main light casts no shadows now
    shadow: Option<shadows::ShadowFrame>,
    shadow_map: Option<(wgpu::Texture, wgpu::TextureView, [u32; 2])>,
    shadow_collect: Option<shadows::Collect>,
    /// this frame's (casters drawn, ms)
    shadow_stats: (usize, f64),
    /// diagnostic (bsr-shot --vivify-no-shadows)
    pub shadows_off: bool,
    /// the draws of the materials' ForwardAdd passes
    add_draws: std::collections::HashSet<usize>,
    /// the draws of LightMode "Vertex" passes: only a VertexLit camera draws them (`vlit_now`), and only them (with the
    /// passes without a LightMode)
    vlit_draws: std::collections::HashSet<usize>,
    vlit_now: std::cell::Cell<bool>,
    /// per add draw this frame's per-pixel lights reaching it (indices into `vertex_lights.pixel`; drawn once per light
    /// with probe-face groups [`ADD_FACE`] + k)
    add_lit: HashMap<usize, Vec<u8>>,
    /// Unity's point-light falloff texture `_LightTexture0`
    falloff: Option<(wgpu::Texture, wgpu::TextureView, wgpu::Sampler)>,
    /// the AudioLink mod's global `_AudioTexture` stand-in and its theme colours (row 23)
    audio_link: Option<(wgpu::Texture, wgpu::TextureView, wgpu::Sampler)>,
    audio_theme: [[f32; 4]; 4],
    audio_theme_dirty: bool,
    /// diagnostic readback of the AudioLink texture
    audio_link_read: Option<Readback>,
    /// the live CreateCamera cameras' textures
    layer_cams: Vec<LayerCam>,
    layer_depth_copy: Option<(wgpu::RenderPipeline, wgpu::BindGroupLayout)>,
    /// the game-layer cameras' pass targets by size
    game_targets: HashMap<[u32; 2], GameTargets>,
    /// the copy into a RenderTexture by its colour format
    game_copy: HashMap<(wgpu::TextureFormat, bool), (wgpu::RenderPipeline, wgpu::BindGroupLayout)>,
    /// [`Self::key_first_uses`]'s draw keys per mirroring state seen, with their first use
    mirror_keys: Vec<(PipeKey, f32)>,
}

/// The Unity layers of the game's own renderers (environment 0, 4, 5, 13, 14, 19, 27, 28; notes 8, debris 9, walls
/// 11 / 27 / 0, sabers 12; not the shockwave's 17): a prefab camera seeing one also renders the game.
pub const GAME_LAYERS: u32 = (1 << 0) | (1 << 4) | (1 << 5) | (1 << 8) | (1 << 9) | (1 << 11) | (1 << 12) | (1 << 13) | (1 << 14) | (1 << 19) | (1 << 27) | (1 << 28);

/// The environment and object draws a game-layer prefab camera renders. No bloom fog: BloomPrePass enables
/// ENABLE_BLOOM_FOG only around the main camera's render.
pub trait GameLayers {
    /// `view`: world -> camera in the engine's left-handed space; `proj`: reversed Z; `backward`: an orthographic
    /// camera's view direction toward it. Written before the camera's submission.
    fn write_frame(&self, queue: &wgpu::Queue, view: Mat4, proj: Mat4, eye: Vec3, size: [u32; 2], near: f32, far: f32, backward: Option<Vec3>);
    /// The main pass's render-queue segments.
    fn segments(&self) -> &[(i32, i32)];
    /// Segment `k`'s environment draws and beatmap objects on the layers of `mask`.
    fn encode_segment<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>, k: usize, mask: u32);
}

/// A game-layer camera pass's targets (the main pass's formats and samples, at the camera's viewport size).
struct GameTargets {
    /// None at one sample
    msaa: Option<wgpu::TextureView>,
    resolved: wgpu::TextureView,
    depth: wgpu::TextureView,
    /// the song time a camera last rendered with them (released [`GEO_IDLE`] seconds later)
    used: f32,
}

/// Uniform buffers the Blit steps fill: those before `cursor` are this frame's.
#[derive(Default)]
struct BlitPool {
    buffers: Vec<wgpu::Buffer>,
    cursor: usize,
}

/// Unity's `_LastCameraDepthTexture` is the last camera's: the main one.
const DEPTH_TEXTURES: [&str; 2] = ["_CameraDepthTexture", "_LastCameraDepthTexture"];

/// The screen-space shadow mask in the SHADOWS_SCREEN programs (AutoLight.cginc).
const SHADOW_MASK_NAME: &str = "_ShadowMapTexture";

/// The shadow cascades among a draw's probe-face groups: cascade c is 16 + c.
const SHADOW_FACE: u8 = 16;

/// A ForwardAdd draw's per-pixel lights among its probe-face groups: light k is 32 + k.
const ADD_FACE: u8 = 32;

/// Unity's point-light falloff texture (builtintex LightAttenuation, 1024 x 1 R16): 1 / (1 + 25 s) faded linearly to 0
/// over s in [0.64, 1], the last texel 0; read at s = |light-space position|².
fn falloff_texels() -> Vec<f32> {
    let n = 1024;
    (0..n)
        .map(|i| {
            if i >= n - 1 {
                return 0.0;
            }
            let s = i as f32 / n as f32;
            let a = 1.0 / (1.0 + 25.0 * s);
            let a = if s < 0.64 { a } else if s > 1.0 { 0.0 } else { a * (1.0 - (s - 0.64) / 0.36) };
            ((a * 65535.0 + 0.5) as u32).min(65535) as f32 / 65535.0
        })
        .collect()
}

/// f32 -> IEEE half (rounded to nearest; subnormals kept).
fn f16_bits(v: f32) -> u16 {
    let b = v.to_bits();
    let sign = ((b >> 16) & 0x8000) as u16;
    let exp = ((b >> 23) & 0xff) as i32 - 127 + 15;
    let mant = b & 0x7f_ffff;
    if v == 0.0 || exp < -10 {
        return sign;
    }
    if exp >= 31 {
        return sign | 0x7c00;
    }
    if exp <= 0 {
        let m = mant | 0x80_0000;
        let shift = (14 - exp) as u32;
        return sign | (((m >> shift) + ((m >> (shift - 1)) & 1)) as u16);
    }
    sign | ((((exp as u32) << 10) | (mant >> 13)) + ((mant >> 12) & 1)) as u16
}

fn f16_value(h: u16) -> f32 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exp = ((h >> 10) & 0x1f) as i32;
    let mant = (h & 0x3ff) as f32;
    sign * match exp {
        0 => mant * (2.0f32).powi(-24),
        31 => {
            if mant == 0.0 {
                f32::INFINITY
            } else {
                f32::NAN
            }
        }
        _ => (1.0 + mant / 1024.0) * (2.0f32).powi(exp - 15),
    }
}

/// [`falloff_texels`] as Rgba16Float (WebGPU core has no R16Unorm; halves keep the 16-bit values within 2.5e-4).
fn make_falloff(device: &wgpu::Device, queue: &wgpu::Queue) -> (wgpu::Texture, wgpu::TextureView, wgpu::Sampler) {
    let texels: Vec<u16> = falloff_texels().iter().flat_map(|&v| [f16_bits(v); 4]).collect();
    let t = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some("vivify UnityAttenuation"),
            size: wgpu::Extent3d { width: 1024, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        bytemuck::cast_slice(&texels),
    );
    let v = t.create_view(&Default::default());
    let s = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("vivify UnityAttenuation"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
    (t, v, s)
}

/// The AudioLink mod's global texture.
const AUDIO_LINK_TEXTURE: &str = "_AudioTexture";
const AUDIO_LINK_SIZE: (u32, u32) = (128, 64);
/// ALPASS_THEME_COLOR0..3 at x 0..3.
const AUDIO_LINK_THEME_ROW: u32 = 23;

/// [`AUDIO_LINK_TEXTURE`]'s stand-in: zero (no audio analysis: silence) but for the theme colours.
fn make_audio_link(device: &wgpu::Device) -> (wgpu::Texture, wgpu::TextureView, wgpu::Sampler) {
    let t = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("vivify AudioLink"),
        size: wgpu::Extent3d { width: AUDIO_LINK_SIZE.0, height: AUDIO_LINK_SIZE.1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        // COPY_SRC: the diagnostic readback
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let v = t.create_view(&Default::default());
    let s = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("vivify AudioLink"), ..Default::default() });
    (t, v, s)
}

/// AudioLink's theme colours as the Beat Saber mod fills them: the light scheme's environmentColor0, environmentColor1
/// and their boost colours (falling back to the normal ones), linear (matches the game's `_AudioTexture` row 23).
pub fn audio_link_theme(scheme: &bsr_game::lights::LightColorScheme) -> [[f32; 4]; 4] {
    let lin = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    let slot = |n: &str| scheme.slot(n).unwrap_or([0.0, 0.0, 0.0, 1.0]);
    ["color0", "color1", "color0Boost", "color1Boost"].map(|n| {
        let c = slot(n);
        [lin(c[0]), lin(c[1]), lin(c[2]), 1.0]
    })
}

/// Seconds of song time an instance stays inactive before its geometry record buffers are released.
const GEO_IDLE: f32 = 2.0;

/// A CreateScreenTexture texture's format from its `colorFormat` (`out`: the default).
fn screen_texture_format(s: &bsr_game::vivify::ScreenTextureEvent, out: wgpu::TextureFormat) -> wgpu::TextureFormat {
    match s.format.as_deref() {
        Some("R8") => wgpu::TextureFormat::R8Unorm,
        // 32-bit floats are not filterable in WebGPU core: their half forms
        Some("RHalf") | Some("RFloat") => wgpu::TextureFormat::R16Float,
        Some("RGHalf") | Some("RGFloat") => wgpu::TextureFormat::Rg16Float,
        Some("ARGBHalf") | Some("DefaultHDR") | Some("ARGBFloat") => wgpu::TextureFormat::Rgba16Float,
        _ => out,
    }
}

/// A key first shown only before the load's time sorts after every later one (this + its time).
const BEFORE_START: f32 = 1.0e6;

/// A Trilight ambient's SH for one channel as UpdateFinalAmbientProbe makes it (a 2 x 2 texel cubemap projected on SH
/// L2, cosine-convolved), as ShadeSH9 reads it: (unity_SHA.w, unity_SHA.y, unity_SHB.z, unity_SHC).
fn trilight_sh(sky: f32, equator: f32, ground: f32) -> (f32, f32, f32, f32) {
    let k = sky + ground - 2.0 * equator;
    let c0 = (sky + ground + 4.0 * equator) / 6.0 - 5.0 * k / 96.0;
    let c1 = (sky - ground) / (3.0 * 1.5f32.sqrt());
    let c2 = 15.0 * k / 96.0;
    (c0 + 0.5 * c2, c1, -0.5 * c2, -0.5 * c2)
}

/// An event's duration counts at most this far past its start (s) when sampling first uses.
const EVENT_SPAN_CAP: f32 = 600.0;

/// The song times [`VivifyRenderer::key_first_uses`] samples from `t0` on (denser near `t0`, every spawn and the frame
/// after it), and the times before `t0` for a seek back.
fn first_use_samples(t0: f32, end: f32, spawns: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let mut forward: Vec<f32> = vec![t0];
    forward.extend((1..=8).map(|k| t0 + 0.25 * k as f32));
    forward.extend((3..=60).map(|k| t0 + k as f32));
    // counted, not accumulated: an f32 time stops advancing by 3 s past 2^26 s (maps with ~1e9-beat events)
    let steps = if end > t0 + 63.0 { ((end - (t0 + 63.0)) / 3.0).floor() as usize } else { 0 };
    forward.extend((0..=steps).map(|k| t0 + 63.0 + 3.0 * k as f32).filter(|&t| t <= end));
    for &s in spawns {
        if s > t0 && s <= end {
            forward.push(s);
            forward.push(s + 0.05);
        }
    }
    forward.retain(|&t| t <= end || t == t0);
    forward.sort_by(f32::total_cmp);
    forward.dedup();
    let mut backward: Vec<f32> = (0..).map(|k| 3.0 * k as f32).take_while(|&t| t < t0).collect();
    backward.extend(spawns.iter().copied().filter(|&s| s < t0));
    backward.sort_by(f32::total_cmp);
    backward.dedup();
    (forward, backward)
}

fn is_depth_texture(name: &str) -> bool {
    DEPTH_TEXTURES.contains(&name)
}

/// The sampler bindings that read the camera's depth texture (unfilterable R32Float: bound non-filtering): its own
/// sampler and every sampler a sample instruction pairs it with.
fn depth_samplers(refl: &pack::Reflection) -> Vec<u32> {
    let depth: Vec<&pack::TextureSlot> = refl.textures.iter().filter(|t| is_depth_texture(&t.name) && !t.shadow).collect();
    if depth.is_empty() {
        return Vec::new();
    }
    let mut v: Vec<u32> = depth.iter().map(|t| t.sampler_binding).collect();
    v.extend(refl.sampled.iter().filter(|(t, _)| depth.iter().any(|d| d.texture_binding == *t)).map(|(_, s)| *s));
    v.sort();
    v.dedup();
    v
}

/// The depth pass's reversed-Z depth into `_CameraDepthTexture`: R32Float, rows bottom-up, values as they are (Unity's
/// D3D11 depth texture is reversed too).
const DEPTH_COPY_WGSL: &str = "
@group(0) @binding(0) var depth: texture_depth_2d;
@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
}
@fragment fn fs(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(depth));
    let src = vec2<i32>(i32(p.x), size.y - 1 - i32(p.y));
    return vec4<f32>(textureLoad(depth, src, 0), 0.0, 0.0, 1.0);
}
// (Vivify 9) a depth-only RenderTexture's depth as its colour, rows as they are (the camera drew it GL-oriented)
@fragment fn fs_same(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(textureLoad(depth, vec2<i32>(p.xy), 0), 0.0, 0.0, 1.0);
}
";

/// A game-layer camera's resolved pass (rows top-down) into its RenderTexture's viewport, rows flipped (GL-oriented),
/// texel for texel.
const GAME_COPY_WGSL: &str = "
@group(0) @binding(0) var src: texture_2d<f32>;
struct V { @builtin(position) p: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs(@builtin(vertex_index) i: u32) -> V {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    // (uv 0..1 over the viewport: the triangle reaches 3 in clip space, 2 in uv)
    return V(vec4<f32>(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0), vec2<f32>(x, y));
}
fn copied(v: V) -> vec4<f32> {
    let size = vec2<i32>(textureDimensions(src));
    // uv.y = 0 at the viewport's bottom (clip y -1): the RenderTexture's last rows hold the image's top, the pass's
    // first rows; at its top (the texture's row 0) the image's bottom
    let t = clamp(vec2<i32>(floor(v.uv * vec2<f32>(size))), vec2<i32>(0), size - 1);
    return textureLoad(src, t, 0);
}
@fragment fn fs(v: V) -> @location(0) vec4<f32> {
    return copied(v);
}
// (Vivify 21) into a float stand-in of a signed normalized RenderTexture: the format's range
@fragment fn fs_snorm(v: V) -> @location(0) vec4<f32> {
    return clamp(copied(v), vec4<f32>(-1.0), vec4<f32>(1.0));
}
";

/// `snorm`: a signed normalized RenderTexture drawn as float (values clamped to [-1, 1]).
fn game_copy_pipeline(device: &wgpu::Device, format: wgpu::TextureFormat, snorm: bool) -> (wgpu::RenderPipeline, wgpu::BindGroupLayout) {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("vivify game camera copy"), source: wgpu::ShaderSource::Wgsl(GAME_COPY_WGSL.into()) });
    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("vivify game camera copy"),
        entries: &[wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None }],
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("vivify game camera copy"), bind_group_layouts: &[Some(&bgl)], ..Default::default() });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("vivify game camera copy"),
        layout: Some(&layout),
        vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some(if snorm { "fs_snorm" } else { "fs" }), compilation_options: Default::default(), targets: &[Some(format.into())] }),
        multiview_mask: None,
        cache: None,
    });
    (pipeline, bgl)
}

/// A [`DEPTH_COPY_WGSL`] pipeline (fragment entry `fs`) into a colour target of `format`, and its layout.
fn depth_copy_pipeline(device: &wgpu::Device, label: &str, fs: &str, format: wgpu::TextureFormat) -> (wgpu::RenderPipeline, wgpu::BindGroupLayout) {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl(DEPTH_COPY_WGSL.into()) });
    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None }],
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some(label), bind_group_layouts: &[Some(&bgl)], ..Default::default() });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some(fs), compilation_options: Default::default(), targets: &[Some(format.into())] }),
        multiview_mask: None,
        cache: None,
    });
    (pipeline, bgl)
}

/// A full-screen pass of a [`depth_copy_pipeline`] reading depth view `src` into `dst` (cleared black first).
fn depth_copy_pass(device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, label: &str, (pipeline, bgl): &(wgpu::RenderPipeline, wgpu::BindGroupLayout), src: &wgpu::TextureView, dst: &wgpu::TextureView) {
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some(label), layout: bgl, entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(src) }] });
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: dst, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
        ..Default::default()
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &group, &[]);
    pass.draw(0..3, 0..1);
}

/// Whether `spans` (sorted by start; [start, end)) together cover [a, b). An infinite `a` (a pooled instance's
/// whole-song lifetime) is never covered.
fn spans_cover(spans: &[(f32, f32)], a: f32, b: f32) -> bool {
    let mut covered = a;
    for &(s, e) in spans {
        if covered >= b || s > covered {
            break;
        }
        covered = covered.max(e);
    }
    a.is_finite() && covered >= b
}

/// The pre-pass workgroups (x, y) for `n` invocations (65535 per row).
fn geo_groups(n: u32) -> (u32, u32) {
    let groups = n.div_ceil(pack::GEOMETRY_WORKGROUP);
    if groups > 65535 {
        (65535, groups.div_ceil(65535))
    } else {
        (groups, 1)
    }
}

/// 0 in wasm.
#[cfg(not(target_arch = "wasm32"))]
fn clock_ms() -> f64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() * 1000.0
}

#[cfg(target_arch = "wasm32")]
fn clock_ms() -> f64 {
    0.0
}

/// Unity's ambient as the shaders read it (unity_SHAr ... unity_SHC, unity_AmbientSky / Equator / Ground), linear.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Ambient {
    sh: [[f32; 4]; 7],
    sky: [f32; 4],
    equator: [f32; 4],
    ground: [f32; 4],
}

fn texture_1x1(device: &wgpu::Device, queue: &wgpu::Queue, rgba: [u8; 4], dim: TexDim, sampler: &wgpu::Sampler) -> GpuTexture {
    let (layers, dimension, view_dim) = match dim {
        TexDim::Cube | TexDim::CubeArray => (6, wgpu::TextureDimension::D2, wgpu::TextureViewDimension::Cube),
        TexDim::D3 => (1, wgpu::TextureDimension::D3, wgpu::TextureViewDimension::D3),
        TexDim::D2Array => (1, wgpu::TextureDimension::D2, wgpu::TextureViewDimension::D2Array),
        TexDim::D2 => (1, wgpu::TextureDimension::D2, wgpu::TextureViewDimension::D2),
    };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("vivify default"),
        size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: layers },
        mip_level_count: 1,
        sample_count: 1,
        dimension,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let data: Vec<u8> = (0..layers).flat_map(|_| rgba).collect();
    queue.write_texture(
        tex.as_image_copy(),
        &data,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4), rows_per_image: Some(1) },
        wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: layers },
    );
    let view = tex.create_view(&wgpu::TextureViewDescriptor { dimension: Some(view_dim), ..Default::default() });
    GpuTexture { view, sampler: sampler.clone(), size: [1, 1], dim, target: None }
}

fn unity_blend(f: i64) -> wgpu::BlendFactor {
    use wgpu::BlendFactor::*;
    match f {
        0 => Zero,
        1 => One,
        2 => Dst,
        3 => Src,
        4 => OneMinusDst,
        5 => SrcAlpha,
        6 => OneMinusSrc,
        7 => DstAlpha,
        8 => OneMinusDstAlpha,
        9 => SrcAlphaSaturated,
        10 => OneMinusSrcAlpha,
        _ => One,
    }
}

fn unity_op(o: i64) -> wgpu::BlendOperation {
    use wgpu::BlendOperation::*;
    match o {
        1 => Subtract,
        2 => ReverseSubtract,
        3 => Min,
        4 => Max,
        _ => Add,
    }
}

fn blend_component(src: i64, dst: i64, op: i64) -> wgpu::BlendComponent {
    let operation = unity_op(op);
    // WebGPU: min / max take factors one
    let (s, d) = if matches!(operation, wgpu::BlendOperation::Min | wgpu::BlendOperation::Max) {
        (wgpu::BlendFactor::One, wgpu::BlendFactor::One)
    } else {
        (unity_blend(src), unity_blend(dst))
    };
    wgpu::BlendComponent { src_factor: s, dst_factor: d, operation }
}

/// Unity's ZTest through this engine's reversed Z (as Unity flips it on D3D11).
fn ztest(z: i64) -> wgpu::CompareFunction {
    use wgpu::CompareFunction::*;
    match z {
        1 => Never,
        2 => Greater,
        3 => Equal,
        4 => GreaterEqual,
        5 => Less,
        6 => NotEqual,
        7 => LessEqual,
        _ => Always,
    }
}

fn color_writes(mask: i64) -> wgpu::ColorWrites {
    // Unity ColorWriteMask: A 1, B 2, G 4, R 8
    let mut w = wgpu::ColorWrites::empty();
    if mask & 8 != 0 {
        w |= wgpu::ColorWrites::RED;
    }
    if mask & 4 != 0 {
        w |= wgpu::ColorWrites::GREEN;
    }
    if mask & 2 != 0 {
        w |= wgpu::ColorWrites::BLUE;
    }
    if mask & 1 != 0 {
        w |= wgpu::ColorWrites::ALPHA;
    }
    w
}

/// A node's ParticleSystemRenderer's serialized enabled flag.
fn particle_renderer_enabled(n: &bsr_vivify::pack::NodeT) -> bool {
    n.particle.as_ref().is_none_or(|p| p.tag["renderer"]["m_Enabled"].as_bool() != Some(false))
}

/// A node's renderer's serialized enabled flag: what a pose without a Renderer.enabled curve counts as when Animator
/// poses mix.
fn renderer_enabled_own(n: &bsr_vivify::pack::NodeT) -> bool {
    match n.renderers.first() {
        Some(r) => r.enabled,
        None => particle_renderer_enabled(n),
    }
}

/// The materials a renderer's slot can show: its own, then each material the clips swap into it, once each.
fn slot_options(base: Option<usize>, swapped: &[usize]) -> Vec<usize> {
    let mut o: Vec<usize> = base.into_iter().collect();
    for &m in swapped {
        if !o.contains(&m) {
            o.push(m);
        }
    }
    o
}

fn state_key(s: &RenderStateDesc) -> [i64; STATE_KEY] {
    let b = s.blend.unwrap_or([-1; 6]);
    let mut k = [0i64; STATE_KEY];
    k[..12].copy_from_slice(&[b[0], b[1], b[2], b[3], b[4], b[5], s.color_mask, s.zwrite as i64, s.ztest, s.cull, s.offset.0.to_bits() as i64, s.offset.1.to_bits() as i64]);
    if let Some(st) = &s.stencil {
        k[12] = 1;
        k[13] = st.reference;
        k[14] = st.read_mask;
        k[15] = st.write_mask;
        k[16..20].copy_from_slice(&st.front);
        k[20..24].copy_from_slice(&st.back);
    }
    k
}

/// Unity CompareFunction as a stencil test (not flipped: the reversed Z only concerns depth).
fn stencil_compare(c: i64) -> wgpu::CompareFunction {
    use wgpu::CompareFunction::*;
    match c {
        1 => Never,
        2 => Less,
        3 => Equal,
        4 => LessEqual,
        5 => Greater,
        6 => NotEqual,
        7 => GreaterEqual,
        _ => Always,
    }
}

fn stencil_op(o: i64) -> wgpu::StencilOperation {
    use wgpu::StencilOperation::*;
    match o {
        1 => Zero,
        2 => Replace,
        3 => IncrementClamp,
        4 => DecrementClamp,
        5 => Invert,
        6 => IncrementWrap,
        7 => DecrementWrap,
        _ => Keep,
    }
}

fn stencil_face(f: &[i64]) -> wgpu::StencilFaceState {
    wgpu::StencilFaceState { compare: stencil_compare(f[0]), pass_op: stencil_op(f[1]), fail_op: stencil_op(f[2]), depth_fail_op: stencil_op(f[3]) }
}

fn grab_texture_name(name: &str) -> &str {
    if name.is_empty() {
        "_GrabTexture"
    } else {
        name
    }
}

/// Unity Quaternion.Euler (degrees; Z, then X, then Y).
fn euler(v: [f32; 3]) -> Quat {
    let [x, y, z] = v.map(f32::to_radians);
    Quat::from_rotation_y(y) * Quat::from_rotation_x(x) * Quat::from_rotation_z(z)
}

/// Unity's Quaternion.eulerAngles (degrees; the inverse of [`euler`]).
fn euler_of(q: Quat) -> [f32; 3] {
    // R = Ry Rx Rz: x = asin(-m21) with m21 = 2 (yz - wx)
    let (x, y, z, w) = (q.x, q.y, q.z, q.w);
    let sx = (-2.0 * (y * z - w * x)).clamp(-1.0, 1.0);
    let ax = sx.asin();
    let (ay, az) = if sx.abs() < 0.9999 {
        ((2.0 * (x * z + w * y)).atan2(1.0 - 2.0 * (x * x + y * y)), (2.0 * (x * y + w * z)).atan2(1.0 - 2.0 * (x * x + z * z)))
    } else {
        ((-2.0 * (x * z - w * y)).atan2(1.0 - 2.0 * (y * y + z * z)), 0.0)
    };
    [ax.to_degrees(), ay.to_degrees(), az.to_degrees()]
}

fn upload_mesh(device: &wgpu::Device, vertices: &[u8], indices: &[u8], submeshes: Vec<(u32, u32, i32)>) -> GpuMesh {
    let v = if vertices.is_empty() { vec![0u8; STRIDE as usize] } else { vertices.to_vec() };
    let i = if indices.is_empty() { vec![0u8; 12] } else { indices.to_vec() };
    let radius = v
        .chunks_exact(STRIDE as usize)
        .map(|c| {
            let f = |k: usize| f32::from_le_bytes([c[4 * k], c[4 * k + 1], c[4 * k + 2], c[4 * k + 3]]);
            (f(0) * f(0) + f(1) * f(1) + f(2) * f(2)).sqrt()
        })
        .filter(|r| r.is_finite())
        .fold(0.0f32, f32::max);
    // STORAGE: a geometry program's vertex module pulls them
    GpuMesh {
        vb: crate::shared_assets::buffer(device, "vivify vertices", &v, wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::STORAGE),
        ib: crate::shared_assets::buffer(device, "vivify indices", &i, wgpu::BufferUsages::INDEX | wgpu::BufferUsages::STORAGE),
        submeshes,
        radius,
        index_count: (indices.len() / 4) as u32,
    }
}

/// Unity's built-in primitives in the pack's vertex layout.
fn builtin_mesh(device: &wgpu::Device, path_id: i64) -> Option<GpuMesh> {
    let (vb, ib) = builtin_mesh_data(path_id)?;
    let count = ib.len() as u32;
    Some(upload_mesh(device, bytemuck::cast_slice(&vb), bytemuck::cast_slice(&ib), vec![(0, count, 0)]))
}

/// A collider's shape in its node's space; Err for what is not modelled.
fn collider_shape(pack: &Pack, c: &bsr_vivify::pack::ColliderT) -> Result<bsr_particles::collide::Geom, &'static str> {
    use bsr_particles::collide::Geom;
    use bsr_vivify::pack::ColliderMeshT;
    let v3 = |a: [f32; 3]| [a[0] as f64, a[1] as f64, a[2] as f64];
    match c.class {
        64 => {
            let (pos, idx): (Vec<[f64; 3]>, Vec<u32>) = match &c.mesh {
                Some(ColliderMeshT::Data { positions, triangles }) => {
                    let p = pack.floats(*positions);
                    let t: Vec<u32> = pack.blob(*triangles).chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
                    (p.chunks_exact(3).map(|q| [q[0] as f64, q[1] as f64, q[2] as f64]).collect(), t)
                }
                Some(ColliderMeshT::Builtin(b)) => {
                    let (vb, ib) = builtin_mesh_data(*b).ok_or("a built-in mesh not modelled")?;
                    (vb.chunks_exact(46).map(|q| [q[0] as f64, q[1] as f64, q[2] as f64]).collect(), ib)
                }
                None => return Err("a MeshCollider without a mesh"),
            };
            let tris = idx.chunks_exact(3).filter(|t| t.iter().all(|&i| (i as usize) < pos.len())).map(|t| [pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]]).collect();
            Ok(Geom::Tris(tris))
        }
        65 => Ok(Geom::boxed(v3(c.center), v3(c.size))),
        135 => Ok(Geom::Sphere { center: v3(c.center), radius: c.radius as f64 }),
        136 => Err("CapsuleCollider not modelled"),
        _ => Err("an unknown collider class"),
    }
}

/// A built-in primitive's vertices (46 floats each, the pack's layout) and indices, by Unity's built-in mesh id.
fn builtin_mesh_data(path_id: i64) -> Option<(Vec<f32>, Vec<u32>)> {
    let shape = match path_id {
        10202 => "Cube",
        10206 => "Cylinder",
        10207 => "Sphere",
        10208 => "Capsule",
        10209 => "Plane",
        10210 => "Quad",
        _ => return None,
    };
    let prims = crate::chroma::primitives();
    let k = bsr_game::lights::environment::GEOMETRY_TYPES.iter().position(|s| *s == shape)?;
    let (first_vertex, first_index, count) = prims.ranges[k];
    let next_vertex = prims.ranges.iter().map(|r| r.0).filter(|&v| v > first_vertex).min().unwrap_or((prims.vertices.len() / 68) as u32);
    let f = |b: &[u8], o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let mut vb: Vec<f32> = Vec::new();
    for v in first_vertex..next_vertex {
        let b = &prims.vertices[v as usize * 68..v as usize * 68 + 68];
        let mut x = [0f32; 46];
        x[0..3].copy_from_slice(&[f(b, 0), f(b, 4), f(b, 8)]);
        x[3..6].copy_from_slice(&[f(b, 12), f(b, 16), f(b, 20)]);
        x[6..10].copy_from_slice(&[f(b, 24), f(b, 28), f(b, 32), f(b, 36)]);
        x[10..14].copy_from_slice(&[1.0; 4]);
        x[14..18].copy_from_slice(&[f(b, 44), f(b, 48), 0.0, 1.0]);
        x[18..22].copy_from_slice(&[f(b, 52), f(b, 56), 0.0, 1.0]);
        for k in 2..8 {
            x[14 + 4 * k + 3] = 1.0;
        }
        vb.extend_from_slice(&x);
    }
    let ib: Vec<u32> = prims.indices[first_index as usize..(first_index + count) as usize].iter().map(|&i| i as u32).collect();
    Some((vb, ib))
}

fn upload_texture(device: &wgpu::Device, queue: &wgpu::Queue, pack: &Pack, t: &bsr_vivify::pack::TextureT, bc: bool) -> Option<GpuTexture> {
    use wgpu::TextureFormat as F;
    if t.format.block_compressed() && !bc {
        return None;
    }
    let srgb = t.srgb;
    let pick = |lin: F, s: F| if srgb { s } else { lin };
    let format = match t.format {
        TexFormat::Bc1 => pick(F::Bc1RgbaUnorm, F::Bc1RgbaUnormSrgb),
        TexFormat::Bc3 => pick(F::Bc3RgbaUnorm, F::Bc3RgbaUnormSrgb),
        TexFormat::Bc7 => pick(F::Bc7RgbaUnorm, F::Bc7RgbaUnormSrgb),
        TexFormat::Bc4 => F::Bc4RUnorm,
        TexFormat::Bc5 => F::Bc5RgUnorm,
        TexFormat::Rgba8 => pick(F::Rgba8Unorm, F::Rgba8UnormSrgb),
        TexFormat::Bgra8 => pick(F::Bgra8Unorm, F::Bgra8UnormSrgb),
        TexFormat::R8 => F::R8Unorm,
        TexFormat::Rg8 => F::Rg8Unorm,
        TexFormat::Rgba16f => F::Rgba16Float,
        TexFormat::Bc6h => F::Bc6hRgbUfloat,
    };
    let faces = t.faces.max(1);
    // a Texture2DArray's slices as array layers
    let layers = if t.layers > 0 { t.layers } else { faces };
    let target = match &t.render_target {
        // a depth-only RenderTexture: a material sampling it reads the camera's depth, kept in a half-float colour
        // texture the depth is copied into
        Some(rt) if rt.color_format == 0 && rt.depth_bits > 0 => {
            let size = wgpu::Extent3d { width: t.width.max(1), height: t.height.max(1), depth_or_array_layers: 1 };
            let mk = |label, format, usage| device.create_texture(&wgpu::TextureDescriptor { label: Some(label), size, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format, usage, view_formats: &[] });
            let color = mk("vivify depth render texture", F::R16Float, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
            let depth = mk("vivify depth render texture depth", F::Depth32Float, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT);
            Some(crate::vivify_video::RenderTarget { color, depth: Some(depth) })
        }
        Some(rt) => Some(crate::vivify_video::create_target(device, pack, t, rt, format)?),
        None => None,
    };
    let tex = match &target {
        Some(rt) => rt.color.clone(),
        None => device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vivify texture"),
            size: wgpu::Extent3d { width: t.width, height: t.height, depth_or_array_layers: layers },
            mip_level_count: t.mips.max(1),
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        }),
    };
    for l in &t.levels {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: l.level, origin: wgpu::Origin3d { x: 0, y: 0, z: l.face }, aspect: wgpu::TextureAspect::All },
            pack.blob(l.data),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(l.bytes_per_row), rows_per_image: Some(l.rows) },
            wgpu::Extent3d { width: l.width, height: l.height, depth_or_array_layers: 1 },
        );
    }
    let (dim, view_dim) = if t.layers > 0 {
        (TexDim::D2Array, wgpu::TextureViewDimension::D2Array)
    } else if faces == 6 {
        (TexDim::Cube, wgpu::TextureViewDimension::Cube)
    } else {
        (TexDim::D2, wgpu::TextureViewDimension::D2)
    };
    let view = tex.create_view(&wgpu::TextureViewDescriptor { dimension: Some(view_dim), ..Default::default() });
    let address = |m: i64| match m {
        1 => wgpu::AddressMode::ClampToEdge,
        2 | 3 => wgpu::AddressMode::MirrorRepeat,
        _ => wgpu::AddressMode::Repeat,
    };
    let linear = t.filter > 0;
    let filter = if linear { wgpu::FilterMode::Linear } else { wgpu::FilterMode::Nearest };
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("vivify sampler"),
        address_mode_u: address(t.wrap_u),
        address_mode_v: address(t.wrap_v),
        address_mode_w: address(t.wrap_u),
        mag_filter: filter,
        min_filter: filter,
        mipmap_filter: if t.filter >= 2 { wgpu::MipmapFilterMode::Linear } else { wgpu::MipmapFilterMode::Nearest },
        anisotropy_clamp: if linear && t.filter >= 2 { (t.aniso.clamp(1, 16)) as u16 } else { 1 },
        ..Default::default()
    });
    Some(GpuTexture { view, sampler, size: [t.width, t.height], dim, target })
}

/// The materials SetRenderingSettings names as RenderSettings.skybox.
fn skybox_materials(show: &VivifyShow) -> Vec<String> {
    let mut v: Vec<String> = show
        .props
        .iter()
        .filter(|e| e.target == Target::RenderSettings)
        .flat_map(|e| e.props.iter())
        .filter(|p| p.id == "skybox")
        .filter_map(|p| match &p.source {
            bsr_game::vivify::PropSource::Texture(t) if !t.is_empty() => Some(t.clone()),
            _ => None,
        })
        .collect();
    v.sort();
    v.dedup();
    v
}

/// What the converter needs besides the bundles, and the show the renderer plays: None when the played difficulty
/// does not require Vivify (the mod is off there).
pub fn request(map: &bsr_format::LoadedMap) -> Option<(VivifyShow, pack::Request)> {
    if !bsr_game::vivify::requires_vivify(map.difficulty.custom_data.as_deref().map(|r| r.get())) {
        return None;
    }
    let timeline = bsr_format::timing::BpmTimeline::new(&map.beatmap, map.info.beats_per_minute);
    let show = VivifyShow::new(&map.beatmap, &timeline);
    let is_trail = |s: PrefabSlot| matches!(s, PrefabSlot::TrailA | PrefabSlot::TrailB);
    // InstantiatePrefab's prefabs and AssignObjectPrefab's (notes, debris, sabers); the trails are materials
    let mut prefabs: Vec<String> = show.prefabs.iter().map(|p| p.asset.clone()).chain(show.assigns.iter().filter(|a| !is_trail(a.slot)).filter_map(|a| a.asset.clone())).collect();
    prefabs.sort();
    prefabs.dedup();
    let mut materials: Vec<String> = show
        .blits
        .iter()
        .filter_map(|b| b.asset.clone())
        .chain(show.props.iter().filter_map(|e| match &e.target {
            Target::Material(m) => Some(m.clone()),
            _ => None,
        }))
        .chain(show.assigns.iter().filter(|a| is_trail(a.slot)).filter_map(|a| a.asset.clone()))
        // a reflection probe's Skybox clear draws them
        .chain(skybox_materials(&show))
        .collect();
    materials.sort();
    materials.dedup();
    let bundle = map.info.custom_data.as_deref().and_then(|r| serde_json::from_str::<serde_json::Value>(r.get()).ok()).map(|v| v["_assetBundle"].clone()).unwrap_or_default();
    // the keywords SetMaterialProperty switches: their passes get a program per combination
    let mut keywords: Vec<(String, String)> = show
        .props
        .iter()
        .filter_map(|e| match &e.target {
            Target::Material(m) => Some(e.props.iter().filter(|p| p.kind == bsr_game::vivify::PropKind::Keyword).map(move |p| (m.clone(), p.id.clone()))),
            _ => None,
        })
        .flatten()
        .collect();
    keywords.sort();
    keywords.dedup();
    let mut textures: Vec<String> = show
        .props
        .iter()
        .filter(|e| matches!(e.target, Target::Material(_)))
        .flat_map(|e| e.props.iter())
        .filter_map(|p| match &p.source {
            bsr_game::vivify::PropSource::Texture(t) if p.kind == bsr_game::vivify::PropKind::Texture && !t.is_empty() => Some(t.clone()),
            _ => None,
        })
        .collect();
    textures.sort();
    textures.dedup();
    // per-pixel point lights need a pixelLightCount event above 0 (the game's quality level has 0)
    let pixel_lights = show.props.iter().filter(|e| e.target == Target::QualitySettings).flat_map(|e| e.props.iter()).any(|p| p.id == "pixelLightCount" && match &p.source {
        bsr_game::vivify::PropSource::Const(v) => v[0] > 0.0,
        // a point definition is assumed to reach above 0
        bsr_game::vivify::PropSource::Def(_) => true,
        bsr_game::vivify::PropSource::Texture(_) => false,
    });
    let req = pack::Request { prefabs, materials, windows_crc: bundle["_windows2021"].as_u64(), android_crc: bundle["_android2021"].as_u64(), shaders: None, game_version: None, keywords, textures, pixel_lights };
    Some((show, req))
}

/// The in-process converter (native tools; the web player converts in the lazy module's worker). None without Vivify
/// or without a Windows bundle.
#[cfg(feature = "vivify")]
pub fn convert_map(files: &bsr_format::MapFiles, map: &bsr_format::LoadedMap, shaders: Option<&str>, game_version: Option<&str>) -> Option<(VivifyShow, Result<Pack, String>)> {
    let (show, mut req) = request(map)?;
    req.shaders = shaders.map(str::to_string);
    req.game_version = game_version.map(str::to_string);
    let win = files.resolve("bundleWindows2021.vivify")?;
    let android = files.resolve("bundleAndroid2021.vivify");
    let start = std::time::Instant::now();
    let now = move || start.elapsed().as_secs_f64() * 1000.0;
    let pack = bsr_vivify::convert::convert(&win.data, android.map(|a| a.data.as_slice()), &req, &now).and_then(Pack::from_vec);
    Some((show, pack))
}

/// [`convert_map`] + every load step at once (native tools). `prime_all`: every pipeline created now, else each at the
/// first frame that shows it.
#[cfg(feature = "vivify")]
#[allow(clippy::too_many_arguments)]
pub fn attach(device: &wgpu::Device, queue: &wgpu::Queue, renderer: &crate::Renderer, files: &bsr_format::MapFiles, map: &bsr_format::LoadedMap, shaders: Option<&str>, game_version: Option<&str>, prime_all: bool) -> Option<VivifyRenderer> {
    let (show, pack) = convert_map(files, map, shaders, game_version)?;
    let pack = match pack {
        Ok(p) => p,
        Err(e) => {
            log::error!("vivify: {e}");
            return None;
        }
    };
    let mut load = VivifyLoad::new(device, queue, show, pack, renderer);
    load.prime_all(prime_all);
    let t0 = std::time::Instant::now();
    let now = move || t0.elapsed().as_secs_f64() * 1000.0;
    while !load.step(device, queue, None, &now, f64::INFINITY) {}
    Some(load.finish())
}

const FLIP_WGSL: &str = "
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var smp: sampler;
struct V { @builtin(position) p: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs(@builtin(vertex_index) i: u32) -> V {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    var o: V;
    o.p = vec4<f32>(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
    // a vertical flip: output row r reads source row (h - 1 - r)
    o.uv = vec2<f32>(x, y);
    return o;
}
// (Vivify 7) a plain copy between two GL-oriented textures: output row r reads source row r
@vertex fn vs_copy(@builtin(vertex_index) i: u32) -> V {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    var o: V;
    o.p = vec4<f32>(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2<f32>(x, 1.0 - y);
    return o;
}
@fragment fn fs(v: V) -> @location(0) vec4<f32> { return textureSampleLevel(src, smp, v.uv, 0.0); }
// into the frame's target: the chain's alpha (the game's bloom mask through the MainEffect) is not shown
@fragment fn fs_opaque(v: V) -> @location(0) vec4<f32> { return vec4<f32>(textureSampleLevel(src, smp, v.uv, 0.0).rgb, 1.0); }
";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Stage {
    Tables,
    Textures,
    Meshes,
    Programs,
    Draws,
    Prime,
    Compile,
    Done,
}

/// A Vivify renderer being set up in slices ([`VivifyLoad::step`]).
pub struct VivifyLoad {
    r: VivifyRenderer,
    stage: Stage,
    cursor: usize,
    bc: bool,
    keys: Vec<PipeKey>,
    steps: Vec<(&'static str, f64, usize)>,
    stage_ms: f64,
    max_slice: f64,
    /// the pipeline keys' kinds and, natively, the prime's (count, ms) per kind
    key_kinds: Vec<&'static str>,
    prime_kinds: std::collections::BTreeMap<&'static str, (usize, f64)>,
    /// the load report's "wgsl" and "variantKeys"
    key_stats: serde_json::Value,
    /// natively, the slowest pipeline compiles
    prime_slowest: Vec<(f64, &'static str, String, usize)>,
    /// the song time the first frame shows; `keys` are in first-use order from it (times in `key_first`), the first
    /// `gate` shown at that time: the browser's load waits only for those
    start_time: f32,
    key_first: Vec<f32>,
    gate: usize,
    first_use_ms: f64,
    async_handle: Option<crate::async_pipelines::AsyncPipelines>,
    prime_all: bool,
    prime_first: bool,
}

impl VivifyLoad {
    /// Nothing is uploaded yet; `renderer` gives the main pass's targets.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, show: VivifyShow, pack: Pack, renderer: &crate::Renderer) -> VivifyLoad {
        let bc = device.features().contains(wgpu::Features::TEXTURE_COMPRESSION_BC);
        let mut r = VivifyRenderer::empty(device, queue, show, pack, crate::renderer::SCENE_FORMAT, renderer.depth_format, renderer.samples(), renderer.format);
        if r.pack.tables.wall.is_some() {
            r.game_mesh_data = renderer.objects.game_meshes().iter().map(|(name, v, i)| (name.to_string(), v.clone(), i.clone())).collect();
        }
        VivifyLoad {
            r,
            stage: Stage::Tables,
            cursor: 0,
            bc,
            keys: Vec::new(),
            steps: Vec::new(),
            stage_ms: 0.0,
            max_slice: 0.0,
            key_kinds: Vec::new(),
            prime_kinds: Default::default(),
            key_stats: serde_json::Value::Null,
            prime_slowest: Vec::new(),
            start_time: 0.0,
            key_first: Vec::new(),
            gate: 0,
            first_use_ms: 0.0,
            async_handle: None,
            prime_all: false,
            prime_first: false,
        }
    }

    /// The song time of the frame the load's end shows; read when the pipelines are ordered (the `draws` stage's end).
    pub fn set_time(&mut self, t: f32) {
        if t.is_finite() {
            self.start_time = t.max(0.0);
        }
    }

    /// Natively, every pipeline created during the load (frame-cost measurements without first-frame compiles); by
    /// default each pipeline is created at the first frame that shows one of its draws.
    pub fn prime_all(&mut self, on: bool) {
        self.prime_all = on;
    }

    /// Natively, the pipelines of the first frame made during the load, as the browser's load waits for them (a custom
    /// model's [`VivifyRenderer::has_model_draws`] reads them).
    pub fn prime_first_frame(&mut self, on: bool) {
        self.prime_first = on;
    }

    /// Advances the setup for about `budget_ms` (at least one item per call). True once every pipeline exists.
    pub fn step(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, async_pipelines: Option<&crate::async_pipelines::AsyncPipelines>, now: &dyn Fn() -> f64, budget_ms: f64) -> bool {
        let t0 = now();
        loop {
            let item = now();
            let stage = self.stage;
            match stage {
                Stage::Tables => {
                    // one table section per item
                    match pack::SECTIONS.get(self.cursor) {
                        Some(name) => {
                            if let Err(e) = self.r.pack.load_section(name) {
                                self.r.log.push(e);
                            }
                            self.cursor += 1;
                        }
                        None => {
                            let mut material_asset = vec![None; self.r.pack.tables.materials.len()];
                            for (name, &i) in &self.r.pack.tables.material_names {
                                if let Some(m) = material_asset.get_mut(i) {
                                    *m = Some(name.clone());
                                }
                            }
                            self.r.material_asset = material_asset;
                            // the materials' [Gamma] floats / vectors, drawn converted gamma -> linear; first in the
                            // log (the native tools print its head)
                            let t = &self.r.pack.tables;
                            let mut census = Vec::new();
                            for m in &t.materials {
                                let Some(sh) = m.shader.and_then(|s| t.shaders.get(s)) else { continue };
                                for p in sh.props.iter().filter(|p| p.flags & 32 != 0 && (1..=3).contains(&p.kind)) {
                                    let saved = m.float(&p.name).map(|f| vec![f]).or_else(|| m.color(&p.name).map(|c| c.to_vec()));
                                    census.push(format!("material {:?} ({}): [Gamma] {} saved {saved:?} default {:?}: drawn converted gamma -> linear", m.name, sh.name, p.name, p.default));
                                }
                            }
                            census.append(&mut self.r.log);
                            self.r.log = census;
                            let mut names: Vec<String> = self.r.pack.tables.materials.iter().flat_map(|m| m.grabs.iter().map(|g| grab_texture_name(&g.name).to_string())).collect();
                            names.sort();
                            names.dedup();
                            self.r.screen_names = names;
                            self.r.depth_used = self.r.pack.tables.programs.iter().any(|p| p.reflection.textures.iter().any(|t| is_depth_texture(&t.name)));
                            // the screen-space shadow collect reads the depth texture
                            self.r.shadow_bits = self.r.pack.tables.materials.iter().map(|m| m.switches.iter().position(|k| k == "SHADOWS_SCREEN").map_or(0, |i| 1u32 << i)).collect();
                            self.r.shadows_used = self.r.shadow_bits.iter().any(|&b| b != 0);
                            self.r.depth_used |= self.r.shadows_used;
                            if self.r.pack.tables.materials.iter().any(|m| m.add.is_some()) {
                                self.r.falloff = Some(make_falloff(device, queue));
                            }
                            if self.r.pack.tables.programs.iter().any(|p| p.reflection.textures.iter().any(|t| t.name == AUDIO_LINK_TEXTURE)) {
                                self.r.audio_link = Some(make_audio_link(device));
                                self.r.audio_theme_dirty = true;
                            }
                            // the material textures SetMaterialProperty sets
                            let mut tex_events: Vec<(usize, String)> = Vec::new();
                            for e in &self.r.show.props {
                                let Target::Material(asset) = &e.target else { continue };
                                let Some(&m) = self.r.pack.tables.material_names.get(asset) else { continue };
                                for p in e.props.iter().filter(|p| p.kind == bsr_game::vivify::PropKind::Texture) {
                                    if !tex_events.iter().any(|(x, n)| *x == m && *n == p.id) {
                                        tex_events.push((m, p.id.clone()));
                                    }
                                }
                            }
                            self.r.tex_events = tex_events;
                            self.next(Stage::Textures);
                        }
                    }
                }
                Stage::Textures => {
                    match self.r.pack.tables.textures.get(self.cursor) {
                        Some(t) => {
                            // over the device's limits (Unity allows 16384, WebGPU 8192 by default): the material's
                            // default texture stands in
                            let max = device.limits().max_texture_dimension_2d;
                            let max_layers = device.limits().max_texture_array_layers;
                            let g = if t.width.max(t.height) > max || t.layers > max_layers { None } else { upload_texture(device, queue, &self.r.pack, t, self.bc) };
                            if g.is_none() {
                                let why = if t.width.max(t.height) > max {
                                    format!(": {}x{} is over this device's largest texture ({max})", t.width, t.height)
                                } else if t.layers > max_layers {
                                    format!(": {} array layers, over this device's {max_layers}", t.layers)
                                } else if self.bc {
                                    String::new()
                                } else {
                                    ": no BC support".to_string()
                                };
                                self.r.log.push(format!("texture {} ({:?}) not uploaded{why}", t.name, t.format));
                            }
                            self.r.textures.push(g);
                            self.cursor += 1;
                        }
                        None => self.next(Stage::Meshes),
                    }
                }
                Stage::Meshes => {
                    let n = self.r.pack.tables.meshes.len();
                    if self.cursor < n {
                        let m = &self.r.pack.tables.meshes[self.cursor];
                        let g = upload_mesh(device, self.r.pack.blob(m.vertices), self.r.pack.blob(m.indices), m.submeshes.clone());
                        self.r.meshes.push(g);
                        self.cursor += 1;
                    } else {
                        let ids: Vec<i64> = self.r.pack.tables.prefabs.values().flatten().flat_map(|n| &n.renderers).filter_map(|r| match r.mesh {
                            Some(MeshRef::Builtin(id)) => Some(id),
                            _ => None,
                        }).collect();
                        for id in ids {
                            if let std::collections::hash_map::Entry::Vacant(e) = self.r.builtin.entry(id) {
                                if let Some(m) = builtin_mesh(device, id) {
                                    self.r.meshes.push(m);
                                    e.insert(self.r.meshes.len() - 1);
                                }
                            }
                        }
                        for (name, v, i) in std::mem::take(&mut self.r.game_mesh_data) {
                            let count = (i.len() / 4) as u32;
                            self.r.meshes.push(upload_mesh(device, &v, &i, vec![(0, count, 0)]));
                            self.r.game_meshes.insert(name, self.r.meshes.len() - 1);
                        }
                        self.next(Stage::Programs);
                    }
                }
                Stage::Programs => {
                    if self.cursor < self.r.pack.tables.programs.len() {
                        let (p, line) = self.r.make_program(device, self.cursor);
                        if let Some(line) = line {
                            // a program over the device's limits: one warning on the page's console too
                            if p.is_none() {
                                self.r.limit_skipped.push(line.clone());
                            }
                            self.r.log.push(line);
                        }
                        self.r.programs.push(p);
                        self.cursor += 1;
                    } else {
                        self.next(Stage::Draws);
                    }
                }
                Stage::Draws => {
                    if self.cursor < self.r.show.prefabs.len() {
                        self.r.build_instance(device, self.cursor);
                        self.cursor += 1;
                    } else {
                        self.r.skins = ObjectSkins::new(&self.r.show, &self.r.pack, &mut self.r.log).map(std::sync::Arc::new);
                        self.r.bound = bound_values(&self.r.pack);
                        self.r.prewarm_pools(device);
                        self.r.build_blits(device);
                        if !self.r.probes.is_empty() {
                            self.r.build_skies(device);
                        }
                        let mut idx: Vec<usize> = (0..self.r.draws.len()).collect();
                        idx.sort_by_key(|&i| self.r.draws[i].queue);
                        self.r.order = idx;
                        self.r.clip_keys = self.r.pack.tables.clips.iter().map(|c| c.curves.iter().map(|cv| self.r.pack.floats(cv.keys)).collect()).collect();
                        // sets the draws' mirroring at the load's time (part of their keys)
                        let _ = self.r.keys_shown_at(self.start_time);
                        let mut keys: Vec<PipeKey> = Vec::new();
                        // each key's kind for the load report
                        let mut kinds: Vec<&'static str> = Vec::new();
                        // a variant key's keywords: "<varying> on <on-states>"
                        let mut labels: Vec<Option<String>> = Vec::new();
                        for d in &self.r.draws {
                            // a skybox's draws show only in the probes' faces
                            if self.r.skies.iter().any(|s| s.1 == d.instance) {
                                continue;
                            }
                            keys.push(d.pipe_key(self.r.samples));
                            kinds.push(if d.caster { "depth" } else if d.variant.is_some() { "variant" } else { "main" });
                            labels.push(d.variant.as_ref().map(|(keys, masks)| {
                                let sw = &self.r.pack.tables.materials[d.material].switches;
                                let names = |m: u32| sw.iter().enumerate().filter(|(i, _)| m & (1 << i) != 0).map(|(_, s)| s.as_str()).collect::<Vec<_>>().join("+");
                                format!("{} on {}", names(*keys), masks.iter().map(|&m| if m == 0 { "-".to_string() } else { names(m) }).collect::<Vec<_>>().join("|"))
                            }));
                        }
                        // per target format its events write (the frame's, a CreateScreenTexture's own)
                        for (bd, b) in self.r.blit_draws.iter().enumerate() {
                            for f in self.r.blit_formats(bd) {
                                keys.push(b.key(f));
                                kinds.push("blit");
                                labels.push(None);
                            }
                        }
                        // the prefab cameras' and the reflection probes' passes
                        for (k, _, _, kind) in self.r.extra_key_draws() {
                            keys.push(k);
                            kinds.push(kind);
                            labels.push(None);
                        }
                        let mut seen = std::collections::HashSet::new();
                        let keep: Vec<bool> = keys.iter().map(|k| seen.insert(k.clone())).collect();
                        let mut it = keep.iter();
                        keys.retain(|_| *it.next().unwrap());
                        let mut it = keep.iter();
                        kinds.retain(|_| *it.next().unwrap());
                        let mut it = keep.iter();
                        labels.retain(|_| *it.next().unwrap());
                        // load report: the WGSL behind the keys, each program once per kind
                        let size = |i: usize| self.r.pack.tables.programs.get(i).map_or(0, |p| {
                            let (v, f) = self.r.pack.wgsl(p);
                            v.len() + f.len()
                        });
                        let mut by_kind: std::collections::BTreeMap<&str, std::collections::BTreeSet<usize>> = Default::default();
                        for (k, kind) in keys.iter().zip(&kinds) {
                            by_kind.entry(kind).or_default().insert(k.program);
                        }
                        let stat = |set: &mut dyn Iterator<Item = usize>| {
                            let s: Vec<usize> = set.map(size).collect();
                            serde_json::json!({"programs": s.len(), "bytes": s.iter().sum::<usize>(), "max": s.iter().max().copied().unwrap_or(0)})
                        };
                        let mut wgsl = serde_json::Map::new();
                        for (kind, set) in &by_kind {
                            wgsl.insert(kind.to_string(), stat(&mut set.iter().copied()));
                        }
                        let used: std::collections::BTreeSet<usize> = keys.iter().map(|k| k.program).collect();
                        let n = self.r.pack.tables.programs.len();
                        wgsl.insert("unused".into(), stat(&mut (0..n).filter(|i| !used.contains(i))));
                        wgsl.insert("all".into(), stat(&mut (0..n)));
                        // programs whose two modules repeat an earlier program's
                        let mut texts = std::collections::HashSet::new();
                        wgsl.insert("repeats".into(), stat(&mut (0..n).filter(|&i| !texts.insert(self.r.pack.wgsl(&self.r.pack.tables.programs[i])))));
                        // of those, the ones whose reflection repeats too; else by shader name
                        let mut same = std::collections::HashSet::new();
                        wgsl.insert("repeatsReflection".into(), stat(&mut (0..n).filter(|&i| {
                            let p = &self.r.pack.tables.programs[i];
                            !same.insert((self.r.pack.wgsl(p), serde_json::to_string(&p.reflection).unwrap_or_default()))
                        })));
                        let mut named = std::collections::HashSet::new();
                        wgsl.insert("repeatsShader".into(), stat(&mut (0..n).filter(|&i| {
                            let p = &self.r.pack.tables.programs[i];
                            !named.insert((self.r.pack.wgsl(p), p.shader.as_str()))
                        })));
                        let mut variant_keys: std::collections::BTreeMap<String, usize> = Default::default();
                        for l in labels.into_iter().flatten() {
                            *variant_keys.entry(l).or_default() += 1;
                        }
                        self.key_stats = serde_json::json!({"wgsl": wgsl, "variantKeys": variant_keys});
                        // the keys in the order their draws first show from the load's time
                        let tf = now();
                        let mut first = self.r.key_first_uses(&keys, self.start_time);
                        // the keys of the other mirroring state objects take later (a negative scale animated or spawned)
                        let mut index: HashMap<PipeKey, usize> = keys.iter().enumerate().map(|(i, k)| (k.clone(), i)).collect();
                        for (k, f) in std::mem::take(&mut self.r.mirror_keys) {
                            match index.get(&k) {
                                Some(&i) => first[i] = first[i].min(f),
                                None => {
                                    index.insert(k.clone(), keys.len());
                                    keys.push(k);
                                    kinds.push("mirror");
                                    first.push(f);
                                }
                            }
                        }
                        let mut order: Vec<usize> = (0..keys.len()).collect();
                        order.sort_by(|&a, &b| first[a].total_cmp(&first[b]));
                        self.gate = order.iter().filter(|&&i| first[i] <= self.start_time).count();
                        self.keys = order.iter().map(|&i| keys[i].clone()).collect();
                        self.key_kinds = order.iter().map(|&i| kinds[i]).collect();
                        self.key_first = order.iter().map(|&i| first[i]).collect();
                        self.first_use_ms = now() - tf;
                        self.next(Stage::Prime);
                    }
                }
                Stage::Prime => {
                    // the browser starts the first frame's compiles now (the rest after the load); natively each
                    // pipeline is made at its first frame, or now one by one: all (`prime_all`) or the first frame's
                    // (`prime_first`)
                    match async_pipelines {
                        Some(a) => {
                            // an earlier Vivify renderer's compiles no longer count
                            a.forget_own();
                            self.async_handle = Some(a.clone());
                            // a browser whose compiles hold up its frames (Firefox): the load waits for every pipeline a
                            // frame from its time on shows; the rest are made at their first frame
                            if a.serial() {
                                self.gate = self.key_first.iter().filter(|t| **t < BEFORE_START).count();
                            }
                            for k in self.keys[..self.gate].to_vec() {
                                a.prime_own(true);
                                let _stand_in = self.r.create_pipeline(device, &k);
                                self.r.prime_geo(device, k.program);
                                a.prime_own(false);
                            }
                            // the compute pipelines too (made for real once compiled)
                            if !self.r.psys_slots.is_empty() {
                                a.prime_own(true);
                                let _stand_in = crate::vivify_particles::ParticleExpander::new(device);
                                a.prime_own(false);
                            }
                            if !self.r.skinned.is_empty() {
                                a.prime_own(true);
                                let _stand_in = crate::vivify_skin::SkinExpander::new(device);
                                a.prime_own(false);
                            }
                            self.next(Stage::Compile);
                        }
                        None => {
                            let primed = if self.prime_all {
                                self.keys.len()
                            } else if self.prime_first {
                                self.gate
                            } else {
                                0
                            };
                            if self.cursor < primed {
                                let k = self.keys[self.cursor].clone();
                                let t = now();
                                self.r.pipeline_for(device, &k);
                                let kind = self.key_kinds.get(self.cursor).copied().unwrap_or("main");
                                let e = self.prime_kinds.entry(kind).or_insert((0, 0.0));
                                let ms = now() - t;
                                e.0 += 1;
                                e.1 += ms;
                                let (v, f) = self.r.pack.wgsl(&self.r.pack.tables.programs[k.program]);
                                self.prime_slowest.push((ms, kind, self.r.pack.tables.programs[k.program].shader.clone(), v.len() + f.len()));
                                self.prime_slowest.sort_by(|a, b| b.0.total_cmp(&a.0));
                                self.prime_slowest.truncate(8);
                                self.cursor += 1;
                            } else {
                                self.r.make_expanders(device);
                                self.next(Stage::Done);
                            }
                        }
                    }
                }
                Stage::Compile => {
                    let a = async_pipelines.expect("asynchronous compiles");
                    // only the first frame's compiles are this load's own so far
                    if a.own_pending() > 0 {
                        self.stage_ms += now() - item;
                        self.max_slice = self.max_slice.max(now() - t0);
                        return false;
                    }
                    if self.cursor == 0 {
                        let _ = a.take_resolved();
                        let failures = a.take_own_failures();
                        if !failures.is_empty() {
                            // render pipelines are dropped (their draws skipped); the compute ones are made synchronously
                            let keys = self.keys[..self.gate].to_vec();
                            self.r.fail_pipelines(&keys, &failures);
                            let compute: Vec<&str> = failures.lines().filter(|l| l.starts_with("compute:")).collect();
                            if !compute.is_empty() {
                                self.r.log.push(format!("asynchronous compiles failed (created synchronously): {}", compute.join("; ")));
                            }
                        }
                    }
                    if self.cursor < self.gate {
                        let k = self.keys[self.cursor].clone();
                        self.r.pipeline_for(device, &k);
                        self.cursor += 1;
                    } else {
                        self.r.make_expanders(device);
                        self.next(Stage::Done);
                    }
                }
                Stage::Done => {
                    self.max_slice = self.max_slice.max(now() - t0);
                    return true;
                }
            }
            self.stage_ms += now() - item;
            let spent = now() - t0;
            if spent >= budget_ms {
                self.max_slice = self.max_slice.max(spent);
                return false;
            }
        }
    }

    /// The renderer of a load whose [`VivifyLoad::step`] returned true.
    pub fn finish(self) -> VivifyRenderer {
        let mut r = self.r;
        // the browser: the pipelines the first frame does not show compile from now on (a serial browser's stay queued
        // for the seeks' holds)
        let rest: std::collections::VecDeque<PipeKey> = self.keys[self.gate.min(self.keys.len())..].iter().cloned().collect();
        let serial = self.async_handle.as_ref().is_some_and(|a| a.serial());
        if let Some(a) = self.async_handle.as_ref().filter(|_| !rest.is_empty()) {
            r.background = Some(Background { a: a.clone(), queue: rest, inflight: HashMap::new(), limit: a.inflight_limit(), since: a.now_ms(), passive: serial });
        }
        let first_frame = self.key_first.iter().filter(|t| **t <= self.start_time).count();
        let later: Vec<f32> = self.key_first[first_frame.min(self.key_first.len())..].to_vec();
        let seen = later.iter().filter(|t| t.is_finite() && **t < BEFORE_START).count();
        let first_use = serde_json::json!({
            "time": self.start_time,
            "firstFrame": first_frame,
            "gate": self.gate,
            "serial": serial,
            "later": seen,
            "before": later.iter().filter(|t| t.is_finite() && **t >= BEFORE_START).count(),
            "never": later.iter().filter(|t| !t.is_finite()).count(),
            "nextMs": later.first().filter(|t| t.is_finite() && **t < BEFORE_START).map(|t| ((t - self.start_time) * 1000.0).round()),
            "ms": (self.first_use_ms * 10.0).round() / 10.0,
            "limit": r.background.as_ref().map(|b| b.limit),
        });
        let steps: serde_json::Map<String, serde_json::Value> = self.steps.iter().map(|(n, ms, c)| (n.to_string(), serde_json::json!({"ms": (ms * 10.0).round() / 10.0, "items": c}))).collect();
        r.load_report = serde_json::json!({
            "steps": steps,
            "maxSliceMs": (self.max_slice * 10.0).round() / 10.0,
            "packBytes": r.pack.len(),
            "converter": r.pack.tables.stats.timings,
            "pipelines": self.key_kinds.iter().fold(std::collections::BTreeMap::<&str, usize>::new(), |mut m, k| {
                *m.entry(k).or_default() += 1;
                m
            }),
            "primeMs": self.prime_kinds.iter().map(|(k, (n, ms))| (k.to_string(), serde_json::json!({"n": n, "ms": (ms * 10.0).round() / 10.0}))).collect::<serde_json::Map<String, serde_json::Value>>(),
            "wgsl": self.key_stats.get("wgsl").cloned().unwrap_or_default(),
            "variantKeys": self.key_stats.get("variantKeys").cloned().unwrap_or_default(),
            "primeSlowest": self.prime_slowest.iter().map(|(ms, kind, shader, bytes)| format!("{ms:.0} ms {kind} {shader} ({bytes} B)")).collect::<Vec<_>>(),
            "vertexLights": {"prefabs": r.light_notes.clone(), "instances": {"unlit": r.light_tally[0], "maybe": r.light_tally[1], "lit": r.light_tally[2]}},
            "firstUse": first_use,
        });
        let pipelines = r.pipelines.len();
        r.report.push_str(&format!("; {} draws, {} blit passes, {pipelines} pipelines", r.draws.len(), r.blit_draws.len()));
        r
    }

    fn next(&mut self, stage: Stage) {
        let name = match self.stage {
            Stage::Tables => "tables",
            Stage::Textures => "textures",
            Stage::Meshes => "meshes",
            Stage::Programs => "programs",
            Stage::Draws => "draws",
            Stage::Prime => "prime",
            Stage::Compile => "pipelines",
            Stage::Done => "done",
        };
        self.steps.push((name, self.stage_ms, self.cursor));
        self.stage_ms = 0.0;
        self.stage = stage;
        self.cursor = 0;
    }

    pub fn stage(&self) -> String {
        format!("{:?}", self.stage).to_lowercase()
    }

    /// Only the browser's pipeline compiles are left.
    pub fn waiting(&self) -> bool {
        self.stage == Stage::Compile
    }
}

impl VivifyRenderer {
    pub fn video_frames(&self) -> &[crate::vivify_video::VideoFrame] {
        &self.video_frames
    }

    /// A VideoClip of the pack and its encoded bytes.
    pub fn video_clip(&self, video: usize) -> Option<(&bsr_vivify::pack::VideoT, &[u8])> {
        self.pack.tables.videos.get(video).map(|v| (v, self.pack.blob(v.data)))
    }

    /// A RenderTexture's colour texture (the page copies a video frame into it).
    pub fn video_target(&self, texture: usize) -> Option<&wgpu::Texture> {
        self.textures.get(texture)?.as_ref()?.target.as_ref().map(|t| &t.color)
    }

    /// The particle and skinning compute expanders the instances need.
    fn make_expanders(&mut self, device: &wgpu::Device) {
        if !self.psys_slots.is_empty() {
            self.psys = Some(crate::vivify_particles::ParticleExpander::new(device));
        }
        if !self.skinned.is_empty() {
            self.skinner = Some(crate::vivify_skin::SkinExpander::new(device));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn empty(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        show: VivifyShow,
        pack: Pack,
        scene_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
        samples: u32,
        out_format: wgpu::TextureFormat,
    ) -> VivifyRenderer {
        let default_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("vivify default"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let clamp_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("vivify clamp"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("vivify shadow"),
            compare: Some(wgpu::CompareFunction::LessEqual),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vivify default depth"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_view = depth_tex.create_view(&Default::default());
        {
            // GL depth 1 = far: an unshadowed shadow map / an empty depth texture
            let mut enc = device.create_command_encoder(&Default::default());
            let _ = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vivify default depth"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            queue.submit(Some(enc.finish()));
        }
        let defaults = Defaults {
            white: texture_1x1(device, queue, [255; 4], TexDim::D2, &default_sampler),
            black: texture_1x1(device, queue, [0, 0, 0, 0], TexDim::D2, &default_sampler),
            gray: texture_1x1(device, queue, [128; 4], TexDim::D2, &default_sampler),
            bump: texture_1x1(device, queue, [128, 128, 255, 128], TexDim::D2, &default_sampler),
            cube: texture_1x1(device, queue, [0, 0, 0, 0], TexDim::Cube, &default_sampler),
            d3: texture_1x1(device, queue, [255; 4], TexDim::D3, &default_sampler),
            array: texture_1x1(device, queue, [255; 4], TexDim::D2Array, &default_sampler),
            depth: depth_view,
            shadow_sampler,
        };
        let quad = upload_mesh(
            device,
            &{
                let mut v = Vec::new();
                for (p, uv) in [([0.0f32, 0.0, 0.1], [0.0f32, 0.0]), ([1.0, 0.0, 0.1], [1.0, 0.0]), ([1.0, 1.0, 0.1], [1.0, 1.0]), ([0.0, 1.0, 0.1], [0.0, 1.0])] {
                    let mut x = [0f32; 46];
                    x[0..3].copy_from_slice(&p);
                    x[3..6].copy_from_slice(&[0.0, 0.0, 1.0]);
                    x[6..10].copy_from_slice(&[1.0, 0.0, 0.0, 1.0]);
                    x[10..14].copy_from_slice(&[1.0; 4]);
                    x[14..18].copy_from_slice(&[uv[0], uv[1], 0.0, 1.0]);
                    for k in 1..8 {
                        x[14 + 4 * k + 3] = 1.0;
                    }
                    v.extend_from_slice(bytemuck::cast_slice(&x));
                }
                v
            },
            // clockwise as seen (Unity's front faces): image effects with Cull Back keep it
            bytemuck::cast_slice(&[0u32, 2, 1, 0, 3, 2]),
            vec![(0, 6, 0)],
        );
        let frame_buf = |label| device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: 16, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let frame_main = frame_buf("vivify frame main");
        let frame_blit = frame_buf("vivify frame blit");
        let flip_module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("vivify flip"), source: wgpu::ShaderSource::Wgsl(FLIP_WGSL.into()) });
        let flip_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vivify flip"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let flip_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("vivify flip"), bind_group_layouts: &[Some(&flip_bgl)], ..Default::default() });
        let flip_with = |entry: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("vivify flip"),
                layout: Some(&flip_layout),
                vertex: wgpu::VertexState { module: &flip_module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState { module: &flip_module, entry_point: Some(entry), compilation_options: Default::default(), targets: &[Some(out_format.into())] }),
                multiview_mask: None,
                cache: None,
            })
        };
        let (flip_pipeline, flip_opaque) = (flip_with("fs"), flip_with("fs_opaque"));
        // filled once the tables are read
        let material_asset = Vec::new();
        let t = &pack.tables;
        let report = format!(
            "{} prefab / {} property / {} blit events; {} programs ({} DXBC, {} GLSL; {} failed), {} materials ({} drawn), {} meshes, {} textures, {} clips; unsupported {:?}",
            show.prefabs.len(),
            show.props.len(),
            show.blits.len(),
            t.stats.programs_ok,
            t.stats.programs_dxbc,
            t.stats.programs_glsl,
            t.stats.programs_failed,
            t.stats.materials,
            t.stats.materials_drawn,
            t.stats.meshes,
            t.stats.textures,
            t.stats.clips,
            show.unsupported
        );
        let mut log = t.log.clone();
        log.extend(t.stats.glsl_fallbacks.iter().map(|f| format!("GLSL program (DXBC failed): {f}")));
        VivifyRenderer {
            show,
            pack,
            material_asset,
            meshes: Vec::new(),
            builtin: HashMap::new(),
            game_meshes: HashMap::new(),
            game_mesh_data: Vec::new(),
            bound: Vec::new(),
            textures: Vec::new(),
            defaults,
            programs: Vec::new(),
            pipelines: HashMap::new(),
            pipeline_list: Vec::new(),
            pipeline_ids: HashMap::new(),
            failed_pipelines: std::collections::HashSet::new(),
            pipe_samples: samples,
            plans: Vec::new(),
            plan_index: HashMap::new(),
            arena: Arena::default(),
            shared_blocks: Vec::new(),
            shared_index: HashMap::new(),
            dyn_keys: Vec::new(),
            dyn_index: HashMap::new(),
            dyn_vals: Vec::new(),
            inline_samplers: HashMap::new(),
            prop_index: None,
            instances: Vec::new(),
            clip_keys: Vec::new(),
            draws: Vec::new(),
            blit_draws: Vec::new(),
            blit_of_material: HashMap::new(),
            frame_main,
            frame_blit,
            quad,
            chain: None,
            flip_pipeline,
            flip_opaque,
            flip_bgl,
            clamp_sampler,
            scene_format,
            depth_format,
            samples,
            out_format,
            active: Vec::new(),
            visible: Vec::new(),
            order: Vec::new(),
            steps: [Vec::new(), Vec::new()],
            named: Vec::new(),
            chain_pipes: HashMap::new(),
            captures: (f32::NAN, Vec::new()),
            tex_events: Vec::new(),
            tex_overrides: HashMap::new(),
            inputs: None,
            last_time: f32::NEG_INFINITY,
            log,
            limit_skipped: Vec::new(),
            report,
            load_report: serde_json::Value::Null,
            time_helper_offset: 0.0,
            skins: None,
            pools: Vec::new(),
            light: None,
            ambient: Ambient::default(),
            psys_slots: Vec::new(),
            field_nodes: Vec::new(),
            collider_nodes: Vec::new(),
            collider_geoms: HashMap::new(),
            collision_world: None,
            collisions_off: false,
            dump_before: false,
            before_dump: None,
            screen_base: None,
            particle_debug: None,
            particle_anchored: Vec::new(),
            video_frames: Vec::new(),
            psys: None,
            frame_cost: Vec::new(),
            encode_ms: std::cell::Cell::new(0.0),
            psys_cost: (0.0, 0.0),
            only_shader: None,
            mpb_override: Vec::new(),
            ambient_override: None,
            track_ids: None,
            track_roots: (f32::NAN, Vec::new()),
            screen_names: Vec::new(),
            screen: None,
            scene_flip: None,
            grabs: Vec::new(),
            skinned: Vec::new(),
            skinner: None,
            trail_slots: HashMap::new(),
            depth_used: false,
            depth_now: false,
            env_depth: false,
            depth_copy: None,
            depth_sampler: device.create_sampler(&wgpu::SamplerDescriptor { label: Some("vivify depth texture"), ..Default::default() }),
            vertex_lights: VertexLights::default(),
            material_masks: Vec::new(),
            light_spans: None,
            light_notes: Vec::new(),
            light_tally: [0; 3],
            building_span: (f32::NEG_INFINITY, f32::INFINITY),
            background: None,
            pipe_events: PipelineEvents::default(),
            cameras: Vec::new(),
            camera_frames: Vec::new(),
            camera_content: HashMap::new(),
            camera_spans: HashMap::new(),
            rt_reads: None,
            camera_depth_copy: None,
            blit_pool: BlitPool::default(),
            probes: Vec::new(),
            cube_draws: Vec::new(),
            probe_frames: Vec::new(),
            probe_groups: HashMap::new(),
            skies: Vec::new(),
            probes_off: false,
            stencil_off: false,
            hide_materials: Vec::new(),
            hold_last: f32::NAN,
            hold_keys: None,
            geo_pipes: HashMap::new(),
            geo_primed: Default::default(),
            geo_out: HashMap::new(),
            geo_faces: HashMap::new(),
            geo_placeholder: device.create_buffer(&wgpu::BufferDescriptor { label: Some("vivify geometry stand-in"), size: 16, usage: wgpu::BufferUsages::STORAGE, mapped_at_creation: false }),
            geo_bytes: 0,
            tess_check: Default::default(),
            last_active: Vec::new(),
            geo_frame: Default::default(),
            geo_list: (0, Vec::new()),
            geo_main: Vec::new(),
            shadows_used: false,
            shadow_bits: Vec::new(),
            shadow: None,
            shadow_map: None,
            shadow_collect: None,
            shadow_stats: (0, 0.0),
            shadows_off: false,
            add_draws: Default::default(),
            vlit_draws: Default::default(),
            vlit_now: Default::default(),
            add_lit: HashMap::new(),
            falloff: None,
            audio_link: None,
            audio_theme: [[0.0; 4]; 4],
            audio_theme_dirty: false,
            audio_link_read: None,
            layer_cams: Vec::new(),
            layer_depth_copy: None,
            game_targets: HashMap::new(),
            game_copy: HashMap::new(),
            mirror_keys: Vec::new(),
        }
    }

    /// The programs a pass draws with, a keyword variant's with the (keys, on-states) that pick it; VERTEXLIGHT_ON
    /// variants `vertex_lights` (can shine, surely shines) rules out get no draw.
    fn pass_programs(&self, material: usize, pass: &pack::PassEntry, vertex_lights: (bool, bool)) -> Vec<(usize, Option<(u32, Vec<u32>)>)> {
        if pass.variants.is_empty() {
            return vec![(pass.program, None)];
        }
        let switches = &self.pack.tables.materials[material].switches;
        let bit = |k: &String| switches.iter().position(|s| s == k).map_or(0, |i| 1u32 << i);
        let keys: u32 = pass.variants.iter().flat_map(|v| v.on.iter()).fold(0, |m, k| m | bit(k));
        let mut out: Vec<(usize, Option<(u32, Vec<u32>)>)> = Vec::new();
        let (can, always) = vertex_lights;
        for v in pass.variants.iter().filter(|v| if v.on.iter().any(|k| k == "VERTEXLIGHT_ON") { can } else { !always }) {
            let on = v.on.iter().fold(0, |m, k| m | bit(k));
            match out.iter_mut().find(|(p, _)| *p == v.program) {
                Some((_, Some((_, masks)))) => masks.push(on),
                _ => out.push((v.program, Some((keys, vec![on])))),
            }
        }
        out
    }

    /// Whether a vertex light can shine while the instance being built lives (upper bound) and whether one surely does
    /// (non-ForcePixel lights on never-toggled nodes; Auto only while no event sets pixelLightCount).
    fn vertex_light_reachable(&mut self) -> (bool, bool) {
        if self.light_spans.is_none() {
            let has_light = |nodes: &[bsr_vivify::pack::NodeT]| nodes.iter().any(|n| n.lights.iter().any(|l| l.enabled && matches!(l.kind, 0 | 2)));
            let mut spans: Vec<(f32, f32)> = self.show.prefabs.iter().filter(|p| self.pack.tables.prefabs.get(&p.asset).is_some_and(|n| has_light(n))).map(|p| (p.time, p.destroyed.unwrap_or(f32::INFINITY))).collect();
            let pooled = self.show.assigns.iter().filter_map(|a| a.asset.as_ref()).any(|a| self.pack.tables.prefabs.get(a).is_some_and(|n| has_light(n)));
            if pooled {
                spans.push((f32::NEG_INFINITY, f32::INFINITY));
            }
            let pixel_events = self.show.props.iter().any(|e| e.target == Target::QualitySettings && e.props.iter().any(|p| p.id == "pixelLightCount"));
            // the clip paths whose activity some clip animates
            let toggled_paths: std::collections::HashSet<u32> = self.pack.tables.clips.iter().flat_map(|c| c.curves.iter()).filter(|c| c.target == AnimTarget::Active).map(|c| c.path).collect();
            let sure_light = |nodes: &[bsr_vivify::pack::NodeT]| {
                let toggled: std::collections::HashSet<usize> = nodes.iter().filter_map(|n| n.animator.as_ref()).flat_map(|a| a.paths.iter()).filter(|(p, _)| toggled_paths.contains(p)).map(|&(_, n)| n).collect();
                nodes.iter().enumerate().any(|(ni, n)| {
                    let lit = n.lights.iter().any(|l| l.enabled && matches!(l.kind, 0 | 2) && (l.render_mode == 2 || (l.render_mode == 0 && !pixel_events)));
                    let mut chain = Some(ni);
                    let mut steady = true;
                    while let Some(c) = chain {
                        steady &= nodes[c].active && !toggled.contains(&c);
                        chain = nodes[c].parent;
                    }
                    lit && steady
                })
            };
            let mut sure: Vec<(f32, f32)> = self.show.prefabs.iter().filter(|p| self.pack.tables.prefabs.get(&p.asset).is_some_and(|n| sure_light(n))).map(|p| (p.time, p.destroyed.unwrap_or(f32::INFINITY))).collect();
            sure.sort_by(|a, b| a.0.total_cmp(&b.0));
            // the load report's "vertexLights"
            for p in &self.show.prefabs {
                let Some(nodes) = self.pack.tables.prefabs.get(&p.asset).filter(|n| has_light(n)) else { continue };
                if self.light_notes.len() >= 24 {
                    self.light_notes.push("...".into());
                    break;
                }
                let modes: Vec<String> = nodes.iter().flat_map(|n| n.lights.iter()).filter(|l| l.enabled && matches!(l.kind, 0 | 2)).map(|l| format!("{}{}", if l.kind == 0 { "spot" } else { "point" }, ["", "/pixel", "/vertex"].get(l.render_mode as usize).unwrap_or(&"/?"))).collect();
                self.light_notes.push(format!("{} [{}, {}): {} {}", p.asset.rsplit('/').next().unwrap_or(&p.asset), p.time, p.destroyed.unwrap_or(f32::INFINITY), modes.join(" "), if sure_light(nodes) { "sure" } else { "not sure" }));
            }
            for a in self.show.assigns.iter().filter_map(|a| a.asset.as_ref()) {
                if self.pack.tables.prefabs.get(a).is_some_and(|n| has_light(n)) && !self.light_notes.iter().any(|l| l.ends_with(&format!("pooled {a}"))) {
                    self.light_notes.push(format!("AssignObjectPrefab, pooled {a}"));
                }
            }
            self.light_spans = Some((spans, sure));
        }
        let (a, b) = self.building_span;
        let (spans, sure) = self.light_spans.as_ref().unwrap();
        let can = spans.iter().any(|&(s, e)| s < b && a < e);
        (can, spans_cover(sure, a, b))
    }

    /// Each material's switchable keywords at `t`: a SetMaterialProperty `Keyword` by its last value (Vivify's
    /// SetKeyword: on at >= 1), the material's saved state before any.
    fn update_switches(&mut self, t: f32) {
        let n = self.pack.tables.materials.len();
        self.material_masks.resize(n, 0);
        for mi in 0..n {
            let m = &self.pack.tables.materials[mi];
            if m.switches.is_empty() {
                continue;
            }
            let mut mask = 0u32;
            for (i, k) in m.switches.iter().enumerate() {
                let on = if k == "VERTEXLIGHT_ON" {
                    self.vertex_lights.count > 0
                } else if k == "SHADOWS_SCREEN" {
                    // cleared per renderer that doesn't receive shadows (draw_live)
                    self.shadow.is_some()
                } else {
                    let event = self.material_asset.get(mi).cloned().flatten().and_then(|a| match self.show.value(&Target::Material(a), k, t) {
                        Some(PropValue::V(v)) => Some(v[0] >= 1.0),
                        _ => None,
                    });
                    event.unwrap_or_else(|| m.keywords.contains(k))
                };
                if on {
                    mask |= 1 << i;
                }
            }
            self.material_masks[mi] = mask;
        }
    }

    /// The point / spot lights at `t`: the per-pixel ones (ForcePixel, then Auto up to pixelLightCount) for ForwardAdd,
    /// the next four as ForwardBase's vertex lights (Unity folds the rest into the SH: not done; cones ignored).
    fn vertex_lights_at(&self, t: f32) -> VertexLights {
        let pixel_count = match self.show.value(&Target::QualitySettings, "pixelLightCount", t) {
            Some(PropValue::V(v)) => v[0].max(0.0) as usize,
            _ => 0,
        };
        let mut lights: Vec<(f32, bool, Vec3, f32, [f32; 4])> = Vec::new();
        for (ii, inst) in self.instances.iter().enumerate() {
            if !self.active.get(ii).copied().unwrap_or(false) {
                continue;
            }
            for (ni, n) in inst.nodes.iter().enumerate() {
                if n.lights.is_empty() || !inst.active.get(ni).copied().unwrap_or(false) {
                    continue;
                }
                for l in n.lights.iter().filter(|l| l.enabled && matches!(l.kind, 0 | 2)) {
                    let c = l.color;
                    let brightness = l.intensity * (0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]);
                    let g = crate::env::gamma_to_linear;
                    let k = l.intensity;
                    let pos = inst.world[ni].w_axis.truncate();
                    // render mode: 0 Auto, 1 ForcePixel, 2 ForceVertex
                    lights.push((brightness, l.render_mode == 1, pos, l.range.max(1e-4), [g(c[0] * k), g(c[1] * k), g(c[2] * k), 1.0]));
                    if l.render_mode == 2 {
                        lights.last_mut().unwrap().0 = -1.0 / (1.0 + brightness);
                    }
                }
            }
        }
        // per-pixel: the ForcePixel ones, then the brightest Auto ones up to the count; the rest are vertex lights
        lights.sort_by(|a, b| b.1.cmp(&a.1).then(b.0.total_cmp(&a.0)));
        let forced = lights.iter().filter(|l| l.1).count();
        let auto = lights.iter().filter(|l| !l.1 && l.0 >= 0.0).count();
        let skip = forced.max(pixel_count).min(forced + auto);
        let mut v = VertexLights::default();
        // spot lights' cones are not drawn per pixel
        for l in lights.iter().take(skip.min(4)) {
            let c = l.4;
            v.pixel[v.pixel_count] = [l.2.x, l.2.y, l.2.z, l.3, c[0], c[1], c[2], c[3]];
            v.pixel_count += 1;
        }
        for (i, l) in lights.iter().skip(skip).take(4).enumerate() {
            v.x[i] = l.2.x;
            v.y[i] = l.2.y;
            v.z[i] = l.2.z;
            v.atten[i] = 25.0 / (l.3 * l.3);
            v.colors[i] = l.4;
            v.count = i + 1;
        }
        v
    }

    /// Whether draw `di` shows this frame (`culled`: per prefab event). `exact` false (the load's first-use sampling):
    /// a particle or skinned draw of an active node counts as shown (an upper bound).
    fn draw_shows(&self, di: usize, culled: &[bool], exact: bool) -> bool {
        // a ForwardAdd draw shows while a per-pixel light reaches it
        if exact && self.add_draws.contains(&di) && !self.add_lit.contains_key(&di) {
            return false;
        }
        // a VertexLit camera draws the "Vertex" passes and the passes without a LightMode; other cameras never draw a
        // "Vertex" pass
        let vlit = self.vlit_draws.contains(&di);
        let shows = if self.vlit_now.get() { vlit || self.always_pass(di) } else { !vlit };
        if !shows {
            return false;
        }
        // a ShadowsOnly renderer draws into shadow maps only
        let d = &self.draws[di];
        if d.renderer != usize::MAX && self.instances[d.instance].nodes[d.node].renderers.get(d.renderer).is_some_and(|r| r.cast_shadows == 3) {
            return false;
        }
        self.draw_live(di, culled, exact)
    }

    /// A particle draw's slot (0 the particles, 1 the trails) shows its material: the renderer's own unless a
    /// MaterialSlot curve put another there.
    fn particle_slot_shows(&self, inst: &Instance, d: &Draw) -> bool {
        let base = inst.nodes[d.node].particle.as_ref().and_then(|p| if d.slot == 0 { p.material } else { p.trail_material });
        inst.slots[d.node].iter().find(|(s, _)| *s == d.slot).map(|(_, m)| *m).or(base) == Some(d.material)
    }

    /// A draw of a pass without a LightMode tag ("Always": every rendering path draws it).
    fn always_pass(&self, di: usize) -> bool {
        let d = &self.draws[di];
        !d.caster && !self.add_draws.contains(&di) && d.particle.is_none() && self.pack.tables.materials[d.material].passes.get(d.pass).is_some_and(|p| p.light_mode.is_empty() || p.light_mode.eq_ignore_ascii_case("Always"))
    }

    /// [`Self::draw_shows`] without the ShadowsOnly rule (the shadow map's casters).
    fn draw_live(&self, di: usize, culled: &[bool], exact: bool) -> bool {
        let d = &self.draws[di];
        let inst = &self.instances[d.instance];
        if !self.active.get(d.instance).copied().unwrap_or(false) || !inst.active.get(d.node).copied().unwrap_or(false) || culled.get(d.instance).copied().unwrap_or(false) {
            return false;
        }
        if exact && self.only_shader.as_ref().is_some_and(|s| self.pack.tables.programs[d.program].shader != *s) {
            return false;
        }
        if exact && !self.hide_materials.is_empty() && self.hide_materials.iter().any(|m| *m == self.pack.tables.materials[d.material].name) {
            return false;
        }
        if let Some((keys, masks)) = &d.variant {
            let mut state = self.material_masks.get(d.material).copied().unwrap_or(0);
            // SHADOWS_SCREEN is per renderer: off for one not receiving shadows
            if d.renderer != usize::MAX && inst.nodes[d.node].renderers.get(d.renderer).is_some_and(|r| !r.receive_shadows) {
                state &= !self.shadow_bits.get(d.material).copied().unwrap_or(0);
            }
            if !masks.contains(&(state & keys)) {
                return false;
            }
        }
        // the renderer enabled: an Animator's Renderer.enabled curve, else the renderer's own flag
        if d.renderer != usize::MAX || d.particle.is_some() {
            let own = if d.particle.is_some() { particle_renderer_enabled(&inst.nodes[d.node]) } else { inst.nodes[d.node].renderers[d.renderer].enabled };
            if !inst.rend.get(d.node).copied().flatten().unwrap_or(own) {
                return false;
            }
        }
        if let Some(p) = d.particle {
            return (!exact || self.psys_slots[p].range.1 > 0) && self.particle_slot_shows(inst, d);
        }
        if exact && d.skin.is_some_and(|s| self.skinned[s].base.is_none()) {
            return false;
        }
        // a saber trail's draw
        if d.renderer == usize::MAX {
            return true;
        }
        Self::renderer_slot_shows(inst, d)
    }

    /// A renderer draw's slot shows its material: the renderer's own unless a MaterialSlot curve put another there.
    fn renderer_slot_shows(inst: &Instance, d: &Draw) -> bool {
        let base = inst.nodes[d.node].renderers[d.renderer].materials.get(d.slot).copied().flatten();
        inst.slots[d.node].iter().find(|(s, _)| *s == d.slot).map(|(_, m)| *m).or(base) == Some(d.material)
    }

    fn reads_depth_texture(&self, program: usize) -> bool {
        self.pack.tables.programs[program].reflection.textures.iter().any(|t| is_depth_texture(&t.name))
    }

    /// Draw `di`'s node position.
    fn draw_origin(&self, di: usize) -> Vec3 {
        let d = &self.draws[di];
        self.instances[d.instance].world.get(d.node).copied().unwrap_or(Mat4::IDENTITY).w_axis.truncate()
    }

    /// Sorts draws by render queue, the transparent queues (> 2500) back to front by `dist`.
    fn sort_by_queue(&self, sel: &mut [usize], dist: impl Fn(usize) -> f32) {
        sel.sort_by(|&a, &b| {
            let (qa, qb) = (self.draws[a].queue, self.draws[b].queue);
            qa.cmp(&qb).then_with(|| if qa > 2500 { dist(b).total_cmp(&dist(a)) } else { std::cmp::Ordering::Equal })
        });
    }

    /// Per prefab event whether the main camera's culling leaves its active instance out.
    fn culled_prefabs(&self, time: f32) -> Vec<bool> {
        match self.skins.as_ref() {
            Some(s) => self.show.prefabs.iter().enumerate().map(|(i, p)| self.active.get(i).copied().unwrap_or(false) && !p.tracks.is_empty() && s.main_culls(p.tracks.iter().map(String::as_str), time)).collect(),
            None => Vec::new(),
        }
    }

    /// Per pipeline key the first song time from `t0` on at which it can show ([`BEFORE_START`] + its time: only before
    /// `t0`; INFINITY: never seen). CPU only: the per-frame state it leaves is rebuilt by the next frame.
    fn key_first_uses(&mut self, keys: &[PipeKey], t0: f32) -> Vec<f32> {
        let n_events = self.show.prefabs.len();
        // the show's last moment (a duration counts at most EVENT_SPAN_CAP: "until the song ends" events)
        let mut end = t0;
        for p in &self.show.prefabs {
            end = end.max(p.time).max(p.destroyed.unwrap_or(0.0));
        }
        for e in &self.show.props {
            end = end.max(e.time + e.duration.min(EVENT_SPAN_CAP));
        }
        for b in &self.show.blits {
            end = end.max(b.time + b.duration.min(EVENT_SPAN_CAP));
        }
        for a in &self.show.assigns {
            end = end.max(a.time);
        }
        let spawns: Vec<f32> = self.show.prefabs.iter().map(|p| p.time).collect();
        let (forward, backward) = first_use_samples(t0, end + 10.0, &spawns);
        let from = self.pooled_from();
        let mut first = vec![f32::INFINITY; self.draws.len()];
        // per draw the first use unmirrored / mirrored (another key: MIRROR_BIT)
        let mut first_m = vec![[f32::INFINITY; 2]; self.draws.len()];
        let mut left = first.len();
        for (t, at) in forward.iter().map(|&t| (t, t)).chain(backward.iter().map(|&t| (t, BEFORE_START + t))) {
            if left == 0 {
                break;
            }
            let mut active = vec![false; self.instances.len()];
            for i in self.show.active_prefabs(t) {
                if let Some(a) = active.get_mut(i) {
                    *a = true;
                }
            }
            for (ii, f) in from.iter().enumerate().skip(n_events) {
                active[ii] = f.is_some_and(|f| f <= t);
            }
            self.active = active;
            self.animate(t);
            self.vertex_lights = self.vertex_lights_at(t);
            self.update_switches(t);
            self.update_mirrors();
            for di in 0..self.draws.len() {
                if self.draw_shows(di, &[], false) {
                    let m = self.draws[di].mirror as usize;
                    if first_m[di][m].is_infinite() {
                        first_m[di][m] = at;
                    }
                    if first[di].is_infinite() {
                        first[di] = at;
                        left -= 1;
                    }
                }
            }
        }
        self.active.clear();
        self.mirror_keys.clear();
        for (di, d) in self.draws.iter().enumerate() {
            // a skybox's draws show only in the probes' faces
            if self.skies.iter().any(|s| s.1 == d.instance) {
                continue;
            }
            for (m, &f) in first_m[di].iter().enumerate() {
                if f.is_finite() {
                    let mut k = d.pipe_key(self.samples);
                    k.state[9] = (k.state[9] & !MIRROR_BIT) | if m == 1 { MIRROR_BIT } else { 0 };
                    self.mirror_keys.push((k, f));
                }
            }
        }
        // the Blits: from their events (BeforeMainEffect / AfterMainEffect)
        let mut blit_first = vec![f32::INFINITY; self.blit_draws.len()];
        let shown_at_t0: Vec<&str> = [BlitOrder::BeforeMainEffect, BlitOrder::AfterMainEffect].into_iter().flat_map(|o| self.show.active_blits(t0, 1.0 / 60.0, o)).filter_map(|b| b.asset.as_deref()).collect();
        for (mi, list) in &self.blit_of_material {
            let Some(asset) = self.material_asset.get(*mi).cloned().flatten() else { continue };
            let t = if shown_at_t0.contains(&asset.as_str()) {
                t0
            } else {
                let times = self.show.blits.iter().filter(|b| b.asset.as_deref() == Some(asset.as_str()) && matches!(b.order, BlitOrder::BeforeMainEffect | BlitOrder::AfterMainEffect));
                let (mut later, mut before) = (f32::INFINITY, f32::INFINITY);
                for b in times {
                    if b.time >= t0 {
                        later = later.min(b.time);
                    } else {
                        before = before.min(BEFORE_START + b.time);
                    }
                }
                later.min(before)
            };
            for &bd in list {
                blit_first[bd] = t;
            }
        }
        let mut by_key: HashMap<PipeKey, f32> = HashMap::new();
        for (k, f) in &self.mirror_keys {
            let e = by_key.entry(k.clone()).or_insert(f32::INFINITY);
            *e = e.min(*f);
        }
        for (bd, b) in self.blit_draws.iter().enumerate() {
            for f in self.blit_formats(bd) {
                let k = b.key(f);
                let e = by_key.entry(k).or_insert(f32::INFINITY);
                *e = e.min(blit_first[bd]);
            }
        }
        // the cameras' and probes' keys: their draw's first show, not before the pass's prefab spawns
        for (k, di, from, kind) in self.extra_key_draws() {
            let t = match first.get(di) {
                Some(&f) if f.is_finite() && f < BEFORE_START => f.max(from),
                // a VertexLit camera's "Vertex" pass draws never show in the main rule: from the camera's spawn
                Some(_) if kind == "camera" && self.vlit_draws.contains(&di) => from.max(t0),
                Some(&f) => f,
                None => from.max(t0),
            };
            let e = by_key.entry(k).or_insert(f32::INFINITY);
            *e = e.min(t);
        }
        keys.iter().map(|k| by_key.get(k).copied().unwrap_or(f32::INFINITY)).collect()
    }

    /// Marks the active draws whose object matrix mirrors (Unity flips their front face); a draw whose mirroring
    /// changed gets its pipeline again.
    fn update_mirrors(&mut self) {
        for di in 0..self.draws.len() {
            let d = &self.draws[di];
            if !self.active.get(d.instance).copied().unwrap_or(false) {
                continue;
            }
            let inst = &self.instances[d.instance];
            let m = match (d.particle, d.skin) {
                (Some(_), _) => false,
                (None, Some(s)) => inst.world.get(self.skinned[s].root.unwrap_or(d.node)).is_some_and(|w| w.determinant() < 0.0),
                (None, None) => inst.world.get(d.node).is_some_and(|w| w.determinant() < 0.0),
            };
            if m != d.mirror {
                self.draws[di].mirror = m;
                self.draws[di].pipe = None;
            }
        }
    }

    /// Per instance the first assignment of its pooled AssignObjectPrefab prefab or saber trail (None: never or not
    /// pooled).
    fn pooled_from(&self) -> Vec<Option<f32>> {
        let mut from: Vec<Option<f32>> = vec![None; self.instances.len()];
        if let Some(skins) = self.skins.clone() {
            for (k, pool) in self.pools.iter().enumerate() {
                let asset = &skins.prefabs[k];
                let start = if skins.custom_object_prefab(k) { f32::MIN } else { f32::INFINITY };
                let t = skins.show.assigns.iter().filter(|a| a.asset.as_deref() == Some(asset.as_str()) && !matches!(a.slot, PrefabSlot::TrailA | PrefabSlot::TrailB)).map(|a| a.time).fold(start, f32::min);
                for &ii in pool {
                    from[ii] = t.is_finite().then_some(t);
                }
            }
            for (&(hand, _, material, _), &(ii, _)) in &self.trail_slots {
                let slot = if hand == 0 { PrefabSlot::TrailA } else { PrefabSlot::TrailB };
                let t = skins.show.assigns.iter().filter(|a| a.slot == slot && a.asset.as_ref().and_then(|x| skins.trail_materials.get(x)) == Some(&material)).map(|a| a.time).fold(f32::INFINITY, f32::min);
                from[ii] = t.is_finite().then_some(t);
            }
        }
        from
    }

    /// The pipeline keys a frame at `t` can need (the load's sampling rule). CPU only: the per-frame state it leaves is
    /// rebuilt by the next frame's prepare.
    fn keys_shown_at(&mut self, t: f32) -> Vec<PipeKey> {
        let n_events = self.show.prefabs.len();
        let mut active = vec![false; self.instances.len()];
        for i in self.show.active_prefabs(t) {
            if let Some(a) = active.get_mut(i) {
                *a = true;
            }
        }
        for (ii, f) in self.pooled_from().iter().enumerate().skip(n_events) {
            active[ii] = f.is_some_and(|f| f <= t);
        }
        self.active = active;
        self.animate(t);
        self.vertex_lights = self.vertex_lights_at(t);
        self.update_switches(t);
        self.update_mirrors();
        let shown: Vec<bool> = (0..self.draws.len()).map(|di| self.draw_shows(di, &[], false)).collect();
        let mut keys: Vec<PipeKey> = self.draws.iter().zip(&shown).filter(|(_, &s)| s).map(|(d, _)| d.pipe_key(self.samples)).collect();
        for (k, di, from, kind) in self.extra_key_draws() {
            // a VertexLit camera's "Vertex" pass draws, which the main rule never shows
            if from <= t && (di == usize::MAX || shown.get(di).copied().unwrap_or(false) || (kind == "camera" && self.vlit_draws.contains(&di))) {
                keys.push(k);
            }
        }
        for order in [BlitOrder::BeforeMainEffect, BlitOrder::AfterMainEffect] {
            for b in self.show.active_blits(t, 1.0 / 60.0, order) {
                let Some(m) = b.asset.as_ref().and_then(|a| self.pack.tables.material_names.get(a)) else { continue };
                for &bd in self.blit_of_material.get(m).map(|v| v.as_slice()).unwrap_or(&[]) {
                    for f in b.destinations.iter().filter_map(|d| self.show.screen_textures.iter().find(|s| &s.id == d)).map(|s| screen_texture_format(s, self.out_format)).chain(std::iter::once(self.out_format)) {
                        let k = self.blit_draws[bd].key(f);
                        if !keys.contains(&k) {
                            keys.push(k);
                        }
                    }
                }
            }
        }
        self.active.clear();
        let mut seen = std::collections::HashSet::new();
        keys.retain(|k| seen.insert(k.clone()));
        keys
    }

    /// Whether the host should keep its last frame instead of drawing `t`: after a seek the missing pipelines compile
    /// asynchronously and the frame waits up to [`HOLD_LIMIT_MS`] (synchronous compiles stall the browser for seconds).
    pub fn hold(&mut self, device: &wgpu::Device, t: f32) -> bool {
        let jumped = (t - self.hold_last).abs() > 0.5;
        self.hold_last = t;
        let Some(now) = self.background.as_ref().map(|bg| bg.a.now_ms()) else {
            self.hold_keys = None;
            return false;
        };
        if jumped {
            let need: Vec<PipeKey> = self.keys_shown_at(t).into_iter().filter(|k| !self.pipelines.contains_key(k) && !self.failed_pipelines.contains(k)).collect();
            if !need.is_empty() {
                let mut bg = self.background.take().unwrap();
                for k in &need {
                    if let Some(i) = bg.queue.iter().position(|q| q == k) {
                        bg.queue.remove(i);
                    } else if bg.inflight.values().any(|q| q == k) {
                        continue;
                    }
                    bg.a.prime_own(true);
                    let _stand_in = self.create_pipeline(device, k);
                    self.prime_geo(device, k.program);
                    bg.a.prime_own(false);
                    let label = self.pipeline_label(k);
                    bg.inflight.insert(label, k.clone());
                    self.pipe_events.started += 1;
                }
                self.background = Some(bg);
                self.pipe_events.holds += 1;
                self.hold_keys = Some((need, now));
            }
        }
        let Some((keys, since)) = self.hold_keys.take() else { return false };
        self.pump_pipelines(device);
        let left: Vec<PipeKey> = keys.into_iter().filter(|k| !self.pipelines.contains_key(k) && !self.failed_pipelines.contains(k)).collect();
        if left.is_empty() || now - since > HOLD_LIMIT_MS {
            self.pipe_events.held_ms += now - since;
            self.report_background();
            return false;
        }
        self.hold_keys = Some((left, since));
        true
    }

    /// The pipeline keys of the prefab cameras', reflection probes' and shadow map's passes: (key, the draw, its pass's
    /// prefab spawn, kind), following render_camera's and render_probe's rules.
    fn extra_key_draws(&self) -> Vec<(PipeKey, usize, f32, &'static str)> {
        let spawn = |ii: usize| self.show.prefabs.get(ii).map_or(0.0, |p| p.time);
        let mut out = Vec::new();
        let candidates: Vec<usize> = (0..self.draws.len())
            .filter(|&di| {
                let d = &self.draws[di];
                !d.caster && !d.screen && !self.add_draws.contains(&di) && !self.vlit_draws.contains(&di) && !self.skies.iter().any(|s| s.1 == d.instance) && !self.reads_depth_texture(d.program)
            })
            .collect();
        // a VertexLit camera's: the "Vertex" passes' draws and the passes without a LightMode
        let vlit_candidates: Vec<usize> = (0..self.draws.len()).filter(|&di| self.vlit_draws.contains(&di) || (candidates.contains(&di) && self.always_pass(di))).collect();
        let mut seen_targets: std::collections::HashSet<(TargetKind, u32, u64, bool, usize)> = std::collections::HashSet::new();
        for &(ii, ni) in &self.cameras {
            let Some(cam) = self.instances[ii].nodes[ni].camera.as_ref().filter(|c| c.enabled) else { continue };
            let Some(ti) = cam.target else { continue };
            let Some(rt) = self.textures.get(ti).and_then(|g| g.as_ref()).and_then(|g| g.target.as_ref()) else { continue };
            let depth_only = self.pack.tables.textures[ti].render_target.as_ref().is_some_and(|r| r.color_format == 0 && r.depth_bits > 0);
            // a camera seeing the game's layers draws with the main pipelines
            let game = self.camera_takes_game(ii, ni);
            let (target, samples) = match (&rt.depth, depth_only) {
                _ if game => (TargetKind::Main, self.samples),
                (Some(d), true) => (TargetKind::CameraDepth(d.format()), 1),
                _ => (TargetKind::Camera(rt.color.format(), rt.depth.as_ref().map(|d| d.format())), 1),
            };
            // cameras of one spawn time, mask, target, rendering path (VertexLit or not) and texture (its readers are
            // left out) share their keys
            let vertex_lit = cam.rendering_path == 0;
            if !seen_targets.insert((target, cam.culling_mask, spawn(ii).to_bits() as u64, vertex_lit, ti)) {
                continue;
            }
            for &di in if vertex_lit { &vlit_candidates } else { &candidates } {
                let d = &self.draws[di];
                let layer = self.instances[d.instance].nodes[d.node].layer.min(31);
                // a depth-only texture's readers draw into its depth
                if (cam.culling_mask >> layer) & 1 != 0 && (depth_only || !self.draw_reads_texture(di, ti)) {
                    out.push((PipeKey { program: d.program, state: d.key_state(), target, samples }, di, spawn(ii), "camera"));
                }
            }
        }
        for g in self.probes.iter().filter(|g| g.cube.is_some()) {
            let Some(p) = self.instances[g.instance].nodes[g.node].probe.as_ref().filter(|p| p.enabled && p.mode == 1) else { continue };
            let target = TargetKind::Probe(g.format);
            for &di in &candidates {
                let d = &self.draws[di];
                let layer = self.instances[d.instance].nodes[d.node].layer.min(31);
                if (p.culling_mask >> layer) & 1 != 0 {
                    out.push((PipeKey { program: d.program, state: d.key_state(), target, samples: 1 }, di, spawn(g.instance), "probe"));
                }
            }
            if p.clear == 1 {
                for (_, _, draws) in &self.skies {
                    for &di in draws {
                        let d = &self.draws[di];
                        out.push((PipeKey { program: d.program, state: d.key_state(), target, samples: 1 }, usize::MAX, spawn(g.instance), "probe"));
                    }
                }
            }
        }
        if self.shadows_used {
            for di in 0..self.draws.len() {
                if self.casts_shadows(di) {
                    out.push((self.shadow_key(di), di, spawn(self.draws[di].instance), "shadow"));
                }
            }
        }
        out
    }

    /// Whether draw `di` is a caster of a renderer casting shadows (On, TwoSided, ShadowsOnly).
    fn casts_shadows(&self, di: usize) -> bool {
        let d = &self.draws[di];
        d.caster && d.renderer != usize::MAX && self.instances[d.instance].nodes[d.node].renderers.get(d.renderer).is_some_and(|r| r.cast_shadows != 0)
    }

    /// A caster's shadow-map pipeline key: a TwoSided renderer casts with culling off.
    fn shadow_key(&self, di: usize) -> PipeKey {
        let d = &self.draws[di];
        let mut state = d.key_state();
        if self.instances[d.instance].nodes[d.node].renderers.get(d.renderer).is_some_and(|r| r.cast_shadows == 2) {
            state[9] &= !0xff;
        }
        PipeKey { program: d.program, state, target: TargetKind::Shadow, samples: 1 }
    }

    /// The browser's compiles after the load: resolved ones get their pipelines, failed ones are dropped, more start up
    /// to the limit (skipping keys of an older sample count). Once per frame, before the frame's pipelines are resolved.
    fn pump_pipelines(&mut self, device: &wgpu::Device) {
        let Some(mut bg) = self.background.take() else { return };
        let counts = self.pipe_events.started + self.pipe_events.resolved + self.pipe_events.failed;
        for label in bg.a.take_resolved() {
            if let Some(key) = bg.inflight.remove(&label) {
                self.pipe_events.resolved += 1;
                self.pipeline_for(device, &key);
            }
        }
        let failures = bg.a.take_own_failures();
        if !failures.is_empty() {
            let failed: Vec<String> = bg.inflight.keys().filter(|l| failures.lines().any(|f| f.starts_with(&format!("{l}: ")))).cloned().collect();
            for label in failed {
                let key = bg.inflight.remove(&label).unwrap();
                let msg = failures.lines().find(|f| f.starts_with(&format!("{label}: "))).map(|f| f[label.len() + 2..].to_string()).unwrap_or_default();
                self.drop_pipeline(&key, &msg);
                self.pipe_events.failed += 1;
            }
        }
        while !bg.passive && (bg.limit == 0 || bg.inflight.len() < bg.limit) {
            let Some(key) = bg.queue.pop_front() else { break };
            let stale = key.target == TargetKind::Main && key.samples != self.samples;
            if stale || self.pipelines.contains_key(&key) || self.failed_pipelines.contains(&key) {
                continue;
            }
            bg.a.prime_own(true);
            let _stand_in = self.create_pipeline(device, &key);
            self.prime_geo(device, key.program);
            bg.a.prime_own(false);
            let label = self.pipeline_label(&key);
            bg.inflight.insert(label, key);
            self.pipe_events.started += 1;
        }
        let changed = self.pipe_events.started + self.pipe_events.resolved + self.pipe_events.failed != counts;
        if bg.queue.is_empty() && bg.inflight.is_empty() {
            self.pipe_events.done_ms = Some(bg.a.now_ms() - bg.since);
            self.report_background();
        } else {
            self.background = Some(bg);
            if changed {
                self.report_background();
            }
        }
    }

    /// A key a shown draw needs now without a pipeline: taken out of the background (its synchronous creation follows)
    /// and recorded.
    fn note_late(&mut self, key: &PipeKey, t: f32) {
        if self.failed_pipelines.contains(key) {
            return;
        }
        let state = match self.background.as_mut() {
            Some(bg) => {
                if let Some(i) = bg.queue.iter().position(|k| k == key) {
                    bg.queue.remove(i);
                    "queued"
                } else if let Some(label) = bg.inflight.iter().find(|(_, k)| *k == key).map(|(l, _)| l.clone()) {
                    bg.inflight.remove(&label);
                    "compiling"
                } else {
                    "first use"
                }
            }
            None => "first use",
        };
        // the materials (and their prefabs) drawing with the program
        let mut who: Vec<String> = Vec::new();
        for d in self.draws.iter().filter(|d| d.program == key.program) {
            let name = format!("{}@{}", self.pack.tables.materials[d.material].name, self.show.prefabs.get(d.instance).map_or("?", |p| p.asset.as_str()));
            if !who.contains(&name) && who.len() < 4 {
                who.push(name);
            }
        }
        let shader = format!("{} {:?} [{}]", self.pack.tables.programs[key.program].shader, key.target, who.join(", "));
        self.pipe_events.late.push((t, shader, state));
        self.report_background();
    }

    /// The background compiles into the load report's `background`.
    fn report_background(&mut self) {
        let e = &self.pipe_events;
        let late: Vec<String> = e.late.iter().take(40).map(|(t, s, st)| format!("{t:.2} s {s} ({st})")).collect();
        let v = serde_json::json!({
            "started": e.started,
            "resolved": e.resolved,
            "failed": e.failed,
            "left": self.background.as_ref().map_or(0, |b| b.queue.len() + b.inflight.len()),
            "doneMs": e.done_ms.map(|m| m.round()),
            "late": e.late.len(),
            "lateKeys": late,
            "holds": e.holds,
            "heldMs": e.held_ms.round(),
        });
        if let Some(o) = self.load_report.as_object_mut() {
            o.insert("background".into(), v);
        }
    }

    /// [`Self::frame_cost`] as one line (the main pass's encode of the previous frame included).
    pub fn frame_cost_report(&self) -> String {
        let mut s: Vec<String> = self.frame_cost.iter().map(|(n, ms)| format!("{n} {ms:.3}")).collect();
        s.push(format!("encode {:.3}", self.encode_ms.get()));
        let visible = self.visible.iter().filter(|v| **v).count();
        let particles: Vec<String> = self.psys_slots.iter().filter(|s| s.range.1 > 0).map(|s| format!("{}:{}", s.node, s.range.1 / 3)).collect();
        format!(
            "{} (ms); {visible} of {} draws visible, {} of {} instances active, {} event values ({} writing events); particle geometry {} vertices / {} triangles (system node:triangles {})",
            s.join(", "),
            self.draws.len(),
            self.active.iter().filter(|a| **a).count(),
            self.instances.len(),
            self.dyn_keys.len(),
            self.dyn_keys.iter().map(|k| k.3.len()).sum::<usize>(),
            self.psys.as_ref().map_or(0, |p| p.vertex_count),
            self.psys.as_ref().map_or(0, |p| p.index_count / 3),
            particles.join(" ")
        )
    }

    /// Diagnostic (bsr-shot --vivify-digest): hashes of this frame's CPU-side state, to find the first state two renders
    /// of one shot differ in.
    pub fn state_digest(&self) -> Vec<String> {
        use std::hash::{Hash, Hasher};
        type H = std::collections::hash_map::DefaultHasher;
        let mut out = Vec::new();
        let mut h = H::new();
        for c in &self.arena.chunks {
            h.write(&c.mirror);
        }
        out.push(format!("arena {:016x} ({} chunks)", h.finish(), self.arena.chunks.len()));
        let mut h = H::new();
        for &di in &self.order {
            (di, self.visible.get(di).copied().unwrap_or(false), self.draws[di].pipe, self.draws[di].mirror, self.draws[di].probe).hash(&mut h);
        }
        out.push(format!("order {:016x} ({} draws, {} visible)", h.finish(), self.order.len(), self.visible.iter().filter(|&&v| v).count()));
        let mut h = H::new();
        for (ii, inst) in self.instances.iter().enumerate() {
            (ii, self.active.get(ii).copied().unwrap_or(false)).hash(&mut h);
            for w in &inst.world {
                h.write(bytemuck::cast_slice(&w.to_cols_array()));
            }
            inst.active.hash(&mut h);
        }
        out.push(format!("worlds {:016x}", h.finish()));
        if let Some(p) = &self.psys {
            let (d, v, i) = p.digest();
            out.push(format!("particles {d:016x} ({v} vertices, {i} indices)"));
        }
        let mut geo: Vec<(usize, u32, u32, u64)> = self.geo_out.iter().map(|(&di, o)| (di, o.prims, o.patches, o.buf.size())).collect();
        geo.sort();
        out.push(format!("geometry {geo:?}"));
        let mut h = H::new();
        format!("{:?} {:?} {:?} {:?}", self.light, self.ambient, self.shadow, self.vertex_lights).hash(&mut h);
        out.push(format!("lights {:016x}", h.finish()));
        let mut by_mat: std::collections::BTreeMap<&str, (usize, H)> = std::collections::BTreeMap::new();
        for (di, d) in self.draws.iter().enumerate().filter(|(di, _)| self.visible.get(*di).copied().unwrap_or(false)) {
            let e = by_mat.entry(self.pack.tables.materials[d.material].name.as_str()).or_insert_with(|| (0, H::new()));
            e.0 += 1;
            di.hash(&mut e.1);
            for b in &d.blocks {
                let c = &self.arena.chunks[b.region.chunk];
                e.1.write(&c.mirror[b.region.offset..(b.region.offset + b.region.size).min(c.mirror.len())]);
            }
        }
        for (m, (n, h)) in by_mat {
            out.push(format!("material {m:?} {n} draws {:016x}", h.finish()));
        }
        out
    }

    /// Diagnostic (bsr-shot --vivify-digest): each tessellation draw's record-buffer header after the frame. Native only
    /// (a blocking read-back).
    pub fn tess_headers(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Vec<String> {
        let mut out = Vec::new();
        let mut tess: Vec<usize> = self.geo_out.iter().filter(|(_, o)| o.tess).map(|(&di, _)| di).collect();
        tess.sort();
        for di in tess {
            let o = &self.geo_out[&di];
            let read = device.create_buffer(&wgpu::BufferDescriptor { label: Some("tess header dump"), size: 48, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
            let mut enc = device.create_command_encoder(&Default::default());
            enc.copy_buffer_to_buffer(&o.buf, 0, &read, 0, 48);
            queue.submit(Some(enc.finish()));
            read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            let Ok(view) = read.slice(..).get_mapped_range() else { continue };
            let w: Vec<u32> = bytemuck::cast_slice::<u8, u32>(&view).to_vec();
            out.push(format!("tess draw {di} ({}): header {w:?}", self.pack.tables.materials[self.draws[di].material].name));
        }
        out
    }

    /// A custom model's report: its kind's table (`model`), the conversion's stats and warnings, the load's.
    pub fn model_report(&self) -> serde_json::Value {
        let t = &self.pack.tables;
        let model = match (&t.saber, &t.note, &t.wall) {
            (Some(s), ..) => serde_json::json!(s),
            (_, Some(n), _) => serde_json::json!(n),
            (.., Some(w)) => serde_json::json!(w),
            _ => serde_json::Value::Null,
        };
        serde_json::json!({"model": model, "stats": t.stats, "warnings": t.log, "runtimeWarnings": self.log, "load": self.load_report,
            "draws": self.draws.len(), "frame": self.frame_report()})
    }

    /// Whether a custom model draws on this device: every saber side, any of a note or wall model's prefabs (a wall that
    /// only hides game parts has none).
    pub fn has_model_draws(&self) -> bool {
        let Some(skins) = &self.skins else { return false };
        let t = &self.pack.tables;
        let draws = |asset: &String| {
            skins.prefabs.iter().position(|p| p == asset).is_some_and(|k| {
                self.pools.get(k).is_some_and(|pool| self.draws.iter().any(|d| pool.contains(&d.instance) && self.pipelines.contains_key(&d.pipe_key(self.samples))))
            })
        };
        if let Some(info) = &t.saber {
            return info.sides.iter().flatten().all(draws);
        }
        let listed: Vec<&String> = t.note.iter().flat_map(|n| n.notes.iter().chain(&n.chains).chain([&n.bomb]).chain(n.debris.iter().flatten())).chain(t.wall.iter().flat_map(|w| [&w.core, &w.frame])).flatten().collect();
        listed.is_empty() || listed.into_iter().any(draws)
    }

    /// Custom note and wall parts none of whose draws this device can make (programs past its limits, pipelines it
    /// rejected) keep the game's object.
    pub fn keep_game_parts_without_draws(&mut self) {
        let Some(skins) = &self.skins else { return };
        let gone: Vec<usize> = (0..skins.prefabs.len())
            .filter(|&k| skins.custom_object_prefab(k))
            .filter(|&k| {
                !self.pools.get(k).is_some_and(|pool| {
                    self.draws.iter().any(|d| pool.contains(&d.instance) && self.programs.get(d.program).is_some_and(Option::is_some) && !self.failed_pipelines.contains(&d.pipe_key(self.samples)))
                })
            })
            .collect();
        for &k in &gone {
            self.log.push(format!("{}: nothing of it can draw on this device, the game's object stays", skins.prefabs[k]));
        }
        let Some(skins) = self.skins.as_mut().and_then(std::sync::Arc::get_mut) else { return };
        let clear = |p: &mut Option<usize>| {
            if p.is_some_and(|k| gone.contains(&k)) {
                *p = None;
            }
        };
        if let Some(c) = &mut skins.custom_notes {
            c.notes.iter_mut().chain(&mut c.chains).chain([&mut c.bomb]).chain(c.debris.iter_mut().flatten()).for_each(clear);
        }
        if let Some(c) = &mut skins.custom_walls {
            [&mut c.core, &mut c.frame].into_iter().for_each(clear);
        }
    }

    /// The last prepared frame (diagnostics).
    pub fn frame_report(&self) -> String {
        let mut s = String::new();
        for (ii, inst) in self.instances.iter().enumerate() {
            if !self.active.get(ii).copied().unwrap_or(false) {
                continue;
            }
            let draws = self.draws.iter().enumerate().filter(|(di, d)| d.instance == ii && self.visible.get(*di).copied().unwrap_or(false)).count();
            let name = inst.nodes.first().map_or("", |n| n.name.as_str());
            s.push_str(&format!("instance {ii} {name:?}: {draws} draws, start {:.2}\n", inst.start));
            for (di, d) in self.draws.iter().enumerate().filter(|(di, d)| d.instance == ii && self.visible.get(*di).copied().unwrap_or(false)).take(12) {
                let w = inst.world.get(d.node).map_or(Vec3::ZERO, |w| w.w_axis.truncate());
                s.push_str(&format!(
                    "  draw {di} node {:?} material {:?} shader {:?} queue {} pipe {:?} stencil {:?} at {:.2?} layer {} mirror {}\n",
                    inst.nodes[d.node].name,
                    self.pack.tables.materials[d.material].name,
                    self.pack.tables.programs[d.program].shader,
                    d.queue,
                    d.pipe,
                    d.state.stencil.as_ref().map(|st| (st.reference, st.front)),
                    w.to_array(),
                    inst.nodes[d.node].layer,
                    d.mirror
                ));
            }
            // its hidden main-pass draws and why
            for (di, d) in self.draws.iter().enumerate().filter(|(di, d)| d.instance == ii && !d.caster && !self.add_draws.contains(di) && !self.vlit_draws.contains(di) && !self.visible.get(*di).copied().unwrap_or(false)).take(8) {
                let node_on = inst.active.get(d.node).copied().unwrap_or(false);
                let slot_ok = if d.particle.is_some() { self.particle_slot_shows(inst, d) } else { d.renderer == usize::MAX || Self::renderer_slot_shows(inst, d) };
                let variant_ok = d.variant.as_ref().is_none_or(|(keys, masks)| masks.contains(&(self.material_masks.get(d.material).copied().unwrap_or(0) & keys)));
                let particles = d.particle.map(|p| self.psys_slots[p].range.1);
                // an Animator's Renderer.enabled (None: not animated)
                let rend = inst.rend.get(d.node).copied().flatten();
                s.push_str(&format!("  hidden draw {di} node {:?} material {:?}: node active {node_on}, slot shows it {slot_ok}, variant picked {variant_ok}, particles {particles:?}, renderer enabled (animated) {rend:?}\n", inst.nodes[d.node].name, self.pack.tables.materials[d.material].name));
            }
        }
        // the shown draws of geometry programs
        for (di, d) in self.draws.iter().enumerate().filter(|(di, _)| self.visible.get(*di).copied().unwrap_or(false)) {
            let Some(g) = &self.pack.tables.programs[d.program].reflection.geometry else { continue };
            let prims = self.meshes.get(d.mesh).and_then(|m| m.submeshes.get(d.submesh)).map_or(0, |s| s.1 / g.primitive_vertices.max(1));
            if let Some(o) = self.geo_out.get(&di).filter(|o| o.tess) {
                s.push_str(&format!(
                    "tessellation draw {di} instance {} material {:?} queue {} pass {}: {} patches, {} triangle slots, drawn up to {} vertices, buffer {} bytes{}\n",
                    d.instance,
                    self.pack.tables.materials[d.material].name,
                    d.queue,
                    d.pass,
                    o.patches,
                    o.prims,
                    o.prims as u64 * g.vertices_per_triangle as u64,
                    o.buf.size(),
                    if o.sizing.is_some() { " (first count on its way)" } else { "" }
                ));
                continue;
            }
            s.push_str(&format!(
                "geometry draw {di} instance {} material {:?} queue {} pass {}: {prims} primitives of {} vertices, drawn {} vertices, records {:?} bytes{}\n",
                d.instance,
                self.pack.tables.materials[d.material].name,
                d.queue,
                d.pass,
                g.primitive_vertices,
                prims as u64 * g.vertices_per_triangle as u64,
                self.geo_out.get(&di).map(|o| o.buf.size()),
                if g.inline { " (vertex stage: the header only)" } else { "" }
            ));
        }
        let (n, prims) = self.geo_frame.get();
        let mirrored: Vec<String> = (0..self.draws.len()).filter(|&di| self.visible.get(di).copied().unwrap_or(false) && self.draws[di].mirror).map(|di| self.pack.tables.materials[self.draws[di].material].name.clone()).collect();
        let mut seen = std::collections::HashSet::new();
        let names: Vec<&String> = mirrored.iter().filter(|m| seen.insert(m.as_str())).take(8).collect();
        s.push_str(&format!("mirrored draws shown: {} {names:?}\n", mirrored.len()));
        s.push_str(&format!("geometry pre-pass: {n} draws, {prims} primitives this frame; record buffers {} draws, {} bytes\n", self.geo_out.len(), self.geo_bytes));
        s.push_str(&format!("light {:?}\nambient {:?}\n", self.light, self.ambient));
        let casters = self.draws.iter().enumerate().filter(|(i, d)| d.caster && self.visible.get(*i).copied().unwrap_or(false)).count();
        let samplers: Vec<&str> = self.draws.iter().enumerate().filter(|(i, d)| !d.caster && self.visible.get(*i).copied().unwrap_or(false)).map(|(_, d)| d.program).filter(|&p| self.reads_depth_texture(p)).map(|p| self.pack.tables.programs[p].shader.as_str()).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
        s.push_str(&format!("depth texture: used {} now {} (env {}), {casters} casters shown, sampled by {samplers:?}\n", self.depth_used, self.depth_now, self.env_depth));
        match &self.shadow {
            Some(f) => s.push_str(&format!(
                "shadows: atlas {}x{} tile {} cascades {} (spheres {:?}) strength {} data {:?} bias {:?} soft {}; {} casters drawn, {:.2} ms\n",
                f.atlas[0],
                f.atlas[1],
                f.tile,
                f.cascades.len(),
                f.cascades.iter().map(|c| [c.sphere[0], c.sphere[1], c.sphere[2], c.sphere[3].sqrt()]).collect::<Vec<_>>(),
                f.strength,
                f.data,
                f.cascades.first().map(|c| c.bias),
                f.soft,
                self.shadow_stats.0,
                self.shadow_stats.1
            )),
            None => s.push_str(&format!("shadows: none (used {})\n", self.shadows_used)),
        }
        for &(pos, k) in &self.grabs {
            let d = &self.draws[self.order[pos]];
            s.push_str(&format!("grab {} before draw {pos} (queue {}, material {:?}, pass {})\n", self.screen_names[k], d.queue, self.pack.tables.materials[d.material].name, d.pass));
        }
        s.push_str(&format!("cameras: {} in the pack's instances\n", self.cameras.len()));
        for &(ii, ni, draws, ms) in &self.camera_frames {
            let n = &self.instances[ii].nodes[ni];
            let cam = self.camera_now(ii, ni);
            let c = cam.as_ref();
            let target = c.and_then(|c| c.target).map(|t| self.pack.tables.textures[t].name.clone());
            s.push_str(&format!("camera {ii}/{ni} {:?} -> {:?}: {draws} draws, {ms:.3} ms, clear {:?} mask {:#x} ortho {:?}\n", n.name, target, c.map(|c| c.clear), c.map_or(0, |c| c.culling_mask), c.map(|c| c.orthographic)));
            let (_, rot, pos) = self.instances[ii].world[ni].to_scale_rotation_translation();
            let e = euler_of(rot);
            s.push_str(&format!("  at [{:.3}, {:.3}, {:.3}] euler [{:.2}, {:.2}, {:.2}] fov {:?} size {:?} near / far {:?}, game layers {}\n", pos.x, pos.y, pos.z, e[0], e[1], e[2], c.map(|c| c.fov), c.map(|c| c.ortho_size), c.map(|c| (c.near, c.far)), self.camera_takes_game(ii, ni)));
        }
        s.push_str(&format!("reflection probes: {} in the pack's instances, {} draws sample unity_SpecCube0\n", self.probes.len(), self.cube_draws.len()));
        for (k, g) in self.probes.iter().enumerate() {
            let n = &self.instances[g.instance].nodes[g.node];
            let bound = self.cube_draws.iter().filter(|&&di| self.draws[di].probe == Some(k) && self.visible.get(di).copied().unwrap_or(false)).count();
            let frame = self.probe_frames.iter().find(|f| f.0 == k);
            let p = n.probe.as_ref();
            s.push_str(&format!(
                "probe {k} {}/{} {:?}: mode {:?} {}x{} {:?} at {:.3?}, mask {:#x}, {bound} shown draws bound, {}\n",
                g.instance,
                g.node,
                n.name,
                p.map(|p| p.mode),
                g.size,
                g.size,
                g.format,
                self.instances[g.instance].world.get(g.node).map(|w| w.w_axis.truncate().to_array()),
                p.map_or(0, |p| p.culling_mask),
                frame.map_or("not rendered this frame".to_string(), |f| format!("rendered: {} draws, {:.3} ms (fills {:.3})", f.1, f.2, f.3))
            ));
        }
        s
    }

    /// The shaders of the programs the draws and Blits use (diagnostics).
    pub fn shader_names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.draws.iter().map(|d| d.program).chain(self.blit_draws.iter().map(|b| b.program)).map(|p| self.pack.tables.programs[p].shader.clone()).collect();
        v.sort();
        v.dedup();
        v
    }

    /// A program's modules and layout, and a log line: a rejected module, or the exceeded limit (None: nothing may reach
    /// the device, an invalid layout would invalidate the browser's frame).
    fn make_program(&self, device: &wgpu::Device, index: usize) -> (Option<GpuProgram>, Option<String>) {
        let p = &self.pack.tables.programs[index];
        let (vertex, fragment) = self.pack.wgsl(p);
        let entries = if PROGRAM_LAYOUT_AB.load(std::sync::atomic::Ordering::Relaxed) & AB_FULL_LAYOUT != 0 { program_entries_full(&p.reflection) } else { program_entries(&p.reflection, vertex, fragment) };
        let mut limits = device.limits();
        let cap = PROGRAM_TEXTURE_LIMIT.load(std::sync::atomic::Ordering::Relaxed);
        if cap > 0 {
            limits.max_sampled_textures_per_shader_stage = limits.max_sampled_textures_per_shader_stage.min(cap);
        }
        if let Err(why) = program_fits(&p.reflection, &entries, vertex, fragment, &limits) {
            return (None, Some(format!("{}: {why}, more than this device allows: not drawn (its draws are skipped)", p.shader)));
        }
        // a geometry program's compute pre-pass (none for one drawn in the vertex stage) within the limits too
        let compute = self.pack.compute_wgsl(p);
        let geo_entries = p.reflection.geometry.is_some_and(|g| !g.inline).then(|| compute_entries(&p.reflection, compute));
        if let Some(why) = geo_entries.as_ref().and_then(|e| crate::limits::exceeded(&[e], &limits)) {
            return (None, Some(format!("{}: geometry pre-pass {why}, more than this device allows: not drawn (its draws are skipped)", p.shader)));
        }
        let ((vs, fs, cs), module_error) = scoped(device, || {
            (
                device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(&p.shader), source: wgpu::ShaderSource::Wgsl(vertex.into()) }),
                device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(&p.shader), source: wgpu::ShaderSource::Wgsl(fragment.into()) }),
                geo_entries.is_some().then(|| device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(&p.shader), source: wgpu::ShaderSource::Wgsl(compute.into()) })),
            )
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("vivify program"), entries: &entries });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("vivify program"), bind_group_layouts: &[Some(&bgl)], ..Default::default() });
        let module_error = module_error.map(|e| format!("{}: shader module rejected by the device: {}", p.shader, one_line(&e)));
        let mut bindings: Vec<u32> = entries.iter().map(|e| e.binding).collect();
        bindings.sort_unstable();
        let geo = cs.zip(geo_entries).map(|(cs, e)| {
            let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("vivify geometry"), entries: &e });
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("vivify geometry"), bind_group_layouts: &[Some(&bgl)], ..Default::default() });
            let mut bindings: Vec<u32> = e.iter().map(|x| x.binding).collect();
            bindings.sort_unstable();
            GeoProgram { cs, bgl, layout, bindings }
        });
        (Some(GpuProgram { vs, fs, bgl, layout, bindings, geo }), module_error)
    }

    fn texture_for(&self, material: Option<usize>, name: &str, dim: &TexDim, shadow: bool) -> (&wgpu::TextureView, &wgpu::Sampler) {
        if shadow {
            return (&self.defaults.depth, &self.defaults.shadow_sampler);
        }
        // the camera's depth texture: black (= far) until the first frame makes it
        if is_depth_texture(name) && *dim == TexDim::D2 {
            let view = self.screen.as_ref().and_then(|s| s.depth.as_ref()).map_or(&self.defaults.black.view, |(_, v)| v);
            return (view, &self.depth_sampler);
        }
        if name == "_LightTexture0" && *dim == TexDim::D2 {
            if let Some((_, v, s)) = &self.falloff {
                return (v, s);
            }
        }
        // the AudioLink global (a material declaring the property keeps its own value)
        if name == AUDIO_LINK_TEXTURE && *dim == TexDim::D2 && material.is_none_or(|m| !self.pack.props(m).iter().any(|p| p.name == name)) {
            if let Some((_, v, s)) = &self.audio_link {
                return (v, s);
            }
        }
        // the screen-space shadow mask: white (lit) until the frame's size is known
        if name == SHADOW_MASK_NAME && *dim == TexDim::D2 {
            let view = self.screen.as_ref().and_then(|s| s.shadow.as_ref()).map_or(&self.defaults.white.view, |(_, v)| v);
            return (view, &self.clamp_sampler);
        }
        // a SetMaterialProperty `Texture` (Material.SetTexture on the asset)
        if let Some(&ti) = material.and_then(|m| self.tex_overrides.get(&(m, name.to_string()))) {
            if let Some(Some(g)) = self.textures.get(ti) {
                if g.dim == *dim {
                    return (&g.view, &g.sampler);
                }
            }
        }
        if let Some(m) = material.map(|m| &self.pack.tables.materials[m]) {
            if let Some(t) = m.textures.iter().find(|t| t.name == name).and_then(|t| t.texture) {
                if let Some(Some(g)) = self.textures.get(t) {
                    if g.dim == *dim {
                        return (&g.view, &g.sampler);
                    }
                }
            }
        }
        // a frame-sized global (a GrabPass texture), once the frame's size is known
        if *dim == TexDim::D2 {
            if let Some((_, _, view)) = self.screen.as_ref().and_then(|s| s.tex.iter().find(|(n, _, _)| n == name)) {
                return (view, &self.clamp_sampler);
            }
            // a CreateScreenTexture texture (Shader.SetGlobalTexture by its name)
            if let Some(t) = self.named_texture(name) {
                return t;
            }
            // a live CreateCamera's colour or depth texture
            for c in &self.layer_cams {
                if c.texture.as_deref() == Some(name) {
                    return (&c.color, &self.clamp_sampler);
                }
                if let (Some(n), Some((_, v))) = (c.depth_texture.as_deref(), &c.depth) {
                    if n == name {
                        return (v, &self.clamp_sampler);
                    }
                }
            }
        }
        let def = match dim {
            TexDim::Cube | TexDim::CubeArray => &self.defaults.cube,
            TexDim::D3 => &self.defaults.d3,
            TexDim::D2Array => &self.defaults.array,
            TexDim::D2 => {
                let d = material.and_then(|m| self.pack.props(m).iter().find(|p| p.name == name)).map(|p| p.default_texture.as_str()).unwrap_or("");
                match d {
                    "black" => &self.defaults.black,
                    "gray" | "grey" => &self.defaults.gray,
                    "bump" => &self.defaults.bump,
                    "white" => &self.defaults.white,
                    // undeclared samplers (unity_SpecCube0 is a cube, _CameraDepthTexture etc.): black
                    _ => &self.defaults.black,
                }
            }
        };
        (&def.view, &def.sampler)
    }

    /// A program's bind group. `main_tex`: the Blit chain's _MainTex; `probe`: `unity_SpecCube0`; `geo_out`: a geometry
    /// draw's records (None: a stand-in); `compute`: the pre-pass's group.
    #[allow(clippy::too_many_arguments)]
    fn make_group_with<'a>(&'a self, device: &wgpu::Device, program: usize, material: Option<usize>, blocks: Vec<(u32, wgpu::BindingResource<'a>)>, frame: &'a wgpu::Buffer, main_tex: Option<&'a wgpu::TextureView>, geometry_mesh: Option<usize>, probe: Option<usize>, geo_out: Option<&'a wgpu::Buffer>, compute: bool) -> wgpu::BindGroup {
        let c = &self.pack.tables.programs[program];
        let p = self.programs[program].as_ref().unwrap();
        let mut entries = vec![wgpu::BindGroupEntry { binding: 0, resource: frame.as_entire_binding() }];
        for (b, r) in blocks {
            entries.push(wgpu::BindGroupEntry { binding: b, resource: r });
        }
        let depth_samplers = depth_samplers(&c.reflection);
        let cube = self.probe_view(probe);
        for t in &c.reflection.textures {
            let (view, sampler) = match (main_tex, t.name.as_str(), cube) {
                (Some(v), "_MainTex", _) => (v, &self.clamp_sampler),
                // Unity's probe textures: trilinear, clamped
                (_, "unity_SpecCube0", Some(v)) if matches!(t.dim, TexDim::Cube) && !t.shadow => (v, &self.clamp_sampler),
                _ => self.texture_for(material, &t.name, &t.dim, t.shadow),
            };
            let sampler = if !t.shadow && depth_samplers.contains(&t.sampler_binding) { &self.depth_sampler } else { sampler };
            entries.push(wgpu::BindGroupEntry { binding: t.texture_binding, resource: wgpu::BindingResource::TextureView(view) });
            entries.push(wgpu::BindGroupEntry { binding: t.sampler_binding, resource: wgpu::BindingResource::Sampler(sampler) });
        }
        for s in &c.reflection.samplers {
            let sampler = if !s.comparison && depth_samplers.contains(&s.binding) { &self.depth_sampler } else { &self.inline_samplers[&s.packed] };
            entries.push(wgpu::BindGroupEntry { binding: s.binding, resource: wgpu::BindingResource::Sampler(sampler) });
        }
        // a geometry program: the mesh's buffers (a Blit's: the quad) and the record buffer the pre-pass writes
        if let Some(g) = &c.reflection.geometry {
            let m = geometry_mesh.map_or(&self.quad, |i| &self.meshes[i]);
            let out = geo_out.unwrap_or(&self.geo_placeholder);
            entries.push(wgpu::BindGroupEntry { binding: g.vertex_binding, resource: m.vb.as_entire_binding() });
            entries.push(wgpu::BindGroupEntry { binding: g.index_binding, resource: m.ib.as_entire_binding() });
            entries.push(wgpu::BindGroupEntry { binding: g.out_binding, resource: out.as_entire_binding() });
            entries.push(wgpu::BindGroupEntry { binding: g.draw_binding, resource: out.as_entire_binding() });
        }
        // only the bindings the program's layout holds
        let (bindings, layout) = match (compute, p.geo.as_ref()) {
            (true, Some(g)) => (&g.bindings, &g.bgl),
            _ => (&p.bindings, &p.bgl),
        };
        entries.retain(|e| bindings.binary_search(&e.binding).is_ok());
        device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some(if compute { "vivify geometry" } else { "vivify draw" }), layout, entries: &entries })
    }

    /// The inline sampler states of `program` (Unity's packed filter / wrap / comparison), once per state.
    fn make_inline_samplers(&mut self, device: &wgpu::Device, program: usize) {
        for s in self.pack.tables.programs[program].reflection.samplers.clone() {
            self.inline_samplers.entry(s.packed).or_insert_with(|| {
                let wrap = |w: u32| match w & 3 {
                    1 => wgpu::AddressMode::ClampToEdge,
                    2 => wgpu::AddressMode::MirrorRepeat,
                    // MirrorOnce has no WebGPU mode: mirrored once then clamped, the clamp's side differs
                    3 => wgpu::AddressMode::MirrorRepeat,
                    _ => wgpu::AddressMode::Repeat,
                };
                let filter = s.packed & 3;
                let lin = if filter == 0 { wgpu::FilterMode::Nearest } else { wgpu::FilterMode::Linear };
                device.create_sampler(&wgpu::SamplerDescriptor {
                    label: Some("vivify inline sampler"),
                    address_mode_u: wrap(s.packed >> 2),
                    address_mode_v: wrap(s.packed >> 4),
                    address_mode_w: wrap(s.packed >> 6),
                    mag_filter: lin,
                    min_filter: lin,
                    mipmap_filter: if filter == 2 { wgpu::MipmapFilterMode::Linear } else { wgpu::MipmapFilterMode::Nearest },
                    compare: s.comparison.then_some(wgpu::CompareFunction::LessEqual),
                    ..Default::default()
                })
            });
        }
    }

    /// A draw's uniform blocks: a region of the arena per block (shared for a block no draw differs in).
    fn draw_blocks(&mut self, device: &wgpu::Device, program: usize, material: Option<usize>) -> Vec<DrawBlock> {
        let n = self.pack.tables.programs[program].reflection.blocks.len();
        let d3d = self.pack.tables.programs[program].reflection.d3d;
        let mut out = Vec::with_capacity(n);
        for k in 0..n {
            let binding = self.pack.tables.programs[program].reflection.blocks[k].binding;
            let plan = self.block_plan(program, k, material);
            let p = &self.plans[plan];
            if p.shared {
                let sig = format!("{d3d} {} {:?}", p.size, p.members);
                let si = match self.shared_index.get(&sig) {
                    Some(&i) => i,
                    None => {
                        let r = self.arena.alloc(device, p.size);
                        self.shared_blocks.push((r, plan, d3d));
                        self.shared_index.insert(sig, self.shared_blocks.len() - 1);
                        self.shared_blocks.len() - 1
                    }
                };
                out.push(DrawBlock { binding, region: self.shared_blocks[si].0, plan, shared: Some(si) });
            } else {
                let region = self.arena.alloc(device, p.size);
                out.push(DrawBlock { binding, region, plan, shared: None });
            }
        }
        out
    }

    /// Whether `program` samples a frame-sized texture by name.
    fn uses_screen(&self, program: usize) -> bool {
        self.pack.tables.programs[program].reflection.textures.iter().any(|t| {
            self.screen_names.contains(&t.name) || is_depth_texture(&t.name) || (t.name == SHADOW_MASK_NAME && self.shadows_used) || self.show.screen_textures.iter().any(|s| s.id == t.name) || self.show.cameras.iter().any(|c| c.texture.as_deref() == Some(t.name.as_str()) || c.depth_texture.as_deref() == Some(t.name.as_str()))
        })
    }

    /// The frame-sized textures (made again on a resize, with the bind groups sampling them) and the flip into them.
    fn ensure_screen(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        if (self.screen_names.is_empty() && !self.depth_used) || self.screen.as_ref().is_some_and(|s| s.size == [width, height]) {
            return;
        }
        let tex = self
            .screen_names
            .iter()
            .map(|n| {
                let t = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("vivify grab"),
                    size: wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.scene_format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                });
                let v = t.create_view(&Default::default());
                (n.clone(), t, v)
            })
            .collect();
        let depth = self.depth_used.then(|| {
            let t = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("vivify _CameraDepthTexture"),
                size: wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R32Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let v = t.create_view(&Default::default());
            (t, v)
        });
        if self.depth_used && self.depth_copy.is_none() {
            self.depth_copy = Some(depth_copy_pipeline(device, "vivify depth copy", "fs", wgpu::TextureFormat::R32Float));
        }
        let shadow = self.shadows_used.then(|| {
            let t = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("vivify _ShadowMapTexture"),
                size: wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: shadows::MASK_FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let v = t.create_view(&Default::default());
            (t, v)
        });
        self.screen = Some(ScreenTextures { size: [width, height], tex, depth, shadow });
        if self.scene_flip.is_none() {
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("vivify grab flip"), source: wgpu::ShaderSource::Wgsl(FLIP_WGSL.into()) });
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("vivify grab flip"), bind_group_layouts: &[Some(&self.flip_bgl)], ..Default::default() });
            self.scene_flip = Some(device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("vivify grab flip"),
                layout: Some(&layout),
                vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(self.scene_format.into())] }),
                multiview_mask: None,
                cache: None,
            }));
        }
        for i in 0..self.draws.len() {
            if !self.draws[i].screen {
                continue;
            }
            self.regroup(device, i);
        }
    }

    /// Draw `i`'s bind group again, after a texture it binds changed.
    fn draw_group(&self, device: &wgpu::Device, i: usize) -> wgpu::BindGroup {
        self.draw_group_of(device, i, false)
    }

    /// [`Self::draw_group`], or (`compute`) a geometry draw's pre-pass group over the same regions.
    fn draw_group_of(&self, device: &wgpu::Device, i: usize, compute: bool) -> wgpu::BindGroup {
        let d = &self.draws[i];
        let res: Vec<(u32, wgpu::BindingResource)> = d.blocks.iter().map(|b| (b.binding, self.arena.binding(b.region))).collect();
        self.make_group_with(device, d.program, Some(d.material), res, &self.frame_main, None, d.particle.is_none().then_some(d.mesh), d.probe, self.geo_out.get(&i).map(|g| &g.buf), compute)
    }

    /// This frame's GrabPasses in draw order: Unity grabs a named texture once per frame, for the first object using
    /// it, and `_GrabTexture` again for every object.
    fn plan_grabs(&mut self) {
        self.grabs.clear();
        if self.screen_names.is_empty() {
            return;
        }
        let mut done = vec![false; self.screen_names.len()];
        for (pos, &i) in self.order.iter().enumerate() {
            if !self.visible.get(i).copied().unwrap_or(false) || self.draws[i].pipe.is_none() {
                continue;
            }
            let d = &self.draws[i];
            for g in self.pack.tables.materials[d.material].grabs.iter().filter(|g| g.before == d.pass) {
                let Some(k) = self.screen_names.iter().position(|n| n == grab_texture_name(&g.name)) else { continue };
                if g.name.is_empty() || !std::mem::replace(&mut done[k], true) {
                    self.grabs.push((pos, k));
                }
            }
        }
    }

    pub fn queue_end(&self, queue: i32) -> usize { self.order.partition_point(|&i| self.draws[i].queue as i32 <= queue) }

    /// This frame's GrabPasses: (the draw's queue, its position in the draw order, the texture). The renderer ends its
    /// render pass there, calls [`Self::grab`] and goes on with [`Self::encode_queues_range`] from that position.
    pub fn grab_points(&self) -> Vec<(i32, usize, usize)> {
        self.grabs.iter().map(|&(pos, k)| (self.draws[self.order[pos]].queue as i32, pos, k)).collect()
    }

    /// GrabPass: the resolved frame (`scene`, top-down) flipped into texture `slot` (bottom-up, as Unity's D3D render
    /// textures: the programs' grab UVs read it so).
    pub fn grab(&self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, slot: usize, scene: &wgpu::TextureView) {
        let (Some(screen), Some(pipeline)) = (self.screen.as_ref(), self.scene_flip.as_ref()) else { return };
        let Some((_, _, dst)) = screen.tex.get(slot) else { return };
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vivify grab"),
            layout: &self.flip_bgl,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(scene) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.clamp_sampler) }],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("vivify grab"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: dst, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }

    /// A draw's blocks and bind group (`mesh`: a geometry program reads it from storage).
    fn make_draw(&mut self, device: &wgpu::Device, program: usize, material: usize, mesh: Option<usize>) -> (Vec<DrawBlock>, wgpu::BindGroup) {
        self.make_inline_samplers(device, program);
        let blocks = self.draw_blocks(device, program, Some(material));
        let res: Vec<(u32, wgpu::BindingResource)> = blocks.iter().map(|b| (b.binding, self.arena.binding(b.region))).collect();
        let group = self.make_group_with(device, program, Some(material), res, &self.frame_main, None, mesh, None, None, false);
        (blocks, group)
    }

    fn build_instance(&mut self, device: &wgpu::Device, ei: usize) {
        let ev = self.show.prefabs[ei].clone();
        // its lifetime decides which vertex-light keyword variants get draws
        self.building_span = (ev.time, ev.destroyed.unwrap_or(f32::INFINITY));
        let ii = self.build_instance_of(device, &ev.asset, ev.time, Some(&ev.transform));
        match self.vertex_light_reachable() {
            (false, _) => self.light_tally[0] += 1,
            (true, false) => self.light_tally[1] += 1,
            (true, true) => self.light_tally[2] += 1,
        }
        self.building_span = (f32::NEG_INFINITY, f32::INFINITY);
        // SetAnimatorProperty's writes into this instance's Animators
        let writes = self.show.animator_writes(ei, anim::PARAM_DT);
        if !writes.is_empty() {
            let horizon = ev.destroyed.map_or(bsr_vivify::animator::MAX_HORIZON, |d| d - ev.time);
            self.plan_animators(ii, &writes, horizon);
        }
    }

    /// An instance of prefab `asset` with a draw per (renderer, submesh, material the slot can show, pass); `transform`:
    /// InstantiatePrefab's TransformData on the root (None: the prefab's own). Returns its index.
    fn build_instance_of(&mut self, device: &wgpu::Device, asset: &str, start: f32, transform: Option<&bsr_game::vivify::TransformData>) -> usize {
        let Some(nodes) = self.pack.tables.prefabs.get(asset).cloned() else {
            self.instances.push(Instance { nodes: Vec::new(), start, parent: Mat4::IDENTITY, mpb: Vec::new(), values: Vec::new(), local: Vec::new(), active: Vec::new(), world: Vec::new(), overrides: Vec::new(), slots: Vec::new(), animators: Vec::new(), psys: None, machines: Vec::new(), root_now: (Vec3::ZERO, Quat::IDENTITY, Vec3::ONE), moving: Vec::new(), cams: Vec::new(), rend: Vec::new() });
            return self.instances.len() - 1;
        };
        let mut local = Vec::with_capacity(nodes.len());
        for (i, n) in nodes.iter().enumerate() {
            let (mut p, mut r, mut s) = (Vec3::from(n.position), Quat::from_array(n.rotation).normalize(), Vec3::from(n.scale));
            if let (0, Some(td)) = (i, transform) {
                // TransformData.Apply on the root (no parent: world = local)
                if let Some(v) = td.local_position.or(td.position) {
                    p = Vec3::from(v);
                }
                if let Some(v) = td.local_rotation.or(td.rotation) {
                    r = euler(v);
                }
                if let Some(v) = td.scale {
                    s = Vec3::from(v);
                }
            }
            local.push((p, r, s));
        }
        let animators: Vec<(usize, usize, HashMap<u32, usize>)> = nodes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| {
                let a = n.animator.as_ref()?;
                Some((i, a.controller?, a.paths.iter().copied().collect()))
            })
            .filter(|(i, _, _)| nodes[*i].animator.as_ref().is_some_and(|a| a.enabled))
            .collect();
        // the materials a clip swaps into each (node, slot); the nodes whose renderer a clip switches on or off (their
        // draws are made even for a disabled renderer)
        let mut slot_materials: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
        let mut rend_nodes: std::collections::HashSet<usize> = std::collections::HashSet::new();
        for (_, ci, paths) in &animators {
            for layer in &self.pack.tables.controllers[*ci].layers {
                for st in &layer.states {
                    let Some(clip) = st.clip.map(|c| &self.pack.tables.clips[c]) else { continue };
                    for cv in clip.curves.iter().filter(|c| c.target == AnimTarget::MaterialSlot) {
                        let Some(&node) = paths.get(&cv.path) else { continue };
                        let e = slot_materials.entry((node, cv.comp as usize)).or_default();
                        e.extend(clip.pptr.iter().flatten().copied());
                    }
                    rend_nodes.extend(clip.curves.iter().filter(|c| c.target == AnimTarget::RendererEnabled).filter_map(|c| paths.get(&c.path).copied()));
                }
            }
        }
        let instance = self.instances.len();
        for (ni, n) in nodes.iter().enumerate() {
            for (ri, r) in n.renderers.iter().enumerate() {
                if !r.enabled && !rend_nodes.contains(&ni) {
                    continue;
                }
                let mesh = match (&r.mesh, &r.skinned) {
                    (Some(MeshRef::Bundle(m)), _) => Some(*m),
                    (Some(MeshRef::Builtin(b)), _) => self.builtin.get(b).copied(),
                    (Some(MeshRef::Game(g)), _) => self.game_meshes.get(g).copied(),
                    // a SkinnedMeshRenderer (a mesh without a skin draws nothing)
                    (None, Some(s)) if self.pack.tables.meshes.get(s.mesh).is_some_and(|m| m.skin.is_some()) => Some(s.mesh),
                    _ => None,
                };
                let Some(mesh) = mesh else {
                    self.log.push(format!("renderer on {:?}: no mesh drawn ({:?}, skinned {})", n.name, r.mesh, r.skinned.is_some()));
                    continue;
                };
                let subs = self.meshes[mesh].submeshes.len();
                if subs == 0 {
                    self.log.push(format!("renderer on {:?}: mesh {mesh} has no submesh", n.name));
                    continue;
                }
                let skin = match (&r.mesh, &r.skinned) {
                    (None, Some(s)) => {
                        self.skinned.push(SkinnedSlot { instance, node: ni, mesh, bones: s.bones.clone(), root: s.root, base: None });
                        Some(self.skinned.len() - 1)
                    }
                    _ => None,
                };
                for (si, mat) in r.materials.iter().enumerate() {
                    let mut options: Vec<usize> = mat.iter().copied().collect();
                    if let Some(extra) = slot_materials.get(&(ni, si)) {
                        options.extend(extra.iter().copied());
                    }
                    options.sort();
                    options.dedup();
                    // extra materials past the submeshes draw the last submesh again (Unity)
                    let submesh = si.min(subs - 1);
                    // a submesh past the index data is not drawn: one draw reading past its index buffer makes WebGPU
                    // reject the whole frame's command buffer. Logged once per mesh.
                    let (first, count, _) = self.meshes[mesh].submeshes[submesh];
                    let have = self.meshes[mesh].index_count;
                    if first as u64 + count as u64 > have as u64 {
                        let line = format!("mesh {mesh} ({:?}): submesh {submesh} reads indices {first}..{} of {have}: not drawn", self.pack.tables.meshes.get(mesh).map_or("built-in", |m| m.name.as_str()), first as u64 + count as u64);
                        let tag = format!("mesh {mesh} (");
                        if !self.log.iter().any(|l| l.starts_with(&tag)) {
                            log::warn!("Vivify: {line}");
                            self.log.push(line);
                        }
                        continue;
                    }
                    // a point-list submesh draws only through a geometry program with point input; casters and
                    // ForwardAdd passes skip it
                    let points = self.pack.tables.meshes.get(mesh).and_then(|m| m.points.get(submesh)).copied().unwrap_or(false);
                    let point_ok = |r: &Self, program: usize| !points || r.pack.tables.programs[program].reflection.geometry.as_ref().is_some_and(|g| g.primitive_vertices == 1 && g.tess.is_none());
                    for mat in options {
                        let (passes, queue) = (self.pack.tables.materials[mat].passes.clone(), self.pack.tables.materials[mat].queue);
                        for (pi, pass) in passes.into_iter().enumerate() {
                            // a pass with switchable keywords: a draw per program its combinations pick
                            let vl = if pass.variants.is_empty() { (false, false) } else { self.vertex_light_reachable() };
                            for (program, variant) in self.pass_programs(mat, &pass, vl) {
                                if self.programs.get(program).is_none_or(|p| p.is_none()) {
                                    self.log.push(format!("renderer on {:?}: material {:?} pass {pi} program {program} not created", n.name, self.pack.tables.materials[mat].name));
                                    continue;
                                }
                                if !point_ok(self, program) {
                                    self.log.push(format!("renderer on {:?}: material {:?} pass {pi} on a point list without a point-input geometry program: not drawn", n.name, self.pack.tables.materials[mat].name));
                                    continue;
                                }
                                let (blocks, group) = self.make_draw(device, program, mat, Some(mesh));
                                let sk = state_key(&pass.state);
                                let screen = self.uses_screen(program);
                                self.draws.push(Draw { instance, node: ni, renderer: ri, mesh, submesh, slot: si, material: mat, program, state: pass.state.clone(), state_key: sk, queue, blocks, group, particle: None, pipe: None, pass: pi, screen, skin, caster: false, variant, probe: None, mirror: false });
                            }
                        }
                        // its ShadowCaster pass into the camera's depth texture (the converter writes one only for
                        // opaque queues)
                        if let Some(c) = self.pack.tables.materials[mat].caster.clone().filter(|_| self.depth_used && !points) {
                            if self.programs.get(c.program).is_some_and(|p| p.is_some()) && self.pack.tables.programs[c.program].reflection.geometry.is_none() {
                                let (blocks, group) = self.make_draw(device, c.program, mat, Some(mesh));
                                let sk = state_key(&c.state);
                                let screen = self.uses_screen(c.program);
                                self.draws.push(Draw { instance, node: ni, renderer: ri, mesh, submesh, slot: si, material: mat, program: c.program, state: c.state, state_key: sk, queue, blocks, group, particle: None, pipe: None, pass: usize::MAX, screen, skin, caster: true, variant: None, probe: None, mirror: false });
                            }
                        }
                        // its ForwardAdd pass (POINT): after its base passes, drawn once per per-pixel light
                        if let Some(a) = self.pack.tables.materials[mat].add.clone().filter(|_| !points) {
                            if self.programs.get(a.program).is_some_and(|p| p.is_some()) && self.pack.tables.programs[a.program].reflection.geometry.is_none() {
                                let (blocks, group) = self.make_draw(device, a.program, mat, Some(mesh));
                                let sk = state_key(&a.state);
                                let screen = self.uses_screen(a.program);
                                let pass = self.pack.tables.materials[mat].passes.len();
                                self.draws.push(Draw { instance, node: ni, renderer: ri, mesh, submesh, slot: si, material: mat, program: a.program, state: a.state, state_key: sk, queue, blocks, group, particle: None, pipe: None, pass, screen, skin, caster: false, variant: None, probe: None, mirror: false });
                                self.add_draws.insert(self.draws.len() - 1);
                            }
                        }
                        // its LightMode "Vertex" passes for the VertexLit cameras, pass indices after the add pass
                        for (k, v) in self.pack.tables.materials[mat].vertex_lit.clone().into_iter().enumerate() {
                            if self.programs.get(v.program).is_some_and(|p| p.is_some()) && point_ok(self, v.program) {
                                let (blocks, group) = self.make_draw(device, v.program, mat, Some(mesh));
                                let sk = state_key(&v.state);
                                let screen = self.uses_screen(v.program);
                                let pass = self.pack.tables.materials[mat].passes.len() + 1 + k;
                                self.draws.push(Draw { instance, node: ni, renderer: ri, mesh, submesh, slot: si, material: mat, program: v.program, state: v.state, state_key: sk, queue, blocks, group, particle: None, pipe: None, pass, screen, skin, caster: false, variant: None, probe: None, mirror: false });
                                self.vlit_draws.insert(self.draws.len() - 1);
                            }
                        }
                    }
                }
            }
        }
        let psys = self.build_particles(device, instance, &nodes, asset, &slot_materials, &rend_nodes);
        for (ni, n) in nodes.iter().enumerate() {
            let Some(ff) = n.force_field.as_ref().filter(|f| f.enabled) else { continue };
            let params = std::rc::Rc::new(bsr_particles::field::FieldParams::parse(&ff.params));
            let line = format!("force field {:?} of {asset}: {} not modelled", n.name, params.unported.join(", "));
            if !params.unported.is_empty() && !self.log.contains(&line) {
                self.log.push(line);
            }
            self.field_nodes.push((instance, ni, params));
        }
        for n in nodes.iter() {
            let Some(c) = n.particle.as_ref().and_then(|p| bsr_particles::collide::CollisionParams::parse(&p.tag["modules"]["CollisionModule"])) else { continue };
            let un = c.unported();
            let line = format!("particle collisions of {asset}: {} not modelled", un.join(", "));
            if !un.is_empty() && !self.log.contains(&line) {
                self.log.push(line);
            }
        }
        // its colliders for the particles' World collisions (ParticleIntersect skips triggers)
        if self.pack.tables.prefabs.values().flatten().any(|n| n.particle.as_ref().is_some_and(|p| p.tag["modules"]["CollisionModule"]["type"].as_i64() == Some(1))) {
            for (ni, n) in nodes.iter().enumerate() {
                for (ci, c) in n.colliders.iter().enumerate().filter(|(_, c)| c.enabled && !c.trigger) {
                    if let Some(g) = self.collider_geom(c, asset) {
                        self.collider_nodes.push((instance, ni, ci, g));
                    }
                }
            }
        }
        let count = nodes.len();
        self.instances.push(Instance {
            active: nodes.iter().map(|n| n.active).collect(),
            nodes,
            start,
            parent: Mat4::IDENTITY,
            mpb: Vec::new(),
            values: Vec::new(),
            local,
            world: vec![Mat4::IDENTITY; count],
            overrides: vec![Vec::new(); count],
            slots: vec![Vec::new(); count],
            animators,
            psys,
            machines: Vec::new(),
            root_now: (Vec3::ZERO, Quat::IDENTITY, Vec3::ONE), moving: Vec::new(), cams: Vec::new(), rend: Vec::new(),
        });
        // the Animators' state machines without parameter writes (build_instance adds an event's own)
        self.plan_animators(instance, &[], bsr_vivify::animator::MAX_HORIZON);
        for (ni, n) in self.instances[instance].nodes.iter().enumerate() {
            if n.camera.as_ref().is_some_and(|c| c.target.is_some()) {
                self.cameras.push((instance, ni));
            }
        }
        let probes: Vec<(usize, pack::ProbeT)> = self.instances[instance].nodes.iter().enumerate().filter_map(|(ni, n)| n.probe.clone().map(|p| (ni, p))).collect();
        for (ni, p) in probes {
            self.add_probe(device, instance, ni, &p);
        }
        for di in 0..self.draws.len() {
            if self.draws[di].instance == instance && !self.draws[di].caster && self.pack.tables.programs[self.draws[di].program].reflection.textures.iter().any(|t| t.name == "unity_SpecCube0" && matches!(t.dim, TexDim::Cube)) {
                self.cube_draws.push(di);
            }
        }
        instance
    }

    /// A Realtime probe's cubemap (HDR: half floats, as Unity's ARGBHalf; else 8-bit sRGB) and face views, or a Custom
    /// probe's cubemap asset. A Baked probe has no texture in a bundle: left out.
    fn add_probe(&mut self, device: &wgpu::Device, ii: usize, ni: usize, p: &pack::ProbeT) {
        let custom = p.custom.filter(|&t| self.textures.get(t).and_then(|g| g.as_ref()).is_some_and(|g| matches!(g.dim, TexDim::Cube)));
        let size = p.resolution.clamp(16, device.limits().max_texture_dimension_2d.min(2048));
        let format = if p.hdr { wgpu::TextureFormat::Rgba16Float } else { wgpu::TextureFormat::Rgba8UnormSrgb };
        let mut g = GpuProbe { instance: ii, node: ni, cube: None, faces: Vec::new(), depth: None, format, size, custom, rendered: f32::NAN };
        match p.mode {
            1 => {
                let tex = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("vivify reflection probe"),
                    size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 6 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    // COPY_SRC: the diagnostic read-back
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                });
                let cube = tex.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::Cube), ..Default::default() });
                g.faces = (0..6).map(|f| tex.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2), base_array_layer: f, array_layer_count: Some(1), ..Default::default() })).collect();
                let depth = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("vivify reflection probe depth"),
                    size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: PROBE_DEPTH,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                });
                g.depth = Some(depth.create_view(&Default::default()));
                g.cube = Some((tex, cube));
            }
            2 if custom.is_some() => {}
            m => {
                self.log.push(format!("reflection probe {:?} (mode {m}, custom {:?}): no texture, the default reflection stands", self.instances[ii].nodes[ni].name, p.custom));
                return;
            }
        }
        self.probes.push(g);
    }

    /// The RenderSettings.skybox materials as instances drawn only in Skybox-clearing probes (the game's main camera
    /// clears to a colour): a sphere of 0.9 x the far plane, culling off, no depth test or write.
    fn build_skies(&mut self, device: &wgpu::Device) {
        let Some(sphere) = self.builtin.get(&10207).copied().or_else(|| {
            let m = builtin_mesh(device, 10207)?;
            self.meshes.push(m);
            self.builtin.insert(10207, self.meshes.len() - 1);
            Some(self.meshes.len() - 1)
        }) else {
            return;
        };
        for name in skybox_materials(&self.show) {
            let Some(&mat) = self.pack.tables.material_names.get(&name) else {
                self.log.push(format!("skybox {name}: not in the bundle (the probes clear to their background colour)"));
                continue;
            };
            let node = pack::NodeT { name: "skybox".into(), parent: None, active: true, position: [0.0; 3], rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], renderers: Vec::new(), animator: None, other: Vec::new(), lights: Vec::new(), particle: None, video: None, layer: 0, camera: None, probe: None, force_field: None, colliders: Vec::new() };
            let ii = self.instances.len();
            self.instances.push(Instance { nodes: vec![node], start: 0.0, parent: Mat4::IDENTITY, mpb: Vec::new(), values: Vec::new(), local: vec![(Vec3::ZERO, Quat::IDENTITY, Vec3::ONE)], active: vec![true], world: vec![Mat4::IDENTITY], overrides: vec![Vec::new()], slots: vec![Vec::new()], animators: Vec::new(), psys: None, machines: Vec::new(), root_now: (Vec3::ZERO, Quat::IDENTITY, Vec3::ONE), moving: vec![false], cams: Vec::new(), rend: Vec::new() });
            let (passes, queue) = (self.pack.tables.materials[mat].passes.clone(), self.pack.tables.materials[mat].queue);
            let mut draws = Vec::new();
            for (pi, pass) in passes.into_iter().enumerate() {
                let Some((program, _)) = self.pass_programs(mat, &pass, (false, false)).into_iter().next() else { continue };
                if self.programs.get(program).is_none_or(|p| p.is_none()) {
                    continue;
                }
                let (blocks, group) = self.make_draw(device, program, mat, Some(sphere));
                let state = RenderStateDesc { cull: 0, zwrite: false, ztest: 8, ..pass.state.clone() };
                let sk = state_key(&state);
                self.draws.push(Draw { instance: ii, node: 0, renderer: usize::MAX, mesh: sphere, submesh: 0, slot: 0, material: mat, program, state, state_key: sk, queue, blocks, group, particle: None, pipe: None, pass: pi, screen: false, skin: None, caster: false, variant: None, probe: None, mirror: false });
                draws.push(self.draws.len() - 1);
            }
            self.skies.push((mat, ii, draws));
        }
    }

    fn probe_view(&self, k: Option<usize>) -> Option<&wgpu::TextureView> {
        let p = self.probes.get(k?)?;
        match (&p.cube, p.custom) {
            (Some((_, v)), _) => Some(v),
            (None, Some(t)) => self.textures.get(t).and_then(|g| g.as_ref()).map(|g| &g.view),
            _ => None,
        }
    }

    /// The probe data of draw `di`: its probe's box at weight 1 (Unity's single-probe case). SpecCube1 repeats
    /// SpecCube0 (no second probe is bound).
    fn spec_boxes(&self, di: usize) -> SpecBoxes {
        let Some(g) = self.draws[di].probe.and_then(|k| self.probes.get(k)) else { return SPEC_DEFAULT };
        let inst = &self.instances[g.instance];
        let Some(p) = inst.nodes[g.node].probe.as_ref() else { return SPEC_DEFAULT };
        let pos = inst.world[g.node].w_axis.truncate();
        let c = pos + Vec3::from(p.box_offset);
        let h = Vec3::from(p.box_size).abs() * 0.5;
        let (lo, hi) = (c - h, c + h);
        let min = [lo.x, lo.y, lo.z, 1.0];
        let max = [hi.x, hi.y, hi.z, 1.0];
        let at = [pos.x, pos.y, pos.z, if p.box_projection { 1.0 } else { 0.0 }];
        [min, max, at, min, max, at]
    }

    /// QualitySettings.realtimeReflectionProbes at `t`: off at the game's quality level until an event turns it on.
    fn realtime_probes_on(&self, t: f32) -> bool {
        matches!(self.show.value(&Target::QualitySettings, "realtimeReflectionProbes", t), Some(PropValue::V(v)) if v[0] >= 0.5)
    }

    fn probe_live(&self, k: usize, t: f32) -> bool {
        if self.probes_off {
            return false;
        }
        let g = &self.probes[k];
        let inst = &self.instances[g.instance];
        if !self.active.get(g.instance).copied().unwrap_or(false) || !inst.active.get(g.node).copied().unwrap_or(false) {
            return false;
        }
        let Some(p) = inst.nodes[g.node].probe.as_ref().filter(|p| p.enabled) else { return false };
        match p.mode {
            1 => self.realtime_probes_on(t),
            2 => g.custom.is_some(),
            _ => false,
        }
    }

    /// Unity's reflection probe per renderer ([`pick_probe`], by the node's world position); a draw whose choice changed
    /// gets a new bind group. No blend with a second probe.
    fn update_probe_bindings(&mut self, device: &wgpu::Device, t: f32) {
        if self.cube_draws.is_empty() {
            return;
        }
        let mut live: Vec<(usize, Vec3, Vec3, i64, f32)> = Vec::new();
        for k in 0..self.probes.len() {
            if !self.probe_live(k, t) {
                continue;
            }
            let g = &self.probes[k];
            let inst = &self.instances[g.instance];
            let Some(p) = inst.nodes[g.node].probe.as_ref() else { continue };
            let c = inst.world[g.node].w_axis.truncate() + Vec3::from(p.box_offset);
            let h = Vec3::from(p.box_size).abs() * 0.5;
            live.push((k, c - h, c + h, p.importance, 8.0 * h.x * h.y * h.z));
        }
        for n in 0..self.cube_draws.len() {
            let di = self.cube_draws[n];
            if !self.visible.get(di).copied().unwrap_or(false) {
                continue;
            }
            let d = &self.draws[di];
            let pos = self.instances[d.instance].world.get(d.node).map_or(Vec3::ZERO, |w| w.w_axis.truncate());
            let pick = pick_probe(pos, &live);
            if pick != d.probe {
                self.draws[di].probe = pick;
                self.regroup(device, di);
            }
        }
    }

    /// This frame's Realtime probes: EveryFrame every frame, OnAwake once, ViaScripting never (nothing calls RenderProbe);
    /// IndividualFaces time slicing renders all six faces too.
    fn render_probes(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, main: &FrameInputs, time: f32, main_height: u32) {
        self.probe_frames.clear();
        let mut any = false;
        for k in 0..self.probes.len() {
            if self.probes[k].cube.is_none() || !self.probe_live(k, time) {
                continue;
            }
            let g = &self.probes[k];
            let Some(p) = self.instances[g.instance].nodes[g.node].probe.clone() else { continue };
            match p.refresh {
                1 => {}
                0 if g.rendered.is_nan() => {}
                _ => continue,
            }
            self.render_probe(device, queue, main, k, &p, time);
            any = true;
        }
        if any {
            // the main pass's frame block again (each face's went with its submission)
            queue.write_buffer(&self.frame_main, 0, bytemuck::cast_slice(&[main_height as f32, 1.0, 0.0, 0.0]));
        }
    }

    /// One Realtime probe's six faces: the shown draws in its culling mask (no casters, frame-sized texture readers or
    /// this probe's own). Clears to the background colour (GameCore has no skybox); particles keep the main billboards.
    fn render_probe(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, main: &FrameInputs, k: usize, p: &pack::ProbeT, time: f32) {
        let t0 = clock_ms();
        let (ii, ni, size, format) = (self.probes[k].instance, self.probes[k].node, self.probes[k].size, self.probes[k].format);
        let pos = self.instances[ii].world[ni].w_axis.truncate();
        let mask = p.culling_mask;
        let mut sel: Vec<usize> = (0..self.draws.len())
            .filter(|&di| {
                let d = &self.draws[di];
                let layer = self.instances[d.instance].nodes[d.node].layer.min(31);
                !d.caster && !d.screen && !self.add_draws.contains(&di) && d.probe != Some(k) && (mask >> layer) & 1 != 0 && self.draw_shows(di, &[], true) && !self.reads_depth_texture(d.program)
            })
            .collect();
        self.sort_by_queue(&mut sel, |di| (self.draw_origin(di) - pos).length_squared());
        // a Skybox clear with a RenderSettings.skybox material: that material first, on a sphere about the probe
        if p.clear == 1 {
            let sky = match self.show.value(&Target::RenderSettings, "skybox", time) {
                Some(PropValue::Texture(name)) => self.pack.tables.material_names.get(&name).and_then(|m| self.skies.iter().find(|s| s.0 == *m)).cloned(),
                _ => None,
            };
            if let Some((_, ii, draws)) = sky {
                let r = 1.8 * p.far.max(p.near.max(1e-4) * 1.001);
                self.instances[ii].world[0] = Mat4::from_scale_rotation_translation(Vec3::splat(r), Quat::IDENTITY, pos);
                sel.splice(0..0, draws);
            }
        }
        let mut pipes: Vec<(usize, usize)> = Vec::with_capacity(sel.len());
        for &di in &sel {
            let key = PipeKey { program: self.draws[di].program, state: self.draws[di].key_state(), target: TargetKind::Probe(format), samples: 1 };
            if !self.pipelines.contains_key(&key) {
                self.note_late(&key, time);
            }
            if let Some(pi) = self.pipeline_for(device, &key) {
                pipes.push((di, pi));
            }
        }
        let near = p.near.max(1e-4);
        let far = p.far.max(near * 1.001);
        // a 90-degree square view
        let proj_gl = gl_perspective(1.0, 1.0, near, far);
        let g = crate::env::gamma_to_linear;
        let bg = p.background;
        let clear = wgpu::Color { r: g(bg[0]) as f64, g: g(bg[1]) as f64, b: g(bg[2]) as f64, a: bg[3] as f64 };
        // each face has its own uniform regions and bind group per draw: the six faces go in one submission
        let drawn: Vec<usize> = pipes.iter().map(|&(di, _)| di).collect();
        // the geometry record buffers before their face groups
        let geo = self.geo_ready(device, queue, &drawn);
        for &di in &drawn {
            for face in 0..6u8 {
                self.ensure_probe_group(device, di, face);
            }
        }
        let inps: Vec<FrameInputs> = (0..6).map(|face| FrameInputs { view_rh: Mat4::from_scale(Vec3::new(1.0, 1.0, -1.0)) * cube_face_view(face, pos), proj_gl, eye: pos, near, far, ..*main }).collect();
        let f0 = clock_ms();
        self.fill_probe_faces(queue, &drawn, &inps, [size, size], 0, &[]);
        let fill_ms = clock_ms() - f0;
        // the frame block: the main pass's orientation (rows top-down), the face's height
        queue.write_buffer(&self.frame_main, 0, bytemuck::cast_slice(&[size as f32, 1.0, 0.0, 0.0]));
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("vivify reflection probe") });
        for face in 0..6usize {
            self.encode_geo(&mut enc, &geo, Some(face as u8));
            let probe = &self.probes[k];
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vivify reflection probe"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &probe.faces[face], depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(clear), store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: probe.depth.as_ref().map(|v| wgpu::RenderPassDepthStencilAttachment {
                    view: v,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0), store: wgpu::StoreOp::Discard }),
                }),
                ..Default::default()
            });
            let mut last = (usize::MAX, usize::MAX);
            for &(di, pi) in &pipes {
                let group = &self.probe_groups[&(di, face as u8)].1;
                self.encode_draw_with(&mut pass, di, pi, &mut last, group);
            }
        }
        queue.submit(Some(enc.finish()));
        self.probes[k].rendered = time;
        self.probe_frames.push((k, pipes.len(), clock_ms() - t0, fill_ms));
    }

    /// The main light's shadow map (the main camera's culling not applied), a submission before the frame's, then the
    /// collect's values.
    fn render_shadows(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, main: &FrameInputs, time: f32, main_height: u32) {
        let t0 = clock_ms();
        let Some(sf) = self.shadow.clone() else {
            self.shadow_stats = (0, 0.0);
            return;
        };
        if self.shadow_map.as_ref().is_none_or(|m| m.2 != sf.atlas) {
            let t = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("vivify shadow map"),
                size: wgpu::Extent3d { width: sf.atlas[0], height: sf.atlas[1], depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: shadows::SHADOW_FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let v = t.create_view(&Default::default());
            self.shadow_map = Some((t, v, sf.atlas));
        }
        let sel: Vec<usize> = (0..self.draws.len())
            .filter(|&di| {
                let d = &self.draws[di];
                let layer = self.instances[d.instance].nodes[d.node].layer.min(31);
                self.casts_shadows(di) && (sf.mask >> layer) & 1 != 0 && self.draw_live(di, &[], true)
            })
            .collect();
        let mut pipes: Vec<(usize, usize)> = Vec::with_capacity(sel.len());
        for &di in &sel {
            let key = self.shadow_key(di);
            if !self.pipelines.contains_key(&key) {
                self.note_late(&key, time);
            }
            if let Some(pi) = self.pipeline_for(device, &key) {
                pipes.push((di, pi));
            }
        }
        let drawn: Vec<usize> = pipes.iter().map(|&(di, _)| di).collect();
        let n = sf.cascades.len().min(4);
        for &di in &drawn {
            for c in 0..n {
                self.ensure_probe_group(device, di, SHADOW_FACE + c as u8);
            }
        }
        let inps: Vec<FrameInputs> = sf.cascades.iter().map(|c| FrameInputs { view_rh: c.view_rh, proj_gl: c.proj_gl, eye: c.eye, near: c.near, far: c.far, ..*main }).collect();
        let bias: Vec<[f32; 4]> = sf.cascades.iter().map(|c| c.bias).collect();
        self.fill_probe_faces(queue, &drawn, &inps, [sf.tile, sf.tile], SHADOW_FACE, &bias);
        // the frame block: the main pass's orientation, a tile's height
        queue.write_buffer(&self.frame_main, 0, bytemuck::cast_slice(&[sf.tile as f32, 1.0, 0.0, 0.0]));
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("vivify shadow map") });
        {
            let map = &self.shadow_map.as_ref().unwrap().1;
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vivify shadow map"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: map, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }), stencil_ops: None }),
                ..Default::default()
            });
            for (c, cas) in sf.cascades.iter().enumerate().take(n) {
                let (x, y, s) = (cas.tile[0], cas.tile[1], sf.tile);
                pass.set_viewport(x as f32, y as f32, s as f32, s as f32, 0.0, 1.0);
                // two or four cascades: each tile scissored one texel in (UnityPlayer RenderShadowMaps)
                if n > 1 && s > 2 {
                    pass.set_scissor_rect(x + 1, y + 1, s - 2, s - 2);
                } else {
                    pass.set_scissor_rect(x, y, s, s);
                }
                let mut last = (usize::MAX, usize::MAX);
                for &(di, pi) in &pipes {
                    let group = &self.probe_groups[&(di, SHADOW_FACE + c as u8)].1;
                    self.encode_draw_with(&mut pass, di, pi, &mut last, group);
                }
            }
        }
        queue.submit(Some(enc.finish()));
        queue.write_buffer(&self.frame_main, 0, bytemuck::cast_slice(&[main_height as f32, 1.0, 0.0, 0.0]));
        let vp: Vec<Mat4> = sf.cascades.iter().map(|c| d3d_projection(c.proj_gl) * c.view_rh).collect();
        let view = shadows::View { view_rh: main.view_rh, eye: main.eye, tan: [1.0 / main.proj_gl.x_axis.x, 1.0 / main.proj_gl.y_axis.y], near: main.near, far: main.far };
        let params = shadows::CollectParams::new(&sf, &view, &vp);
        let collect = self.shadow_collect.get_or_insert_with(|| shadows::Collect::new(device));
        queue.write_buffer(&collect.params, 0, bytemuck::bytes_of(&params));
        self.shadow_stats = (pipes.len(), clock_ms() - t0);
    }

    /// Unity's screen-space shadow collect into `_ShadowMapTexture`: after the camera depth texture's copy, before the
    /// main pass.
    pub fn encode_shadow_collect(&self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder) {
        let (Some(_), Some(collect), Some(map), Some(screen)) = (&self.shadow, &self.shadow_collect, &self.shadow_map, &self.screen) else { return };
        let (Some((_, depth)), Some((_, mask))) = (&screen.depth, &screen.shadow) else { return };
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vivify shadow collect"),
            layout: &collect.bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: collect.params.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(depth) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&map.1) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&collect.sampler) },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("vivify shadow collect"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: mask, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::WHITE), store: wgpu::StoreOp::Store } })],
            ..Default::default()
        });
        pass.set_pipeline(&collect.pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Diagnostic (bsr-shot --vivify-probe-dump): each Realtime probe's six faces as 8-bit sRGB RGBA rows. Native only
    /// (a blocking read-back).
    pub fn probe_faces_rgba8(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Vec<(usize, u32, [Vec<u8>; 6])> {
        let mut out = Vec::new();
        for (k, g) in self.probes.iter().enumerate() {
            let Some((tex, _)) = &g.cube else { continue };
            let (size, half) = (g.size, g.format == wgpu::TextureFormat::Rgba16Float);
            let bpp = if half { 8 } else { 4 };
            let row = (size * bpp).div_ceil(256) * 256;
            let buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("probe dump"), size: (row * size * 6) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
            let mut enc = device.create_command_encoder(&Default::default());
            for face in 0..6u32 {
                enc.copy_texture_to_buffer(
                    wgpu::TexelCopyTextureInfo { texture: tex, mip_level: 0, origin: wgpu::Origin3d { x: 0, y: 0, z: face }, aspect: wgpu::TextureAspect::All },
                    wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: (row * size * face) as u64, bytes_per_row: Some(row), rows_per_image: Some(size) } },
                    wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
                );
            }
            queue.submit(Some(enc.finish()));
            buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            let Ok(view) = buf.slice(..).get_mapped_range() else { continue };
            let data = view.to_vec();
            let enc8 = |v: f32| {
                // NaN as 0, as the GPU converts float to unorm (the 8-bit probes' bytes)
                let v = if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) };
                let s = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
                (s * 255.0 + 0.5) as u8
            };
            let faces: [Vec<u8>; 6] = std::array::from_fn(|face| {
                let mut px = Vec::with_capacity((size * size * 4) as usize);
                for y in 0..size {
                    let base = (row * size * face as u32 + row * y) as usize;
                    for x in 0..size as usize {
                        if half {
                            let h = |c: usize| half_le([data[base + x * 8 + c * 2], data[base + x * 8 + c * 2 + 1]]);
                            px.extend_from_slice(&[enc8(h(0)), enc8(h(1)), enc8(h(2)), 255]);
                        } else {
                            px.extend_from_slice(&[data[base + x * 4], data[base + x * 4 + 1], data[base + x * 4 + 2], 255]);
                        }
                    }
                }
                px
            });
            out.push((k, size, faces));
        }
        out
    }

    /// Diagnostic (bsr-shot --vivify-uniforms <material>): the uniform members of material `name`'s draws as the last
    /// fill left them, one line per member.
    pub fn draw_uniforms(&self, name: &str) -> Vec<String> {
        let mut out = Vec::new();
        for (di, d) in self.draws.iter().enumerate().filter(|(_, d)| self.pack.tables.materials[d.material].name == name) {
            let refl = &self.pack.tables.programs[d.program].reflection;
            for b in &d.blocks {
                let Some(blk) = refl.blocks.iter().find(|x| x.binding == b.binding) else { continue };
                let Some(c) = self.arena.chunks.get(b.region.chunk) else { continue };
                let bytes = &c.mirror[b.region.offset..(b.region.offset + b.region.size).min(c.mirror.len())];
                for m in &blk.members {
                    let at = |e: u32, k: u32| (m.offset + e * m.stride + 4 * k) as usize;
                    let vals: Vec<f32> = (0..m.count.max(1)).flat_map(|e| (0..m.components).map(move |k| (e, k))).filter_map(|(e, k)| bytes.get(at(e, k)..at(e, k) + 4).map(|x| f32::from_le_bytes([x[0], x[1], x[2], x[3]]))).collect();
                    out.push(format!("draw {di} pass {} program {} block {} @{}: {} = {vals:?}", d.pass, d.program, blk.name, b.binding, m.name));
                }
            }
        }
        out
    }

    /// Diagnostic (bsr-shot --vivify-dump-rt <name>): RenderTexture `name`'s non-zero colour texels as text (rows as
    /// stored) and its stencil values. Native only (a blocking read-back).
    pub fn render_texture_dump(&self, device: &wgpu::Device, queue: &wgpu::Queue, name: &str) -> Vec<String> {
        let mut out = Vec::new();
        let found = self.pack.tables.texture_names.get(name).copied().or_else(|| self.pack.tables.textures.iter().position(|t| t.name == name && t.render_target.is_some()));
        let Some(ti) = found else {
            let rts: Vec<&str> = self.pack.tables.textures.iter().filter(|t| t.render_target.is_some()).map(|t| t.name.as_str()).collect();
            out.push(format!("no texture named {name:?}; the RenderTextures: {rts:?}"));
            return out;
        };
        let Some((rt, size)) = self.textures.get(ti).and_then(|g| g.as_ref()).and_then(|g| g.target.as_ref().map(|rt| (rt, g.size))) else {
            out.push(format!("texture {name:?} ({ti}) has no render target"));
            return out;
        };
        let (w, h) = (size[0], size[1]);
        let fmt = rt.color.format();
        out.push(format!("render texture {name:?} ({ti}): {w} x {h} {fmt:?}, depth {:?}, last drawn at {:?}", rt.depth.as_ref().map(|d| d.format()), self.camera_content.get(&ti)));
        let read = |tex: &wgpu::Texture, aspect: wgpu::TextureAspect, bpp: u32| -> Option<(u32, Vec<u8>)> {
            let row = (w * bpp).div_ceil(256) * 256;
            let buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("rt dump"), size: (row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
            let mut enc = device.create_command_encoder(&Default::default());
            enc.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo { texture: tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect },
                wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
            queue.submit(Some(enc.finish()));
            buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            let view = buf.slice(..).get_mapped_range().ok()?;
            Some((row, view.to_vec()))
        };
        let bpp = match fmt {
            wgpu::TextureFormat::Rgba16Float => 8,
            wgpu::TextureFormat::R16Float => 2,
            wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb | wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => 4,
            f => {
                out.push(format!("colour format {f:?} not dumped"));
                0
            }
        };
        if bpp > 0 {
            if let Some((row, data)) = read(&rt.color, wgpu::TextureAspect::All, bpp) {
                let mut nonzero = 0;
                let mut sums = [0.0f64; 4];
                // more texels than this: only the summary
                let listed = w * h <= 4096;
                for y in 0..h {
                    for x in 0..w {
                        let b = (row * y + x * bpp) as usize;
                        let px: [f32; 4] = match bpp {
                            8 => std::array::from_fn(|c| half_le([data[b + c * 2], data[b + c * 2 + 1]])),
                            2 => [half_le([data[b], data[b + 1]]), 0.0, 0.0, 0.0],
                            _ => std::array::from_fn(|c| data[b + c] as f32 / 255.0),
                        };
                        for c in 0..4 {
                            sums[c] += px[c] as f64;
                        }
                        if px.iter().any(|&v| v != 0.0) {
                            nonzero += 1;
                            if listed {
                                out.push(format!("  {x} {y} {:.5} {:.5} {:.5} {:.5}", px[0], px[1], px[2], px[3]));
                            }
                        }
                    }
                }
                let n = (w * h) as f64;
                out.push(format!("  {nonzero} of {} texels not zero; means {:.5} {:.5} {:.5} {:.5} (as stored)", w * h, sums[0] / n, sums[1] / n, sums[2] / n, sums[3] / n));
            }
        }
        if let Some(d) = rt.depth.as_ref().filter(|d| d.format().has_stencil_aspect() && d.usage().contains(wgpu::TextureUsages::COPY_SRC)) {
            if let Some((row, data)) = read(d, wgpu::TextureAspect::StencilOnly, 1) {
                for y in 0..h {
                    let vals: Vec<String> = (0..w).map(|x| data[(row * y + x) as usize].to_string()).collect();
                    out.push(format!("  stencil row {y}: {}", vals.join(" ")));
                }
            }
        }
        out
    }

    /// Diagnostic (bsr-shot --vivify-dump-rt-raw <dir>): RenderTexture `name`'s colour texels as the materials sample
    /// them, rows as stored (the game probe's TexelDumps layout). Native only.
    pub fn render_texture_texels(&self, device: &wgpu::Device, queue: &wgpu::Queue, name: &str) -> Option<(u32, u32, Vec<[f32; 4]>)> {
        let ti = self.pack.tables.texture_names.get(name).copied().or_else(|| self.pack.tables.textures.iter().position(|t| t.name == name && t.render_target.is_some()))?;
        let (rt, size) = self.textures.get(ti).and_then(|g| g.as_ref()).and_then(|g| g.target.as_ref().map(|rt| (rt, g.size)))?;
        read_texels(device, queue, &rt.color, size[0], size[1]).map(|px| (size[0], size[1], px))
    }

    /// The MainEffect's source of the last frame (`dump_before`), rows bottom-up.
    pub fn before_texels(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Option<(u32, u32, Vec<[f32; 4]>)> {
        let t = self.before_dump.as_ref()?;
        read_texels(device, queue, t, t.width(), t.height()).map(|px| (t.width(), t.height(), px))
    }
}

/// Little-endian IEEE half bytes -> f32.
fn half_le(b: [u8; 2]) -> f32 {
    let hv = u16::from_le_bytes(b) as u32;
    let (sign, exp, man) = ((hv >> 15) & 1, (hv >> 10) & 31, hv & 1023);
    let mag = match exp {
        0 => man as f32 * (1.0 / 16_777_216.0),
        31 => if man == 0 { f32::INFINITY } else { f32::NAN },
        e => f32::from_bits(((e + 112) << 23) | (man << 13)),
    };
    if sign == 1 { -mag } else { mag }
}

/// A texture's level 0 read back as the shaders read it (R16Float as (r, 0, 0, 1)), rows as stored; None for other
/// formats.
fn read_texels(device: &wgpu::Device, queue: &wgpu::Queue, tex: &wgpu::Texture, w: u32, h: u32) -> Option<Vec<[f32; 4]>> {
    let fmt = tex.format();
    let bpp = match fmt {
        wgpu::TextureFormat::Rgba16Float => 8,
        wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => 4,
        wgpu::TextureFormat::R16Float => 2,
        _ => return None,
    };
    let row = (w * bpp).div_ceil(256) * 256;
    let buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("rt texels"), size: (row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
    let mut enc = device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo { texture: tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    queue.submit(Some(enc.finish()));
    buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let data = buf.slice(..).get_mapped_range().ok()?.to_vec();
    let srgb = fmt == wgpu::TextureFormat::Rgba8UnormSrgb;
    let mut out = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let b = (row * y + x * bpp) as usize;
            out.push(match bpp {
                8 => std::array::from_fn(|c| half_le([data[b + c * 2], data[b + c * 2 + 1]])),
                2 => [half_le([data[b], data[b + 1]]), 0.0, 0.0, 1.0],
                _ => std::array::from_fn(|c| {
                    let v = data[b + c] as f32 / 255.0;
                    if srgb && c < 3 { crate::env::gamma_to_linear(v) } else { v }
                }),
            });
        }
    }
    Some(out)
}

impl VivifyRenderer {
    /// Draw `di`'s uniform regions and bind group for probe face `face`, made once.
    fn ensure_probe_group(&mut self, device: &wgpu::Device, di: usize, face: u8) {
        if self.probe_groups.contains_key(&(di, face)) {
            return;
        }
        let sizes: Vec<usize> = self.draws[di].blocks.iter().map(|b| self.plans[b.plan].size).collect();
        let regions: Vec<Region> = sizes.iter().map(|&s| self.arena.alloc(device, s)).collect();
        let group = self.probe_face_group(device, di, &regions, false);
        // a geometry draw's pre-pass over the face's regions
        if self.geo_out.contains_key(&di) {
            let g = self.probe_face_group(device, di, &regions, true);
            self.geo_faces.insert((di, face), g);
        }
        self.probe_groups.insert((di, face), (regions, group));
    }

    /// Draw `di`'s bind group over the given uniform regions; `compute`: a geometry draw's pre-pass group.
    fn probe_face_group(&self, device: &wgpu::Device, di: usize, regions: &[Region], compute: bool) -> wgpu::BindGroup {
        let d = &self.draws[di];
        let res: Vec<(u32, wgpu::BindingResource)> = d.blocks.iter().zip(regions).map(|(b, r)| (b.binding, self.arena.binding(*r))).collect();
        self.make_group_with(device, d.program, Some(d.material), res, &self.frame_main, None, d.particle.is_none().then_some(d.mesh), d.probe, self.geo_out.get(&di).map(|g| &g.buf), compute)
    }

    /// Draw `i`'s bind groups made again (a texture or probe it binds changed), its probe faces' and pre-pass groups
    /// included.
    fn regroup(&mut self, device: &wgpu::Device, i: usize) {
        self.draws[i].group = self.draw_group(device, i);
        // no pre-pass groups for a program drawn in the vertex stage
        let geo = self.geo_out.contains_key(&i) && self.programs.get(self.draws[i].program).and_then(|p| p.as_ref()).is_some_and(|p| p.geo.is_some());
        if geo {
            let g = self.draw_group_of(device, i, true);
            if let Some(o) = self.geo_out.get_mut(&i) {
                o.group = Some(g);
            }
        }
        for face in (0..6u8).chain(SHADOW_FACE..SHADOW_FACE + 4).chain(ADD_FACE..ADD_FACE + 4) {
            if let Some(regions) = self.probe_groups.get(&(i, face)).map(|e| e.0.clone()) {
                let group = self.probe_face_group(device, i, &regions, false);
                if geo {
                    let g = self.probe_face_group(device, i, &regions, true);
                    self.geo_faces.insert((i, face), g);
                }
                self.probe_groups.insert((i, face), (regions, group));
            }
        }
    }

    /// Geometry draw `di`'s record buffer (made at its first frame) and its program's pre-pass pipeline. False: not
    /// drawn (no pre-pass, or the buffer exceeds the device's limits).
    fn ensure_geo(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, di: usize) -> bool {
        let (program, mesh, submesh) = (self.draws[di].program, self.draws[di].mesh, self.draws[di].submesh);
        let Some(g) = self.pack.tables.programs[program].reflection.geometry else { return false };
        // a program drawn in the vertex stage has no pre-pass
        if !g.inline && !self.geo_pipeline(device, program) {
            return false;
        }
        if let Some(o) = self.geo_out.get(&di) {
            if o.sizing.is_none() {
                return true;
            }
            // a tessellation draw's first count in flight: drawn once it is back
            return self.tess_sized(device, queue, di);
        }
        let Some(&(first, count, base)) = self.meshes.get(mesh).and_then(|m| m.submeshes.get(submesh)) else { return false };
        let prims = count / g.primitive_vertices.max(1);
        if g.tess.is_some() {
            return self.tess_first(device, queue, di, &g, first, prims, base);
        }
        // a program drawn in the vertex stage: the header alone
        let bytes = if g.inline { 16 } else { (4 + prims as u64 * g.record_words as u64) * 4 };
        let lim = device.limits();
        if prims == 0 || bytes > lim.max_storage_buffer_binding_size as u64 || bytes > lim.max_buffer_size {
            return false;
        }
        let buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("vivify geometry records"), size: bytes, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        queue.write_buffer(&buf, 0, bytemuck::cast_slice(&[first, prims, base as u32, 0]));
        self.geo_bytes += bytes;
        self.geo_out.insert(di, GeoOut { buf, prims, group: None, tess: false, patches: prims, sizing: None });
        self.regroup(device, di);
        true
    }

    /// Tessellation draw `di`'s buffer for `capacity` triangle slots, with its header (first index, patches, base
    /// vertex, capacity). False: past the device's limits.
    fn tess_buffer(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, di: usize, g: &pack::GeometryT, first: u32, patches: u32, base: i32, capacity: u32) -> bool {
        if !crate::gpu::INDIRECT_DRAWS.load(std::sync::atomic::Ordering::Relaxed) {
            return false;
        }
        let lim = device.limits();
        let max = (lim.max_storage_buffer_binding_size as u64).min(lim.max_buffer_size);
        // a capacity past the limit: as many slots as fit, the rest not drawn
        let fixed = g.tess_words(patches, 0) * 4;
        if patches == 0 || fixed > max {
            return false;
        }
        let capacity = capacity.min(((max - fixed) / (g.record_words as u64 * 4)) as u32);
        let bytes = g.tess_words(patches, capacity) * 4;
        // also the draw's indirect arguments (header words 8-11, written by the scan)
        let buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("vivify tessellation records"), size: bytes, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::INDIRECT, mapped_at_creation: false });
        let mut header = vec![0u32; g.tess.map_or(8, |t| t.header_words) as usize];
        header[..4].copy_from_slice(&[first, patches, base as u32, capacity]);
        if header.len() >= 12 {
            // nothing drawn until the first scan: 0 vertices, 1 instance
            header[9] = 1;
        }
        queue.write_buffer(&buf, 0, bytemuck::cast_slice(&header));
        if let Some(o) = self.geo_out.remove(&di) {
            self.geo_bytes = self.geo_bytes.saturating_sub(o.buf.size());
        }
        self.geo_bytes += bytes;
        self.geo_out.insert(di, GeoOut { buf, prims: capacity, group: None, tess: true, patches, sizing: None });
        self.regroup(device, di);
        true
    }

    /// A tessellation draw's first frame: `count` and `scan` run once in their own submission and the needed slots are
    /// read back; natively waited for (drawn this frame), in the browser asynchronously.
    #[allow(clippy::too_many_arguments)]
    fn tess_first(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, di: usize, g: &pack::GeometryT, first: u32, patches: u32, base: i32) -> bool {
        if !self.tess_buffer(device, queue, di, g, first, patches, base, 0) {
            return false;
        }
        let program = self.draws[di].program;
        let (Some(pipes), Some(o)) = (self.geo_pipes.get(&program), self.geo_out.get(&di)) else { return false };
        let Some(group) = o.group.as_ref() else { return false };
        let staging = device.create_buffer(&wgpu::BufferDescriptor { label: Some("vivify tessellation count"), size: 32, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("vivify tessellation count") });
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("vivify tessellation count"), timestamp_writes: None });
            pass.set_bind_group(0, group, &[]);
            let (x, y) = geo_groups(patches);
            pass.set_pipeline(&pipes[0]);
            pass.dispatch_workgroups(x, y, 1);
            pass.set_pipeline(&pipes[1]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        enc.copy_buffer_to_buffer(&o.buf, 0, &staging, 0, 32);
        queue.submit(Some(enc.finish()));
        let read = Readback::start(staging);
        if let Some(o) = self.geo_out.get_mut(&di) {
            o.sizing = Some(read);
        }
        #[cfg(not(target_arch = "wasm32"))]
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        self.tess_sized(device, queue, di)
    }

    /// A tessellation draw's first count back: the buffer made with room for the needed slots (true); still in flight:
    /// false.
    fn tess_sized(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, di: usize) -> bool {
        let Some(o) = self.geo_out.get_mut(&di) else { return false };
        let Some(read) = o.sizing.as_ref() else { return true };
        let Some(words) = read.poll() else { return false };
        o.sizing = None;
        let material = self.pack.tables.materials[self.draws[di].material].name.clone();
        let Some(w) = words.filter(|w| w.len() >= 8) else {
            self.log.push(format!("tessellation draw {di} ({material}): its first count was not read back; not drawn until a growth check"));
            return false;
        };
        let Some(g) = self.pack.tables.programs[self.draws[di].program].reflection.geometry else { return false };
        let needed = w[5];
        // room for what the first frame needs; tess_check_poll grows it on overflow
        let ok = self.tess_buffer(device, queue, di, &g, w[0], w[1], w[2] as i32, needed + 64);
        let slots = self.geo_out.get(&di).map_or(0, |o| o.prims);
        self.log.push(format!("tessellation draw {di} ({material}): {} patches, {needed} triangles, {slots} slots{}", w[1], if ok { "" } else { ": past the device's limits, not drawn" }));
        ok
    }

    /// The tessellation draws' growth: maps last frame's copy of their needed slots, grows a draw needing more than its
    /// capacity, and prepares a new copy for [`Self::encode_geo`].
    fn tess_check_poll(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let mut grow = Vec::new();
        {
            let mut c = self.tess_check.borrow_mut();
            match c.state {
                1 => match c.staging.take() {
                    Some(s) => {
                        c.read = Some(Readback::start(s));
                        c.state = 2;
                    }
                    None => c.state = 0,
                },
                2 => {
                    let result = c.read.as_ref().map_or(Some(None), |r| r.poll());
                    if let Some(words) = result {
                        if let Some(w) = words {
                            grow = c.draws.iter().zip(&w).map(|(&di, &n)| (di, n)).collect();
                        }
                        // the staging buffer back for the next check
                        c.staging = c.read.take().map(|r| r.buf);
                        c.state = 0;
                    }
                }
                _ => {}
            }
        }
        for (di, needed) in grow {
            let Some(o) = self.geo_out.get(&di) else { continue };
            if !o.tess || o.sizing.is_some() || needed <= o.prims {
                continue;
            }
            let Some(g) = self.pack.tables.programs[self.draws[di].program].reflection.geometry else { continue };
            let Some(&(first, _, base)) = self.meshes.get(self.draws[di].mesh).and_then(|m| m.submeshes.get(self.draws[di].submesh)) else { continue };
            let patches = o.patches;
            self.tess_buffer(device, queue, di, &g, first, patches, base, needed + needed / 4 + 64);
            let slots = self.geo_out.get(&di).map_or(0, |o| o.prims);
            self.log.push(format!("tessellation draw {di}: grown to {slots} slots ({needed} triangles needed)"));
        }
        let mut c = self.tess_check.borrow_mut();
        if c.state == 0 {
            let draws: Vec<usize> = self.geo_main.iter().copied().filter(|di| self.geo_out.get(di).is_some_and(|o| o.tess && o.sizing.is_none())).collect();
            if !draws.is_empty() {
                let size = 4 * draws.len() as u64;
                if c.staging.as_ref().is_none_or(|s| s.size() < size) {
                    c.staging = Some(device.create_buffer(&wgpu::BufferDescriptor { label: Some("vivify tessellation growth"), size: size.next_power_of_two().max(16), usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false }));
                }
            }
            c.draws = draws;
        }
    }

    /// The target formats Blit draw `bd`'s events write: the output format and each CreateScreenTexture destination's.
    fn blit_formats(&self, bd: usize) -> Vec<wgpu::TextureFormat> {
        let mut formats = vec![self.out_format];
        let material = self.blit_draws[bd].material;
        for e in self.show.blits.iter().filter(|e| e.asset.as_ref().and_then(|a| self.pack.tables.material_names.get(a)) == Some(&material)) {
            for dst in &e.destinations {
                if let Some(s) = self.show.screen_textures.iter().find(|s| &s.id == dst) {
                    let f = screen_texture_format(s, self.out_format);
                    if !formats.contains(&f) {
                        formats.push(f);
                    }
                }
            }
        }
        formats
    }

    /// Releases the record buffers (up to hundreds of MB) of instances inactive for [`GEO_IDLE`] seconds; their groups
    /// are made again without them (a bind group keeps its buffer alive).
    fn free_geometry_records(&mut self, device: &wgpu::Device, time: f32) {
        self.last_active.resize(self.instances.len(), f32::NEG_INFINITY);
        for (i, &on) in self.active.iter().enumerate() {
            if on {
                self.last_active[i] = time;
            }
        }
        if self.geo_out.is_empty() {
            return;
        }
        let idle = |i: usize| !self.active.get(i).copied().unwrap_or(false) && (time - self.last_active[i]).abs() > GEO_IDLE;
        let gone: Vec<usize> = self.geo_out.keys().copied().filter(|&di| idle(self.draws[di].instance)).collect();
        for di in gone {
            if let Some(o) = self.geo_out.remove(&di) {
                self.geo_bytes = self.geo_bytes.saturating_sub(o.buf.size());
            }
            self.geo_faces.retain(|k, _| k.0 != di);
            self.regroup(device, di);
        }
    }

    /// Makes geometry program `program`'s pre-pass pipelines once; false without a pre-pass.
    fn geo_pipeline(&mut self, device: &wgpu::Device, program: usize) -> bool {
        if self.geo_pipes.contains_key(&program) {
            return true;
        }
        let Some(g) = self.programs.get(program).and_then(|p| p.as_ref()).and_then(|p| p.geo.as_ref()) else { return false };
        // a label per entry point: the page's priming shim finds a primed compile by its label
        let shader = self.pack.tables.programs[program].shader.clone();
        let pipes = self.geo_entries(program).iter().map(|e| device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some(&format!("vivify geometry {shader} #{program} {e}")), layout: Some(&g.layout), module: &g.cs, entry_point: Some(e), compilation_options: Default::default(), cache: None })).collect();
        self.geo_pipes.insert(program, pipes);
        true
    }

    fn geo_entries(&self, program: usize) -> &'static [&'static str] {
        match self.pack.tables.programs[program].reflection.geometry.as_ref().and_then(|g| g.tess) {
            Some(_) => &TESS_ENTRIES,
            None => &["main"],
        }
    }

    /// The browser: starts a geometry program's pre-pass compile once, under the caller's asynchronous priming.
    fn prime_geo(&mut self, device: &wgpu::Device, program: usize) {
        if self.geo_pipes.contains_key(&program) || !self.geo_primed.insert(program) {
            return;
        }
        let Some(g) = self.programs.get(program).and_then(|p| p.as_ref()).and_then(|p| p.geo.as_ref()) else { return };
        let shader = self.pack.tables.programs[program].shader.clone();
        for e in self.geo_entries(program) {
            let _stand_in = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some(&format!("vivify geometry {shader} #{program} {e}")), layout: Some(&g.layout), module: &g.cs, entry_point: Some(e), compilation_options: Default::default(), cache: None });
        }
    }

    /// The geometry draws among `sel` made ready for a pass: the ones to pre-pass.
    fn geo_ready(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, sel: &[usize]) -> Vec<usize> {
        let mut out = Vec::new();
        for &di in sel {
            let d = &self.draws[di];
            if d.caster || d.particle.is_some() || self.pack.tables.programs[d.program].reflection.geometry.is_none() {
                continue;
            }
            if self.ensure_geo(device, queue, di) {
                out.push(di);
            }
        }
        out
    }

    /// The geometry pre-pass of draws `ready` (one compute pass), with the uniform regions of the pass that follows
    /// (`face`: a probe face's).
    fn encode_geo(&self, enc: &mut wgpu::CommandEncoder, ready: &[usize], face: Option<u8>) {
        if ready.is_empty() {
            return;
        }
        let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("vivify geometry"), timestamp_writes: None });
        let (mut n, mut prims) = self.geo_frame.get();
        for &di in ready {
            let (Some(pipe), Some(out)) = (self.geo_pipes.get(&self.draws[di].program), self.geo_out.get(&di)) else { continue };
            let group = match face {
                None => out.group.as_ref(),
                Some(f) => self.geo_faces.get(&(di, f)),
            };
            let Some(group) = group else { continue };
            pass.set_bind_group(0, group, &[]);
            if out.tess {
                // count per patch, scan (one workgroup), emit per patch
                if pipe.len() < 3 || out.sizing.is_some() {
                    continue;
                }
                let (x, y) = geo_groups(out.patches);
                pass.set_pipeline(&pipe[0]);
                pass.dispatch_workgroups(x, y, 1);
                pass.set_pipeline(&pipe[1]);
                pass.dispatch_workgroups(1, 1, 1);
                pass.set_pipeline(&pipe[2]);
                pass.dispatch_workgroups(x, y, 1);
                n += 1;
                prims += out.patches as u64;
                continue;
            }
            let Some(pipe) = pipe.first() else { continue };
            pass.set_pipeline(pipe);
            let (x, y) = geo_groups(out.prims);
            pass.dispatch_workgroups(x, y, 1);
            n += 1;
            prims += out.prims as u64;
        }
        self.geo_frame.set((n, prims));
        drop(pass);
        // the main pass's tessellation draws' needed slots copied for the growth check (mapped at the next frame)
        if face.is_none() && std::ptr::eq(ready, self.geo_main.as_slice()) {
            let mut c = self.tess_check.borrow_mut();
            if c.state == 0 && !c.draws.is_empty() {
                if let Some(staging) = c.staging.as_ref() {
                    for (k, di) in c.draws.iter().enumerate() {
                        if let Some(o) = self.geo_out.get(di) {
                            enc.copy_buffer_to_buffer(&o.buf, 20, staging, 4 * k as u64, 4);
                        }
                    }
                    c.state = 1;
                }
            }
        }
    }

    /// The per-pixel point lights reaching each ForwardAdd draw this frame: the light's range sphere meets the mesh's
    /// bounding sphere (Unity's per-object light culling, approximated).
    fn update_add_lights(&mut self) {
        self.add_lit.clear();
        let n = self.vertex_lights.pixel_count;
        if n == 0 || self.add_draws.is_empty() {
            return;
        }
        for &di in &self.add_draws {
            let d = &self.draws[di];
            let Some(w) = self.instances[d.instance].world.get(d.node) else { continue };
            let center = w.w_axis.truncate();
            let scale = w.x_axis.truncate().length().max(w.y_axis.truncate().length()).max(w.z_axis.truncate().length());
            let r = self.meshes.get(d.mesh).map_or(0.0, |m| m.radius) * scale;
            let lit: Vec<u8> = (0..n)
                .filter(|&k| {
                    let p = self.vertex_lights.pixel[k];
                    (Vec3::new(p[0], p[1], p[2]) - center).length() < p[3] + r
                })
                .map(|k| k as u8)
                .collect();
            if !lit.is_empty() {
                self.add_lit.insert(di, lit);
            }
        }
    }

    /// Each lit ForwardAdd draw's uniform regions per light: `_WorldSpaceLightPos0` (position, 1), `_LightColor0`,
    /// `unity_WorldToLight` (translation to the light, scaled by 1 / range).
    fn fill_add_lights(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, inp: &FrameInputs, size: [u32; 2]) {
        if self.add_lit.is_empty() {
            return;
        }
        let mut jobs: Vec<(usize, u8)> = self.add_lit.iter().flat_map(|(&di, ks)| ks.iter().map(move |&k| (di, k))).collect();
        jobs.sort();
        for &(di, k) in &jobs {
            self.ensure_probe_group(device, di, ADD_FACE + k);
        }
        let mut lighting = Lighting { light: self.light, ambient: self.ambient, vertex: self.vertex_lights, named: self.named_texels(), shadow: self.shadow_values(), world_to_light: Mat4::IDENTITY };
        let fv = FrameValues::new(inp);
        let mut arena = std::mem::take(&mut self.arena);
        let mut overrides: Vec<&Override> = Vec::new();
        for &(di, k) in &jobs {
            let p = self.vertex_lights.pixel[k as usize];
            lighting.light = Some(([p[0], p[1], p[2], 1.0], [p[4], p[5], p[6], p[7]]));
            lighting.world_to_light = Mat4::from_scale(Vec3::splat(1.0 / p[3].max(1e-4))) * Mat4::from_translation(-Vec3::new(p[0], p[1], p[2]));
            let d = &self.draws[di];
            let inst = &self.instances[d.instance];
            let object = match d.skin {
                Some(s) => inst.world[self.skinned[s].root.unwrap_or(d.node)],
                None => inst.world[d.node],
            };
            let d3d = self.pack.tables.programs[d.program].reflection.d3d;
            overrides.clear();
            self.object_values(d, &mut overrides);
            let mut object_inv = None;
            let Some((regions, _)) = self.probe_groups.get(&(di, ADD_FACE + k)) else { continue };
            let spec = self.spec_boxes(di);
            for (b, r) in d.blocks.iter().zip(regions) {
                fill_plan(&self.plans[b.plan], arena.bytes(*r), &fv, inp, d3d, size, object, &mut object_inv, &lighting, &self.dyn_vals, if b.shared.is_some() { &[] } else { &overrides }, &spec);
            }
        }
        drop(overrides);
        arena.upload(queue);
        self.arena = arena;
    }

    /// [`Self::fill_draws`] for several faces at once (a probe's six, the shadow cascades) into the draws' face regions,
    /// one upload.
    fn fill_probe_faces(&mut self, queue: &wgpu::Queue, sel: &[usize], inps: &[FrameInputs], size: [u32; 2], first_face: u8, bias: &[[f32; 4]]) {
        let mut lighting = Lighting { light: self.light, ambient: self.ambient, vertex: self.vertex_lights, named: self.named_texels(), shadow: self.shadow_values(), world_to_light: Mat4::IDENTITY };
        let mut arena = std::mem::take(&mut self.arena);
        let mut overrides: Vec<&Override> = Vec::new();
        for (k, inp) in inps.iter().enumerate() {
            let face = first_face as usize + k;
            // a shadow cascade's unity_LightShadowBias
            lighting.shadow[0] = bias.get(k).copied().unwrap_or([0.0; 4]);
            let fv = FrameValues::new(inp);
            for &di in sel {
                let d = &self.draws[di];
                let inst = &self.instances[d.instance];
                let object = match (d.particle, d.skin) {
                    (Some(_), _) => Mat4::IDENTITY,
                    (None, Some(s)) => inst.world[self.skinned[s].root.unwrap_or(d.node)],
                    (None, None) => inst.world[d.node],
                };
                let d3d = self.pack.tables.programs[d.program].reflection.d3d;
                overrides.clear();
                self.object_values(d, &mut overrides);
                let mut object_inv = None;
                let Some((regions, _)) = self.probe_groups.get(&(di, face as u8)) else { continue };
                let spec = self.spec_boxes(di);
                for (b, r) in d.blocks.iter().zip(regions) {
                    fill_plan(&self.plans[b.plan], arena.bytes(*r), &fv, inp, d3d, size, object, &mut object_inv, &lighting, &self.dyn_vals, if b.shared.is_some() { &[] } else { &overrides }, &spec);
                }
            }
        }
        drop(overrides);
        arena.upload(queue);
        self.arena = arena;
    }

    /// A collider's shape, shared by the colliders of one mesh or the same parameters.
    fn collider_geom(&mut self, c: &bsr_vivify::pack::ColliderT, asset: &str) -> Option<std::rc::Rc<bsr_particles::collide::Geom>> {
        use bsr_vivify::pack::ColliderMeshT;
        let key = match (&c.mesh, c.class) {
            (Some(ColliderMeshT::Data { positions, .. }), 64) => (64, positions.offset),
            (Some(ColliderMeshT::Builtin(b)), 64) => (-64, *b as u64),
            _ => (c.class as i64, c.center.iter().chain(&c.size).chain([c.radius, c.height].iter()).fold(0u64, |h, x| h.rotate_left(13) ^ x.to_bits() as u64)),
        };
        if let Some(g) = self.collider_geoms.get(&key) {
            return Some(g.clone());
        }
        if c.convex {
            let line = format!("convex MeshColliders of {asset} collide as their triangles (not their hull)");
            if !self.log.contains(&line) {
                self.log.push(line);
            }
        }
        match collider_shape(&self.pack, c) {
            Ok(g) => {
                let g = std::rc::Rc::new(g);
                self.collider_geoms.insert(key, g.clone());
                Some(g)
            }
            Err(why) => {
                let line = format!("collider of {asset}: {why} (particles pass it)");
                if !self.log.contains(&line) {
                    self.log.push(line);
                }
                None
            }
        }
    }

    /// The instance's particle scene, with a slot and draws per drawn system: a draw per material a clip can swap into
    /// slot 0 (particles) / 1 (trails), and draws for a disabled renderer a clip can switch on.
    fn build_particles(&mut self, device: &wgpu::Device, instance: usize, nodes: &[bsr_vivify::pack::NodeT], asset: &str, slot_materials: &HashMap<(usize, usize), Vec<usize>>, rend_nodes: &std::collections::HashSet<usize>) -> Option<bsr_particles::ParticleScene> {
        if nodes.iter().all(|n| n.particle.is_none()) {
            return None;
        }
        let extras: Vec<serde_json::Value> = nodes.iter().map(|n| n.particle.as_ref().map_or(serde_json::Value::Null, |p| serde_json::json!({"psys": p.tag}))).collect();
        let views: Vec<bsr_particles::NodeView> = nodes.iter().zip(&extras).map(|(n, e)| bsr_particles::NodeView { name: &n.name, parent: n.parent.map(|p| p as u32), extras: e }).collect();
        // the per-run random seeds (autoRandomSeed) of a map's systems: a stable stand-in per prefab and instance
        let seed = bsr_vivify::crc32(format!("{asset}#{instance}").as_bytes());
        let mut scene = bsr_particles::ParticleScene::new(&views, false, seed);
        // unlike the environments': Death sub-emitters and orbital / radial velocity on
        scene.set_death_subemitters(true);
        scene.set_orbital(true);
        // a prewarm with sub-emitters lasts their lifetimes longer (ComputePrewarmStartParameters); stepped noise
        scene.set_subemitter_prewarm();
        scene.set_noise_stepped(true);
        for (ni, n) in nodes.iter().enumerate() {
            let Some(p) = &n.particle else { continue };
            let r = &p.tag["renderer"];
            if r["m_Enabled"].as_bool() == Some(false) && !rend_nodes.contains(&ni) {
                continue;
            }
            let mesh = match p.meshes.first() {
                Some(MeshRef::Builtin(b)) if builtin_mesh_data(*b).is_none() => None,
                Some(MeshRef::Game(_)) => None,
                m => m.cloned(),
            };
            let Some(&system) = scene.systems_of(ni as u32).first() else { continue };
            // the particles (none in render mode None (5), nor Mesh (4) without a mesh) with the first material, the
            // TrailModule's trails with the second
            let mode = r["m_RenderMode"].as_i64();
            let draws_particles = mode != Some(5) && !(mode == Some(4) && mesh.is_none());
            let has_trails = scene.systems[system].trail.is_some();
            let options = |base: Option<usize>, k: usize| slot_options(base, slot_materials.get(&(ni, k)).map_or(&[][..], Vec::as_slice));
            let kinds = [(false, if draws_particles { options(p.material, 0) } else { Vec::new() }), (true, if has_trails { options(p.trail_material, 1) } else { Vec::new() })];
            for (trail, mats) in kinds {
                if mats.is_empty() {
                    continue;
                }
                scene.set_drawn(system, true);
                if trail {
                    scene.set_trails(system, true);
                } else if scene.systems[system].render.custom_streams.is_some() {
                    // custom vertex streams: the records carry the streams' data
                    scene.set_stream_data(system, true);
                }
                let slot = self.psys_slots.len();
                self.psys_slots.push(PsysSlot {
                    instance,
                    node: ni,
                    system,
                    play_on_awake: p.tag["playOnAwake"].as_bool() != Some(false),
                    sort_by_distance: r["m_SortMode"].as_i64() == Some(1),
                    mesh: if trail { None } else { mesh.clone() },
                    range: (0, 0),
                    trail,
                });
                for mat in mats {
                    let m = &self.pack.tables.materials[mat];
                    for (pi, pass) in m.passes.clone().into_iter().enumerate() {
                        if self.programs.get(pass.program).is_none_or(|p| p.is_none()) {
                            continue;
                        }
                        // a geometry program on a particle system draws nothing
                        if self.pack.tables.programs[pass.program].reflection.geometry.is_some() {
                            continue;
                        }
                        let (blocks, group) = self.make_draw(device, pass.program, mat, None);
                        let queue = self.pack.tables.materials[mat].queue;
                        let sk = state_key(&pass.state);
                        let screen = self.uses_screen(pass.program);
                        self.draws.push(Draw { instance, node: ni, renderer: usize::MAX, mesh: 0, submesh: 0, slot: trail as usize, material: mat, program: pass.program, state: pass.state, state_key: sk, queue, blocks, group, particle: Some(slot), pipe: None, pass: pi, screen, skin: None, caster: false, variant: None, probe: None, mirror: false });
                    }
                }
            }
        }
        Some(scene)
    }

    /// AssignObjectPrefab: the frame's skinned objects onto pooled instances of their prefabs (made on demand; their
    /// draws join the order), each with its parent, MaterialPropertyBlock and start time, marked active.
    fn assign_objects(&mut self, device: &wgpu::Device, objects: &[SkinnedObject], active: &mut Vec<bool>) {
        let Some(skins) = self.skins.clone() else { return };
        let mut used = vec![0usize; self.pools.len()];
        for o in objects {
            let Some(asset) = skins.prefabs.get(o.prefab) else { continue };
            let k = used[o.prefab];
            used[o.prefab] += 1;
            if k >= self.pools[o.prefab].len() {
                let draws_before = self.draws.len();
                let ii = self.build_instance_of(device, asset, o.start, None);
                self.order.extend(draws_before..self.draws.len());
                self.pools[o.prefab].push(ii);
                active.resize(self.instances.len(), false);
            }
            let ii = self.pools[o.prefab][k];
            let inst = &mut self.instances[ii];
            inst.parent = o.parent;
            inst.start = o.start;
            inst.mpb.clear();
            inst.mpb.extend(o.mpb.iter().map(|(n, v)| (n.to_string(), *v, 0xf, false)));
            inst.values.clear();
            inst.values.extend(o.values.iter().map(|(n, v)| (n.to_string(), *v, 0xf, false)));
            for (n, v) in &self.mpb_override {
                for e in inst.mpb.iter_mut().chain(inst.values.iter_mut()).filter(|e| e.0 == *n) {
                    e.1 = *v;
                }
            }
            active[ii] = true;
        }
    }

    /// The prefab pools' first instances (Vivify prewarms its pools) and the saber trails' draws, so their pipelines are
    /// primed with the load's.
    fn prewarm_pools(&mut self, device: &wgpu::Device) {
        let Some(skins) = self.skins.clone() else { return };
        self.pools = vec![Vec::new(); skins.prefabs.len()];
        for (k, asset) in skins.prefabs.iter().enumerate() {
            let ii = self.build_instance_of(device, asset, 0.0, None);
            self.pools[k].push(ii);
        }
        let mut trails: Vec<(usize, usize, usize, usize)> = Vec::new();
        for a in &skins.show.assigns {
            let hand = match a.slot {
                PrefabSlot::TrailA => 0,
                PrefabSlot::TrailB => 1,
                _ => continue,
            };
            let (Some(asset), Some(p)) = (&a.asset, &a.trail) else { continue };
            if let Some(&m) = skins.trail_materials.get(asset) {
                trails.push((hand, 0, m, p.granularity.max(0) as usize));
            }
        }
        for (hand, list) in skins.custom_trails.iter().flat_map(|c| c.iter().enumerate()) {
            for (slot, t) in list.iter().enumerate() {
                if let Some(m) = t.material {
                    trails.push((hand, slot, m, custom_trail_rows(&t.kind)));
                }
            }
        }
        trails.sort();
        trails.dedup();
        for (hand, slot, material, granularity) in trails {
            self.trail_slot(device, hand, slot, material, granularity);
        }
    }

    /// The draws of saber `hand`'s trail `slot` with `material` and `granularity` rows (made once): (instance, mesh).
    fn trail_slot(&mut self, device: &wgpu::Device, hand: usize, slot: usize, material: usize, granularity: usize) -> (usize, usize) {
        if let Some(&s) = self.trail_slots.get(&(hand, slot, material, granularity)) {
            return s;
        }
        let rows = granularity.max(2);
        let vb = device.create_buffer(&wgpu::BufferDescriptor { label: Some("vivify saber trail"), size: (rows * 3) as u64 * STRIDE, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let indices = bsr_game::saber_trail::trail_indices_for(rows);
        let ib = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("vivify saber trail"), contents: bytemuck::cast_slice(&indices), usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::STORAGE });
        self.meshes.push(GpuMesh { vb, ib, submeshes: vec![(0, indices.len() as u32, 0)], radius: 0.0, index_count: indices.len() as u32 });
        let mesh = self.meshes.len() - 1;
        // one node at the origin: the SaberTrailRenderer's mesh is world space
        let node: bsr_vivify::pack::NodeT = serde_json::from_value(serde_json::json!({
            "name": format!("FollowedSaberTrail {hand}"), "parent": null, "active": true, "position": [0.0, 0.0, 0.0], "rotation": [0.0, 0.0, 0.0, 1.0],
            "scale": [1.0, 1.0, 1.0], "renderers": [], "animator": null, "other": []
        }))
        .expect("a trail node");
        let instance = self.instances.len();
        self.instances.push(Instance {
            nodes: vec![node],
            start: 0.0,
            parent: Mat4::IDENTITY,
            mpb: Vec::new(),
            values: Vec::new(),
            local: vec![(Vec3::ZERO, Quat::IDENTITY, Vec3::ONE)],
            active: vec![true],
            world: vec![Mat4::IDENTITY],
            overrides: vec![Vec::new()],
            slots: vec![Vec::new()],
            animators: Vec::new(),
            psys: None,
            machines: Vec::new(),
            root_now: (Vec3::ZERO, Quat::IDENTITY, Vec3::ONE), moving: Vec::new(), cams: Vec::new(), rend: Vec::new(),
        });
        let (passes, queue) = (self.pack.tables.materials[material].passes.clone(), self.pack.tables.materials[material].queue);
        let first = self.draws.len();
        for (pi, pass) in passes.into_iter().enumerate() {
            if self.programs.get(pass.program).is_none_or(|p| p.is_none()) {
                continue;
            }
            let (blocks, group) = self.make_draw(device, pass.program, material, Some(mesh));
            let sk = state_key(&pass.state);
            let screen = self.uses_screen(pass.program);
            self.draws.push(Draw { instance, node: 0, renderer: usize::MAX, mesh, submesh: 0, slot: 0, material, program: pass.program, state: pass.state.clone(), state_key: sk, queue, blocks, group, particle: None, pipe: None, pass: pi, screen, skin: None, caster: false, variant: None, probe: None, mirror: false });
        }
        self.order.extend(first..self.draws.len());
        self.trail_slots.insert((hand, slot, material, granularity), (instance, mesh));
        (instance, mesh)
    }

    /// The frame's saber trails: each one's rows into its mesh, its instance active with its MaterialPropertyBlock.
    fn assign_trails(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, trails: &[SkinnedTrail], active: &mut Vec<bool>) {
        for tr in trails {
            let (ii, mesh) = self.trail_slot(device, tr.hand, tr.slot, tr.material, tr.granularity);
            active.resize(self.instances.len(), false);
            let mut v = vec![0f32; tr.rows.len() * 46];
            for (k, r) in tr.rows.iter().enumerate() {
                let x = &mut v[k * 46..k * 46 + 46];
                x[0..3].copy_from_slice(&r.position.to_array());
                x[6..10].copy_from_slice(&[1.0, 0.0, 0.0, 1.0]);
                x[10..14].copy_from_slice(&r.color.to_array());
                x[14..18].copy_from_slice(&[r.uv.x, r.uv.y, 0.0, 1.0]);
                for j in 1..8 {
                    x[14 + 4 * j + 3] = 1.0;
                }
            }
            let cap = (self.meshes[mesh].vb.size() / STRIDE) as usize;
            let n = tr.rows.len().min(cap);
            queue.write_buffer(&self.meshes[mesh].vb, 0, bytemuck::cast_slice(&v[..n * 46]));
            let inst = &mut self.instances[ii];
            inst.mpb.clear();
            inst.mpb.extend(tr.mpb.iter().map(|&(name, value)| (name.to_string(), value, 0xf, false)));
            active[ii] = true;
        }
    }

    fn build_blits(&mut self, device: &wgpu::Device) {
        let mut done: HashMap<usize, Vec<usize>> = HashMap::new();
        for b in self.show.blits.clone() {
            let Some(asset) = &b.asset else { continue };
            let Some(&mat) = self.pack.tables.material_names.get(asset) else { continue };
            if done.contains_key(&mat) {
                continue;
            }
            let mut list = Vec::new();
            for (pi, pass) in self.pack.tables.materials[mat].passes.clone().into_iter().enumerate() {
                if self.programs.get(pass.program).is_none_or(|p| p.is_none()) {
                    continue;
                }
                self.make_inline_samplers(device, pass.program);
                let n = self.pack.tables.programs[pass.program].reflection.blocks.len();
                let plans = (0..n).map(|k| self.block_plan(pass.program, k, Some(mat))).collect();
                self.blit_draws.push(BlitDraw { material: mat, pass: pi, program: pass.program, state: pass.state.clone(), plans });
                list.push(self.blit_draws.len() - 1);
            }
            done.insert(mat, list);
        }
        self.blit_of_material = done;
    }

    /// A draw's object values, the first match winning: its Animators', the object's MaterialPropertyBlock, then the
    /// material values its material is bound to.
    fn object_values<'a>(&'a self, d: &Draw, out: &mut Vec<&'a Override>) {
        let inst = &self.instances[d.instance];
        out.extend(inst.overrides[d.node].iter());
        out.extend(inst.mpb.iter());
        if let Some(bound) = self.bound.get(d.material).filter(|b| !b.is_empty()) {
            out.extend(inst.values.iter().filter(|v| bound.contains(&v.0)));
        }
    }

    fn pipeline_label(&mut self, key: &PipeKey) -> String {
        let next = self.pipeline_ids.len() as u32;
        let id = *self.pipeline_ids.entry(key.clone()).or_insert(next);
        let program = &self.pack.tables.programs[key.program];
        let source = self.pack.wgsl(program);
        let fingerprint = crate::shared_assets::hash(source);
        format!("vivify {} {fingerprint:016x} {:?} x{} #{id}", program.shader, key.state, key.samples)
    }

    /// Creates the pipeline of `key` (an asynchronously primed descriptor: the same label returns the compiled one).
    fn create_pipeline(&mut self, device: &wgpu::Device, key: &PipeKey) -> Option<wgpu::RenderPipeline> {
        let label = self.pipeline_label(key);
        let p = self.programs.get(key.program)?.as_ref()?;
        let refl = &self.pack.tables.programs[key.program].reflection;
        let attrs: Vec<wgpu::VertexAttribute> = refl
            .inputs
            .iter()
            .map(|i| {
                let format = match (i.kind, i.components) {
                    ('i', _) => wgpu::VertexFormat::Sint32x4,
                    ('u', _) => wgpu::VertexFormat::Uint32x4,
                    (_, 1) => wgpu::VertexFormat::Float32,
                    (_, 2) => wgpu::VertexFormat::Float32x2,
                    (_, 3) => wgpu::VertexFormat::Float32x3,
                    _ if i.location <= 1 => wgpu::VertexFormat::Float32x3,
                    _ => wgpu::VertexFormat::Float32x4,
                };
                wgpu::VertexAttribute { format, offset: attr_offset(i.location), shader_location: i.location }
            })
            .collect();
        let vertex_layout = [Some(wgpu::VertexBufferLayout { array_stride: STRIDE, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attrs })];
        // a geometry program pulls the mesh from storage: no vertex buffers
        let buffers: &[Option<wgpu::VertexBufferLayout>] = if refl.geometry.is_some() { &[] } else { &vertex_layout };
        let s = {
            let b = &key.state;
            RenderStateDesc {
                blend: if b[0] < 0 { None } else { Some([b[0], b[1], b[2], b[3], b[4], b[5]]) },
                color_mask: b[6],
                zwrite: b[7] != 0,
                ztest: b[8],
                cull: b[9] & 0xff,
                offset: (f32::from_bits(b[10] as u32), f32::from_bits(b[11] as u32)),
                stencil: None,
            }
        };
        // the main pass's stencil buffer is shared with the environment's, as in the game
        let stencil = if key.state[12] != 0 && !self.stencil_off {
            let b = &key.state;
            wgpu::StencilState { front: stencil_face(&b[16..20]), back: stencil_face(&b[20..24]), read_mask: b[14] as u32 & 0xff, write_mask: b[15] as u32 & 0xff }
        } else {
            wgpu::StencilState { front: wgpu::StencilFaceState::IGNORE, back: wgpu::StencilFaceState::IGNORE, read_mask: 0xff, write_mask: 0 }
        };
        let blend = s.blend.map(|b| wgpu::BlendState { color: blend_component(b[0], b[1], b[4]), alpha: blend_component(b[2], b[3], b[5]) });
        let (format, depth) = match key.target {
            TargetKind::Main => (
                self.scene_format,
                Some(wgpu::DepthStencilState {
                    format: self.depth_format,
                    depth_write_enabled: Some(s.zwrite),
                    depth_compare: Some(ztest(s.ztest)),
                    stencil,
                    bias: wgpu::DepthBiasState { constant: -(s.offset.1 as i32), slope_scale: -s.offset.0, clamp: 0.0 },
                }),
            ),
            TargetKind::Blit(f) => (f, None),
            // the depth pass: no stencil (the program's shadow bias is zero there)
            TargetKind::Depth => (
                self.scene_format,
                Some(wgpu::DepthStencilState {
                    format: crate::renderer::SOFT_DEPTH_FORMAT,
                    depth_write_enabled: Some(s.zwrite),
                    depth_compare: Some(ztest(s.ztest)),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState { constant: -(s.offset.1 as i32), slope_scale: -s.offset.0, clamp: 0.0 },
                }),
            ),
            // a prefab camera's RenderTexture: its own depth buffer (none: no depth test, as Unity's)
            TargetKind::Camera(f, depth) => (
                f,
                depth.map(|df| wgpu::DepthStencilState {
                    format: df,
                    depth_write_enabled: Some(s.zwrite),
                    depth_compare: Some(ztest(s.ztest)),
                    stencil: if df.has_stencil_aspect() { stencil.clone() } else { wgpu::StencilState::default() },
                    bias: wgpu::DepthBiasState { constant: -(s.offset.1 as i32), slope_scale: -s.offset.0, clamp: 0.0 },
                }),
            ),
            TargetKind::CameraDepth(df) => (
                self.scene_format,
                Some(wgpu::DepthStencilState {
                    format: df,
                    depth_write_enabled: Some(s.zwrite),
                    depth_compare: Some(ztest(s.ztest)),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState { constant: -(s.offset.1 as i32), slope_scale: -s.offset.0, clamp: 0.0 },
                }),
            ),
            // the shadow map: no stencil (the shadow bias is the program's unity_LightShadowBias)
            TargetKind::Shadow => (
                self.scene_format,
                Some(wgpu::DepthStencilState {
                    format: shadows::SHADOW_FORMAT,
                    depth_write_enabled: Some(s.zwrite),
                    depth_compare: Some(ztest(s.ztest)),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState { constant: -(s.offset.1 as i32), slope_scale: -s.offset.0, clamp: 0.0 },
                }),
            ),
            TargetKind::Probe(f) => (
                f,
                Some(wgpu::DepthStencilState {
                    format: PROBE_DEPTH,
                    depth_write_enabled: Some(s.zwrite),
                    depth_compare: Some(ztest(s.ztest)),
                    stencil: stencil.clone(),
                    bias: wgpu::DepthBiasState { constant: -(s.offset.1 as i32), slope_scale: -s.offset.0, clamp: 0.0 },
                }),
            ),
        };
        let cull = match s.cull {
            1 => Some(wgpu::Face::Front),
            2 => Some(wgpu::Face::Back),
            _ => None,
        };
        // Unity's clockwise front faces; the GL-oriented targets render y-flipped, which reverses the winding; a mirrored
        // object reverses it again
        let gl = matches!(key.target, TargetKind::Blit(_) | TargetKind::Camera(..) | TargetKind::CameraDepth(_));
        let front_face = if gl != (key.state[9] & MIRROR_BIT != 0) { wgpu::FrontFace::Ccw } else { wgpu::FrontFace::Cw };
        let outputs_zero = refl.outputs.iter().any(|(l, _)| *l == 0) || refl.outputs.is_empty();
        let mut targets: Vec<Option<wgpu::ColorTargetState>> = vec![None; refl.outputs.iter().map(|(l, _)| *l as usize + 1).max().unwrap_or(1)];
        if matches!(key.target, TargetKind::Depth | TargetKind::CameraDepth(_) | TargetKind::Shadow) {
            // depth only: the program's color outputs go nowhere
            targets.clear();
        } else if outputs_zero {
            targets[0] = Some(wgpu::ColorTargetState { format, blend, write_mask: color_writes(s.color_mask) });
        }
        // natively a pipeline the backend's compiler rejects (FXC: "unable to unroll loop") is caught here instead of
        // panicking in wgpu's uncaptured handler; in the browser the asynchronous compile reports it
        let (pipeline, err) = scoped(device, || {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(&label),
                layout: Some(&p.layout),
                vertex: wgpu::VertexState { module: &p.vs, entry_point: Some("main"), compilation_options: Default::default(), buffers },
                primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, front_face, cull_mode: cull, ..Default::default() },
                depth_stencil: depth,
                multisample: wgpu::MultisampleState { count: key.samples, ..Default::default() },
                fragment: Some(wgpu::FragmentState { module: &p.fs, entry_point: Some("main"), compilation_options: Default::default(), targets: &targets }),
                multiview_mask: None,
                cache: None,
            })
        });
        if let Some(e) = err {
            self.drop_pipeline(key, &e);
            return None;
        }
        Some(pipeline)
    }

    /// A pipeline the device could not create: its draws are skipped, logged once.
    fn drop_pipeline(&mut self, key: &PipeKey, error: &str) {
        if self.failed_pipelines.insert(key.clone()) {
            let shader = &self.pack.tables.programs[key.program].shader;
            let line = format!("{shader}: pipeline not created, its draws are skipped: {}", one_line(error));
            self.log.push(line);
        }
    }

    /// The browser's rejected asynchronous compiles (`label: message` lines) are dropped before their synchronous
    /// creation (an invalid pipeline would invalidate the frame's command buffer).
    fn fail_pipelines(&mut self, keys: &[PipeKey], failures: &str) {
        for k in keys {
            let label = format!("{}: ", self.pipeline_label(k));
            if let Some(line) = failures.lines().find(|l| l.starts_with(&label)) {
                let msg = line[label.len()..].to_string();
                self.drop_pipeline(k, &msg);
            }
        }
    }

    /// The pipeline of `key` (created on first use) as an index into `pipeline_list`.
    fn pipeline_for(&mut self, device: &wgpu::Device, key: &PipeKey) -> Option<usize> {
        if let Some(&i) = self.pipelines.get(key) {
            return Some(i);
        }
        if self.failed_pipelines.contains(key) {
            return None;
        }
        let p = self.create_pipeline(device, key)?;
        self.pipeline_list.push(p);
        let i = self.pipeline_list.len() - 1;
        self.pipelines.insert(key.clone(), i);
        Some(i)
    }

    /// The fill plan of `block` of `program` for `material`, cached: index into `plans`.
    fn block_plan(&mut self, program: usize, block: usize, material: Option<usize>) -> usize {
        let key = (program, block, material);
        if let Some(&i) = self.plan_index.get(&key) {
            return i;
        }
        let refl = &self.pack.tables.programs[program].reflection;
        let b = refl.blocks[block].clone();
        let tex_names: Vec<String> = refl.textures.iter().map(|t| t.name.clone()).collect();
        let size = (b.size.max(16) as usize).div_ceil(16) * 16;
        let mut plan = BlockPlan { size, template: vec![0; size], ..Default::default() };
        for m in &b.members {
            if m.name == "vivify_frame" {
                continue;
            }
            let mp = |write, src| MemberPlan { offset: m.offset, kind: m.kind, comps: m.components.min(16) as u8, count: m.count, stride: m.stride, write, src };
            // HLSLcc's matrices: `hlslcc_mtx4x4<name>` vec4[4] = the columns
            if let Some(name) = m.name.strip_prefix("hlslcc_mtx4x4") {
                if let Some(src) = Src::matrix(name) {
                    plan.members.push(mp(Write::Columns, src));
                }
                continue;
            }
            if m.components == 16 {
                if let Some(src) = Src::matrix(&m.name) {
                    plan.members.push(mp(Write::Matrix, src));
                }
                continue;
            }
            if let Some(src) = Src::vector(&m.name) {
                plan.members.push(mp(Write::Vector, src));
                continue;
            }
            if m.name.strip_suffix("_TexelSize").is_some_and(|t| self.screen_names.iter().any(|n| n == t) || is_depth_texture(t)) {
                plan.members.push(mp(Write::Vector, Src::ScreenTexel));
                continue;
            }
            if let Some(i) = m.name.strip_suffix("_TexelSize").and_then(|t| self.show.screen_textures.iter().position(|s| s.id == t)) {
                plan.members.push(mp(Write::Vector, Src::NamedTexel(i as u16)));
                continue;
            }
            // `<texture>_HDR`: Unity's decode instructions of a sampled texture ((1, 1, 0, 0): DecodeHDR returns its rgb)
            if m.name.strip_suffix("_HDR").is_some_and(|t| tex_names.iter().any(|x| x == t)) {
                plan.members.push(mp(Write::Vector, Src::SpecHdr));
                continue;
            }
            let slot = self.material_slot(material, m);
            if !slot.dynamic() {
                if let Some(v) = slot.value(&[]) {
                    write_member(&mut plan.template, slot.offset, slot.count, slot.stride, slot.comps, slot.kind, &v);
                }
            }
            plan.slots.push(slot);
        }
        plan.by_name = plan.slots.iter().enumerate().map(|(i, s)| (s.name.clone(), i as u16)).collect();
        plan.by_name.sort();
        plan.shared = plan.slots.is_empty() && plan.members.iter().all(|m| !m.src.per_object());
        self.plans.push(plan);
        let i = self.plans.len() - 1;
        self.plan_index.insert(key, i);
        i
    }

    /// The index of a per-frame event value in `dyn_vals`.
    fn dyn_key(&mut self, target: Target, name: &str, lin: bool) -> u16 {
        if let Some(&k) = self.dyn_index.get(&(target.clone(), name.to_string())) {
            return k;
        }
        let k = self.dyn_keys.len() as u16;
        let events = self.prop_index.as_ref().and_then(|ix| ix.written.get(&(target.clone(), name.to_string()))).cloned().unwrap_or_default();
        let writers = self.show.writers_of(events);
        self.dyn_keys.push((target.clone(), name.to_string(), lin, writers));
        self.dyn_index.insert((target, name.to_string()), k);
        k
    }

    /// A material / global member's sources: the event's value, the material's own float / color / `_ST` /
    /// `_TexelSize`, a global, the shader's default (linear colors).
    fn material_slot(&mut self, material: Option<usize>, m: &Member) -> MatSlot {
        let lin = |c: [f32; 4]| [crate::env::gamma_to_linear(c[0]), crate::env::gamma_to_linear(c[1]), crate::env::gamma_to_linear(c[2]), c[3]];
        let name = m.name.as_str();
        let mut slot = MatSlot { name: m.name.clone(), offset: m.offset, kind: m.kind, comps: m.components.clamp(1, 4) as u8, count: m.count, stride: m.stride, event: None, base: None, global: None, fallback: None, hdr: false };
        // what the property events write (once: a map can have tens of thousands of them)
        let idx = self.prop_index.get_or_insert_with(|| {
            let mut ix = PropIndex { written: self.show.writer_index(), ..Default::default() };
            for e in &self.show.props {
                for p in &e.props {
                    if p.kind == bsr_game::vivify::PropKind::Color {
                        ix.colors.insert(p.id.clone());
                    }
                }
            }
            ix
        });
        // Material.SetColor converts gamma -> linear; vectors and floats are raw. Shader.SetGlobalColor stores the color
        // as given (checked against the game).
        let (lin_event, lin_global) = (idx.colors.contains(name), false);
        let has_global = idx.written.contains_key(&(Target::Global, name.to_string()));
        if let Some(mi) = material {
            let prop = self.pack.props(mi).iter().find(|p| p.name == name).cloned();
            let is_color = prop.as_ref().is_some_and(|p| p.kind == 0);
            slot.hdr = prop.as_ref().is_some_and(|p| p.flags & 16 != 0);
            // a [Gamma] float / vector (SerializedPropertyFlags 32, e.g. Standard's _Metallic) is sRGB like a colour:
            // Unity's material sheet holds it converted gamma -> linear (saved values, defaults and SetFloat / SetVector)
            let gamma = prop.as_ref().is_some_and(|p| p.flags & 32 != 0 && (1..=3).contains(&p.kind));
            if let Some(asset) = self.material_asset[mi].clone() {
                let target = Target::Material(asset);
                if self.prop_index.as_ref().is_some_and(|ix| ix.written.contains_key(&(target.clone(), name.to_string()))) {
                    slot.event = Some(self.dyn_key(target, name, lin_event || gamma));
                }
            }
            let entry = &self.pack.tables.materials[mi];
            // a saved float / color counts only for a property the shader declares: Unity builds the sheet from the
            // shader's Properties, so a leftover saved value is inert and the global (or 0) is read
            let declared = prop.is_some();
            slot.base = entry
                .float(name)
                .filter(|_| declared)
                .map(|f| [if gamma { crate::env::gamma_to_linear(f) } else { f }, 0.0, 0.0, 0.0])
                // [HDR] colors are serialized linear; other colors gamma (and [Gamma] vectors)
                .or_else(|| entry.color(name).filter(|_| declared).map(|c| if (is_color && !slot.hdr) || gamma { lin(c) } else { c }))
                .or_else(|| name.strip_suffix("_ST").and_then(|tex| entry.textures.iter().find(|x| x.name == tex)).map(|tv| [tv.scale[0], tv.scale[1], tv.offset[0], tv.offset[1]]))
                .or_else(|| {
                    let ti = name.strip_suffix("_TexelSize").and_then(|tex| entry.textures.iter().find(|x| x.name == tex)).and_then(|x| x.texture)?;
                    let g = self.textures.get(ti)?.as_ref()?;
                    let (w, h) = (g.size[0] as f32, g.size[1] as f32);
                    Some([1.0 / w, 1.0 / h, w, h])
                });
            slot.fallback = prop.map(|p| sheet_value(p.kind, p.flags, p.default));
        }
        if has_global {
            slot.global = Some(self.dyn_key(Target::Global, name, lin_global));
        }
        slot
    }

    fn eval_dyn(&mut self, t: f32) {
        let lin = |c: [f32; 4]| [crate::env::gamma_to_linear(c[0]), crate::env::gamma_to_linear(c[1]), crate::env::gamma_to_linear(c[2]), c[3]];
        self.dyn_vals.clear();
        for (target, name, l, writers) in &self.dyn_keys {
            self.dyn_vals.push(match self.show.value_in(writers, target, name, t) {
                Some(PropValue::V(v)) => Some(if *l { lin(v) } else { v }),
                _ => None,
            });
        }
    }

    /// The ForwardBase main light: the brightest active directional light (not ForceVertex); _WorldSpaceLightPos0 =
    /// (-forward, 0), _LightColor0 = color x intensity in gamma space, linearized (lightsUseLinearIntensity false).
    fn main_light(&self) -> Option<([f32; 4], [f32; 4])> {
        let (ii, ni, li) = self.main_light_node()?;
        let inst = &self.instances[ii];
        let l = &inst.nodes[ni].lights[li];
        let c = l.color;
        let fwd = inst.world[ni].transform_vector3(Vec3::Z).normalize_or_zero();
        let k = l.intensity;
        let g = crate::env::gamma_to_linear;
        Some(([-fwd.x, -fwd.y, -fwd.z, 0.0], [g(c[0] * k), g(c[1] * k), g(c[2] * k), 1.0]))
    }

    /// [`Self::main_light`]'s light: (instance, node, light index), the first of the brightest.
    fn main_light_node(&self) -> Option<(usize, usize, usize)> {
        let mut best: Option<(f32, (usize, usize, usize))> = None;
        for (ii, inst) in self.instances.iter().enumerate() {
            if !self.active.get(ii).copied().unwrap_or(false) {
                continue;
            }
            for (ni, n) in inst.nodes.iter().enumerate() {
                if n.lights.is_empty() || !inst.active.get(ni).copied().unwrap_or(false) {
                    continue;
                }
                for (li, l) in n.lights.iter().enumerate().filter(|(_, l)| l.enabled && l.kind == 1 && l.render_mode != 2) {
                    let c = l.color;
                    let brightness = l.intensity * (0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]);
                    if best.as_ref().is_some_and(|b| b.0 >= brightness) {
                        continue;
                    }
                    best = Some((brightness, (ii, ni, li)));
                }
            }
        }
        best.map(|(_, at)| at)
    }

    /// The frame's directional shadows, when the main light casts. QualitySettings: the events' values over the game's
    /// level.
    fn shadow_frame(&self, t: f32, inp: &FrameInputs, aspect: f32, max_dim: u32, device_max: u32) -> Option<shadows::ShadowFrame> {
        if !self.shadows_used || self.shadows_off {
            return None;
        }
        let (ii, ni, li) = self.main_light_node()?;
        let l = &self.instances[ii].nodes[ni].lights[li];
        let g = shadows::GAME_QUALITY;
        let qv = |name: &str, def: f32| match self.show.value(&Target::QualitySettings, name, t) {
            Some(PropValue::V(v)) => v[0],
            _ => def,
        };
        let q = shadows::Quality {
            shadows: qv("shadows", g.shadows as f32) as i64,
            resolution: qv("shadowResolution", g.resolution as f32) as i64,
            projection: qv("shadowProjection", g.projection as f32) as i64,
            cascades: qv("shadowCascades", g.cascades as f32).max(1.0) as usize,
            distance: qv("shadowDistance", g.distance),
            near_offset: qv("shadowNearPlaneOffset", g.near_offset),
            split2: qv("shadowCascade2Split", g.split2),
            split4: g.split4,
        };
        if l.shadows == 0 || q.shadows == 0 || q.distance <= 0.0 || l.shadow_strength <= 0.0 {
            return None;
        }
        let tan_y = 1.0 / inp.proj_gl.y_axis.y;
        let view = shadows::View { view_rh: inp.view_rh, eye: inp.eye, tan: [tan_y * aspect, tan_y], near: inp.near, far: inp.far };
        let size = shadows::map_size(max_dim, q.resolution, l.shadow_custom_resolution, device_max);
        Some(shadows::fit(&view, self.instances[ii].world[ni], l, &q, size))
    }

    /// The frame's `unity_LightShadowBias` (zero outside the shadow map), `_LightShadowData` and
    /// `unity_ShadowFadeCenterAndType`.
    fn shadow_values(&self) -> [[f32; 4]; 3] {
        match &self.shadow {
            Some(f) => [[0.0; 4], f.data, f.fade],
            None => [[0.0; 4]; 3],
        }
    }

    /// RenderSettings' ambient at `t` (DynamicGI.UpdateEnvironment after each set). Zero until an event sets it.
    fn ambient_at(&self, t: f32) -> Ambient {
        if let Some(c) = self.ambient_override {
            let mut a = Ambient { sky: [c[0], c[1], c[2], 1.0], equator: [c[0], c[1], c[2], 1.0], ground: [c[0], c[1], c[2], 1.0], sh: [[0.0; 4]; 7] };
            for k in 0..3 {
                a.sh[k][3] = c[k];
            }
            return a;
        }
        let rs = Target::RenderSettings;
        let v = |name: &str| match self.show.value(&rs, name, t) {
            Some(PropValue::V(v)) => Some(v),
            _ => None,
        };
        let lin = |c: [f32; 4]| [crate::env::gamma_to_linear(c[0]), crate::env::gamma_to_linear(c[1]), crate::env::gamma_to_linear(c[2]), c[3]];
        // ambientLight is ambientSkyColor's other name
        let sky = v("ambientSkyColor").or(v("ambientLight"));
        let (equator, ground) = (v("ambientEquatorColor"), v("ambientGroundColor"));
        // before any event the active scene's (GameCore's) RenderSettings: Flat ambient, sky black, equator / ground as
        // serialized, ambient probe zero. An ambientSkyColor event alone thus sets the flat ambient.
        let mode = v("ambientMode").map_or(3, |m| m[0] as i64);
        if sky.is_none() && equator.is_none() && ground.is_none() && v("ambientMode").is_none() {
            return Ambient::default();
        }
        let mut a = Ambient {
            sky: lin(sky.unwrap_or([0.0, 0.0, 0.0, 1.0])),
            equator: lin(equator.unwrap_or([0.0, 0.176_704_15, 0.323_529_42, 0.0])),
            ground: lin(ground.unwrap_or([0.0, 0.333_328_25, 0.610_294_1, 0.0])),
            sh: [[0.0; 4]; 7],
        };
        match mode {
            // Flat: the constant term
            3 => {
                for c in 0..3 {
                    a.sh[c][3] = a.sky[c];
                }
            }
            // Trilight: the gradient's ambient probe
            1 => {
                for c in 0..3 {
                    let (w, y, b, cc) = trilight_sh(a.sky[c], a.equator[c], a.ground[c]);
                    a.sh[c] = [0.0, y, 0.0, w];
                    a.sh[3 + c] = [0.0, 0.0, b, 0.0];
                    a.sh[6][c] = cc;
                }
            }
            // Skybox (0) / Custom (4): the probe of a skybox / a custom probe (not known here: none)
            _ => {}
        }
        a
    }

    /// Comparisons only: anchors the active particle systems on a game capture's dump at `t` ("<Prefab>(Clone)/<path>",
    /// randomSeed, particles), undoing earlier anchors. Returns a log line per system.
    pub fn anchor_particle_dumps(&mut self, t: f32, dumps: &[(String, u32, Vec<bsr_particles::sim::DumpParticle>)]) -> Vec<String> {
        let mut log = Vec::new();
        for (ii, si) in std::mem::take(&mut self.particle_anchored) {
            if let Some(scene) = self.instances[ii].psys.as_mut() {
                scene.anchor_dump(si, None);
            }
        }
        let mut used = vec![false; dumps.len()];
        let active: Vec<usize> = self.show.active_prefabs(t).filter(|&i| i < self.instances.len()).collect();
        for ii in active {
            let Some(mut scene) = self.instances[ii].psys.take() else { continue };
            let inst = &self.instances[ii];
            let local_t = (t - inst.start) as f64;
            let mut seen = Vec::new();
            for s in self.psys_slots.iter().filter(|s| s.instance == ii) {
                if seen.contains(&s.system) {
                    continue;
                }
                seen.push(s.system);
                let path = &scene.systems[s.system].path;
                let want = match path.split_once('/') {
                    Some((root, rest)) => format!("{root}(Clone)/{rest}"),
                    None => format!("{path}(Clone)"),
                };
                let Some(d) = (0..dumps.len()).find(|&k| !used[k] && dumps[k].0 == want) else { continue };
                used[d] = true;
                // update_particles' clock at t
                let keys = |ci: usize, k: usize| self.clip_keys[ci][k].as_slice();
                let since = pack::activation(&inst.nodes, &inst.animators, &self.pack.tables, &keys, s.node, local_t as f32) as f64;
                let speed = if since > 0.0 { inst.nodes[s.node].particle.as_ref().and_then(|p| p.tag["simulationSpeed"].as_f64()).unwrap_or(1.0) } else { 1.0 };
                let clock = scene.speed_clock(s.node as u32, local_t, since).unwrap_or((local_t - since) * speed);
                log.push(format!("instance {ii} clock {clock:.4} {}", scene.anchor_dump(s.system, Some((dumps[d].1, clock, &dumps[d].2)))));
                self.particle_anchored.push((ii, s.system));
            }
            self.instances[ii].psys = Some(scene);
        }
        for (d, _) in dumps.iter().zip(&used).filter(|(_, u)| !**u) {
            log.push(format!("dump {} (seed {}, {} listed): no drawn system matched", d.0, d.1, d.2.len()));
        }
        log
    }

    /// The frame's particles: ParticleSystemSyncController plays a prefab's systems on the song clock from its
    /// activation (a playOnAwake-off system never plays: no script starts it).
    fn update_particles(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, time: f32, view: Mat4, eye: Vec3, focal_x: f32) {
        self.psys_cost = (0.0, 0.0);
        if self.psys_slots.is_empty() {
            return;
        }
        let expander = self.psys.get_or_insert_with(|| crate::vivify_particles::ParticleExpander::new(device));
        expander.begin();
        for s in self.psys_slots.iter_mut() {
            s.range = (0, 0);
        }
        // the Mesh-mode meshes, registered once
        let mut mesh_ranges = HashMap::new();
        for s in &self.psys_slots {
            // a pack mesh's index; a built-in primitive's above every index
            let key = match &s.mesh {
                Some(MeshRef::Bundle(m)) => *m,
                Some(MeshRef::Builtin(b)) => usize::MAX - *b as usize,
                Some(MeshRef::Game(_)) | None => continue,
            };
            let pack = &self.pack;
            let mesh = s.mesh.clone();
            let r = expander.mesh(key, || match mesh {
                Some(MeshRef::Bundle(m)) => {
                    let mt = &pack.tables.meshes[m];
                    let idx: Vec<u32> = pack.blob(mt.indices).chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
                    // the first triangle list (point lists are a geometry program's)
                    let (first, count, base) = mt.submeshes.iter().enumerate().find(|(k, _)| !mt.points.get(*k).copied().unwrap_or(false)).map(|(_, s)| *s).unwrap_or((0, idx.len() as u32, 0));
                    let sub = idx.get(first as usize..(first + count) as usize).unwrap_or(&[]).iter().map(|&i| (i as i32 + base) as u32).collect();
                    (pack.floats(mt.vertices), sub)
                }
                // checked when the slot was made
                Some(MeshRef::Builtin(b)) => builtin_mesh_data(b).unwrap_or_default(),
                Some(MeshRef::Game(_)) | None => Default::default(),
            });
            mesh_ranges.insert(key, r);
        }
        let mut recs: Vec<[f32; 4]> = Vec::new();
        let mut ranges = Vec::new();
        // the active force fields: every ExternalForcesModule chooses among them (its own prefab's nodes for an
        // influence list)
        let fields: Vec<(usize, bsr_particles::FieldInstance)> = self
            .field_nodes
            .iter()
            .filter(|(ii, n, _)| self.active.get(*ii).copied().unwrap_or(false) && self.instances[*ii].active.get(*n).copied().unwrap_or(false))
            .map(|(ii, n, p)| {
                let inst = &self.instances[*ii];
                (*ii, bsr_particles::FieldInstance { params: p.clone(), world: inst.world[*n], layer: inst.nodes[*n].layer, own_node: Some(*n as u32), id: ((*ii as u64) << 32) | *n as u64 })
            })
            .collect();
        // the active colliders: one collision world shared by every scene, rebuilt when the set or a pose changed
        if !self.collider_nodes.is_empty() {
            let colliders: Vec<bsr_particles::collide::ColliderInstance> = self
                .collider_nodes
                .iter()
                .filter(|(ii, n, _, _)| self.active.get(*ii).copied().unwrap_or(false) && self.instances[*ii].active.get(*n).copied().unwrap_or(false))
                .map(|(ii, n, ci, g)| {
                    let inst = &self.instances[*ii];
                    bsr_particles::collide::ColliderInstance { geom: g.clone(), world: bsr_particles::field::Affine::from_cols(&inst.world[*n].to_cols_array_2d()), layer: inst.nodes[*n].layer, id: ((*ii as u64) << 32) | ((*n as u64) << 8) | *ci as u64 }
                })
                .collect();
            if !self.collision_world.as_ref().is_some_and(|w| w.same(&colliders)) {
                self.collision_world = (!colliders.is_empty()).then(|| std::rc::Rc::new(bsr_particles::collide::CollisionWorld::new(&colliders)));
                if let Some(w) = &self.collision_world {
                    let line = format!("particle collision world: {} colliders, {} triangles", colliders.len(), w.triangles());
                    if !self.log.contains(&line) {
                        self.log.push(line);
                    }
                }
            }
        }
        let mut scene_fields = Vec::new();
        for ii in 0..self.instances.len() {
            if !self.active.get(ii).copied().unwrap_or(false) {
                continue;
            }
            let Some(mut scene) = self.instances[ii].psys.take() else { continue };
            // an empty list too: a field gone stops acting
            scene_fields.clear();
            scene_fields.extend(fields.iter().map(|(fi, f)| bsr_particles::FieldInstance { own_node: f.own_node.filter(|_| *fi == ii), ..f.clone() }));
            scene.set_force_fields(&scene_fields);
            if !self.collisions_off {
                scene.set_collision_world(self.collision_world.clone());
            }
            let inst = &self.instances[ii];
            let local_t = (time - inst.start) as f64;
            let mine: Vec<usize> = (0..self.psys_slots.len()).filter(|&k| self.psys_slots[k].instance == ii).collect();
            for &k in &mine {
                let s = &self.psys_slots[k];
                let on = s.play_on_awake && inst.active.get(s.node).copied().unwrap_or(false) && local_t >= 0.0;
                // Vivify syncs only the systems active at the spawn; one under a node the Animator switches on later
                // plays from that moment
                let keys = |ci: usize, k: usize| self.clip_keys[ci][k].as_slice();
                let since = if on { pack::activation(&inst.nodes, &inst.animators, &self.pack.tables, &keys, s.node, local_t as f32) as f64 } else { 0.0 };
                // a synced system runs at the song's rate (ParticleSystemSyncController sets simulationSpeed), a
                // late-activated one at its own main.simulationSpeed
                let speed = if since > 0.0 { inst.nodes[s.node].particle.as_ref().and_then(|p| p.tag["simulationSpeed"].as_f64()).unwrap_or(1.0) } else { 1.0 };
                // an Animator-driven simulationSpeed: its integral since then
                let clock = scene.speed_clock(s.node as u32, local_t, since).unwrap_or((local_t - since) * speed);
                scene.set_control_time(s.node as u32, on.then_some(clock));
                // an Animator-driven force's clock starts at the activation
                scene.set_force_origin(s.node as u32, since);
            }
            recs.clear();
            let pose = |n: u32| {
                let n = n as usize;
                bsr_particles::NodePose { world: inst.world[n], local_scale: inst.local[n].2, visible: inst.active[n] }
            };
            // the nodes' poses at earlier times, for World-space particles and trails
            let history = |n: u32, t: f64| {
                let (world, visible) = self.node_world_at(ii, n as usize, t as f32)?;
                Some(bsr_particles::NodePose { world, local_scale: inst.local[n as usize].2, visible })
            };
            let t0 = clock_ms();
            if self.particle_debug.is_some() {
                scene.debug = Some(Vec::new());
            }
            scene.frame_history(time as f64, &pose, Some(&history), &mut recs, &mut ranges);
            if let (Some((part, lines)), Some(d)) = (self.particle_debug.as_mut(), scene.debug.take()) {
                for (i, a, st, w) in d {
                    let path = &scene.systems[i].path;
                    if path.contains(part.as_str()) {
                        lines.push(format!(
                            "instance {ii} {path} k {} birth {:.4} age {:.4} life {:.4} local {:.3?} world {:.3?} vel {:.3?} size {:.4?} rot3 {:.4?} rot {:.4} color8 {:?}",
                            a.k, a.birth, a.age, a.life, st.pos, w, st.vel, st.size, st.rot3, st.rot, st.color8
                        ));
                    }
                }
            }
            // a system past bsr-particles' safety limits draws nothing: logged once
            for w in scene.warnings.drain(..) {
                log::warn!("Vivify: {w}");
                self.log.push(w);
            }
            let t1 = clock_ms();
            let expander = self.psys.as_mut().unwrap();
            for &k in &mine {
                let s = &self.psys_slots[k];
                let sys = &scene.systems[s.system];
                let range = if s.trail {
                    let Some(&(first, count)) = scene.trail_ranges.get(s.system) else { continue };
                    expander.push_trails(&scene.trail_out, first, count)
                } else {
                    let Some(&(first, count)) = ranges.get(s.system) else { continue };
                    let key = match &s.mesh {
                        Some(MeshRef::Bundle(m)) => Some(*m),
                        Some(MeshRef::Builtin(b)) => Some(usize::MAX - *b as usize),
                        Some(MeshRef::Game(_)) | None => None,
                    };
                    let mesh = key.and_then(|m| mesh_ranges.get(&m).copied());
                    let data_at = sys.stream_data.then(|| sys.stride - bsr_particles::scene::EXTRA_VEC4S);
                    expander.push(&recs, first, count, sys.stride, &sys.render, mesh, s.sort_by_distance, eye, data_at)
                };
                self.psys_slots[k].range = range;
            }
            self.psys_cost.0 += t1 - t0;
            self.psys_cost.1 += clock_ms() - t1;
            self.instances[ii].psys = Some(scene);
        }
        let t2 = clock_ms();
        let right = Vec3::new(view.x_axis.x, view.y_axis.x, view.z_axis.x);
        let up = Vec3::new(view.x_axis.y, view.y_axis.y, view.z_axis.y);
        let fwd = Vec3::new(view.x_axis.z, view.y_axis.z, view.z_axis.z);
        self.psys.as_mut().unwrap().run(device, queue, right, up, fwd, eye, focal_x);
        self.psys_cost.1 += clock_ms() - t2;
    }

    /// The active prefabs' roots under their tracks (TransformController, ParentObject) for the next prepare, and the
    /// property events' base providers at `t`.
    pub fn set_tracks(&mut self, level: &bsr_game::Level, tf: &bsr_game::heck::TrackFrame, t: f32) {
        self.show.set_level_providers(t, level);
        let Some(heck) = level.heck.as_deref() else { return };
        let key = heck as *const _ as usize;
        if self.track_ids.as_ref().is_none_or(|(k, _)| *k != key) {
            let ids: Vec<Vec<u32>> = self.show.prefabs.iter().map(|p| p.tracks.iter().filter_map(|n| heck.track_ids.get(n).copied()).collect()).collect();
            self.track_ids = Some((key, ids));
        }
        let ids = &self.track_ids.as_ref().unwrap().1;
        let roots = &mut self.track_roots.1;
        roots.clear();
        roots.resize(self.show.prefabs.len(), None);
        let view = bsr_game::noodle::FrameView { heck, frame: tf };
        for i in self.show.active_prefabs(tf.time) {
            let (Some(tracks), Some(inst)) = (ids.get(i), self.instances.get(i)) else { continue };
            if tracks.is_empty() || inst.local.is_empty() {
                continue;
            }
            roots[i] = Some(bsr_game::vivify::prefab_root(&view, tracks, self.show.prefabs[i].time, inst.local[0]));
        }
        self.track_roots.0 = tf.time;
    }

    /// The base providers' values the property events read now (diagnostics): (key, values).
    pub fn provider_values(&self) -> Vec<(String, [f32; 4])> {
        let keys = &self.show.heck.providers.keys;
        keys.iter().zip(self.show.providers.now.values.iter()).map(|(k, v)| (k.text.clone(), *v)).collect()
    }

    /// The frame's active SkinnedMeshRenderers, skinned into the root bone's space (after the Animators moved the bones).
    fn update_skins(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.skinned.is_empty() {
            return;
        }
        let skinner = self.skinner.get_or_insert_with(|| crate::vivify_skin::SkinExpander::new(device));
        skinner.begin();
        for s in self.skinned.iter_mut() {
            s.base = None;
            let inst = &self.instances[s.instance];
            if !self.active.get(s.instance).copied().unwrap_or(false) || !inst.active.get(s.node).copied().unwrap_or(false) {
                continue;
            }
            let pack = &self.pack;
            let mesh = s.mesh;
            skinner.mesh(mesh, || {
                let mt = &pack.tables.meshes[mesh];
                let sk = mt.skin.as_ref().expect("a skinned mesh");
                let words: Vec<u32> = pack.blob(sk.vertices).chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
                let bind: Vec<Mat4> = pack.floats(sk.bind_poses).chunks_exact(16).map(|c| Mat4::from_cols_slice(c)).collect();
                (pack.floats(mt.vertices), words, bind)
            });
            let root = inst.world[s.root.unwrap_or(s.node)];
            let bones = &s.bones;
            s.base = skinner.push(mesh, root.inverse(), |i| bones.get(i).copied().flatten().and_then(|n| inst.world.get(n).copied()).unwrap_or(Mat4::IDENTITY));
        }
        skinner.run(device, queue);
    }

    /// The light scheme the AudioLink stand-in's theme colours follow, written at the next prepare.
    pub fn set_audio_link_scheme(&mut self, scheme: &bsr_game::lights::LightColorScheme) {
        let theme = audio_link_theme(scheme);
        if theme != self.audio_theme || self.audio_theme == [[0.0; 4]; 4] {
            self.audio_theme = theme;
            self.audio_theme_dirty = true;
        }
    }

    /// The AudioLink stand-in's whole texture (128 x 64 float RGBA, rows bottom first), e.g. from a game capture's dump;
    /// None puts the silent stand-in back (the theme row rewritten at the next prepare).
    pub fn set_audio_link_texels(&mut self, queue: &wgpu::Queue, texels: Option<&[f32]>) {
        let Some((t, _, _)) = &self.audio_link else { return };
        let (w, h) = AUDIO_LINK_SIZE;
        let n = (w * h * 4) as usize;
        let half: Vec<u16> = match texels {
            Some(px) if px.len() >= n => px[..n].iter().map(|&v| f16_bits(v)).collect(),
            _ => vec![0; n],
        };
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: t, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            bytemuck::cast_slice(&half),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 8), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.audio_theme_dirty = !texels.is_some_and(|px| px.len() >= n);
    }

    /// Whether some program reads the AudioLink mod's `_AudioTexture`.
    pub fn reads_audio_link(&self) -> bool {
        self.audio_link.is_some()
    }

    /// The AudioLink analysis of this frame (128 x 64 RGBA, row 0 first) into the texture; the theme colours are
    /// written over it at the next prepare.
    pub fn set_audio_link_analysis(&mut self, queue: &wgpu::Queue, texels: &[f32]) {
        if self.audio_link.is_none() || texels.len() < (AUDIO_LINK_SIZE.0 * AUDIO_LINK_SIZE.1 * 4) as usize {
            return;
        }
        self.set_audio_link_texels(queue, Some(texels));
        self.audio_theme_dirty = true;
    }

    /// Diagnostic: starts a readback of the AudioLink texture (call it between frames); false without the texture.
    pub fn audio_link_read_start(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        let Some((t, _, _)) = &self.audio_link else { return false };
        let (w, h) = AUDIO_LINK_SIZE;
        let buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("vivify AudioLink readback"), size: (w * h * 8) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("vivify AudioLink readback") });
        enc.copy_texture_to_buffer(t.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 8), rows_per_image: Some(h) } }, t.size());
        queue.submit([enc.finish()]);
        self.audio_link_read = Some(Readback::start(buf));
        true
    }

    /// The readback's texels once mapped; None while in flight (or without one); empty when it failed.
    pub fn audio_link_read(&mut self) -> Option<Vec<f32>> {
        let words = self.audio_link_read.as_ref()?.poll()?;
        self.audio_link_read = None;
        Some(words.map_or_else(Vec::new, |w| w.iter().flat_map(|&v| [f16_value(v as u16), f16_value((v >> 16) as u16)]).collect()))
    }

    /// The frame's state. `view`: the engine's left-handed view; `fov_y` in degrees; `shader_clock`: Beat Saber's
    /// `_Time.y + _TimeHelperOffset.y`; `game`: the environment and objects for game-layer cameras.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_samples(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, time: f32, shader_clock: f32, view: Mat4, eye: Vec3, fov_y: f32, near: f32, far: f32, width: u32, height: u32, samples: u32, objects: &[SkinnedObject], trails: &[SkinnedTrail], game: Option<&dyn GameLayers>) {
        self.samples = samples;
        // the AudioLink stand-in's theme colours, once per change
        if let (true, Some((t, _, _))) = (self.audio_theme_dirty, &self.audio_link) {
            let half: Vec<u16> = self.audio_theme.iter().flatten().map(|&v| f16_bits(v)).collect();
            queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: t, mip_level: 0, origin: wgpu::Origin3d { x: 0, y: AUDIO_LINK_THEME_ROW, z: 0 }, aspect: wgpu::TextureAspect::All },
                bytemuck::cast_slice(&half),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * 8), rows_per_image: Some(1) },
                wgpu::Extent3d { width: 4, height: 1, depth_or_array_layers: 1 },
            );
            self.audio_theme_dirty = false;
        }
        // a frame whose song time doesn't advance has Unity's stopped clock: unity_DeltaTime.x 0.0001 (dt-scaled feedback
        // stands still); a seek (back, or on by 0.5 s or more) a 60 Hz frame's step
        let dt = if time > self.last_time && time - self.last_time < 0.5 {
            time - self.last_time
        } else if time == self.last_time {
            1.0e-4
        } else {
            1.0 / 60.0
        };
        self.last_time = time;
        let aspect = width as f32 / height.max(1) as f32;
        let fy = 1.0 / (fov_y.to_radians() * 0.5).tan();
        let proj_gl = gl_perspective(fy / aspect, fy, near, far);
        // Unity's worldToCameraMatrix: the camera's view with z negated (right-handed, looking down -Z)
        let view_rh = Mat4::from_scale(Vec3::new(1.0, 1.0, -1.0)) * view;
        let inp = FrameInputs { view_rh, proj_gl, eye, shader_time: shader_clock - self.time_helper_offset, dt, near, far, ortho: [0.0; 4] };
        self.inputs = Some(inp);
        let mut cost: Vec<(&'static str, f64)> = Vec::with_capacity(10);
        let mut lap = {
            let mut last = clock_ms();
            move |cost: &mut Vec<(&'static str, f64)>, name: &'static str| {
                let now = clock_ms();
                cost.push((name, now - last));
                last = now;
            }
        };
        queue.write_buffer(&self.frame_main, 0, bytemuck::cast_slice(&[height as f32, 1.0, 0.0, 0.0]));
        self.blit_pool.cursor = 0;
        self.ensure_screen(device, width, height);
        self.ensure_named(device, width, height, time);
        self.ensure_layer_cams(device, width, height, time);
        self.update_textures(device, time);
        let mut active = vec![false; self.instances.len()];
        for i in self.show.active_prefabs(time) {
            active[i] = true;
        }
        self.assign_objects(device, objects, &mut active);
        self.assign_trails(device, queue, trails, &mut active);
        self.active = active;
        self.free_geometry_records(device, time);
        lap(&mut cost, "assign");
        self.animate(time);
        lap(&mut cost, "animate");
        self.light = self.main_light();
        // before update_switches: SHADOWS_SCREEN and VERTEXLIGHT_ON follow the shadows and the vertex lights
        self.shadow = self.shadow_frame(time, &inp, aspect, width.max(height), device.limits().max_texture_dimension_2d);
        self.ambient = self.ambient_at(time);
        self.vertex_lights = self.vertex_lights_at(time);
        self.update_switches(time);
        self.update_add_lights();
        lap(&mut cost, "light");
        self.update_particles(device, queue, time, view, eye, fy / aspect);
        let instances = self.instances.iter().zip(&self.active).filter(|(_, &on)| on).map(|(i, _)| (i.nodes.as_slice(), i.start, i.active.as_slice()));
        crate::vivify_video::frames(instances, &self.pack.tables.videos, time, &mut self.video_frames);
        lap(&mut cost, "particles");
        self.update_skins(device, queue);
        lap(&mut cost, "skin");
        cost.push(("particles.sim", self.psys_cost.0));
        cost.push(("particles.expand", self.psys_cost.1));
        let culled = self.culled_prefabs(time);
        let mut visible: Vec<bool> = (0..self.draws.len()).map(|di| self.draw_shows(di, &culled, true)).collect();
        // the camera depth texture is drawn when a shown draw or an active Blit samples it; the casters show while a
        // depth pass runs (for it, or the renderer's own)
        if self.depth_used {
            let draws = self.draws.iter().zip(&visible).any(|(d, &v)| v && !d.caster && self.reads_depth_texture(d.program));
            let mut active = self.show.active_blits(time, dt, BlitOrder::AfterMainEffect);
            active.extend(self.show.active_blits(time, dt, BlitOrder::BeforeMainEffect));
            let blits = active.iter().filter_map(|b| b.asset.as_ref()).filter_map(|a| self.pack.tables.material_names.get(a)).filter_map(|m| self.blit_of_material.get(m)).flatten().any(|&bd| self.reads_depth_texture(self.blit_draws[bd].program));
            // the screen-space shadows are collected from it
            self.depth_now = draws || blits || self.shadow.is_some();
            let casters = self.depth_now || self.env_depth;
            for (d, v) in self.draws.iter().zip(visible.iter_mut()) {
                if d.caster && !casters {
                    *v = false;
                }
            }
        }
        self.visible = visible;
        self.update_mirrors();
        lap(&mut cost, "visible");
        self.eval_dyn(time);
        self.update_probe_bindings(device, time);
        // the prefab cameras, probes and shadow map: each its own submission before this frame's, the shared uniform
        // regions written for it first, then for the main camera below
        self.geo_frame.set((0, 0));
        self.render_cameras(device, queue, &inp, time, height, game);
        lap(&mut cost, "cameras");
        self.render_probes(device, queue, &inp, time, height);
        lap(&mut cost, "probes");
        self.render_shadows(device, queue, &inp, time, height);
        lap(&mut cost, "shadows");
        let sel: Vec<usize> = (0..self.draws.len()).filter(|&di| self.visible[di]).collect();
        self.fill_draws(queue, &sel, &inp, [width, height]);
        self.fill_add_lights(device, queue, &inp, [width, height]);
        // a changed sample count: the main-pass pipelines are made again
        if self.pipe_samples != self.samples {
            self.pipe_samples = self.samples;
            for d in self.draws.iter_mut() {
                d.pipe = None;
            }
        }
        // a shown draw whose background compile has not finished gets its pipeline synchronously now
        self.pump_pipelines(device);
        for di in 0..self.draws.len() {
            if self.visible[di] && self.draws[di].pipe.is_none() {
                let k = self.draws[di].pipe_key(self.samples);
                if !self.pipelines.contains_key(&k) {
                    self.note_late(&k, time);
                }
                self.draws[di].pipe = self.pipeline_for(device, &k);
            }
        }
        lap(&mut cost, "pipelines");
        // the geometry draws the main pass shows (pre-passed over the regions filled above, [`Self::encode_geometry`])
        if self.geo_list.0 != self.draws.len() {
            self.geo_list = (self.draws.len(), (0..self.draws.len()).filter(|&di| self.pack.tables.programs[self.draws[di].program].reflection.geometry.is_some()).collect());
        }
        let shown: Vec<usize> = self.geo_list.1.iter().copied().filter(|&di| self.visible[di] && self.draws[di].pipe.is_some()).collect();
        self.geo_main = self.geo_ready(device, queue, &shown);
        self.tess_check_poll(device, queue);
        lap(&mut cost, "geometry");
        let mut order = std::mem::take(&mut self.order);
        self.sort_by_queue(&mut order, |i| (self.draw_origin(i) - eye).length_squared());
        self.order = order;
        self.plan_grabs();
        lap(&mut cost, "sort");
        for (k, order) in [BlitOrder::BeforeMainEffect, BlitOrder::AfterMainEffect].into_iter().enumerate() {
            let mut steps = Vec::new();
            for b in self.show.active_blits(time, dt, order) {
                let mut draws = Vec::new();
                match &b.asset {
                    Some(asset) => {
                        // a material the bundle lacks: the mod returns before adding the effect
                        let Some(&mat) = self.pack.tables.material_names.get(asset) else { continue };
                        if self.hide_materials.iter().any(|m| *m == self.pack.tables.materials[mat].name) {
                            continue;
                        }
                        for &bd in self.blit_of_material.get(&mat).map(|v| v.as_slice()).unwrap_or(&[]) {
                            let shown = self.only_shader.as_ref().is_none_or(|s| self.pack.tables.programs[self.blit_draws[bd].program].shader == *s);
                            if b.pass.is_none_or(|p| p >= 0 && p as usize == self.blit_draws[bd].pass) && shown {
                                draws.push(bd);
                            }
                        }
                        if draws.is_empty() {
                            continue;
                        }
                    }
                    // no material: a plain copy (CommandBuffer.Blit(src, dst))
                    None => {}
                }
                steps.push(BlitStep { draws, copy: b.asset.is_none(), source: b.source.clone(), targets: b.destinations.clone() });
            }
            self.steps[k] = steps;
        }
        // the pipelines: each draw at each target's format
        let mut keys = Vec::new();
        for steps in &self.steps {
            for s in steps {
                let formats: Vec<wgpu::TextureFormat> = s.targets.iter().map(|t| self.named_format(t)).chain(std::iter::once(self.out_format)).collect();
                for &bd in &s.draws {
                    for &f in &formats {
                        keys.push(self.blit_draws[bd].key(f));
                    }
                }
            }
        }
        for k in keys {
            if !self.pipelines.contains_key(&k) {
                self.note_late(&k, time);
            }
            self.pipeline_for(device, &k);
        }
        lap(&mut cost, "blits");
        self.frame_cost = cost;
        self.encode_ms.set(0.0);
    }

    /// The active prefab cameras, each into its RenderTexture in Camera.depth order (a stopped camera's texture keeps
    /// its last frame), each its own submission with its uniform regions and frame block written first.
    fn render_cameras(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, main: &FrameInputs, time: f32, main_height: u32, game: Option<&dyn GameLayers>) {
        self.camera_frames.clear();
        if self.cameras.is_empty() {
            return;
        }
        let mut list: Vec<(f32, usize, usize)> = Vec::new();
        for &(ii, ni) in &self.cameras {
            let inst = &self.instances[ii];
            if !self.active.get(ii).copied().unwrap_or(false) || !inst.active.get(ni).copied().unwrap_or(false) {
                continue;
            }
            let Some(cam) = inst.nodes[ni].camera.as_ref().filter(|c| c.enabled) else { continue };
            let Some(t) = cam.target else { continue };
            if self.textures.get(t).and_then(|g| g.as_ref()).is_none_or(|g| g.target.is_none()) {
                continue;
            }
            list.push((cam.depth, ii, ni));
        }
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
        for &(_, ii, ni) in &list {
            match game.filter(|_| self.camera_takes_game(ii, ni)) {
                Some(g) => self.render_camera_game(device, queue, main, ii, ni, time, g),
                None => self.render_camera(device, queue, main, ii, ni, time),
            }
        }
        if !list.is_empty() {
            // the main pass's frame block again (each camera's went with its submission)
            queue.write_buffer(&self.frame_main, 0, bytemuck::cast_slice(&[main_height as f32, 1.0, 0.0, 0.0]));
        }
        // release the game-layer targets no camera used for GEO_IDLE seconds
        if !self.game_targets.is_empty() {
            self.game_targets.retain(|_, t| (time - t.used).abs() <= GEO_IDLE);
        }
    }

    /// A node's Camera as it renders now, with the projection values its Animators write this frame.
    fn camera_now(&self, ii: usize, ni: usize) -> Option<bsr_vivify::pack::CameraT> {
        let mut c = self.instances[ii].nodes[ni].camera.clone()?;
        if let Some(v) = self.instances[ii].cams.get(ni) {
            for (k, f) in [&mut c.ortho_size, &mut c.fov, &mut c.near, &mut c.far].into_iter().enumerate() {
                if let Some(x) = v[k] {
                    *f = x;
                }
            }
        }
        Some(c)
    }

    /// Whether draw `di` samples texture `ti`: a camera's pass leaves such draws out (a texture cannot be drawn into
    /// and read in one pass).
    fn draw_reads_texture(&self, di: usize, ti: usize) -> bool {
        let d = &self.draws[di];
        let m = &self.pack.tables.materials[d.material];
        self.pack.tables.programs[d.program].reflection.textures.iter().any(|t| self.tex_overrides.get(&(d.material, t.name.clone())).copied().or_else(|| m.textures.iter().find(|x| x.name == t.name).and_then(|x| x.texture)) == Some(ti))
    }

    /// One prefab camera's frame into its RenderTexture (GL-oriented). Skybox and SolidColor clear to the background
    /// colour, Depth keeps the colour, Nothing keeps both.
    fn render_camera(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, main: &FrameInputs, ii: usize, ni: usize, time: f32) {
        let t0 = clock_ms();
        let Some(cam) = self.camera_now(ii, ni) else { return };
        let Some(ti) = cam.target else { return };
        let Some((color, depth, size)) = self.textures.get(ti).and_then(|g| g.as_ref()).and_then(|g| g.target.as_ref().map(|rt| (rt.color.clone(), rt.depth.clone(), g.size))) else { return };
        let (_, rot, pos) = self.instances[ii].world[ni].to_scale_rotation_translation();
        let view = Mat4::from_rotation_translation(rot, pos).inverse();
        let vw = (size[0] as f32 * cam.rect[2]).max(1.0);
        let vh = (size[1] as f32 * cam.rect[3]).max(1.0);
        let aspect = vw / vh;
        let near = cam.near.max(1e-4);
        let far = cam.far.max(near * 1.001);
        let proj_gl = if cam.orthographic {
            let s = cam.ortho_size.max(1e-6);
            gl_ortho(s * aspect, s, near, far)
        } else {
            let fy = 1.0 / (cam.fov.to_radians() * 0.5).tan();
            gl_perspective(fy / aspect, fy, near, far)
        };
        let ortho = if cam.orthographic { [cam.ortho_size * aspect, cam.ortho_size, 0.0, 1.0] } else { [0.0; 4] };
        let inp = FrameInputs { view_rh: Mat4::from_scale(Vec3::new(1.0, 1.0, -1.0)) * view, proj_gl, eye: pos, near, far, ortho, ..*main };
        let mask = cam.culling_mask;
        // a VertexLit camera (m_RenderingPath 0) picks from every draw: the main order holds no "Vertex" pass
        let vlit_cam = cam.rendering_path == 0;
        self.vlit_now.set(vlit_cam);
        // a depth-only RenderTexture: the depth alone, then copied into the texture materials sample
        let depth_only = self.pack.tables.textures[ti].render_target.as_ref().is_some_and(|r| r.color_format == 0 && r.depth_bits > 0);
        let pool: Vec<usize> = if vlit_cam { (0..self.draws.len()).collect() } else { self.order.clone() };
        let mut sel: Vec<usize> = pool
            .into_iter()
            .filter(|&di| {
                let d = &self.draws[di];
                let layer = self.instances[d.instance].nodes[d.node].layer.min(31);
                // a draw sampling a depth-only texture still draws into its camera's depth: it reads the previous
                // frame's colour copy, the pass writes the depth buffer
                !d.caster && !d.screen && !self.add_draws.contains(&di) && (mask >> layer) & 1 != 0 && self.draw_shows(di, &[], true) && !self.reads_depth_texture(d.program) && (depth_only || !self.draw_reads_texture(di, ti))
            })
            .collect();
        self.vlit_now.set(false);
        self.sort_by_queue(&mut sel, |di| (self.draw_origin(di) - pos).length_squared());
        self.fill_draws(queue, &sel, &inp, [vw as u32, vh as u32]);
        let target = match (&depth, depth_only) {
            (Some(d), true) => TargetKind::CameraDepth(d.format()),
            _ => TargetKind::Camera(color.format(), depth.as_ref().map(|d| d.format())),
        };
        let mut pipes: Vec<(usize, usize)> = Vec::with_capacity(sel.len());
        for &di in &sel {
            let k = PipeKey { program: self.draws[di].program, state: self.draws[di].key_state(), target, samples: 1 };
            if !self.pipelines.contains_key(&k) {
                self.note_late(&k, time);
            }
            if let Some(pi) = self.pipeline_for(device, &k) {
                pipes.push((di, pi));
            }
        }
        // its geometry draws' pre-pass first
        let shown: Vec<usize> = pipes.iter().map(|&(di, _)| di).collect();
        let geo = self.geo_ready(device, queue, &shown);
        // the frame block: GL-oriented rows (vivify_frame.y = -1), the texture's height
        queue.write_buffer(&self.frame_main, 0, bytemuck::cast_slice(&[size[1] as f32, -1.0, 0.0, 0.0]));
        let cview = color.create_view(&Default::default());
        let dview = depth.as_ref().map(|d| d.create_view(&Default::default()));
        let stencil = depth.as_ref().is_some_and(|d| d.format().has_stencil_aspect());
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("vivify camera") });
        self.encode_geo(&mut enc, &geo, None);
        {
            let g = crate::env::gamma_to_linear;
            let bg = cam.background;
            let load = if matches!(cam.clear, 1 | 2) { wgpu::LoadOp::Clear(wgpu::Color { r: g(bg[0]) as f64, g: g(bg[1]) as f64, b: g(bg[2]) as f64, a: bg[3] as f64 }) } else { wgpu::LoadOp::Load };
            let keep = cam.clear == 4;
            let color_attachments = [Some(wgpu::RenderPassColorAttachment { view: &cview, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load, store: wgpu::StoreOp::Store } })];
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vivify camera"),
                color_attachments: if depth_only { &[] } else { &color_attachments },
                depth_stencil_attachment: dview.as_ref().map(|v| wgpu::RenderPassDepthStencilAttachment {
                    view: v,
                    depth_ops: Some(wgpu::Operations { load: if keep { wgpu::LoadOp::Load } else { wgpu::LoadOp::Clear(0.0) }, store: wgpu::StoreOp::Store }),
                    stencil_ops: stencil.then_some(wgpu::Operations { load: if keep { wgpu::LoadOp::Load } else { wgpu::LoadOp::Clear(0) }, store: wgpu::StoreOp::Store }),
                }),
                ..Default::default()
            });
            if cam.rect != [0.0, 0.0, 1.0, 1.0] {
                // Unity's rect is from the bottom-left: the GL-oriented rows put the image's bottom at row 0
                pass.set_viewport(cam.rect[0] * size[0] as f32, cam.rect[1] * size[1] as f32, vw, vh, 0.0, 1.0);
            }
            let mut last = (usize::MAX, usize::MAX);
            for &(di, pi) in &pipes {
                self.encode_draw(&mut pass, di, pi, &mut last);
            }
        }
        if let (true, Some(dv)) = (depth_only, dview.as_ref()) {
            let copy = self.camera_depth_copy.get_or_insert_with(|| depth_copy_pipeline(device, "vivify camera depth copy", "fs_same", wgpu::TextureFormat::R16Float));
            depth_copy_pass(device, &mut enc, "vivify camera depth copy", copy, dv, &cview);
        }
        queue.submit(Some(enc.finish()));
        self.camera_content.insert(ti, time);
        self.camera_frames.push((ii, ni, pipes.len(), clock_ms() - t0));
    }

    /// Whether a prefab camera renders the game's own renderers (Depth-only textures, Depth / Nothing clears and the
    /// VertexLit path are not modelled).
    fn camera_takes_game(&self, ii: usize, ni: usize) -> bool {
        let Some(cam) = self.instances[ii].nodes[ni].camera.as_ref() else { return false };
        let Some(ti) = cam.target else { return false };
        let depth_only = self.pack.tables.textures[ti].render_target.as_ref().is_some_and(|r| r.color_format == 0 && r.depth_bits > 0);
        cam.culling_mask & GAME_LAYERS != 0 && !depth_only && cam.rendering_path != 0 && matches!(cam.clear, 1 | 2)
    }

    /// A game-layer prefab camera: `game`'s draws and the Vivify draws interleaved per queue segment as in the main pass,
    /// then copied rows flipped. The main view's mirror and shadow mask are not this camera's (mirrors show black).
    #[allow(clippy::too_many_arguments)]
    fn render_camera_game(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, main: &FrameInputs, ii: usize, ni: usize, time: f32, game: &dyn GameLayers) {
        let t0 = clock_ms();
        let Some(cam) = self.camera_now(ii, ni) else { return };
        let Some(ti) = cam.target else { return };
        let Some((color, size)) = self.textures.get(ti).and_then(|g| g.as_ref()).and_then(|g| g.target.as_ref().map(|rt| (rt.color.clone(), g.size))) else { return };
        let (_, rot, pos) = self.instances[ii].world[ni].to_scale_rotation_translation();
        let view = Mat4::from_rotation_translation(rot, pos).inverse();
        let (w, h) = (((size[0] as f32 * cam.rect[2]).round() as u32).max(1), ((size[1] as f32 * cam.rect[3]).round() as u32).max(1));
        let aspect = w as f32 / h as f32;
        let near = cam.near.max(1e-4);
        let far = cam.far.max(near * 1.001);
        // the uniform blocks' OpenGL projection and the renderer's reversed-Z one, the same frustum
        let (proj_gl, proj) = if cam.orthographic {
            let s = cam.ortho_size.max(1e-6);
            (gl_ortho(s * aspect, s, near, far), crate::side_views::ortho_projection(s * aspect, s, near, far))
        } else {
            let fy = 1.0 / (cam.fov.to_radians() * 0.5).tan();
            (gl_perspective(fy / aspect, fy, near, far), crate::camera::Camera { position: pos, rotation: rot, fov_y: cam.fov, near, far }.projection(aspect))
        };
        let ortho = if cam.orthographic { [cam.ortho_size * aspect, cam.ortho_size, 0.0, 1.0] } else { [0.0; 4] };
        let inp = FrameInputs { view_rh: Mat4::from_scale(Vec3::new(1.0, 1.0, -1.0)) * view, proj_gl, eye: pos, near, far, ortho, ..*main };
        let mask = cam.culling_mask;
        let mut sel: Vec<usize> = self
            .order
            .iter()
            .copied()
            .filter(|&di| {
                let d = &self.draws[di];
                let layer = self.instances[d.instance].nodes[d.node].layer.min(31);
                !d.caster && !d.screen && !self.add_draws.contains(&di) && (mask >> layer) & 1 != 0 && self.draw_shows(di, &[], true) && !self.reads_depth_texture(d.program) && !self.draw_reads_texture(di, ti)
            })
            .collect();
        self.sort_by_queue(&mut sel, |di| (self.draw_origin(di) - pos).length_squared());
        self.fill_draws(queue, &sel, &inp, [w, h]);
        let mut pipes: Vec<(usize, usize)> = Vec::with_capacity(sel.len());
        for &di in &sel {
            let k = PipeKey { program: self.draws[di].program, state: self.draws[di].key_state(), target: TargetKind::Main, samples: self.samples };
            if !self.pipelines.contains_key(&k) {
                self.note_late(&k, time);
            }
            if let Some(pi) = self.pipeline_for(device, &k) {
                pipes.push((di, pi));
            }
        }
        let shown: Vec<usize> = pipes.iter().map(|&(di, _)| di).collect();
        let geo = self.geo_ready(device, queue, &shown);
        // the frame blocks: Vivify's (rows top-down) and the renderer's for the environment and the objects
        queue.write_buffer(&self.frame_main, 0, bytemuck::cast_slice(&[h as f32, 1.0, 0.0, 0.0]));
        let backward = cam.orthographic.then(|| -Vec3::new(view.x_axis.z, view.y_axis.z, view.z_axis.z).normalize());
        game.write_frame(queue, view, proj, pos, [w, h], near, far, backward);
        let snorm = self.snorm_target(ti, color.format());
        self.ensure_game_pass(device, [w, h], color.format(), snorm);
        if let Some(t) = self.game_targets.get_mut(&[w, h]) {
            t.used = time;
        }
        let targets = &self.game_targets[&[w, h]];
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("vivify game camera") });
        self.encode_geo(&mut enc, &geo, None);
        {
            let g = crate::env::gamma_to_linear;
            let bg = cam.background;
            let clear = wgpu::Color { r: g(bg[0]) as f64, g: g(bg[1]) as f64, b: g(bg[2]) as f64, a: bg[3] as f64 };
            let (view_att, resolve) = match &targets.msaa {
                Some(m) => (m, Some(&targets.resolved)),
                None => (&targets.resolved, None),
            };
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vivify game camera"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: view_att, depth_slice: None, resolve_target: resolve, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(clear), store: if resolve.is_some() { wgpu::StoreOp::Discard } else { wgpu::StoreOp::Store } } })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &targets.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: self.depth_format.has_stencil_aspect().then_some(wgpu::Operations { load: wgpu::LoadOp::Clear(0), store: wgpu::StoreOp::Discard }),
                }),
                ..Default::default()
            });
            let segments = game.segments();
            let mut next = 0;
            for (k, &(lo, hi)) in segments.iter().enumerate() {
                game.encode_segment(&mut pass, k, mask);
                let mut last = (usize::MAX, usize::MAX);
                while next < pipes.len() && (self.draws[pipes[next].0].queue as i32) < hi {
                    let (di, pi) = pipes[next];
                    if self.draws[di].queue as i32 >= lo {
                        self.encode_draw(&mut pass, di, pi, &mut last);
                    }
                    next += 1;
                }
            }
        }
        // into the RenderTexture's viewport (Unity's rect is from the bottom-left, as the GL-oriented rows)
        if let Some((pipeline, bgl)) = self.game_copy.get(&(color.format(), snorm)) {
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("vivify game camera copy"), layout: bgl, entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&targets.resolved) }] });
            let cview = color.create_view(&Default::default());
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vivify game camera copy"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &cview, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })],
                ..Default::default()
            });
            pass.set_viewport(cam.rect[0] * size[0] as f32, cam.rect[1] * size[1] as f32, w as f32, h as f32, 0.0, 1.0);
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit(Some(enc.finish()));
        self.camera_content.insert(ti, time);
        self.camera_frames.push((ii, ni, pipes.len(), clock_ms() - t0));
    }

    /// The game-layer camera pass's targets of `size` and the copy pipeline into a RenderTexture of `format`.
    fn ensure_game_pass(&mut self, device: &wgpu::Device, size: [u32; 2], format: wgpu::TextureFormat, snorm: bool) {
        let samples = self.samples;
        if self.game_targets.get(&size).is_none_or(|t| t.msaa.is_some() != (samples > 1)) {
            let tex = |label: &str, format: wgpu::TextureFormat, samples: u32, sampled: bool| {
                device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some(label),
                        size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: samples,
                        dimension: wgpu::TextureDimension::D2,
                        format,
                        usage: if sampled { wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING } else { wgpu::TextureUsages::RENDER_ATTACHMENT },
                        view_formats: &[],
                    })
                    .create_view(&Default::default())
            };
            let t = GameTargets {
                msaa: (samples > 1).then(|| tex("vivify game camera msaa", self.scene_format, samples, false)),
                resolved: tex("vivify game camera", self.scene_format, 1, true),
                depth: tex("vivify game camera depth", self.depth_format, samples, false),
                used: f32::NAN,
            };
            self.game_targets.insert(size, t);
        }
        if !self.game_copy.contains_key(&(format, snorm)) {
            self.game_copy.insert((format, snorm), game_copy_pipeline(device, format, snorm));
        }
    }

    /// Whether RenderTexture `ti` is R16G16B16A16_SNorm (GraphicsFormat 28) drawn as float: its copy clamps to [-1, 1].
    fn snorm_target(&self, ti: usize, format: wgpu::TextureFormat) -> bool {
        format == wgpu::TextureFormat::Rgba16Float && self.pack.tables.textures.get(ti).and_then(|t| t.render_target.as_ref()).is_some_and(|r| r.color_format == 28)
    }

    /// The spans of song time in which a prefab camera's node is active while its instance lives (sampled every 1/60 s
    /// for the first 2 s, then every 1/4 s, edges refined to 1/120 s). Made once per camera.
    fn camera_active_spans(&mut self, ii: usize, ni: usize) -> &[(f32, f32)] {
        if !self.camera_spans.contains_key(&(ii, ni)) {
            let mut spans: Vec<(f32, f32)> = Vec::new();
            let enabled = self.instances[ii].nodes[ni].camera.as_ref().is_some_and(|c| c.enabled);
            if let (true, Some(ev)) = (enabled, self.show.prefabs.get(ii)) {
                let (start, end) = (ev.time, ev.destroyed.unwrap_or(ev.time + 1.0e4).min(ev.time + 1.0e4));
                let mut t = start;
                let mut prev = start;
                let mut open: Option<f32> = None;
                let refine = |r: &Self, a: f32, b: f32, on: bool| {
                    let (mut lo, mut hi) = (a, b);
                    while hi - lo > 1.0 / 120.0 {
                        let mid = 0.5 * (lo + hi);
                        if r.node_active_at(ii, ni, mid) == on {
                            hi = mid;
                        } else {
                            lo = mid;
                        }
                    }
                    hi
                };
                while t < end {
                    let on = self.node_active_at(ii, ni, t);
                    match (on, open) {
                        (true, None) => open = Some(if t > prev { refine(self, prev, t, true) } else { t }),
                        (false, Some(s)) => {
                            spans.push((s, if t > prev { refine(self, prev, t, false) } else { t }));
                            open = None;
                        }
                        _ => {}
                    }
                    prev = t;
                    t += if t - start < 2.0 { 1.0 / 60.0 } else { 0.25 };
                }
                if let Some(s) = open {
                    spans.push((s, end));
                }
            }
            self.camera_spans.insert((ii, ni), spans);
        }
        &self.camera_spans[&(ii, ni)]
    }

    /// The RenderTextures a material samples at `t`: SetMaterialProperty `Texture` values, and the materials' own
    /// slots of the instances alive then.
    fn render_textures_read(&mut self, t: f32) -> std::collections::HashSet<usize> {
        if self.rt_reads.is_none() {
            let mut v: Vec<(usize, usize)> = Vec::new();
            for d in &self.draws {
                for tv in &self.pack.tables.materials[d.material].textures {
                    if let Some(ti) = tv.texture.filter(|&ti| self.textures.get(ti).and_then(|g| g.as_ref()).is_some_and(|g| g.target.is_some())) {
                        v.push((d.instance, ti));
                    }
                }
            }
            v.sort();
            v.dedup();
            self.rt_reads = Some(v);
        }
        let mut out = std::collections::HashSet::new();
        for (m, prop) in &self.tex_events {
            let Some(asset) = self.material_asset.get(*m).cloned().flatten() else { continue };
            if let Some(PropValue::Texture(name)) = self.show.value(&Target::Material(asset), prop, t) {
                if let Some(&ti) = self.pack.tables.texture_names.get(&name) {
                    out.insert(ti);
                }
            }
        }
        let reads = self.rt_reads.as_deref().unwrap_or(&[]);
        if !reads.is_empty() {
            let alive: std::collections::HashSet<usize> = self.show.active_prefabs(t).collect();
            out.extend(reads.iter().filter(|(i, _)| alive.contains(i)).map(|&(_, ti)| ti));
        }
        out
    }

    /// The Vivify draws of the main pass's queues [lo, hi) (after the environment's and the objects' of the segment).
    pub fn encode_queues<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>, queues: std::ops::Range<i32>) {
        self.encode_queues_range(pass, queues, 0, usize::MAX);
    }

    /// The geometry pre-pass of the draws the main pass shows (before the frame's first pass).
    pub fn encode_geometry(&self, encoder: &mut wgpu::CommandEncoder) {
        let t0 = clock_ms();
        self.encode_geo(encoder, &self.geo_main, None);
        self.encode_ms.set(self.encode_ms.get() + clock_ms() - t0);
    }

    /// [`Self::encode_queues`] over the draw order's positions [from, to) (the parts between GrabPasses).
    pub fn encode_queues_range<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>, queues: std::ops::Range<i32>, from: usize, to: usize) {
        let t0 = clock_ms();
        let to = to.min(self.order.len());
        if from < to {
            self.encode_queues_inner(pass, queues, &self.order[from..to], false);
        }
        self.encode_ms.set(self.encode_ms.get() + clock_ms() - t0);
    }

    /// An orthographic side view's draws (`half`: its half extents), unshadowed (the mask is the main camera's) and
    /// without frame-sized texture readers. Returns the view's order for [`Self::encode_side_queues`].
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_side(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, view: Mat4, half: [f32; 2], near: f32, far: f32, eye: Vec3, size: [u32; 2]) -> Vec<usize> {
        let Some(main) = self.inputs else { return Vec::new() };
        let t0 = clock_ms();
        let time = self.last_time;
        // the receivers' variants without SHADOWS_SCREEN while selecting, the frame's switches back after the fill
        let shadow = self.shadow.take();
        if shadow.is_some() {
            self.update_switches(time);
        }
        let culled = self.culled_prefabs(time);
        let mut sel: Vec<usize> = (0..self.draws.len()).filter(|&di| !self.draws[di].caster && !self.draws[di].screen && self.draw_shows(di, &culled, true) && !self.reads_depth_texture(self.draws[di].program)).collect();
        // the engine's view looks down +Z: its third row is the camera's forward axis
        let fwd = Vec3::new(view.x_axis.z, view.y_axis.z, view.z_axis.z);
        self.sort_by_queue(&mut sel, |di| (self.draw_origin(di) - eye).dot(fwd));
        // pipelines of the draws the main pass did not show (the unshadowed variants)
        for &di in &sel {
            if self.draws[di].pipe.is_none() {
                let k = self.draws[di].pipe_key(self.samples);
                if !self.pipelines.contains_key(&k) {
                    self.note_late(&k, time);
                }
                self.draws[di].pipe = self.pipeline_for(device, &k);
            }
        }
        sel.retain(|&di| self.draws[di].pipe.is_some());
        let (n, f) = (near, far.max(near * 1.001));
        let proj_gl = gl_ortho(half[0], half[1], n, f);
        let inp = FrameInputs { view_rh: Mat4::from_scale(Vec3::new(1.0, 1.0, -1.0)) * view, proj_gl, eye, near: n, far: f, ortho: [half[0], half[1], 0.0, 1.0], ..main };
        self.fill_draws(queue, &sel, &inp, size);
        // the particles facing this view's camera: the frame's records expanded again in their own submission
        if let Some(psys) = self.psys.as_mut() {
            let right = Vec3::new(view.x_axis.x, view.y_axis.x, view.z_axis.x);
            let up = Vec3::new(view.x_axis.y, view.y_axis.y, view.z_axis.y);
            psys.run_view(device, queue, right, up, fwd, eye, half[0]);
        }
        let geo_sel: Vec<usize> = sel.iter().copied().filter(|&di| self.pack.tables.programs[self.draws[di].program].reflection.geometry.is_some()).collect();
        let geo = self.geo_ready(device, queue, &geo_sel);
        self.encode_geo(encoder, &geo, None);
        // the frame block: D3D-oriented rows, the view's height
        queue.write_buffer(&self.frame_main, 0, bytemuck::cast_slice(&[size[1] as f32, 1.0, 0.0, 0.0]));
        self.shadow = shadow;
        if self.shadow.is_some() {
            self.update_switches(time);
        }
        self.frame_cost.push(("side view", clock_ms() - t0));
        sel
    }

    /// The Vivify draws of a side view's queues [lo, hi) in [`Self::prepare_side`]'s order.
    pub fn encode_side_queues<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>, queues: std::ops::Range<i32>, order: &[usize]) {
        let mut last = (usize::MAX, usize::MAX);
        for &i in order {
            let d = &self.draws[i];
            if (d.queue as i32) < queues.start || (d.queue as i32) >= queues.end {
                continue;
            }
            let Some(pi) = d.pipe else { continue };
            self.encode_draw(pass, i, pi, &mut last);
        }
    }

    /// Whether this frame's draws or Blits sample the camera's depth texture (the renderer then runs its depth pass with
    /// [`Self::encode_depth`] and [`Self::copy_depth`] after it).
    pub fn depth_now(&self) -> bool {
        self.depth_now
    }

    /// The shown opaque renderers' ShadowCaster draws into the depth pass.
    pub fn encode_depth<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>) {
        if self.depth_used {
            self.encode_queues_inner(pass, i32::MIN..2501, &self.order, true);
        }
    }

    /// The depth pass's result (reversed-Z, top-down) into `_CameraDepthTexture` (R32Float, bottom-up).
    pub fn copy_depth(&self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, depth: &wgpu::TextureView) {
        let (Some(screen), Some(copy)) = (self.screen.as_ref(), self.depth_copy.as_ref()) else { return };
        let Some((_, dst)) = screen.depth.as_ref() else { return };
        depth_copy_pass(device, encoder, "vivify depth copy", copy, depth, dst);
    }

    /// The draws of `order` in `queues` that show this frame: the main pass's (`casters` false) or the depth pass's.
    fn encode_queues_inner<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>, queues: std::ops::Range<i32>, order: &[usize], casters: bool) {
        // the previous draw's pipeline and geometry, not set again
        let mut last = (usize::MAX, usize::MAX);
        for &i in order {
            let d = &self.draws[i];
            if d.caster != casters || (d.queue as i32) < queues.start || (d.queue as i32) >= queues.end || !self.visible.get(i).copied().unwrap_or(false) {
                continue;
            }
            let Some(pi) = d.pipe else { continue };
            // a ForwardAdd draw: once per per-pixel light reaching it, each with its regions
            if let Some(ks) = self.add_lit.get(&i) {
                for &k in ks {
                    if let Some((_, g)) = self.probe_groups.get(&(i, ADD_FACE + k)) {
                        self.encode_draw_with(pass, i, pi, &mut last, g);
                    }
                }
                continue;
            }
            self.encode_draw(pass, i, pi, &mut last);
        }
    }

    /// One draw with pipeline `pi` (`last`: the previous draw's pipeline and geometry, skipped when the same).
    fn encode_draw<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>, i: usize, pi: usize, last: &mut (usize, usize)) {
        self.encode_draw_with(pass, i, pi, last, &self.draws[i].group);
    }

    /// [`Self::encode_draw`] with another bind group of the draw's layout (a probe face's).
    fn encode_draw_with<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>, i: usize, pi: usize, last: &mut (usize, usize), group: &'p wgpu::BindGroup) {
        let d = &self.draws[i];
        let (vb, ib, first, count, base, geometry) = match (d.particle, d.skin) {
            (Some(p), _) => {
                let Some((Some(vb), Some(ib))) = self.psys.as_ref().map(|x| (&x.vertices, &x.indices)) else { return };
                let (first, count) = self.psys_slots[p].range;
                (vb, ib, first, count, 0, usize::MAX - 1)
            }
            (None, Some(s)) => {
                // the skinner's vertices, the mesh's indices
                let (Some(vb), Some(b)) = (self.skinner.as_ref().and_then(|x| x.vertices.as_ref()), self.skinned[s].base) else { return };
                let mesh = &self.meshes[d.mesh];
                let Some(&(first, count, sub_base)) = mesh.submeshes.get(d.submesh) else { return };
                // the vertex buffer is shared: one geometry key per skinned renderer
                (vb, &mesh.ib, first, count, sub_base + b as i32, usize::MAX - 2 - s)
            }
            (None, None) => {
                let mesh = &self.meshes[d.mesh];
                let Some(&(first, count, base)) = mesh.submeshes.get(d.submesh) else { return };
                (&mesh.vb, &mesh.ib, first, count, base, d.mesh)
            }
        };
        // Dawn warns of empty draws
        if count == 0 {
            return;
        }
        // a geometry program draws from its record buffer (none: not drawn)
        let geometry_records = match &self.pack.tables.programs[d.program].reflection.geometry {
            Some(g) => match self.geo_out.get(&i) {
                // a tessellation draw: not before its first count is back; drawn indirectly from header words 8-11
                Some(o) if o.prims > 0 && o.sizing.is_none() => Some((o.prims * g.vertices_per_triangle, g.tess.filter(|t| t.header_words >= 12 && o.tess).map(|t| (&o.buf, (t.header_words as u64 - 4) * 4)))),
                _ => return,
            },
            None => None,
        };
        if pi != last.0 {
            pass.set_pipeline(&self.pipeline_list[pi]);
            last.0 = pi;
        }
        if let Some(st) = &d.state.stencil {
            pass.set_stencil_reference(st.reference as u32 & 0xff);
        }
        pass.set_bind_group(0, group, &[]);
        // the vertex index = the input primitive x its output vertices + the output vertex
        if let Some((vertices, indirect)) = geometry_records {
            match indirect {
                Some((buf, offset)) => pass.draw_indirect(buf, offset),
                None => pass.draw(0..vertices, 0..1),
            }
            last.1 = usize::MAX - 3;
            return;
        }
        if geometry != last.1 {
            pass.set_vertex_buffer(0, vb.slice(..));
            pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
            last.1 = geometry;
        }
        pass.draw_indexed(first..first + count, base, 0..1);
    }

    /// The uniform blocks of draws `sel` for a camera's inputs (`size`: its target's pixels), one upload per arena chunk.
    fn fill_draws(&mut self, queue: &wgpu::Queue, sel: &[usize], inp: &FrameInputs, size: [u32; 2]) {
        let fv = FrameValues::new(inp);
        let lighting = Lighting { light: self.light, ambient: self.ambient, vertex: self.vertex_lights, named: self.named_texels(), shadow: self.shadow_values(), world_to_light: Mat4::IDENTITY };
        let mut arena = std::mem::take(&mut self.arena);
        let mut shared_done = vec![false; self.shared_blocks.len()];
        let mut overrides: Vec<&Override> = Vec::new();
        for &di in sel {
            // a ForwardAdd draw has its own regions per light
            if self.add_draws.contains(&di) {
                continue;
            }
            let d = &self.draws[di];
            let inst = &self.instances[d.instance];
            // a particle renderer's geometry is world space; a skinned mesh's in its root bone's space
            let object = match (d.particle, d.skin) {
                (Some(_), _) => Mat4::IDENTITY,
                (None, Some(s)) => inst.world[self.skinned[s].root.unwrap_or(d.node)],
                (None, None) => inst.world[d.node],
            };
            let d3d = self.pack.tables.programs[d.program].reflection.d3d;
            // the Animator's values above the object's MaterialPropertyBlock (the first match wins)
            overrides.clear();
            self.object_values(d, &mut overrides);
            let mut object_inv = None;
            let spec = self.spec_boxes(di);
            for b in &d.blocks {
                if let Some(si) = b.shared {
                    if std::mem::replace(&mut shared_done[si], true) {
                        continue;
                    }
                }
                fill_plan(&self.plans[b.plan], arena.bytes(b.region), &fv, inp, d3d, size, object, &mut object_inv, &lighting, &self.dyn_vals, if b.shared.is_some() { &[] } else { &overrides }, &spec);
            }
        }
        drop(overrides);
        arena.upload(queue);
        self.arena = arena;
    }

    /// Whether this frame runs Blits after the MainEffect (the renderer then composites into [`Self::after_input`]).
    pub fn has_after_effects(&self) -> bool {
        !self.steps[1].is_empty()
    }

    /// Whether this frame runs Blits before the MainEffect ([`Self::run_before`] on the resolved scene).
    pub fn has_before_effects(&self) -> bool {
        !self.steps[0].is_empty()
    }

    /// The texture the MainEffect composites into when Blits follow (created / resized here).
    pub fn after_input(&mut self, device: &wgpu::Device, width: u32, height: u32) -> &wgpu::TextureView {
        if self.chain.as_ref().is_none_or(|c| c.size != [width, height]) {
            let mk = |label| {
                device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.out_format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
            };
            let tex = [mk("vivify chain a"), mk("vivify chain b")];
            let view = [tex[0].create_view(&Default::default()), tex[1].create_view(&Default::default())];
            self.chain = Some(Chain { size: [width, height], _tex: tex, view });
        }
        // the composite goes to B (top-down); the flip brings it to A
        &self.chain.as_ref().unwrap().view[1]
    }

    /// A full-screen pass of a flip-layout `pipeline` sampling `src` into `dst`.
    fn screen_pass(&self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, pipeline: &wgpu::RenderPipeline, src: &wgpu::TextureView, dst: &wgpu::TextureView) {
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vivify chain"),
            layout: &self.flip_bgl,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(src) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.clamp_sampler) }],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("vivify chain"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: dst, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }

    /// The chain's full-screen pipelines for a target format: (flip between top-down and GL-oriented rows, copy).
    fn chain_pipelines(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) {
        if self.chain_pipes.contains_key(&format) {
            return;
        }
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("vivify chain"), source: wgpu::ShaderSource::Wgsl(FLIP_WGSL.into()) });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("vivify chain"), bind_group_layouts: &[Some(&self.flip_bgl)], ..Default::default() });
        let mk = |vs: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("vivify chain"),
                layout: Some(&layout),
                vertex: wgpu::VertexState { module: &module, entry_point: Some(vs), compilation_options: Default::default(), buffers: &[] },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(format.into())] }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipes = (mk("vs"), mk("vs_copy"));
        self.chain_pipes.insert(format, pipes);
    }

    /// The format of Blit target `name` (`_Main`: the chain's).
    fn named_format(&self, name: &str) -> wgpu::TextureFormat {
        self.named.iter().find(|n| self.show.screen_textures[n.event].id == name).map_or(self.out_format, |n| n.format)
    }

    /// The CreateScreenTexture textures live at `t`, made (and their readers rebound) when an event starts one or the
    /// frame's size changes (CreateDeclaredTextures: the camera's size over the ratios, or `width` / `height`).
    fn ensure_named(&mut self, device: &wgpu::Device, width: u32, height: u32, t: f32) {
        let (width, height) = self.screen_base.map_or((width, height), |b| (b[0], b[1]));
        let live: Vec<usize> = self.show.screen_textures.iter().enumerate().filter(|(_, s)| s.time <= t && s.destroyed.is_none_or(|d| t < d)).map(|(i, _)| i).collect();
        let size_of = |s: &bsr_game::vivify::ScreenTextureEvent| -> [u32; 2] {
            [((s.width.unwrap_or(width) as f32 / s.x_ratio.max(1e-3)) as u32).max(1), ((s.height.unwrap_or(height) as f32 / s.y_ratio.max(1e-3)) as u32).max(1)]
        };
        let same = live.len() == self.named.len() && live.iter().zip(&self.named).all(|(&i, n)| n.event == i && n.size == size_of(&self.show.screen_textures[i]));
        if same {
            return;
        }
        let mut old = std::mem::take(&mut self.named);
        for i in live {
            let s = &self.show.screen_textures[i];
            let size = size_of(s);
            if let Some(k) = old.iter().position(|n| n.event == i && n.size == size) {
                self.named.push(old.swap_remove(k));
                continue;
            }
            let format = screen_texture_format(s, self.out_format);
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(&s.id),
                size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let view = tex.create_view(&Default::default());
            let filter = if s.filter.as_deref() == Some("Point") { wgpu::FilterMode::Nearest } else { wgpu::FilterMode::Linear };
            let sampler = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("vivify screen texture"), mag_filter: filter, min_filter: filter, ..Default::default() });
            self.named.push(NamedTexture { event: i, size, format, _tex: tex, view, sampler, content: f32::NAN, scratch: None });
            self.chain_pipelines(device, format);
        }
        // the draws sampling them get new groups
        for i in 0..self.draws.len() {
            if !self.draws[i].screen {
                continue;
            }
            self.regroup(device, i);
        }
    }

    /// SetMaterialProperty `Texture` at `t` (Material.SetTexture on the asset; a name the bundle lacks changes nothing):
    /// the draws of a material whose textures changed get new bind groups.
    fn update_textures(&mut self, device: &wgpu::Device, t: f32) {
        if self.tex_events.is_empty() {
            return;
        }
        let mut now: HashMap<(usize, String), usize> = HashMap::new();
        for (m, prop) in &self.tex_events {
            let Some(asset) = self.material_asset.get(*m).cloned().flatten() else { continue };
            if let Some(PropValue::Texture(name)) = self.show.value(&Target::Material(asset), prop, t) {
                if let Some(&ti) = self.pack.tables.texture_names.get(&name) {
                    now.insert((*m, prop.clone()), ti);
                }
            }
        }
        if now == self.tex_overrides {
            return;
        }
        let changed: std::collections::HashSet<usize> = now.keys().chain(self.tex_overrides.keys()).filter(|k| now.get(*k) != self.tex_overrides.get(*k)).map(|k| k.0).collect();
        self.tex_overrides = now;
        for i in 0..self.draws.len() {
            if !changed.contains(&self.draws[i].material) {
                continue;
            }
            self.regroup(device, i);
        }
    }

    /// Per CreateScreenTexture id (its first event's index) the live texture's (1 / w, 1 / h, w, h).
    fn named_texels(&self) -> Vec<[f32; 4]> {
        let mut v = vec![[0.0; 4]; self.show.screen_textures.len()];
        for n in &self.named {
            let id = &self.show.screen_textures[n.event].id;
            let first = self.show.screen_textures.iter().position(|s| &s.id == id).unwrap_or(n.event);
            v[first] = [1.0 / n.size[0] as f32, 1.0 / n.size[1] as f32, n.size[0] as f32, n.size[1] as f32];
        }
        v
    }

    fn named_texture(&self, name: &str) -> Option<(&wgpu::TextureView, &wgpu::Sampler)> {
        self.named.iter().find(|n| self.show.screen_textures[n.event].id == name).map(|n| (&n.view, &n.sampler))
    }

    /// The CreateCamera cameras live at `t` get their textures at the frame's size and this frame's clear colour
    /// (SetCameraProperty's backgroundColor, else the main camera's (0, 0, 0, 0)).
    fn ensure_layer_cams(&mut self, device: &wgpu::Device, width: u32, height: u32, t: f32) {
        let Some(skins) = self.skins.clone() else { return };
        let live: Vec<usize> = skins.cameras.iter().enumerate().filter(|(_, c)| c.time <= t && c.destroyed.is_none_or(|d| t < d)).map(|(k, _)| k).collect();
        let size = [width.max(1), height.max(1)];
        let same = live.len() == self.layer_cams.len() && live.iter().zip(&self.layer_cams).all(|(&k, c)| c.k == k && c.size == size);
        if !same {
            let tex = |label: &str, format: wgpu::TextureFormat| {
                let t = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                });
                let v = t.create_view(&Default::default());
                (t, v)
            };
            self.layer_cams = live
                .iter()
                .map(|&k| {
                    let c = &skins.cameras[k];
                    let (out_tex, out) = tex("vivify camera out", self.out_format);
                    let (color_tex, color) = tex(c.texture.as_deref().unwrap_or("vivify camera"), self.out_format);
                    let depth = c.depth_texture.as_deref().map(|n| (tex("vivify camera depth pass", crate::renderer::SOFT_DEPTH_FORMAT), tex(n, wgpu::TextureFormat::R16Float)));
                    let (depth_pass, depth) = match depth {
                        Some((a, b)) => (Some(a), Some(b)),
                        None => (None, None),
                    };
                    LayerCam { k, size, texture: c.texture.clone(), depth_texture: c.depth_texture.clone(), clear: wgpu::Color::TRANSPARENT, _out_tex: out_tex, out, _color_tex: color_tex, color, depth_pass, depth }
                })
                .collect();
            if self.layer_cams.iter().any(|c| c.depth.is_some()) && self.layer_depth_copy.is_none() {
                self.layer_depth_copy = Some(depth_copy_pipeline(device, "vivify camera layer depth copy", "fs", wgpu::TextureFormat::R16Float));
            }
            // the draws sampling them get new groups
            for i in 0..self.draws.len() {
                if self.draws[i].screen {
                    self.regroup(device, i);
                }
            }
        }
        let g = crate::env::gamma_to_linear;
        for c in self.layer_cams.iter_mut() {
            let cam = &skins.cameras[c.k];
            let p = skins.show.camera_props_at(&cam.id, t, Some(&cam.props));
            // Depth / Nothing would keep the last frame's colour: not modelled, cleared
            c.clear = match p.clear_flags.flatten() {
                Some(3) | Some(4) => wgpu::Color::TRANSPARENT,
                _ => p.background_color.flatten().map_or(wgpu::Color::TRANSPARENT, |b| wgpu::Color { r: g(b[0]) as f64, g: g(b[1]) as f64, b: g(b[2]) as f64, a: b[3] as f64 }),
            };
        }
    }

    /// The CreateCamera cameras whose texture something reads this frame: (the objects renderer's layer `k`, the clear
    /// colour, the composite's target, the depth pass's target).
    pub fn layer_cameras(&self) -> Vec<(usize, wgpu::Color, &wgpu::TextureView, Option<&wgpu::TextureView>)> {
        self.layer_cams.iter().filter(|c| self.layer_read(c)).map(|c| (c.k, c.clear, &c.out, c.depth_pass.as_ref().map(|d| &d.1))).collect()
    }

    /// Whether a shown draw or a Blit step of this frame samples camera `c`'s colour or depth.
    fn layer_read(&self, c: &LayerCam) -> bool {
        let reads = |p: usize| self.pack.tables.programs[p].reflection.textures.iter().any(|t| c.texture.as_deref() == Some(t.name.as_str()) || c.depth_texture.as_deref() == Some(t.name.as_str()));
        self.draws.iter().zip(&self.visible).any(|(d, &v)| v && reads(d.program)) || self.steps.iter().flatten().any(|s| s.draws.iter().any(|&bd| reads(self.blit_draws[bd].program)))
    }

    /// After the renderer's camera passes: camera `k`'s composite flipped into its colour texture and its depth pass
    /// copied (bottom-up) into its depth texture.
    pub fn finish_layer(&self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, k: usize) {
        let Some(c) = self.layer_cams.iter().find(|c| c.k == k) else { return };
        self.screen_pass(device, encoder, &self.flip_pipeline, &c.out, &c.color);
        if let (Some((_, src)), Some((_, dst)), Some(copy)) = (&c.depth_pass, &c.depth, &self.layer_depth_copy) {
            depth_copy_pass(device, encoder, "vivify camera layer depth copy", copy, src, dst);
        }
    }

    /// After a seek, the song time before `t` whose frame the host draws first so the sampled textures hold what the
    /// game shows (the last Blit into them, a stopped camera's last frame); then it asks again. None: nothing.
    pub fn pending_capture(&mut self, t: f32, dt: f32) -> Option<f32> {
        // each time answered once per `t`: a frame that does not write the texture is not drawn again
        if self.captures.0 != t {
            self.captures = (t, Vec::new());
        }
        let mut best: Option<f32> = None;
        // the textures live at t (made by the next frame if not yet)
        let live: Vec<usize> = self.show.screen_textures.iter().enumerate().filter(|(_, s)| s.time <= t && s.destroyed.is_none_or(|d| t < d)).map(|(i, _)| i).collect();
        for ev in live {
            let content = self.named.iter().find(|n| n.event == ev).map_or(f32::NAN, |n| n.content);
            let id = &self.show.screen_textures[ev].id;
            // only a texture a program samples or an active Blit reads: the chains' intermediates are written before
            // they are read in the frame
            let read = self.pack.tables.programs.iter().any(|p| p.reflection.textures.iter().any(|x| x.name == *id)) || self.steps.iter().flatten().any(|s| s.source == *id);
            if !read {
                continue;
            }
            // the newest Blit writing it at or before t, not in this frame's window (over a duration: its last frame)
            let last = self.show.blits.iter().filter(|b| b.destinations.iter().any(|d| d == id) && b.time <= t).map(|b| if b.duration > 0.0 { (b.time + b.duration - 1e-3).min(t) } else { b.time }).fold(f32::NEG_INFINITY, f32::max);
            if !last.is_finite() || t - last < dt.max(1e-4) || last < self.show.screen_textures[ev].time {
                continue;
            }
            // stale: never written, written after t (a seek back), or before its last write (a seek on; a Blit over a
            // duration ends within 50 ms of its last frame drawn)
            let stale = content.is_nan() || content > t + 1e-4 || content < last - 0.05;
            if stale && !self.captures.1.contains(&last) {
                best = Some(best.map_or(last, |b: f32| b.min(last)));
            }
        }
        // a RenderTexture read at t whose camera doesn't render then holds the camera's last active frame
        if !self.cameras.is_empty() {
            let read = self.render_textures_read(t);
            for (ii, ni) in self.cameras.clone() {
                let Some(ti) = self.instances[ii].nodes[ni].camera.as_ref().and_then(|c| c.target) else { continue };
                if !read.contains(&ti) || ii >= self.show.prefabs.len() {
                    continue;
                }
                let Some((s, e)) = self.camera_active_spans(ii, ni).iter().rev().find(|(s, _)| *s <= t).copied() else { continue };
                // active at t: this frame renders it
                if e > t {
                    continue;
                }
                let last = (e - 1.0 / 120.0).max(s);
                let content = self.camera_content.get(&ti).copied().unwrap_or(f32::NAN);
                let stale = content.is_nan() || content > t + 1e-4 || content < last - 0.05;
                if stale && !self.captures.1.contains(&last) {
                    best = Some(best.map_or(last, |b: f32| b.min(last)));
                }
            }
        }
        if let Some(b) = best {
            self.captures.1.push(b);
        }
        best
    }

    /// Video feedback (a texture a running Blit fills from `_Main` each frame) depends on every frame since the Blit
    /// began: after a seek, the Blit's start, from which the host draws the frames first. None: nothing.
    pub fn feedback_from(&self, t: f32, dt: f32) -> Option<f32> {
        let mut from: Option<f32> = None;
        for (ev, s) in self.show.screen_textures.iter().enumerate() {
            if !(s.time <= t && s.destroyed.is_none_or(|d| t < d)) {
                continue;
            }
            let id = &s.id;
            if !self.pack.tables.programs.iter().any(|p| p.reflection.textures.iter().any(|x| x.name == *id)) {
                continue;
            }
            let start = self.show.blits.iter().filter(|b| b.duration > 0.0 && b.time <= t && t < b.time + b.duration && b.source == "_Main" && b.destinations.iter().any(|d| d == id)).map(|b| b.time).reduce(f32::min);
            let Some(start) = start else { continue };
            let content = self.named.iter().find(|n| n.event == ev).map_or(f32::NAN, |n| n.content);
            // the frame just before t, or t's own: current
            if content <= t + 1e-4 && content >= t - 2.0 * dt {
                continue;
            }
            from = Some(from.map_or(start, |f: f32| f.min(start)));
        }
        from
    }

    /// The BeforeMainEffect Blits on the resolved scene (top-down, the bloom mask in alpha), before the MainEffect reads
    /// it.
    pub fn run_before(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, scene: &wgpu::TextureView, scene_format: wgpu::TextureFormat, width: u32, height: u32) {
        if self.steps[0].is_empty() {
            return;
        }
        let t0 = clock_ms();
        self.run_before_inner(device, queue, encoder, scene, scene_format, width, height);
        self.frame_cost.push(("blits.before", clock_ms() - t0));
    }

    #[allow(clippy::too_many_arguments)]
    fn run_before_inner(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, scene: &wgpu::TextureView, scene_format: wgpu::TextureFormat, width: u32, height: u32) {
        self.after_input(device, width, height);
        self.chain_pipelines(device, self.out_format);
        self.chain_pipelines(device, scene_format);
        let a = self.chain.as_ref().unwrap().view[0].clone();
        // the scene -> A (GL orientation)
        self.screen_pass(device, encoder, &self.chain_pipes[&self.out_format].0, scene, &a);
        let cur = self.run_steps(device, queue, encoder, 0, 0);
        let src = self.chain.as_ref().unwrap().view[cur].clone();
        if self.dump_before {
            let size = self.chain.as_ref().unwrap().size;
            let t = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("vivify before-main dump"),
                size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.out_format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let copy = self.chain_pipes[&self.out_format].1.clone();
            self.screen_pass(device, encoder, &copy, &src, &t.create_view(&Default::default()));
            self.before_dump = Some(t);
        }
        // back to the scene's orientation, alpha kept (the MainEffect's bloom mask)
        self.screen_pass(device, encoder, &self.chain_pipes[&scene_format].0, &src, scene);
    }

    /// The AfterMainEffect Blits: the composite (in [`Self::after_input`]) flipped to GL orientation, the steps, the
    /// result flipped back into `target` (alpha 1).
    pub fn run_after(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        if self.chain.is_none() {
            return;
        }
        let t0 = clock_ms();
        self.run_after_inner(device, queue, encoder, target);
        self.frame_cost.push(("blits.after", clock_ms() - t0));
    }

    fn run_after_inner(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        self.chain_pipelines(device, self.out_format);
        let (b, a) = {
            let c = self.chain.as_ref().unwrap();
            (c.view[1].clone(), c.view[0].clone())
        };
        // B (top-down composite) -> A (GL orientation)
        self.screen_pass(device, encoder, &self.flip_pipeline, &b, &a);
        let cur = self.run_steps(device, queue, encoder, 1, 0);
        let src = self.chain.as_ref().unwrap().view[cur].clone();
        // back to the screen's orientation
        self.screen_pass(device, encoder, &self.flip_opaque, &src, target);
    }

    /// One order's Blit steps (PostProcessingController.RenderImage) over the chain, the image in chain texture `cur`;
    /// returns the texture holding the result. A texture into itself goes through its scratch copy.
    fn run_steps(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, order: usize, mut cur: usize) -> usize {
        let Some(inp) = self.inputs else { return cur };
        let steps = self.steps[order].clone();
        // vivify_frame: GL-oriented targets render y-flipped
        let size = self.chain.as_ref().unwrap().size;
        queue.write_buffer(&self.frame_blit, 0, bytemuck::cast_slice(&[size[1] as f32, -1.0, 0.0, 0.0]));
        let time = self.last_time;
        for s in &steps {
            for target in &s.targets {
                let (src_view, src_size) = if s.source == "_Main" {
                    (self.chain.as_ref().unwrap().view[cur].clone(), size)
                } else {
                    match self.named.iter().find(|n| self.show.screen_textures[n.event].id == s.source) {
                        Some(n) => (n.view.clone(), n.size),
                        // a CreateCamera's texture, an unknown name: Vivify logs and skips
                        None => continue,
                    }
                };
                if target == "_Main" {
                    if s.source == "_Main" && s.copy {
                        continue;
                    }
                    let dst = 1 - cur;
                    let dst_view = self.chain.as_ref().unwrap().view[dst].clone();
                    // a Blit none of whose passes has a pipeline leaves the image as it was (the other chain texture
                    // holds an older frame)
                    if self.blit_into(device, queue, encoder, s, &src_view, src_size, &dst_view, size, self.out_format, inp, true) {
                        cur = dst;
                    }
                    continue;
                }
                let Some(k) = self.named.iter().position(|n| self.show.screen_textures[n.event].id == *target) else { continue };
                let (dst_view, dst_size, dst_format) = (self.named[k].view.clone(), self.named[k].size, self.named[k].format);
                if s.source == *target {
                    // into itself: through the scratch copy (Vivify: a temporary texture, then a plain copy back)
                    if s.copy {
                        continue;
                    }
                    if self.named[k].scratch.is_none() {
                        let t = device.create_texture(&wgpu::TextureDescriptor {
                            label: Some("vivify screen texture scratch"),
                            size: wgpu::Extent3d { width: dst_size[0], height: dst_size[1], depth_or_array_layers: 1 },
                            mip_level_count: 1,
                            sample_count: 1,
                            dimension: wgpu::TextureDimension::D2,
                            format: dst_format,
                            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
                            view_formats: &[],
                        });
                        let v = t.create_view(&Default::default());
                        self.named[k].scratch = Some((t, v));
                    }
                    let scratch = self.named[k].scratch.as_ref().unwrap().1.clone();
                    if !self.blit_into(device, queue, encoder, s, &src_view, src_size, &scratch, dst_size, dst_format, inp, true) {
                        continue;
                    }
                    let copy = self.chain_pipes[&dst_format].1.clone();
                    self.screen_pass(device, encoder, &copy, &scratch, &dst_view);
                } else if !self.blit_into(device, queue, encoder, s, &src_view, src_size, &dst_view, dst_size, dst_format, inp, false) {
                    continue;
                }
                self.named[k].content = time;
            }
        }
        cur
    }

    /// One Graphics.Blit of a step: its material's passes (each into `dst` with `_MainTex` = `src`) or a plain copy.
    /// False when no pass was drawn (`dst` untouched).
    #[allow(clippy::too_many_arguments)]
    fn blit_into(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, s: &BlitStep, src: &wgpu::TextureView, src_size: [u32; 2], dst: &wgpu::TextureView, dst_size: [u32; 2], format: wgpu::TextureFormat, inp: FrameInputs, fresh: bool) -> bool {
        if s.copy {
            self.chain_pipelines(device, format);
            let copy = self.chain_pipes[&format].1.clone();
            self.screen_pass(device, encoder, &copy, src, dst);
            return true;
        }
        let mut drawn = 0usize;
        // Graphics.Blit's quad: GL.LoadOrtho (x, y in [0, 1] -> clip [-1, 1]), identity model and view
        let ortho = Mat4::from_cols(Vec4::new(2.0, 0.0, 0.0, 0.0), Vec4::new(0.0, 2.0, 0.0, 0.0), Vec4::new(0.0, 0.0, 0.0, 0.0), Vec4::new(-1.0, -1.0, 0.0, 1.0));
        let blit_inp = FrameInputs { view_rh: Mat4::IDENTITY, proj_gl: ortho, ..inp };
        let fv = FrameValues::new(&blit_inp).with_camera(&inp);
        let lighting = Lighting { light: self.light, ambient: self.ambient, vertex: self.vertex_lights, named: self.named_texels(), shadow: self.shadow_values(), world_to_light: Mat4::IDENTITY };
        for &bd in &s.draws {
            let (program, material) = (self.blit_draws[bd].program, self.blit_draws[bd].material);
            // a geometry program's pass in a Blit is not drawn (its pre-pass runs on renderers' meshes only)
            if self.pack.tables.programs[program].reflection.geometry.is_some() {
                continue;
            }
            let key = self.blit_draws[bd].key(format);
            let Some(pi) = self.pipeline_for(device, &key) else { continue };
            // a buffer per block (several Blits of one material in a frame read their own sizes), from a pool, each used
            // once per frame
            let n_blocks = self.pack.tables.programs[program].reflection.blocks.len();
            let d3d = self.pack.tables.programs[program].reflection.d3d;
            let mut buffers: Vec<(u32, usize)> = Vec::with_capacity(n_blocks);
            for k in 0..n_blocks {
                let blk = &self.pack.tables.programs[program].reflection.blocks[k];
                let plan = &self.plans[self.blit_draws[bd].plans[k]];
                let mut bytes = vec![0u8; plan.size];
                fill_plan(plan, &mut bytes, &fv, &blit_inp, d3d, dst_size, Mat4::IDENTITY, &mut None, &lighting, &self.dyn_vals, &[], &SPEC_DEFAULT);
                for m in &blk.members {
                    let v: Option<[f32; 4]> = match m.name.as_str() {
                        "_MainTex_TexelSize" => Some([1.0 / src_size[0] as f32, 1.0 / src_size[1] as f32, src_size[0] as f32, src_size[1] as f32]),
                        "_MainTex_ST" => Some([1.0, 1.0, 0.0, 0.0]),
                        _ => None,
                    };
                    if let Some(v) = v {
                        write_values(&mut bytes, m.offset as usize, &v[..m.components.clamp(1, 4) as usize], 'f');
                    }
                }
                let binding = blk.binding;
                let size = bytes.len().max(16) as u64;
                let slot = match (self.blit_pool.cursor..self.blit_pool.buffers.len()).find(|&i| self.blit_pool.buffers[i].size() == size) {
                    Some(i) => {
                        self.blit_pool.buffers.swap(i, self.blit_pool.cursor);
                        self.blit_pool.cursor
                    }
                    None => {
                        self.blit_pool.buffers.push(device.create_buffer(&wgpu::BufferDescriptor { label: Some("vivify blit block"), size, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }));
                        let last = self.blit_pool.buffers.len() - 1;
                        self.blit_pool.buffers.swap(last, self.blit_pool.cursor);
                        self.blit_pool.cursor
                    }
                };
                self.blit_pool.cursor += 1;
                queue.write_buffer(&self.blit_pool.buffers[slot], 0, &bytes);
                buffers.push((binding, slot));
            }
            let res: Vec<(u32, wgpu::BindingResource)> = buffers.iter().map(|&(b, slot)| (b, self.blit_pool.buffers[slot].as_entire_binding())).collect();
            let group = self.make_group_with(device, program, Some(material), res, &self.frame_blit, Some(src), None, None, None, false);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vivify blit"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: dst,
                    depth_slice: None,
                    resolve_target: None,
                    // the material's passes in turn into the destination (Graphics.Blit pass -1); a chain texture (a
                    // temporary render texture) cleared first, a CreateScreenTexture texture drawn over as it is
                    ops: wgpu::Operations { load: if drawn == 0 && fresh { wgpu::LoadOp::Clear(wgpu::Color::BLACK) } else { wgpu::LoadOp::Load }, store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline_list[pi]);
            pass.set_bind_group(0, &group, &[]);
            pass.set_vertex_buffer(0, self.quad.vb.slice(..));
            pass.set_index_buffer(self.quad.ib.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..6, 0, 0..1);
            drawn += 1;
        }
        drawn > 0
    }
}

/// A property default as Unity's linear-space material sheet holds it (`kind` 0 Color, 1 Vector, 2 Float, 3 Range;
/// `flags` 16 [HDR], 32 [Gamma]): non-[HDR] colours and [Gamma] values converted gamma -> linear.
fn sheet_value(kind: i64, flags: i64, v: [f32; 4]) -> [f32; 4] {
    let g = crate::env::gamma_to_linear;
    let gamma = flags & 32 != 0;
    match kind {
        0 if flags & 16 == 0 => [g(v[0]), g(v[1]), g(v[2]), v[3]],
        1 if gamma => [g(v[0]), g(v[1]), g(v[2]), v[3]],
        2 | 3 if gamma => [g(v[0]), v[1], v[2], v[3]],
        _ => v,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A slot's materials: its own first, then the swapped-in ones without repeats.
    #[test]
    fn particle_slot_options() {
        assert_eq!(slot_options(Some(4), &[9, 4, 9, 11]), vec![4, 9, 11]);
        assert_eq!(slot_options(None, &[7]), vec![7]);
        assert_eq!(slot_options(Some(3), &[]), vec![3]);
        assert!(slot_options(None, &[]).is_empty());
    }

    /// [Gamma] floats / vectors and plain colours are converted, [HDR] colours and plain floats / vectors are not
    /// (0.5 -> 0.214, Unity's GammaToLinearSpace).
    #[test]
    fn sheet_values_gamma_and_hdr() {
        let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5);
        assert!(near(sheet_value(3, 32, [0.5, 0.0, 1.0, 0.0]), [0.214041, 0.0, 1.0, 0.0]));
        assert!(near(sheet_value(2, 32, [1.0, 0.0, 0.0, 0.0]), [1.0, 0.0, 0.0, 0.0]));
        assert!(near(sheet_value(3, 0, [0.5, 0.0, 1.0, 0.0]), [0.5, 0.0, 1.0, 0.0]));
        assert!(near(sheet_value(1, 32, [0.5, 2.0, 0.02, 0.5]), [0.214041, 4.594794, 0.001548, 0.5]));
        assert!(near(sheet_value(1, 0, [0.5, 2.0, 0.02, 0.5]), [0.5, 2.0, 0.02, 0.5]));
        assert!(near(sheet_value(0, 0, [0.5, 0.5, 0.5, 0.5]), [0.214041, 0.214041, 0.214041, 0.5]));
        assert!(near(sheet_value(0, 16, [1.5, 0.5, 0.5, 0.5]), [1.5, 0.5, 0.5, 0.5]));
        assert!(near(sheet_value(4, 32, [0.5, 0.5, 0.5, 0.5]), [0.5, 0.5, 0.5, 0.5]));
    }

    /// unity_WorldToCamera / unity_CameraToWorld are in Unity's camera space (+z forward); a Blit keeps them, so an image
    /// effect's view ray points along the camera's forward.
    #[test]
    fn camera_own_matrices() {
        let rot = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let pos = Vec3::new(1.0, 2.0, 3.0);
        let forward = rot * Vec3::Z;
        let view = Mat4::from_rotation_translation(rot, pos).inverse();
        // fov 60 degrees, 16:9, near 0.3, far 100
        let (fy, aspect, n, f) = (1.0 / 30f32.to_radians().tan(), 16.0 / 9.0, 0.3f32, 100.0f32);
        let proj_gl = Mat4::from_cols(Vec4::new(fy / aspect, 0.0, 0.0, 0.0), Vec4::new(0.0, fy, 0.0, 0.0), Vec4::new(0.0, 0.0, -(f + n) / (f - n), -1.0), Vec4::new(0.0, 0.0, -2.0 * f * n / (f - n), 0.0));
        let inp = FrameInputs { view_rh: Mat4::from_scale(Vec3::new(1.0, 1.0, -1.0)) * view, proj_gl, eye: pos, shader_time: 0.0, dt: 0.0, near: 0.3, far: 100.0, ortho: [0.0; 4] };
        let fv = FrameValues::new(&inp);
        assert!(fv.cam_view_inv.transform_vector3(Vec3::Z).abs_diff_eq(forward, 1e-5));
        assert!(fv.cam_view_inv.transform_point3(Vec3::ZERO).abs_diff_eq(pos, 1e-5));
        assert!(fv.cam_view.transform_point3(pos + forward).abs_diff_eq(Vec3::Z, 1e-5));
        assert!(fv.view_inv.transform_vector3(-Vec3::Z).abs_diff_eq(forward, 1e-5));
        let ortho = Mat4::from_cols(Vec4::new(2.0, 0.0, 0.0, 0.0), Vec4::new(0.0, 2.0, 0.0, 0.0), Vec4::new(0.0, 0.0, 0.0, 0.0), Vec4::new(-1.0, -1.0, 0.0, 1.0));
        let blit = FrameValues::new(&FrameInputs { view_rh: Mat4::IDENTITY, proj_gl: ortho, ..inp }).with_camera(&inp);
        assert_eq!(blit.view, Mat4::IDENTITY);
        assert!(blit.cam_proj.abs_diff_eq(proj_gl, 1e-6) && blit.cam_proj_inv.abs_diff_eq(proj_gl.inverse(), 1e-5));
        assert!(blit.cam_view_inv.abs_diff_eq(fv.cam_view_inv, 1e-6) && blit.cam_view.abs_diff_eq(fv.cam_view, 1e-6));
        let v = blit.cam_proj_inv * Vec4::new(0.0, 0.0, 0.0, 1.0);
        let ray = blit.cam_view_inv.transform_vector3(Vec3::new(v.x, v.y, -v.z));
        assert!(ray.is_finite() && ray.normalize().abs_diff_eq(forward, 1e-5));
    }

    /// The WGSL tessellator (run on the GPU; skipped without an adapter) produces the Rust reference's triangles
    /// exactly: count, order, leading vertex and 16-bit fixed-point domain points, for every partitioning.
    #[test]
    fn tessellator_wgsl_matches_reference() {
        use bsr_vivify::tess::{TriPattern, PART_EVEN, PART_INTEGER, PART_ODD, WGSL};
        let Ok(gpu) = pollster::block_on(crate::Gpu::with_limits(crate::gpu::instance(), None, crate::gpu::LimitsChoice::SpecDefault)) else {
            eprintln!("no adapter: skipped");
            return;
        };
        let (device, queue) = (&gpu.device, &gpu.queue);
        let cases: Vec<([f32; 3], f32, u32)> = vec![
            ([5.0; 3], 5.0, PART_INTEGER),
            ([1.0; 3], 1.0, PART_INTEGER),
            ([2.0, 7.3, 3.1], 4.4, PART_INTEGER),
            ([7.9, 6.2, 9.4], 7.83, PART_ODD),
            ([1.0, 1.0, 1.0], 1.0, PART_ODD),
            ([12.5, 1.0, 9.9], 3.2, PART_ODD),
            ([2.0, 5.5, 63.0], 30.1, PART_EVEN),
            ([0.0, 5.0, 5.0], 5.0, PART_INTEGER),
        ];
        let src = format!(
            "@group(0) @binding(0) var<storage, read> cfg: array<vec4<f32>>;\n@group(0) @binding(1) var<storage, read_write> outp: array<f32>;\nvar<private> w: u32;\nfn ts_triangle(a: vec3<f32>, b: vec3<f32>, c: vec3<f32>) {{\n    for (var k = 0u; k < 3u; k = k + 1u) {{\n        let p = select(select(c, b, k == 1u), a, k == 0u);\n        outp[w] = p.x;\n        outp[w + 1u] = p.y;\n        outp[w + 2u] = p.z;\n        w = w + 3u;\n    }}\n}}\n{WGSL}\n@compute @workgroup_size(1)\nfn main(@builtin(workgroup_id) id: vec3<u32>) {{\n    let e = cfg[id.x * 2u];\n    let x = cfg[id.x * 2u + 1u];\n    w = id.x * 40000u + 1u;\n    var n = 0u;\n    if (ts_setup(e.xyz, e.w, u32(x.x), 64.0f)) {{\n        n = ts_count();\n        ts_run();\n    }}\n    outp[id.x * 40000u] = f32(n);\n}}\n"
        );
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("tess test"), source: wgpu::ShaderSource::Wgsl(src.into()) });
        let pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: None, layout: None, module: &module, entry_point: Some("main"), compilation_options: Default::default(), cache: None });
        let cfg: Vec<f32> = cases.iter().flat_map(|(e, i, m)| [e[0], e[1], e[2], *i, *m as f32, 0.0, 0.0, 0.0]).collect();
        let cfg_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&cfg), usage: wgpu::BufferUsages::STORAGE });
        let size = (cases.len() * 40000 * 4) as u64;
        let out = device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: false });
        let read = device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipe.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: cfg_buf.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: out.as_entire_binding() }],
        });
        let mut enc = device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_compute_pass(&Default::default());
            pass.set_pipeline(&pipe);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(cases.len() as u32, 1, 1);
        }
        enc.copy_buffer_to_buffer(&out, 0, &read, 0, size);
        queue.submit(Some(enc.finish()));
        read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        let data: Vec<f32> = bytemuck::cast_slice(&read.slice(..).get_mapped_range().unwrap()).to_vec();
        for (k, (e, i, m)) in cases.iter().enumerate() {
            let at = k * 40000;
            let gpu_tris = data[at] as usize;
            let reference = TriPattern::new(*e, *i, *m, 64.0).map(|p| p.triangles()).unwrap_or_default();
            assert_eq!(gpu_tris, reference.len(), "case {k}: count");
            for (t, tri) in reference.iter().enumerate() {
                for (c, p) in tri.iter().enumerate() {
                    for (a, &x) in p.iter().enumerate() {
                        let g = data[at + 1 + t * 9 + c * 3 + a];
                        assert!((g - x).abs() <= 1.0 / 65536.0, "case {k} triangle {t} corner {c}: GPU {g} reference {x}");
                    }
                }
            }
        }
    }

    fn slot(name: &str, texture_binding: u32) -> pack::TextureSlot {
        pack::TextureSlot { name: name.into(), dim: TexDim::D2, shadow: false, texture_binding, sampler_binding: texture_binding + 1, kind: 'f' }
    }

    /// A program's layout holds the bindings its modules declare, each in the stages declaring it.
    #[test]
    fn program_layout_declared_bindings() {
        let refl = pack::Reflection {
            blocks: vec![pack::Block { name: "cb0".into(), binding: 1, size: 16, members: vec![], vertex: true, fragment: false }],
            textures: vec![slot("_MainTex", 2), slot("_Mask", 4)],
            ..Default::default()
        };
        let vertex = "@group(0) @binding(0) var<uniform> vivify_frame: vec4<f32>;\n@group(0) @binding(1) var<uniform> cb0: Cb0;";
        // both textures sampled with the first one's sampler (binding 3); binding 5 never declared
        let fragment = "@group(0) @binding(0) var<uniform> vivify_frame: vec4<f32>;\n@group(0) @binding(2) var t0: texture_2d<f32>;\n@group(0) @binding(4) var t1: texture_2d<f32>;\n@group(0) @binding(3) var s0: sampler;";
        let e = program_entries(&refl, vertex, fragment);
        let vis = |b: u32| e.iter().find(|x| x.binding == b).map(|x| x.visibility);
        assert_eq!(vis(0), Some(wgpu::ShaderStages::VERTEX_FRAGMENT));
        assert_eq!(vis(1), Some(wgpu::ShaderStages::VERTEX));
        assert_eq!(vis(2), Some(wgpu::ShaderStages::FRAGMENT));
        assert_eq!(vis(3), Some(wgpu::ShaderStages::FRAGMENT));
        assert_eq!(vis(4), Some(wgpu::ShaderStages::FRAGMENT));
        assert_eq!(vis(5), None);
        assert_eq!(program_entries_full(&refl).len(), 6);
        assert_eq!(program_fits(&refl, &e, vertex, fragment, &wgpu::Limits::default()), Ok(()));
    }

    /// A program over the device's limits is refused: 17 textures in the fragment stage, 17 inter-stage variables.
    #[test]
    fn program_over_the_limits_is_refused() {
        let refl = pack::Reflection { textures: (0..17).map(|k| slot(&format!("_T{k}"), 2 + 2 * k)).collect(), ..Default::default() };
        let mut fragment = String::from("@group(0) @binding(0) var<uniform> vivify_frame: vec4<f32>;\n");
        for k in 0..17 {
            fragment += &format!("@group(0) @binding({}) var t{k}: texture_2d<f32>;\n@group(0) @binding({}) var s{k}: sampler;\n", 2 + 2 * k, 3 + 2 * k);
        }
        let vertex = "@group(0) @binding(0) var<uniform> vivify_frame: vec4<f32>;";
        let e = program_entries(&refl, vertex, &fragment);
        let defaults = wgpu::Limits::default();
        assert_eq!(program_fits(&refl, &e, vertex, &fragment, &defaults), Err("17 sampled textures in the fragment stage, limit 16".to_string()));
        let more = wgpu::Limits { max_sampled_textures_per_shader_stage: 48, max_samplers_per_shader_stage: 48, ..defaults.clone() };
        assert_eq!(program_fits(&refl, &e, vertex, &fragment, &more), Ok(()));
        let none = pack::Reflection::default();
        let fields: Vec<String> = (0..17).map(|k| format!("@location({k}) l{k}: vec4<f32>")).collect();
        let vs = format!("struct VOut {{\n    @builtin(position) pos: vec4<f32>,\n    {},\n}}\n@vertex\nfn main(@location(0) a0: vec4<f32>) -> VOut {{\n    var o: VOut;\n    return o;\n}}\n", fields.join(",\n    "));
        let fs = "@fragment\nfn main(@builtin(position) fc: vec4<f32>) -> @location(0) vec4<f32> {\n    return fc;\n}\n";
        assert_eq!(program_varyings(&vs, fs), Some(17));
        assert_eq!(program_fits(&none, &[], &vs, fs, &defaults), Err("17 inter-stage variables, limit 16".to_string()));
    }

    /// The text count of inter-stage variables agrees with naga's on the translators' shapes.
    #[test]
    fn program_varyings_match_naga() {
        let vs = "struct VOut {\n    @builtin(position) pos: vec4<f32>,\n    @location(0) l0: vec4<f32>,\n    @location(3) @interpolate(linear, sample) l3: vec4<f32>,\n    @location(5) @interpolate(flat) l5: vec4<u32>,\n}\n@vertex\nfn main(@location(0) a0: vec4<f32>, @location(1) a1: vec3<f32>) -> VOut {\n    var o: VOut;\n    o.pos = a0;\n    return o;\n}\n";
        let fs_struct = "struct PIn {\n    @location(0) l0: vec4<f32>,\n    @location(3) @interpolate(linear, sample) l3: vec4<f32>,\n    @builtin(position) fc: vec4<f32>,\n    @builtin(front_facing) ff: bool,\n}\n@fragment\nfn main(i: PIn) -> @location(0) vec4<f32> {\n    return i.l0;\n}\n";
        let fs_params = "@fragment\nfn main(@location(1) uv: vec2<f32>, @location(4) @interpolate(flat) n: u32, @builtin(position) fc: vec4<f32>, @builtin(sample_index) si: u32) -> @location(0) vec4<f32> {\n    return vec4(uv, fc.xy);\n}\n";
        for fs in [fs_struct, fs_params] {
            let naga_count = crate::limits::inter_stage(vs).into_iter().chain(crate::limits::inter_stage(fs)).map(|(_, _, l, b)| l + b).max();
            assert_eq!(program_varyings(vs, fs), naga_count, "{fs}");
        }
        assert_eq!(program_varyings(vs, fs_struct), Some(6));
        assert_eq!(program_varyings(vs, fs_params), Some(6));
    }

    /// A geometry program's draw layout reads the records in the vertex stage; the pre-pass layout holds the blocks,
    /// textures, mesh and writable records; both within WebGPU's default limits.
    #[test]
    fn geometry_prepass_layouts() {
        let g = pack::GeometryT { vertices_per_triangle: 30, vertex_binding: 90, index_binding: 91, out_binding: 92, draw_binding: 93, primitive_vertices: 3, record_words: 1 + 12 + 12 * 44, tess: None, inline: false };
        let refl = pack::Reflection {
            blocks: vec![pack::Block { name: "cb0".into(), binding: 3, size: 16, members: vec![], vertex: true, fragment: true }],
            textures: vec![slot("_Noise", 16)],
            geometry: Some(g),
            ..Default::default()
        };
        let vertex = "@group(0) @binding(0) var<uniform> vivify_frame: vec4<f32>;\n@group(0) @binding(93) var<storage, read> gout: array<u32>;";
        let fragment = "@group(0) @binding(0) var<uniform> vivify_frame: vec4<f32>;\n@group(0) @binding(3) var<uniform> ub3: Ub3;\n@group(0) @binding(16) var tb16: texture_2d<f32>;\n@group(0) @binding(17) var sb17: sampler;";
        let compute = "@group(0) @binding(3) var<uniform> ub3: Ub3;\n@group(0) @binding(16) var tb16: texture_2d<f32>;\n@group(0) @binding(17) var sb17: sampler;\n@group(0) @binding(90) var<storage, read> gvb: array<f32>;\n@group(0) @binding(91) var<storage, read> gib: array<u32>;\n@group(0) @binding(92) var<storage, read_write> gout: array<u32>;";
        let draw = program_entries(&refl, vertex, fragment);
        let vis = |e: &[wgpu::BindGroupLayoutEntry], b: u32| e.iter().find(|x| x.binding == b).map(|x| x.visibility);
        assert_eq!(vis(&draw, 93), Some(wgpu::ShaderStages::VERTEX));
        assert_eq!((vis(&draw, 90), vis(&draw, 91), vis(&draw, 92)), (None, None, None));
        assert_eq!(vis(&draw, 3), Some(wgpu::ShaderStages::FRAGMENT));
        let pre = compute_entries(&refl, compute);
        assert!(pre.iter().all(|e| e.visibility == wgpu::ShaderStages::COMPUTE));
        let mut bindings: Vec<u32> = pre.iter().map(|e| e.binding).collect();
        bindings.sort_unstable();
        assert_eq!(bindings, vec![3, 16, 17, 90, 91, 92]);
        assert!(pre.iter().any(|e| e.binding == 92 && matches!(e.ty, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: false }, .. })));
        let limits = wgpu::Limits::default();
        assert_eq!(crate::limits::exceeded(&[&draw], &limits), None);
        assert_eq!(crate::limits::exceeded(&[&pre], &limits), None);
        // the diagnostic full layout leaves the writable records out (no writable storage in the vertex stage)
        assert!(program_entries_full(&refl).iter().all(|e| e.binding != 92));
    }

    /// A point-input program drawn in the vertex stage: mesh and header read-only in the vertex stage, nothing writable,
    /// no pre-pass layout.
    #[test]
    fn inline_geometry_layout() {
        let g = pack::GeometryT { vertices_per_triangle: 6, vertex_binding: 90, index_binding: 91, out_binding: 92, draw_binding: 93, primitive_vertices: 1, record_words: 1 + 4 + 4 * 8, tess: None, inline: true };
        let refl = pack::Reflection {
            blocks: vec![pack::Block { name: "cb0".into(), binding: 3, size: 16, members: vec![], vertex: true, fragment: true }],
            textures: vec![slot("_MainTex", 16)],
            geometry: Some(g),
            ..Default::default()
        };
        let vertex = "@group(0) @binding(0) var<uniform> vivify_frame: vec4<f32>;\n@group(0) @binding(3) var<uniform> ub3: Ub3;\n@group(0) @binding(16) var tb16: texture_2d<f32>;\n@group(0) @binding(17) var sb17: sampler;\n@group(0) @binding(90) var<storage, read> gvb: array<f32>;\n@group(0) @binding(91) var<storage, read> gib: array<u32>;\n@group(0) @binding(93) var<storage, read> gout: array<u32>;";
        let fragment = "@group(0) @binding(0) var<uniform> vivify_frame: vec4<f32>;\n@group(0) @binding(3) var<uniform> ub3: Ub3;";
        let draw = program_entries(&refl, vertex, fragment);
        let vis = |b: u32| draw.iter().find(|x| x.binding == b).map(|x| x.visibility);
        assert_eq!((vis(90), vis(91), vis(93), vis(92)), (Some(wgpu::ShaderStages::VERTEX), Some(wgpu::ShaderStages::VERTEX), Some(wgpu::ShaderStages::VERTEX), None));
        assert_eq!((vis(16), vis(17), vis(3)), (Some(wgpu::ShaderStages::VERTEX), Some(wgpu::ShaderStages::VERTEX), Some(wgpu::ShaderStages::VERTEX_FRAGMENT)));
        assert!(draw.iter().all(|e| !matches!(e.ty, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: false }, .. })));
        assert_eq!(crate::limits::exceeded(&[&draw], &wgpu::Limits::default()), None);
        assert!(compute_entries(&refl, "").is_empty());
    }

    #[test]
    fn map_saber_ownership_follows_assignments() {
        let mut tables = pack::PackTables { version: pack::VERSION, ..Default::default() };
        tables.prefabs.insert("map-saber".into(), Vec::new());
        let mut pack = Pack::from_vec(pack::PackWriter::default().finish(&tables)).unwrap();
        pack.load_all().unwrap();
        let mut show = VivifyShow::default();
        show.assigns = vec![
            bsr_game::vivify::AssignEvent { time: 2.0, ord: 0, slot: PrefabSlot::SaberA, tracks: Vec::new(), asset: Some("map-saber".into()), single: false, trail: None },
            bsr_game::vivify::AssignEvent { time: 4.0, ord: 1, slot: PrefabSlot::SaberA, tracks: Vec::new(), asset: None, single: true, trail: None },
        ];
        let skins = ObjectSkins::new(&show, &pack, &mut Vec::new()).unwrap();
        assert!(!skins.owns_saber(0, 1.0));
        assert!(skins.owns_saber(0, 2.0), "additive map sabers still take priority over uploaded sabers");
        assert!(!skins.hides_saber(0, 2.0), "an additive assignment retains the default model");
        assert!(!skins.owns_saber(1, 2.0), "each hand is resolved independently");
        assert!(!skins.owns_saber(0, 4.0), "returning to the default permits the uploaded model");
    }

    #[test]
    fn object_skins_rules() {
        let text = r#"{"version":"3.2.0","customData":{"customEvents":[
            {"b":0,"t":"AssignObjectPrefab","d":{"colorNotes":{"track":["a","b"],"asset":"n.prefab"},"saber":{"type":"Both","asset":"missing.prefab"}}},
            {"b":2,"t":"AssignObjectPrefab","d":{"loadMode":"Additive","colorNotes":{"track":"b","asset":null}}}]}}"#;
        let map = bsr_format::beatmap::Beatmap::parse(text.as_bytes(), None, None).unwrap();
        let show = VivifyShow::new(&map, &bsr_format::timing::BpmTimeline::new(&map, 120.0));
        let mut tables = pack::PackTables { version: pack::VERSION, ..Default::default() };
        tables.prefabs.insert("n.prefab".into(), Vec::new());
        let mut p = Pack::from_vec(pack::PackWriter::default().finish(&tables)).unwrap();
        p.load_all().unwrap();
        let s = ObjectSkins::new(&show, &p, &mut Vec::new()).unwrap();
        // the bundle lacks the saber prefab: a null pool, the saber keeps its model
        assert_eq!(s.prefabs, vec!["n.prefab".to_string()]);
        assert_eq!(s.resolve(PrefabSlot::SaberA, std::iter::once(""), 1.0).1, false);
        // track a: {N} hides the note; track b after the Additive null: {N, null} shows both
        assert_eq!(s.resolve(PrefabSlot::ColorNote, ["a"].into_iter(), 0.5), (vec![0], true, 0.0));
        assert_eq!(s.resolve(PrefabSlot::ColorNote, ["b"].into_iter(), 1.5), (vec![0], false, 1.0));
        // a note on both: one instance of the pool, hidden (one track's set has no null)
        assert_eq!(s.resolve(PrefabSlot::ColorNote, ["a", "b"].into_iter(), 1.5), (vec![0], true, 1.0));
        // dots are another dictionary: nothing
        assert_eq!(s.resolve(PrefabSlot::AnyDirectionNote, ["a"].into_iter(), 0.5), (vec![], false, 0.0));
    }

    /// A dropped pipeline's log line: the shader compiler's error codes, not its warnings, paths or wgpu's headings.
    #[test]
    fn device_errors_on_one_line() {
        let fxc = "Validation Error\n\nCaused by:\n  In Device::create_render_pipeline, label = 'vivify X #1'\n    Internal error in ShaderStages(FRAGMENT) shader: FXC D3DCompile error (Unspecified error (0x80004005)): C:\\a\\X(174,24-46): warning X3570: gradient instruction used in a loop\nC:\\a\\X(169,17-28): error X3511: unable to unroll loop, loop does not appear to terminate in a timely manner (289 iterations)\n";
        assert_eq!(one_line(fxc), "Internal error in ShaderStages(FRAGMENT) shader: error X3511: unable to unroll loop, loop does not appear to terminate in a timely manner (289 iterations)");
        assert_eq!(one_line("Validation Error\n\nCaused by:\n  In Device::create_shader_module\n    Shader 'x' parsing error"), "Shader 'x' parsing error");
    }

    #[test]
    fn depth_copy_and_chain_wgsl_validate() {
        for src in [DEPTH_COPY_WGSL, FLIP_WGSL, GAME_COPY_WGSL] {
            let module = naga::front::wgsl::parse_str(src).unwrap_or_else(|e| panic!("{}", e.emit_to_string(src)));
            naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::default()).validate(&module).unwrap_or_else(|e| panic!("{}", e.emit_to_string(src)));
        }
        assert!(FLIP_WGSL.contains("fn vs_copy"));
    }

    /// The game-layer camera's copy: the whole pass into the RenderTexture texel for texel, rows flipped (GPU; skipped
    /// without an adapter).
    #[test]
    fn game_copy_flips_rows() {
        let Ok(gpu) = pollster::block_on(crate::Gpu::with_limits(crate::gpu::instance(), None, crate::gpu::LimitsChoice::SpecDefault)) else {
            eprintln!("no adapter: skipped");
            return;
        };
        let (device, queue) = (&gpu.device, &gpu.queue);
        let (w, h) = (4u32, 3u32);
        // the pass: texel (x, y) = (x, y, 0, 1) x 40 / 255
        let texels: Vec<u8> = (0..h).flat_map(|y| (0..w).flat_map(move |x| [(x * 40) as u8, (y * 40) as u8, 0, 255])).collect();
        let fmt = wgpu::TextureFormat::Rgba8Unorm;
        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST;
        let tex = |label| device.create_texture(&wgpu::TextureDescriptor { label: Some(label), size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: fmt, usage, view_formats: &[] });
        let (src, dst) = (tex("pass"), tex("render texture"));
        queue.write_texture(src.as_image_copy(), &texels, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) }, src.size());
        let (pipeline, bgl) = game_copy_pipeline(device, fmt, false);
        let sv = src.create_view(&Default::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &bgl, entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&sv) }] });
        let dv = dst.create_view(&Default::default());
        let read = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 256 * h as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut enc = device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &dv, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                ..Default::default()
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        }
        enc.copy_texture_to_buffer(dst.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &read, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(256), rows_per_image: Some(h) } }, dst.size());
        queue.submit(Some(enc.finish()));
        read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        let data = read.slice(..).get_mapped_range().unwrap().to_vec();
        for y in 0..h {
            for x in 0..w {
                let b = (y * 256 + x * 4) as usize;
                assert_eq!((data[b], data[b + 1]), ((x * 40) as u8, ((h - 1 - y) * 40) as u8), "texel {x} {y}");
            }
        }
    }

    /// The camera copy into a float stand-in of an SNorm RenderTexture clamps to [-1, 1].
    #[test]
    fn game_copy_clamps_snorm() {
        let Ok(gpu) = pollster::block_on(crate::Gpu::with_limits(crate::gpu::instance(), None, crate::gpu::LimitsChoice::SpecDefault)) else {
            eprintln!("no adapter: skipped");
            return;
        };
        let (device, queue) = (&gpu.device, &gpu.queue);
        let fmt = wgpu::TextureFormat::Rgba16Float;
        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST;
        let tex = |label| device.create_texture(&wgpu::TextureDescriptor { label: Some(label), size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: fmt, usage, view_formats: &[] });
        let (src, dst) = (tex("pass"), tex("render texture"));
        let px: Vec<u16> = [-2.0f32, 0.5, 3.0, 1.0].iter().map(|&v| f16_bits(v)).collect();
        queue.write_texture(src.as_image_copy(), bytemuck::cast_slice(&px), wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(8), rows_per_image: Some(1) }, src.size());
        let (pipeline, bgl) = game_copy_pipeline(device, fmt, true);
        let sv = src.create_view(&Default::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &bgl, entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&sv) }] });
        let dv = dst.create_view(&Default::default());
        let read = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 256, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut enc = device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &dv, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                ..Default::default()
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        }
        enc.copy_texture_to_buffer(dst.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &read, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(256), rows_per_image: Some(1) } }, dst.size());
        queue.submit(Some(enc.finish()));
        read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        let data = read.slice(..).get_mapped_range().unwrap().to_vec();
        let got: Vec<u16> = data[..8].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        assert_eq!(got, [-1.0f32, 0.5, 1.0, 1.0].iter().map(|&v| f16_bits(v)).collect::<Vec<_>>());
    }

    #[test]
    fn light_spans_cover() {
        let inf = f32::INFINITY;
        assert!(spans_cover(&[(0.0, 10.0), (10.0, inf)], 2.0, 30.0));
        assert!(spans_cover(&[(0.0, 5.0), (4.0, 12.0)], 1.0, 12.0));
        assert!(!spans_cover(&[(0.0, 5.0), (6.0, 12.0)], 1.0, 12.0));
        assert!(!spans_cover(&[(3.0, inf)], 2.0, 30.0));
        assert!(spans_cover(&[(-0.5, inf)], 0.0, inf));
        assert!(!spans_cover(&[(f32::NEG_INFINITY, inf)], f32::NEG_INFINITY, inf));
        assert!(!spans_cover(&[], 0.0, 1.0));
    }

    #[test]
    fn depth_texture_samplers() {
        let slot = |name: &str, t: u32| pack::TextureSlot { name: name.into(), dim: TexDim::D2, shadow: false, texture_binding: t, sampler_binding: t + 1, kind: 'f' };
        let refl = pack::Reflection { textures: vec![slot("_MainTex", 16), slot("_CameraDepthTexture", 18)], sampled: vec![(16, 17), (18, 21), (18, 19)], ..Default::default() };
        assert_eq!(depth_samplers(&refl), vec![19, 21]);
        let refl = pack::Reflection { textures: vec![slot("_MainTex", 16)], sampled: vec![(16, 17)], ..Default::default() };
        assert!(depth_samplers(&refl).is_empty());
        assert!(is_depth_texture("_LastCameraDepthTexture") && !is_depth_texture("_CameraDepthNormalsTexture"));
    }

    #[test]
    fn euler_round_trip() {
        for e in [[10.0f32, 20.0, 30.0], [-45.0, 90.0 - 1.0, 5.0], [0.0, -170.0, 60.0]] {
            let back = euler_of(euler(e));
            let q1 = euler(e);
            let q2 = euler(back);
            assert!(q1.dot(q2).abs() > 0.9999, "{e:?} -> {back:?}");
        }
    }

    /// The Trilight probe: a constant gradient is that colour everywhere; ShadeSH9 of the packed terms equals Unity's
    /// projection of its 2 x 2 per face cubemap.
    #[test]
    fn trilight_probe() {
        let (w, y, b, c) = trilight_sh(0.4, 0.4, 0.4);
        assert!((w - 0.4).abs() < 1e-6 && y.abs() < 1e-6 && b.abs() < 1e-6 && c.abs() < 1e-6);
        // ShadeSH9 for normal n: w + y n.y + b n.z^2 + c (n.x^2 - n.y^2)
        let eval = |s: f32, q: f32, g: f32, n: [f32; 3]| {
            let (w, y, b, c) = trilight_sh(s, q, g);
            w + y * n[1] + b * n[2] * n[2] + c * (n[0] * n[0] - n[1] * n[1])
        };
        let (up, side, down) = (eval(1.0, 0.5, 0.0, [0.0, 1.0, 0.0]), eval(1.0, 0.5, 0.0, [1.0, 0.0, 0.0]), eval(1.0, 0.5, 0.0, [0.0, -1.0, 0.0]));
        assert!(up > side && side > down, "{up} {side} {down}");
        // the same irradiance about the vertical axis
        assert!((eval(1.0, 0.5, 0.0, [1.0, 0.0, 0.0]) - eval(1.0, 0.5, 0.0, [0.0, 0.0, 1.0])).abs() < 1e-6);
        // the sphere's mean, c0 + c2 / 3 = the 24 texels' mean (S + G + 4Q) / 6
        let (s, q, g) = (0.9f32, 0.3f32, 0.1f32);
        let mean = (0..2000).map(|k| -1.0 + (k as f32 + 0.5) / 1000.0).map(|yy: f32| eval(s, q, g, [(1.0 - yy * yy).sqrt(), yy, 0.0])).sum::<f32>() / 2000.0;
        assert!((mean - (s + g + 4.0 * q) / 6.0).abs() < 1e-3, "{mean}");
        // Unity's projection texel by texel: 2 x 2 texels per face at (+-0.5, +-0.5), equal weights, with the cosine lobe:
        // E / pi (n) = sum_i L_i / 24 (1 + 2 P1(d_i.n) + 5/4 P2(d_i.n))
        let mut texels: Vec<([f32; 3], f32)> = Vec::new();
        for (axis, sign) in [(0usize, 1.0f32), (0, -1.0), (1, 1.0), (1, -1.0), (2, 1.0), (2, -1.0)] {
            let colour = match (axis, sign > 0.0) {
                (1, true) => s,
                (1, false) => g,
                _ => q,
            };
            for (u, v) in [(-0.5f32, -0.5f32), (-0.5, 0.5), (0.5, -0.5), (0.5, 0.5)] {
                let mut d = [0.0f32; 3];
                d[axis] = sign;
                d[(axis + 1) % 3] = u;
                d[(axis + 2) % 3] = v;
                let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                texels.push(([d[0] / l, d[1] / l, d[2] / l], colour));
            }
        }
        for n in [[0.0f32, 1.0, 0.0], [0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.48, 0.6, 0.64], [-0.36, -0.48, 0.8]] {
            let e: f32 = texels
                .iter()
                .map(|(d, c)| {
                    let x = d[0] * n[0] + d[1] * n[1] + d[2] * n[2];
                    c / 24.0 * (1.0 + 2.0 * x + 1.25 * (1.5 * x * x - 0.5))
                })
                .sum();
            assert!((eval(s, q, g, n) - e).abs() < 1e-5, "{n:?}: {} vs {e}", eval(s, q, g, n));
        }
    }

    /// The first-use samples: the load's time first, dense after it, every spawn and the frame after it, nothing past
    /// the end, the times before it apart.
    #[test]
    fn first_use_sampling() {
        let (f, b) = first_use_samples(10.0, 200.0, &[5.0, 12.3, 150.2, 400.0]);
        assert_eq!(f[0], 10.0);
        assert!(f.windows(2).all(|w| w[0] < w[1]), "sorted, distinct");
        assert!(f.contains(&10.25) && f.contains(&12.0) && f.contains(&70.0) && f.contains(&73.0));
        assert!(f.contains(&12.3) && f.contains(&12.35) && f.contains(&150.2) && f.iter().any(|&t| (t - 150.25).abs() < 1e-4));
        assert!(f.iter().all(|&t| (10.0..=200.0).contains(&t)), "{f:?}");
        assert_eq!(b, vec![0.0, 3.0, 5.0, 6.0, 9.0]);
        // a load at the end of the show: its own time still sampled
        let (f, b) = first_use_samples(300.0, 210.0, &[]);
        assert_eq!(f, vec![300.0]);
        assert_eq!(b.len(), 100);
        const { assert!(BEFORE_START > 1.0e5) };
        // past 2^26 s an f32 no longer advances by 3 s: the counted steps still end
        let (f, _) = first_use_samples(7.0e7, 7.0e7 + 300.0, &[]);
        assert!(f.len() < 200, "{}", f.len());
    }

    /// A probe face's pixel sees the direction the cube addressing (WebGPU's, D3D's) maps to that face and texel.
    #[test]
    fn cube_faces_follow_the_cube_addressing() {
        let n = 8;
        for face in 0..6 {
            let inv = cube_face_view(face, Vec3::new(3.0, -2.0, 7.0)).inverse();
            for row in 0..n {
                for col in 0..n {
                    let (x, y) = ((col as f32 + 0.5) / n as f32 * 2.0 - 1.0, 1.0 - (row as f32 + 0.5) / n as f32 * 2.0);
                    // the view's direction through the pixel (left-handed camera: x right, y up, z forward)
                    let d = inv.transform_vector3(Vec3::new(x, y, 1.0));
                    let a = d.abs();
                    let (f, sc, tc, ma) = if a.x >= a.y && a.x >= a.z {
                        if d.x > 0.0 { (0, -d.z, -d.y, a.x) } else { (1, d.z, -d.y, a.x) }
                    } else if a.y >= a.z {
                        if d.y > 0.0 { (2, d.x, d.z, a.y) } else { (3, d.x, -d.z, a.y) }
                    } else if d.z > 0.0 {
                        (4, d.x, -d.y, a.z)
                    } else {
                        (5, -d.x, -d.y, a.z)
                    };
                    let (s, t) = ((sc / ma + 1.0) * 0.5, (tc / ma + 1.0) * 0.5);
                    assert_eq!(f, face, "face {face} pixel {col},{row}: {d}");
                    assert!((s - (col as f32 + 0.5) / n as f32).abs() < 1e-5 && (t - (row as f32 + 0.5) / n as f32).abs() < 1e-5, "face {face} pixel {col},{row}: s {s} t {t}");
                }
            }
        }
    }

    #[test]
    fn probe_choice() {
        let b = |k: usize, c: f32, h: f32, imp: i64| (k, Vec3::splat(c - h), Vec3::splat(c + h), imp, 8.0 * h * h * h);
        let live = [b(0, 0.0, 250.0, 32767), b(1, 0.0, 50.0, 32767), b(2, 100.0, 20.0, 1)];
        assert_eq!(pick_probe(Vec3::ZERO, &live), Some(1), "nested, equal importance: the inner box");
        assert_eq!(pick_probe(Vec3::splat(100.0), &live), Some(0), "the higher importance wins over a smaller box");
        assert_eq!(pick_probe(Vec3::splat(240.0), &live), Some(0));
        assert_eq!(pick_probe(Vec3::splat(300.0), &live), None, "outside every box: the default reflection");
        assert_eq!(pick_probe(Vec3::splat(100.0), &[b(2, 100.0, 20.0, 1)]), Some(2));
    }

    #[test]
    fn arena_upload_ranges() {
        let mut d = vec![(4096, 4352), (0, 256), (300_000, 300_256), (256, 512), (20_000, 20_256)];
        assert_eq!(merged_ranges(&mut d, 16 << 10), vec![(0, 20_256), (300_000, 300_256)]);
        let mut d = vec![(0, 256), (0, 256)];
        assert_eq!(merged_ranges(&mut d, 0), vec![(0, 256)]);
        assert!(merged_ranges(&mut [], 16).is_empty());
    }
}
