// The sabers' fake glows (BasicSaberModel FakeGlow0 / FakeGlow1, Parametric3SliceSpriteController + SaberFakeGlow.mat).
// Shown only with the main effect off, so the variant drawn is the one without MAIN_EFFECT_ENABLED (and no fog code).
// The mesh (Parametric3SliceSpriteController.CreateMesh: 8 vertices, 6 triangles) is generated from the vertex index,
// turned toward the object-space camera about its local y axis. The fragment multiplies the angle term in twice, as
// the game's program does.
// Instance: model = the saber pose × the FakeGlow's local TRS, p[0] = _Color (saber color × _tintColor (1, 1, 1,
// 0.5019608), rgb linearized, a raw), p[1] = _SizeParams (width·_widthMultiplier, length, center,
// width·2·_widthMultiplier), p[2] = (_AlphaStart, _AlphaEnd, _StartWidth, _EndWidth).

const CAP_UV_SIZE = 0.22;
const WHITE_BOOST_MULTIPLIER = 1.0;
const BLOOM_MULTIPLIER = 1.0;

@group(1) @binding(25) var saber_glow_tex: texture_2d<f32>;
@group(1) @binding(26) var saber_glow_samp: sampler;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(1) uvq: vec3<f32>,
    @location(2) alpha_w: f32,
    @location(3) angle: f32,
    @location(4) @interpolate(flat) inst: u32,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VsOut {
    let inst = instances[ii];
    var index = array<u32, 18>(0u, 2u, 1u, 1u, 2u, 3u, 2u, 4u, 3u, 3u, 4u, 5u, 4u, 6u, 5u, 5u, 6u, 7u);
    var pos = array<vec2<f32>, 8>(vec2(-1.0, 0.0), vec2(1.0, 0.0), vec2(-1.0, 0.0), vec2(1.0, 0.0), vec2(-1.0, 1.0), vec2(1.0, 1.0), vec2(-1.0, 1.0), vec2(1.0, 1.0));
    var uvs = array<vec2<f32>, 8>(vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 0.25), vec2(1.0, 0.25), vec2(0.0, 0.75), vec2(1.0, 0.75), vec2(0.0, 1.0), vec2(1.0, 1.0));
    let k = index[vi % 18u];
    let p = pos[k];
    let uv = uvs[k];
    let sp = inst.p[1];
    let ap = inst.p[2];
    let sw = ap.z;
    let ew = ap.w;
    var w: f32;
    if uv.y > 0.9 {
        w = max(mix(sw, ew, 1.3333), 0.01 * ew);
    } else if uv.y > 0.5 {
        w = ew;
    } else if uv.y > 0.1 {
        w = sw;
    } else {
        w = max(mix(ew, sw, 1.3333), 0.01 * sw);
    }
    let off = sp.x * p.x * w;
    // unity_WorldToObject · _WorldSpaceCameraPos (the cofactor rows over the determinant)
    let m = inst.model;
    let a = m[0].xyz;
    let b = m[1].xyz;
    let c = m[2].xyz;
    let rel = to_camera(m[3].xyz);
    let det = dot(a, cross(b, c));
    let cam = vec3(dot(cross(b, c), rel), dot(cross(c, a), rel), dot(cross(a, b), rel)) / det;
    let xz_len = length(cam.xz);
    let d = select(vec2(1.0, 0.0), cam.xz / xz_len, xz_len > 1e-6);
    let cap = abs(uv.y - 0.5) >= 0.49;
    let ly = (p.y - sp.z) * sp.y + select(0.0, (p.y - 0.5) * sp.w, cap);
    let wp = m * vec4(-d.y * off, ly, d.x * off, 1.0);
    var o: VsOut;
    o.clip = frame.view_proj * wp;
    o.uvq = vec3(uv.x * w, uv.y + select(sign(uv.y - 0.5) * (0.25 - CAP_UV_SIZE), 0.0, cap), w);
    o.alpha_w = select(ap.x, ap.y, 0.5 - sp.z < ly);
    let cam_len = length(vec3(cam.x, cam.z, cam.y - ly));
    let t = clamp((select(0.0, dot(cam.xz / cam_len, d), cam_len > 1e-6) - 0.05) * 2.22222233, 0.0, 1.0);
    o.angle = t * t * (3.0 - 2.0 * t);
    o.inst = ii;
    return o;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    let inst = instances[i.inst];
    let g = globals();
    let ta = textureSample(saber_glow_tex, saber_glow_samp, vec2(i.uvq.x / i.uvq.z, i.uvq.y)).a;
    let a = (ta * ta * i.angle) * (i.alpha_w * i.alpha_w * i.alpha_w * inst.p[0].a * i.angle);
    let wb0 = a * a * WHITE_BOOST_MULTIPLIER;
    let wb = wb0 * wb0 * g.base_color_boost - g.base_color_boost_threshold;
    return vec4(clamp(inst.p[0].rgb * a + vec3(wb), vec3(0.0), vec3(1.0)), a * BLOOM_MULTIPLIER);
}
