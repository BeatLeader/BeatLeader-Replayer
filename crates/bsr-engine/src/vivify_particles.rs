//! Vivify's particle geometry on the GPU: the frame's bsr-particles records are uploaded as they are and a compute pass
//! expands them into the pack's vertex layout (world space) and indices as ParticleSystemRenderer builds them. The CPU
//! only sorts (m_SortMode By Distance: far to near) and copies the records.
//!
//! Custom vertex streams: the streams other than Position / Normal / Tangent / Color are packed in order into TEXCOORD0..
//! four floats each, a stream running on into the next TEXCOORD, unfilled components (0, 0, 0, 1). StableRandom /
//! VaryingRandom take per-particle stand-ins; UV3 / UV4, rotation speeds, Custom1 / 2, Noise* and MeshIndex stay 0.
//!
//! Trails (mode 6): camera-facing strips, two vertices per point half its width to either side of the path.

use std::collections::HashMap;

use glam::Vec3;
use wgpu::util::DeviceExt;

const WGSL: &str = r#"
struct Params { right: vec4<f32>, up: vec4<f32>, fwd: vec4<f32>, eye: vec4<f32>, counts: vec4<u32> };
// a = (record offset, stride, count, mode), b = (align, vertex offset, index offset, mesh vertex offset),
// c = (mesh vertices | trail points, mesh index offset, mesh indices, -), d = (tiles x, y, pivot x, y),
// e = (min size, max size, length scale, velocity scale),
// f = (streams 0-3, streams 4-7 (a byte each), 1 + stream count (0: the default layout), the stream data's vec4 in a record)
struct Slot { a: vec4<u32>, b: vec4<u32>, c: vec4<u32>, d: vec4<f32>, e: vec4<f32>, f: vec4<u32> };
@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> slots: array<Slot>;
@group(0) @binding(2) var<storage, read> recs: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> mesh_v: array<f32>;
@group(0) @binding(4) var<storage, read> mesh_i: array<u32>;
@group(0) @binding(5) var<storage, read_write> out_v: array<f32>;
@group(0) @binding(6) var<storage, read_write> out_i: array<u32>;

fn vertex_count(s: Slot) -> u32 {
    if (s.a.w == 4u) { return s.a.z * s.c.x; }
    if (s.a.w == 6u) { return s.a.z * s.c.x * 2u; }
    return s.a.z * 4u;
}
fn index_count(s: Slot) -> u32 {
    if (s.a.w == 4u) { return s.a.z * s.c.z; }
    if (s.a.w == 6u) { return s.a.z * (s.c.x - 1u) * 6u; }
    return s.a.z * 6u;
}

fn normalize_or_zero(v: vec3<f32>) -> vec3<f32> {
    let r = 1.0 / length(v);
    if (r > 0.0 && r < 3.0e38) { return v * r; }
    return vec3<f32>(0.0);
}

fn rec(s: Slot, k: u32, j: u32) -> vec4<f32> { return recs[s.a.x + k * s.a.y + j]; }

fn unpack_color(bits: f32) -> vec4<f32> {
    let packed = bitcast<u32>(bits);
    return vec4<f32>(f32(packed & 0xffu), f32((packed >> 8u) & 0xffu), f32((packed >> 16u) & 0xffu), f32(packed >> 24u)) / 255.0;
}

// the vertex's TEXCOORD0-7
var<private> tex: array<f32, 32>;

fn tex_default(uv: vec2<f32>) {
    for (var k = 0u; k < 8u; k = k + 1u) {
        tex[4u * k] = 0.0; tex[4u * k + 1u] = 0.0; tex[4u * k + 2u] = 0.0; tex[4u * k + 3u] = 1.0;
    }
    tex[0] = uv.x;
    tex[1] = uv.y;
}

