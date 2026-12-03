// Custom/BloomPrePassLine: the screen-space quad a TubeBloomPrePassLight draws into the bloom pre-pass, built by the
// FillMeshData compute kernel; here in the vertex stage of an instanced draw, one instance per light in the game's
// BloomPrePassLight HashSet order (the R11G11B10 light buffer rounds every blend, so the order matters).
// The endpoints are clipped in homogeneous space against x = ±w, y = ±w, far and near (both outside: no quad); the quad
// is screen linear (z = 0), its ends pushed out by 1/64 of the buffer width. collisionEndAlpha = _endAlpha
// (InputData.length is never set). The fog has no per-material window. Add lines blend One One, Max lines BlendOp Max
// (Add first).

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    // the view-space position of the (clipped) endpoint: the fog distance
    @location(0) view_pos: vec3<f32>,
    // screen-linear like the game's quad: (u·q, v, q) (projective across a taper) and the linearized vertex rgb
    @location(1) @interpolate(linear) uvq: vec3<f32>,
    @location(2) @interpolate(linear) rgb: vec3<f32>,
    @location(3) @interpolate(linear) taper: f32,
    @location(4) @interpolate(flat) tube: u32,
};

// UnityCG's polynomial GammaToLinearSpace: the BloomPrePassLine vertex stage linearizes the raw C# mesh colors
fn line_gamma_to_linear(c: vec3<f32>) -> vec3<f32> {
    return c * (c * (c * 0.305306017 + 0.682171106) + 0.0125228781);
}

// FillMeshData's encode: the exact sRGB curve for every value (also above 1)
fn srgb_encode(x: f32) -> f32 {
    if x <= 0.0031308 {
        return max(x * 12.92, 0.0);
    }
    return 1.055 * pow(x, 1.0 / 2.4) - 0.055;
}

const QUAD_END: array<f32, 6> = array<f32, 6>(0.0, 0.0, 1.0, 1.0, 0.0, 1.0);
const QUAD_SIDE: array<f32, 6> = array<f32, 6>(-1.0, 1.0, -1.0, -1.0, 1.0, 1.0);

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @builtin(instance_index) tube: u32) -> VsOut {
    let ts = tube_static[tube];
    let td = tube_dyn[tube];
    var o: VsOut;
    o.tube = tube;
    let end = QUAD_END[vi];
    let side = QUAD_SIDE[vi];
    // InputData.calculatedLength = calculatedCollisionLength (the current _length: a reflection bounce's remaining budget)
    let len = tube_clipped(td, tube_length_now(ts, td));
    let center = ts.geom.y;
    let p_from = vec3(0.0, -len * center * td.mults.y, 0.0);
    let p_to = vec3(0.0, len * (1.0 - center) * td.mults.y, 0.0);
    var pa = (td.world * vec4(p_from, 1.0)).xyz;
    var pb = (td.world * vec4(p_to, 1.0)).xyz;
    var ca = frame.view_proj * vec4(pa, 1.0);
    var cb = frame.view_proj * vec4(pb, 1.0);
    var culled = !tube_part_on(td, 1u);
    // the kernel's planes in order: x >= −w, x <= w, y >= −w, y <= w, far, near (reversed Z: z >= 0 far, z <= w near)
    for (var k = 0; k < 6; k++) {
        var da: f32;
        var db: f32;
        switch k {
            case 0: { da = ca.x + ca.w; db = cb.x + cb.w; }
            case 1: { da = ca.w - ca.x; db = cb.w - cb.x; }
            case 2: { da = ca.y + ca.w; db = cb.y + cb.w; }
            case 3: { da = ca.w - ca.y; db = cb.w - cb.y; }
            case 4: { da = ca.z; db = cb.z; }
            default: { da = ca.w - ca.z + 0.0001; db = cb.w - cb.z + 0.0001; }
        }
        let a_in = da >= 0.0;
        let b_in = db >= 0.0;
        if !a_in && !b_in {
            culled = true;
        } else if a_in != b_in {
            let t = da / (da - db);
            let c = mix(ca, cb, t);
            let p = mix(pa, pb, t);
            if a_in {
                cb = c;
                pb = p;
            } else {
                ca = c;
                pa = p;
            }
        }
    }
    if culled {
        o.clip = vec4(2.0, 2.0, 2.0, 1.0);
        return o;
    }
    var clip = mix(ca, cb, end);
    let fog_point = mix(pa, pb, end);
    o.view_pos = (frame.view * vec4(fog_point, 1.0)).xyz;
    // the pixel-space direction from the clipped endpoints (one perpendicular for all four vertices)
    let res = frame.screen.xy;
    let s_from = (ca.xy / ca.w) * 0.5 * res;
    let s_to = (cb.xy / cb.w) * 0.5 * res;
    let dvec = s_to - s_from;
    let l = length(dvec);
    let dir = select(vec2(1.0, 0.0), dvec / l, l > 0.0);
    let perp = vec2(-dir.y, dir.x);
    let width_mul = mix(ts.line_a.z, ts.line_a.w, end);
    var offset = perp * (side * frame.misc.w * width_mul * ts.line_b.y);
    offset += dir * ((end * 2.0 - 1.0) * res.x / 64.0);
    clip = vec4(clip.xy + (offset / (0.5 * res)) * clip.w, 0.0, clip.w);
    o.clip = clip;
    o.uvq = vec3((side * 0.5 + 0.5) * width_mul, end, width_mul);
    // the end taper carries _multiplyLengthByAlphaMultiplier; a bounce's start alpha is its previous segment's
    // collisionEndAlpha
    let start_alpha = select(ts.line_a.x, td.coll.w, tube_coll_flag(td, 4u));
    let taper = select(start_alpha, ts.line_a.y * td.mults.x, end > 0.5);
    o.rgb = line_gamma_to_linear(taper * (td.color.rgb + vec3(ts.line_b.z)));
    o.taper = taper;
    return o;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    let ts = tube_static[i.tube];
    let td = tube_dyn[i.tube];
    let gi = srgb_encode(max(td.color.a * td.ovr.z, 0.0));
    let b = i.taper * gi;
    // BloomPrePassRendererSO enables the bloom fog before RenderAllLights: the lines fog
    var vis = 1.0;
    if fog_enabled() {
        let t = max(dot(i.view_pos, i.view_pos) / max(b, 1.0) - frame.fog.y, 0.0);
        vis = 1.0 / (1.0 + t * frame.fog.x);
    }
    let lm = textureSample(line_mask, probe_samp, vec2(i.uvq.x / i.uvq.z, i.uvq.y));
    let r = b * b * vis * lm.a;
    return vec4(i.rgb * lm.rgb * r, r);
}
