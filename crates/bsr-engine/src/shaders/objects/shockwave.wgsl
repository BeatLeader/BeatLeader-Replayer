// The note-cut shockwave ring: ShockwaveEffect's particle drawn with the "Shockwave" material, Custom/ScreenDisplacementHD
// with CLIP_LOW_ALPHA DEPTH_AWARE_DISTORTION VIEW_ANGLE_AFFECTS_DISTORTION and the global DEPTH_TEXTURE_ENABLED (no fog
// code: ENABLE_FOG is off). A HorizontalBillboard quad, side = size·√½. Instance p[0] = (centre, side), p[1] = (rotation
// radians, the vertex color alpha through the 8-bit gradient).
// With the depth texture only the scene BEHIND the ring bends, at texel-centre snapped positions; without it the shift is
// plain, with no aspect term. The game's grab uv runs bottom-up (an RT), so its +y displacement is −y here.

// "Shockwave" material
const DISPLACEMENT_STRENGTH = 350.0;
const DISPLACEMENT_ALPHA_MUL = 1.0;
const VIEW_ANGLE_DISTORTION = 1.5;
const TINT_COLOR = vec4<f32>(1.0, 1.0, 1.0, 1.0);
const ADD_COLOR = vec4<f32>(0.0, 0.0, 0.0, 0.0);

// DistortionWave: 256² RGB24, linear, one level, Bilinear, Repeat
@group(1) @binding(23) var distortion_tex: texture_2d<f32>;
@group(1) @binding(24) var distortion_samp: sampler;
// _GrabTexture1 (the frame before queue 3003, the wall cores' grab) and its bilinear clamp sampler
@group(2) @binding(0) var grab_tex: texture_2d<f32>;
@group(2) @binding(1) var grab_samp: sampler;
// _CameraDepthTexture (this frame's soft-depth pass: frame.soft.x = 1)
@group(0) @binding(17) var scene_depth: texture_depth_2d;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) world: vec3<f32>,
    @location(2) @interpolate(flat) inst: u32,
    // the displacement joins the homogeneous screen position before the divide
    @location(3) clip_w: f32,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VsOut {
    let inst = instances[ii];
    // clockwise seen from +Y (Unity's front faces: the ring is culled from below)
    var corners = array<vec2<f32>, 6>(vec2(-0.5, -0.5), vec2(0.5, 0.5), vec2(0.5, -0.5), vec2(-0.5, -0.5), vec2(-0.5, 0.5), vec2(0.5, 0.5));
    let c = corners[vi % 6u];
    let side = inst.p[0].w;
    let q = c * side;
    let cr = cos(inst.p[1].x);
    let sr = sin(inst.p[1].x);
    // Quaternion.Euler(0, rot, 0) · (qx, 0, qz), left-handed
    let wp = inst.p[0].xyz + vec3(q.x * cr + q.y * sr, 0.0, -q.x * sr + q.y * cr);
    var o: VsOut;
    o.uv = c + 0.5;
    o.world = wp;
    o.inst = ii;
    o.clip = frame.view_proj * vec4(wp, 1.0);
    o.clip_w = o.clip.w;
    return o;
}

// The ring's eye depth as the game reconstructs it (UNITY_Z_0_FAR_FROM_CLIPSPACE, reversed Z): clip.z comes from the
// float32 projection, whose m22 rounds to −1.0000009537 at 0.01 / 20000, so the game's ring depth is 0.9537·eye − 0.0098.
fn ring_depth(eye: f32) -> f32 {
    let n = frame.proj.z;
    let f = frame.proj.w;
    let m22 = (f + n) / (n - f);
    let m23 = (2.0 * n * f) / (n - f);
    let a = 0.5 * (1.0 + m22);
    let b = -0.5 * m23;
    return max(f * (1.0 - b / n) + (-f * a / n) * eye, 0.0);
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    let inst = instances[i.inst];
    let k = inst.p[1].y * TINT_COLOR.a;
    if k - 0.01 < 0.0 {
        discard;
    }
    // VIEW_ANGLE_AFFECTS_DISTORTION with N = +Y
    let v = normalize(from_camera(i.world));
    let va = clamp(sqrt(abs(v.y)) * VIEW_ANGLE_DISTORTION, 0.0, 1.0);
    var d = (textureSample(distortion_tex, distortion_samp, i.uv).xy - 0.5) * (DISPLACEMENT_STRENGTH * 0.001) * k * va;
    let res = frame.screen.xy;
    let base = i.clip.xy * frame.screen.zw;
    var p2: vec2<f32>;
    if frame.soft.x > 0.5 {
        d.y *= res.x / res.y;
        let dd = vec2(d.x, -d.y) / i.clip_w;
        let p = (floor((base + dd) * res) + 0.5) / res;
        let zd = textureLoad(scene_depth, vec2<i32>(clamp(p * res, vec2(0.0), res - 1.0)), 0);
        let scene_eye = frame.soft.z / max(zd - frame.soft.y, 1e-30);
        let w = clamp(scene_eye - ring_depth(i.clip_w), 0.0, 1.0);
        p2 = (floor((base + dd * w) * res) + 0.5) / res;
    } else {
        p2 = base + vec2(d.x, -d.y) / i.clip_w;
    }
    let displaced = textureSampleLevel(grab_tex, grab_samp, p2, 0.0) * TINT_COLOR + ADD_COLOR;
    let center = textureSampleLevel(grab_tex, grab_samp, base, 0.0);
    let o = (k * 1.01 - 0.01) * (displaced - center) + center;
    return vec4(o.rgb, o.a * DISPLACEMENT_ALPHA_MUL);
}