// the tile of texture-sheet frame `f` (0 = the top-left tile, row-major; Unity uv from the bottom): (x, y, w, h)
fn tile_of(s: Slot, f: f32) -> vec4<f32> {
    let tiles = s.d.xy;
    if (f < 0.0) { return vec4<f32>(0.0, 0.0, 1.0, 1.0); }
    let row = floor(f / tiles.x);
    let col = f - row * tiles.x;
    return vec4<f32>(col / tiles.x, 1.0 - (row + 1.0) / tiles.y, 1.0 / tiles.x, 1.0 / tiles.y);
}

// custom vertex streams: every stream after Position / Normal / Tangent / Color packed into `tex` in order. `uv` / `uv2`:
// the corner's coordinates in this frame's tile and the next frame's
fn tex_streams(s: Slot, k: u32, center: vec3<f32>, uv: vec2<f32>, uv2: vec2<f32>, vid: f32) {
    tex_default(vec2<f32>(0.0, 0.0));
    let x = s.f.w;
    let e = rec(s, k, x);
    let f = rec(s, k, x + 1u);
    let g = rec(s, k, x + 2u);
    let h = rec(s, k, x + 3u);
    var at = 0u;
    for (var i = 0u; i + 1u < s.f.z; i = i + 1u) {
        let id = (select(s.f.x, s.f.y, i >= 4u) >> (8u * (i % 4u))) & 0xffu;
        var v = vec4<f32>(0.0);
        var n = 1u;
        switch (id) {
            case 4u: { v = vec4<f32>(uv, 0.0, 0.0); n = 2u; }
            case 5u: { v = vec4<f32>(uv2, 0.0, 0.0); n = 2u; }
            case 6u, 7u: { n = 2u; }
            case 8u: { v.x = fract(h.w); }
            case 9u: { v.x = h.w; }
            case 10u: { v = vec4<f32>(center, 0.0); n = 3u; }
            case 11u: { v.x = vid; }
            case 12u: { v.x = g.x; }
            case 13u: { v = vec4<f32>(g.xy, 0.0, 0.0); n = 2u; }
            case 14u: { v = vec4<f32>(g.xyz, 0.0); n = 3u; }
            case 15u: { v.x = h.z; }
            case 16u: { v = vec4<f32>(h.xyz, 0.0); n = 3u; }
            case 18u: { n = 3u; }
            case 19u: { v = vec4<f32>(e.xyz, 0.0); n = 3u; }
            case 20u: { v.x = length(e.xyz); }
            case 21u: { v.x = e.w; }
            case 22u: { v.x = g.w; }
            case 23u, 27u: { v.x = f.x; }
            case 24u, 28u: { v = vec4<f32>(f.xy, 0.0, 0.0); n = 2u; }
            case 25u, 29u: { v = vec4<f32>(f.xyz, 0.0); n = 3u; }
            case 26u, 30u: { v = f; n = 4u; }
            case 32u, 36u, 40u, 43u: { n = 2u; }
            case 33u, 37u, 41u, 44u: { n = 3u; }
            case 34u, 38u: { n = 4u; }
            // Position, Normal, Tangent, Color: their own attributes
            case 0u, 1u, 2u, 3u: { n = 0u; }
            default: { }
        }
        for (var c = 0u; c < n; c = c + 1u) {
            if (at < 32u) { tex[at] = v[c]; }
            at = at + 1u;
        }
    }
}

fn put(g: u32, p: vec3<f32>, n: vec3<f32>, color: vec4<f32>) {
    let o = g * 46u;
    out_v[o] = p.x; out_v[o + 1u] = p.y; out_v[o + 2u] = p.z;
    out_v[o + 3u] = n.x; out_v[o + 4u] = n.y; out_v[o + 5u] = n.z;
    out_v[o + 6u] = P.right.x; out_v[o + 7u] = P.right.y; out_v[o + 8u] = P.right.z; out_v[o + 9u] = 1.0;
    out_v[o + 10u] = color.x; out_v[o + 11u] = color.y; out_v[o + 12u] = color.z; out_v[o + 13u] = color.w;
    for (var k = 0u; k < 32u; k = k + 1u) {
        out_v[o + 14u + k] = tex[k];
    }
}

