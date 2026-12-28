pub(super) const WGSL: &str = r#"
struct Params { right: vec4<f32>, up: vec4<f32>, fwd: vec4<f32>, eye: vec4<f32>, counts: vec4<u32> };
// a = (record offset, stride, count, mode), b = (align, vertex offset, index offset, mesh vertex offset),
// c = (mesh vertices | trail points, mesh index offset, mesh indices, sprite rects' first float in mesh_v),
// d = (tiles x (sprite mode: -sprite count), y, pivot x, y),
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

fn frame_count(s: Slot) -> f32 {
    if (s.d.x < 0.0) { return -s.d.x; }
    return s.d.x * s.d.y;
}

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
    if (tiles.x < 0.0) {
        let o = s.c.w + 4u * min(u32(f), u32(-tiles.x) - 1u);
        return vec4<f32>(mesh_v[o], mesh_v[o + 1u], mesh_v[o + 2u] - mesh_v[o], mesh_v[o + 3u] - mesh_v[o + 1u]);
    }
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
    let tile2 = tile_of(s, select(-1.0, (b.w + 1.0) % frame_count(s), b.w >= 0.0));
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
    // the view's width at the particle's depth (an orthographic side view's is its width, eye.w its half)
    let pxw = select(2.0 * dot(center - eye, fwd) / P.eye.w, 2.0 * P.eye.w, P.counts.w == 1u);
    // Unity: the larger side within min / max particle size x pxw, both sides scaled; no max clamp behind the eye
    let big = max(max(sx, sy), 1e-6);
    var fit = select(0.0, max(big, s.e.x * pxw), s.e.x * pxw >= 0.0);
    if (s.e.y * pxw >= 0.0) { fit = min(fit, s.e.y * pxw); }
    let fs = fit / big;
    var p: vec3<f32>;
    if (mode == 0u && align == 0u) {
        let lx = (u - 0.5 + px) * sx * fs;
        let ly = (v - 0.5 + py) * sy * fs;
        p = center + right * (lx * cr + ly * sr) + up * (-lx * sr + ly * cr);
    } else if (mode == 1u) {
        // Stretched (legacy helper): u from the particle (0) back to it - S (1), v across in the view plane, no pivot
        let vv = c.xyz;
        let v2 = dot(vv, vv);
        let st = vv * (sy * s.e.z * select(0.0, inverseSqrt(v2), v2 > 1e-30) + s.e.w);
        let n = cross(st, center - eye);
        let nx = dot(n, right);
        let ny = dot(n, up);
        let n2 = nx * nx + ny * ny;
        let side = select(vec3<f32>(0.0), (right * nx + up * ny) * inverseSqrt(n2), n2 > 1e-30);
        p = center - st * u + side * ((v - 0.5) * sx * fs);
    } else {
        var r = vec3<f32>(1.0, 0.0, 0.0);
        var q = vec3<f32>(0.0, 1.0, 0.0);
        let w = sx * fs;
        let h = sy * fs;
        if (mode == 2u) {
            q = vec3<f32>(0.0, 0.0, 1.0);
        } else if (mode == 3u) {
            let t = eye - center;
            let l = max(sqrt(t.x * t.x + t.z * t.z), 1e-6);
            r = vec3<f32>(-t.z / l, 0.0, t.x / l);
        } else if (align == 1u || align == 2u) {
            r = c.xyz;
            q = d.xyz;
        } else {
            let f = normalize_or_zero(eye - center);
            r = normalize_or_zero(cross(f, up));
            q = cross(r, f);
        }
        let lx = (u - 0.5 + px) * w;
        let ly = (v - 0.5 + py) * h;
        p = center + r * (lx * cr + ly * sr) + q * (-lx * sr + ly * cr);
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