@compute @workgroup_size(64)
fn vertices(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) nw: vec3<u32>) {
    let g = id.x + id.y * nw.x * 64u;
    if (g >= P.counts.y) { return; }
    var si = 0u;
    for (; si < P.counts.x; si = si + 1u) {
        let s = slots[si];
        if (g >= s.b.y && g < s.b.y + vertex_count(s)) { break; }
    }
    if (si >= P.counts.x) { return; }
    let s = slots[si];
    let local = g - s.b.y;
    let mode = s.a.w;
    let align = s.b.x;
    let right = P.right.xyz;
    let up = P.up.xyz;
    let fwd = P.fwd.xyz;
    let eye = P.eye.xyz;
    if (mode == 6u) {
        // a trail: point j's two vertices, half its width to either side of the path (across the path's direction
        // there and the view direction)
        let np = s.c.x;
        let k = local / (np * 2u);
        let j = (local % (np * 2u)) / 2u;
        let side = local % 2u;
        let pw = rec(s, k, 2u * j);
        let cu = rec(s, k, 2u * j + 1u);
        let newer = rec(s, k, 2u * select(j - 1u, j, j == 0u)).xyz;
        let older = rec(s, k, 2u * min(j + 1u, np - 1u)).xyz;
        let to_cam = eye - pw.xyz;
        // (Unity's left-handed world: this order puts side 0 so that the segments' triangles turn clockwise on screen,
        // Unity's front faces)
        let across = normalize_or_zero(cross(to_cam, newer - older));
        let half = 0.5 * pw.w;
        tex_default(vec2<f32>(cu.y, f32(side)));
        put(g, pw.xyz + across * select(-half, half, side == 1u), -fwd, unpack_color(cu.x));
        return;
    }
    let per = select(4u, s.c.x, mode == 4u);
    let k = local / per;
    let corner = local % per;
    let a = rec(s, k, 0u);
    let b = rec(s, k, 1u);
    var c = vec4<f32>(0.0);
    var d = vec4<f32>(0.0);
    let drawn = select(s.a.y, s.f.w, s.f.z > 0u);
    if (drawn > 2u) { c = rec(s, k, 2u); d = rec(s, k, 3u); }
    let center = a.xyz;
    let color = unpack_color(a.w);
    // the texture sheet tile, and the next frame's (UV2)
    let tile = tile_of(s, b.w);
    let tile2 = tile_of(s, select(-1.0, (b.w + 1.0) % (s.d.x * s.d.y), b.w >= 0.0));
    if (mode == 4u) {
        let mo = (s.b.w + corner) * 8u;
        let m3 = mat3x3<f32>(b.xyz, c.xyz, d.xyz);
        let lp = m3 * vec3<f32>(mesh_v[mo], mesh_v[mo + 1u], mesh_v[mo + 2u]);
        let ln = normalize_or_zero(m3 * vec3<f32>(mesh_v[mo + 3u], mesh_v[mo + 4u], mesh_v[mo + 5u]));
        let mu = vec2<f32>(mesh_v[mo + 6u], mesh_v[mo + 7u]);
        let uv = tile.xy + mu * tile.zw;
        if (s.f.z > 0u) {
            tex_streams(s, k, center, uv, tile2.xy + mu * tile2.zw, f32(corner));
        } else {
            tex_default(uv);
        }
        if (align == 0u || align == 3u) {
            put(g, center + right * lp.x + up * lp.y + fwd * lp.z, right * ln.x + up * ln.y + fwd * ln.z, color);
        } else {
            put(g, center + lp, ln, color);
        }
        return;
    }
    let uvs = array<vec2<f32>, 4>(vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0));
    let u = uvs[corner].x;
    let v = uvs[corner].y;
    if (s.f.z > 0u) {
        tex_streams(s, k, center, tile.xy + uvs[corner] * tile.zw, tile2.xy + uvs[corner] * tile2.zw, f32(corner));
    } else {
        tex_default(tile.xy + uvs[corner] * tile.zw);
    }
    let sx = b.x;
    let sy = b.y;
    let cr = cos(b.z);
    let sr = sin(b.z);
    let px = -s.d.z;
    let py = -s.d.w;
    let depth = max(dot(center - eye, fwd), 1e-3);
    // the view's width at the particle's depth (Vivify 15: an orthographic side view's is its width, eye.w its half)
    let pxw = select(2.0 * depth / P.eye.w, 2.0 * P.eye.w, P.counts.w == 1u);
    var p: vec3<f32>;
    if (mode == 0u && align == 0u) {
        // View billboard: the rolled corner in view space, the size clamped to the min / max particle size x the far
        // plane's width at its depth
        var sp = max(sy, s.e.x * pxw);
        if (s.e.y > 0.0) { sp = min(sp, s.e.y * pxw); }
        var ratio = 1.0;
        if (sy != 0.0 && sx != 0.0) { ratio = sx / sy; }
        let lx = (u - 0.5 + px) * ratio;
        let ly = v - 0.5 + py;
        p = center + right * ((lx * cr + ly * sr) * sp) + up * ((-lx * sr + ly * cr) * sp);
    } else {
        var r = vec3<f32>(1.0, 0.0, 0.0);
        var q = vec3<f32>(0.0, 1.0, 0.0);
        var w = sx;
        var h = sy;
        var ox = 0.0;
        if (mode == 2u) {
            q = vec3<f32>(0.0, 0.0, 1.0);
        } else if (mode == 3u) {
            let t = eye - center;
            let l = max(sqrt(t.x * t.x + t.z * t.z), 1e-6);
            r = vec3<f32>(-t.z / l, 0.0, t.x / l);
        } else if (mode == 1u) {
            let vv = c.xyz;
            let speed = length(vv);
            var dir = up;
            if (speed > 1e-6) { dir = vv / max(speed, 1e-12); }
            let to_cam = normalize_or_zero(eye - center);
            r = normalize_or_zero(cross(to_cam, dir));
            q = dir;
            h = sy * s.e.z + speed * s.e.w;
            ox = -0.5 * h + 0.5 * sy;
        } else if (align == 1u) {
            r = c.xyz;
            q = d.xyz;
        } else {
            let f = normalize_or_zero(eye - center);
            r = normalize_or_zero(cross(f, up));
            q = cross(r, f);
        }
        if (mode == 0u && s.e.y > 0.0) {
            let max_w = s.e.y * pxw;
            if (h > max_w) { w = w * max_w / h; h = max_w; }
        }
        var lx = (u - 0.5 + px) * w;
        var ly = (v - 0.5 + py) * h + ox;
        if (mode != 1u) {
            let rx = lx * cr + ly * sr;
            let ry = -lx * sr + ly * cr;
            lx = rx;
            ly = ry;
        }
        p = center + r * lx + q * ly;
    }
    put(g, p, -fwd, color);
}

@compute @workgroup_size(64)
fn indices(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) nw: vec3<u32>) {
    let g = id.x + id.y * nw.x * 64u;
    if (g >= P.counts.z) { return; }
    var si = 0u;
    for (; si < P.counts.x; si = si + 1u) {
        let s = slots[si];
        if (g >= s.b.z && g < s.b.z + index_count(s)) { break; }
    }
    if (si >= P.counts.x) { return; }
    let s = slots[si];
    let local = g - s.b.z;
    if (s.a.w == 4u) {
        let k = local / s.c.z;
        out_i[g] = s.b.y + k * s.c.x + mesh_i[s.c.y + local % s.c.z];
    } else if (s.a.w == 6u) {
        // a trail's segment j: points j (vertices 2j, 2j + 1) and j + 1, clockwise as the camera sees it
        let per = (s.c.x - 1u) * 6u;
        let k = local / per;
        let r = local % per;
        let quad = array<u32, 6>(0u, 1u, 3u, 0u, 3u, 2u);
        out_i[g] = s.b.y + k * s.c.x * 2u + (r / 6u) * 2u + quad[r % 6u];
    } else {
        // clockwise as the camera sees the quad (Unity's front faces)
        let quad = array<u32, 6>(0u, 2u, 1u, 0u, 3u, 2u);
        out_i[g] = s.b.y + (local / 6u) * 4u + quad[local % 6u];
    }
}
"#;

/// A Mesh-mode particle mesh in the expander's tables: (first vertex, vertices, first index, indices).
pub(crate) type MeshRange = (u32, u32, u32, u32);

/// One system's draw this frame: (first index, index count) in [`ParticleExpander::indices`].
pub(crate) type DrawRange = (u32, u32);

pub(crate) struct ParticleExpander {
    vertices_pipeline: wgpu::ComputePipeline,
    indices_pipeline: wgpu::ComputePipeline,
    bgl: wgpu::BindGroupLayout,
    params: wgpu::Buffer,
    slots: Option<wgpu::Buffer>,
    recs: Option<wgpu::Buffer>,
    mesh_v: Option<wgpu::Buffer>,
    mesh_i: Option<wgpu::Buffer>,
    /// the expanded geometry (the pack's vertex layout; u32 indices), read by the particle draws
    pub vertices: Option<wgpu::Buffer>,
    pub indices: Option<wgpu::Buffer>,
    group: Option<wgpu::BindGroup>,
    meshes: HashMap<usize, MeshRange>,
    mesh_v_cpu: Vec<f32>,
    mesh_i_cpu: Vec<u32>,
    mesh_dirty: bool,
    slots_cpu: Vec<[u32; 24]>,
    /// per slot: its records sorted by distance (again for a side view's camera)
    slot_sort: Vec<bool>,
    recs_cpu: Vec<[f32; 4]>,
    pub vertex_count: u32,
    pub index_count: u32,
}

/// A slot's custom vertex streams (`f.xyz`): the streams that go to TEXCOORDs (at most 8) a byte each in two words, and
/// 1 + their count (0: no custom streams, the default layout).
fn stream_words(streams: Option<&[u8]>) -> [u32; 3] {
    let Some(streams) = streams else { return [0; 3] };
    let mut w = [0u32; 3];
    for &id in streams.iter().filter(|&&id| id > 3).take(8) {
        let n = w[2];
        w[(n / 4) as usize] |= (id as u32) << (8 * (n % 4));
        w[2] += 1;
    }
    w[2] += 1;
    w
}

/// `buf` made again (power-of-two size, COPY_DST) when smaller than `need`; true when it was.
pub(crate) fn grow(device: &wgpu::Device, buf: &mut Option<wgpu::Buffer>, need: u64, usage: wgpu::BufferUsages, label: &str) -> bool {
    if buf.as_ref().is_none_or(|b| b.size() < need) {
        *buf = Some(device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: need.next_power_of_two().max(256), usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }));
        return true;
    }
    false
}

impl ParticleExpander {
    pub fn new(device: &wgpu::Device) -> ParticleExpander {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("vivify particles"), source: wgpu::ShaderSource::Wgsl(WGSL.into()) });
        let storage = |binding, read_only| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only }, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vivify particles"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                storage(1, true),
                storage(2, true),
                storage(3, true),
                storage(4, true),
                storage(5, false),
                storage(6, false),
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("vivify particles"), bind_group_layouts: &[Some(&bgl)], ..Default::default() });
        // one label per entry point: async_pipelines.rs finds a primed compile by its label
        let pipe = |entry: &str| {
            let label = format!("vivify particles {entry}");
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some(&label), layout: Some(&layout), module: &module, entry_point: Some(entry), compilation_options: Default::default(), cache: None })
        };
        ParticleExpander {
            vertices_pipeline: pipe("vertices"),
            indices_pipeline: pipe("indices"),
            bgl,
            params: device.create_buffer(&wgpu::BufferDescriptor { label: Some("vivify particles params"), size: 80, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }),
            slots: None,
            recs: None,
            mesh_v: None,
            mesh_i: None,
            vertices: None,
            indices: None,
            group: None,
            meshes: HashMap::new(),
            mesh_v_cpu: Vec::new(),
            mesh_i_cpu: Vec::new(),
            mesh_dirty: true,
            slots_cpu: Vec::new(),
            slot_sort: Vec::new(),
            recs_cpu: Vec::new(),
            vertex_count: 0,
            index_count: 0,
        }
    }

    /// A Mesh-mode mesh (the pack's vertex layout, the submesh's indices), registered once under `key`.
    pub fn mesh(&mut self, key: usize, vertices: impl FnOnce() -> (Vec<f32>, Vec<u32>)) -> MeshRange {
        if let Some(r) = self.meshes.get(&key) {
            return *r;
        }
        let (v, i) = vertices();
        let r = ((self.mesh_v_cpu.len() / 8) as u32, (v.len() / 46) as u32, self.mesh_i_cpu.len() as u32, i.len() as u32);
        for x in v.chunks_exact(46) {
            self.mesh_v_cpu.extend_from_slice(&[x[0], x[1], x[2], x[3], x[4], x[5], x[14], x[15]]);
        }
        self.mesh_i_cpu.extend_from_slice(&i);
        self.mesh_dirty = true;
        self.meshes.insert(key, r);
        r
    }

    pub fn begin(&mut self) {
        self.slots_cpu.clear();
        self.slot_sort.clear();
        self.recs_cpu.clear();
        self.vertex_count = 0;
        self.index_count = 0;
    }

    /// Diagnostic (bsr-shot --vivify-digest): a hash of the frame's records and systems, and the vertex / index counts.
    pub fn digest(&self) -> (u64, u32, u32) {
        use std::hash::Hasher;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        h.write(bytemuck::cast_slice(&self.slots_cpu));
        h.write(bytemuck::cast_slice(&self.recs_cpu));
        (h.finish(), self.vertex_count, self.index_count)
    }

    /// One system's records (`count` particles of `stride` vec4s from vec4 `first` of `recs`), far to near from `eye`
    /// when `sort`; `data_at`: where the records' vertex-stream data starts. Returns the draw's index range.
    #[allow(clippy::too_many_arguments)]
    pub fn push(&mut self, recs: &[[f32; 4]], first: u32, count: u32, stride: u32, r: &bsr_particles::RenderInfo, mesh: Option<MeshRange>, sort: bool, eye: Vec3, data_at: Option<u32>) -> DrawRange {
        let mode = r.mode as u32;
        let (per_v, per_i) = match (mode, mesh) {
            (4, Some(m)) => (m.1, m.3),
            (4, None) => return (self.index_count, 0),
            _ => (4, 6),
        };
        let rec_off = self.recs_cpu.len() as u32;
        let rec = |k: u32| -> &[[f32; 4]] {
            let s = (first + k * stride) as usize;
            recs.get(s..s + stride as usize).unwrap_or(&[])
        };
        if sort {
            let mut order: Vec<u32> = (0..count).collect();
            let d = |k: u32| rec(k).first().map_or(0.0, |a| (Vec3::new(a[0], a[1], a[2]) - eye).length_squared());
            order.sort_by(|&x, &y| d(y).total_cmp(&d(x)));
            for k in order {
                self.recs_cpu.extend_from_slice(rec(k));
            }
        } else {
            let s = first as usize;
            self.recs_cpu.extend_from_slice(recs.get(s..s + (count * stride) as usize).unwrap_or(&[]));
        }
        let (v_off, i_off) = (self.vertex_count, self.index_count);
        let m = mesh.unwrap_or((0, 0, 0, 0));
        let f = |x: f32| x.to_bits();
        let [lo, hi, n] = stream_words(data_at.and(r.custom_streams.as_deref()));
        self.slots_cpu.push([
            rec_off,
            stride,
            count,
            mode,
            r.align as u32,
            v_off,
            i_off,
            m.0,
            m.1,
            m.2,
            m.3,
            0,
            f(r.tiles[0].max(1) as f32),
            f(r.tiles[1].max(1) as f32),
            f(r.pivot[0]),
            f(r.pivot[1]),
            f(r.min_size),
            f(r.max_size),
            f(r.length_scale),
            f(r.velocity_scale),
            lo,
            hi,
            n,
            if n > 0 { data_at.unwrap_or(stride) } else { 0 },
        ]);
        self.slot_sort.push(sort);
        self.vertex_count += count * per_v;
        self.index_count += count * per_i;
        (i_off, count * per_i)
    }

    /// One system's trails (`count` records of TRAIL_STRIDE vec4s from vec4 `first` of `recs`). Returns the draw's index
    /// range.
    pub fn push_trails(&mut self, recs: &[[f32; 4]], first: u32, count: u32) -> DrawRange {
        let points = bsr_particles::trail::TRAIL_POINTS as u32;
        let stride = bsr_particles::trail::TRAIL_STRIDE;
        let rec_off = self.recs_cpu.len() as u32;
        let s = first as usize;
        self.recs_cpu.extend_from_slice(recs.get(s..s + (count * stride) as usize).unwrap_or(&[]));
        let (v_off, i_off) = (self.vertex_count, self.index_count);
        let mut slot = [0u32; 24];
        slot[..8].copy_from_slice(&[rec_off, stride, count, 6, 0, v_off, i_off, 0]);
        slot[8] = points;
        slot[12] = 1f32.to_bits();
        slot[13] = 1f32.to_bits();
        self.slots_cpu.push(slot);
        self.slot_sort.push(false);
        self.vertex_count += count * points * 2;
        self.index_count += count * (points - 1) * 6;
        (i_off, count * (points - 1) * 6)
    }

    /// Uploads the frame's records and expands them (its own submission, before the frame's).
    pub fn run(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, right: Vec3, up: Vec3, fwd: Vec3, eye: Vec3, focal_x: f32) {
        self.dispatch(device, queue, None, right, up, fwd, eye, focal_x, false);
    }

    /// The frame's records expanded again into the same buffers for an orthographic side view's camera (`half_x`: its
    /// half width): called between the main pass's submission and the view's, so each reads geometry facing its camera.
    pub fn run_view(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, right: Vec3, up: Vec3, fwd: Vec3, eye: Vec3, half_x: f32) {
        if self.index_count == 0 {
            return;
        }
        let sorted = self.slot_sort.iter().any(|&s| s);
        let recs = sorted.then(|| {
            let mut recs = self.recs_cpu.clone();
            for (s, _) in self.slots_cpu.iter().zip(&self.slot_sort).filter(|(_, &on)| on) {
                let (off, stride, count) = (s[0] as usize, s[1] as usize, s[2] as usize);
                let Some(src) = self.recs_cpu.get(off..off + stride * count) else { continue };
                let d = |k: usize| src.get(k * stride).map_or(0.0, |a| (Vec3::new(a[0], a[1], a[2]) - eye).length_squared());
                let mut order: Vec<usize> = (0..count).collect();
                order.sort_by(|&x, &y| d(y).total_cmp(&d(x)));
                for (j, k) in order.into_iter().enumerate() {
                    recs[off + j * stride..off + (j + 1) * stride].copy_from_slice(&src[k * stride..(k + 1) * stride]);
                }
            }
            recs
        });
        self.dispatch(device, queue, recs, right, up, fwd, eye, half_x, true);
    }

    #[allow(clippy::too_many_arguments)]
    fn dispatch(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, recs_view: Option<Vec<[f32; 4]>>, right: Vec3, up: Vec3, fwd: Vec3, eye: Vec3, w: f32, ortho: bool) {
        if self.index_count == 0 {
            return;
        }
        let mut changed = false;
        if self.mesh_dirty {
            let v = if self.mesh_v_cpu.is_empty() { vec![0.0f32; 8] } else { self.mesh_v_cpu.clone() };
            let i = if self.mesh_i_cpu.is_empty() { vec![0u32; 4] } else { self.mesh_i_cpu.clone() };
            self.mesh_v = Some(device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("vivify particle meshes"), contents: bytemuck::cast_slice(&v), usage: wgpu::BufferUsages::STORAGE }));
            self.mesh_i = Some(device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("vivify particle mesh indices"), contents: bytemuck::cast_slice(&i), usage: wgpu::BufferUsages::STORAGE }));
            self.mesh_dirty = false;
            changed = true;
        }
        let slots: &[u8] = bytemuck::cast_slice(&self.slots_cpu);
        let recs: &[u8] = bytemuck::cast_slice(recs_view.as_deref().unwrap_or(&self.recs_cpu));
        changed |= grow(device, &mut self.slots, slots.len() as u64, wgpu::BufferUsages::STORAGE, "vivify particle systems");
        changed |= grow(device, &mut self.recs, (recs.len() as u64).max(16), wgpu::BufferUsages::STORAGE, "vivify particle records");
        changed |= grow(device, &mut self.vertices, self.vertex_count as u64 * 184, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::VERTEX, "vivify particle vertices");
        changed |= grow(device, &mut self.indices, self.index_count as u64 * 4, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::INDEX, "vivify particle indices");
        if changed || self.group.is_none() {
            fn b(binding: u32, buf: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
                wgpu::BindGroupEntry { binding, resource: buf.as_entire_binding() }
            }
            self.group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("vivify particles"),
                layout: &self.bgl,
                entries: &[
                    b(0, &self.params),
                    b(1, self.slots.as_ref().unwrap()),
                    b(2, self.recs.as_ref().unwrap()),
                    b(3, self.mesh_v.as_ref().unwrap()),
                    b(4, self.mesh_i.as_ref().unwrap()),
                    b(5, self.vertices.as_ref().unwrap()),
                    b(6, self.indices.as_ref().unwrap()),
                ],
            }));
        }
        let mut params = [0u32; 20];
        let fl = |v: Vec3, w: f32| [v.x.to_bits(), v.y.to_bits(), v.z.to_bits(), w.to_bits()];
        params[0..4].copy_from_slice(&fl(right, 0.0));
        params[4..8].copy_from_slice(&fl(up, 0.0));
        params[8..12].copy_from_slice(&fl(fwd, 0.0));
        params[12..16].copy_from_slice(&fl(eye, w));
        params[16..20].copy_from_slice(&[self.slots_cpu.len() as u32, self.vertex_count, self.index_count, ortho as u32]);
        queue.write_buffer(&self.params, 0, bytemuck::cast_slice(&params));
        queue.write_buffer(self.slots.as_ref().unwrap(), 0, slots);
        if !recs.is_empty() {
            queue.write_buffer(self.recs.as_ref().unwrap(), 0, recs);
        }
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("vivify particles") });
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("vivify particles"), timestamp_writes: None });
            pass.set_bind_group(0, self.group.as_ref().unwrap(), &[]);
            for (pipeline, n) in [(&self.vertices_pipeline, self.vertex_count), (&self.indices_pipeline, self.index_count)] {
                // 64 per workgroup, rows of at most 65535 workgroups
                let groups = n.div_ceil(64);
                let (x, y) = if groups > 65535 { (65535, groups.div_ceil(65535)) } else { (groups, 1) };
                pass.set_pipeline(pipeline);
                pass.dispatch_workgroups(x, y, 1);
            }
        }
        queue.submit(Some(enc.finish()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expander_wgsl_validates() {
        let module = naga::front::wgsl::parse_str(WGSL).unwrap_or_else(|e| panic!("{}", e.emit_to_string(WGSL)));
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all()).validate(&module).unwrap_or_else(|e| panic!("{}", e.emit_to_string(WGSL)));
    }

    /// A slot's custom streams: the TEXCOORD ones a byte each, then 1 + their count (0: the default layout).
    #[test]
    fn stream_words_pack_texcoord_streams() {
        assert_eq!(stream_words(Some(&[0, 10, 12, 24, 19])), [10 | 12 << 8 | 24 << 16 | 19 << 24, 0, 5]);
        assert_eq!(stream_words(Some(&[0, 1, 3, 4, 10, 19, 23, 20])), [4 | 10 << 8 | 19 << 16 | 23 << 24, 20, 6]);
        assert_eq!(stream_words(Some(&[0, 3])), [0, 0, 1]);
        assert_eq!(stream_words(None), [0, 0, 0]);
    }
}
