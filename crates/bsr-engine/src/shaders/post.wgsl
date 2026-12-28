// The game's bloom chains as fullscreen passes: Hidden/PostProcessing/Bloom as PyramidBloomRendererSO drives it, and
// Hidden/MainEffect.
//  - the fog chain (BloomPrePassHDBloomTextureEffect / LD for the mirror): Downsample4, UpsampleTent or UpsampleBox,
//    the final pass 13 = tent + auto exposure + ACES;
//  - the screen bloom (PyramidBloomMainEffectSO): Prefilter13 into the 928-wide level 0, Downsample13, UpsampleTent;
//  - the MainEffect composite.
// Every bloom target is RGB111110Float, which D3D11 stores rounding toward zero; each pass output is quantized the same
// way here (rz11), so the target holds the game's texels whatever the backend's own conversion does.

struct Pass {
    texel: vec4<f32>,    // 1/source size (xy), 1/target size (zw)
    a: vec4<f32>,        // _SampleScale, _CombineSrc, _CombineDst, _AlphaWeights
    b: vec4<f32>,        // _AutoExposureLimit, LEGACY_AUTOEXPOSURE, _BloomBlendFactor, _BaseColorBoost
    c: vec4<f32>,        // _BaseColorBoostThreshold, _GlobalRandomValue, blue noise params xy
    d: vec4<f32>,        // screen px (MainEffect), the alpha kept (1: a Vivify Blit chain reads it), 0
};
@group(0) @binding(0) var<uniform> p: Pass;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var bloom: texture_2d<f32>;
@group(0) @binding(3) var global_intensity: texture_2d<f32>;
@group(0) @binding(4) var samp: sampler;
@group(0) @binding(5) var noise: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    let q = vec2(f32((vi << 1u) & 2u), f32(vi & 2u));
    var o: VsOut;
    o.pos = vec4(q * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2(q.x, 1.0 - q.y);
    return o;
}

// RGB111110Float with D3D11's round-toward-zero conversion
fn rz11(c: vec3<f32>) -> vec3<f32> {
    let v = clamp(c, vec3(0.0), vec3(65024.0));
    var e = floor(log2(max(v, vec3(5.9604645e-8))));
    // log2 next to an exact power of two can land on the wrong side: snap so that 2^e <= v < 2^(e+1)
    e -= 1.0 - step(exp2(e), v);
    e += step(exp2(e + 1.0), v);
    e = max(e, vec3(-14.0));
    let ulp = exp2(e - vec3(6.0, 6.0, 5.0));
    return floor(v / ulp) * ulp;
}

fn tap(uv: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(src, samp, uv, 0.0);
}

// DownsampleBox13Tap
fn down13(uv: vec2<f32>, t: vec2<f32>) -> vec4<f32> {
    let a = tap(uv + t * vec2(-1.0, -1.0));
    let b = tap(uv + t * vec2(0.0, -1.0));
    let c = tap(uv + t * vec2(1.0, -1.0));
    let d = tap(uv + t * vec2(-0.5, -0.5));
    let e = tap(uv + t * vec2(0.5, -0.5));
    let f = tap(uv + t * vec2(-1.0, 0.0));
    let g = tap(uv);
    let h = tap(uv + t * vec2(1.0, 0.0));
    let i = tap(uv + t * vec2(-0.5, 0.5));
    let j = tap(uv + t * vec2(0.5, 0.5));
    let k = tap(uv + t * vec2(-1.0, 1.0));
    let l = tap(uv + t * vec2(0.0, 1.0));
    let m = tap(uv + t * vec2(1.0, 1.0));
    var o = (d + e + i + j) * 0.125;
    o += (a + b + g + f) * 0.03125;
    o += (b + c + h + g) * 0.03125;
    o += (f + g + l + k) * 0.03125;
    o += (g + h + m + l) * 0.03125;
    return o;
}

// UpsampleTent: 9 taps at ±_SampleScale texels
fn tent(uv: vec2<f32>) -> vec4<f32> {
    let d = p.texel.xyxy * vec4(1.0, 1.0, -1.0, 0.0) * p.a.x;
    var s = tap(uv - d.xy);
    s += tap(uv - d.wy) * 2.0;
    s += tap(uv - d.zy);
    s += tap(uv + d.zw) * 2.0;
    s += tap(uv) * 4.0;
    s += tap(uv + d.xw) * 2.0;
    s += tap(uv + d.zy);
    s += tap(uv + d.wy) * 2.0;
    s += tap(uv + d.xy);
    return s * 0.0625;
}

// Downsample4 (pass 3, the fog chain's prefilter and downsample)
fn down4(uv: vec2<f32>) -> vec4<f32> {
    let t = p.texel.xy;
    var o = tap(uv + t * vec2(-1.0, -1.0));
    o += tap(uv + t * vec2(1.0, -1.0));
    o += tap(uv + t * vec2(-1.0, 1.0));
    o += tap(uv + t * vec2(1.0, 1.0));
    return vec4(rz11(o.rgb * 0.25), 1.0);
}

@fragment
fn fs_down4(i: VsOut) -> @location(0) vec4<f32> {
    return down4(i.uv);
}

// Downsample13 (pass 2, the screen chain)
@fragment
fn fs_down13(i: VsOut) -> @location(0) vec4<f32> {
    return vec4(rz11(down13(i.uv, p.texel.xy).rgb), 1.0);
}

// Prefilter13 (pass 0): the 13-tap RGBA average, then rgb × saturate(_AlphaWeights · a)
@fragment
fn fs_prefilter13(i: VsOut) -> @location(0) vec4<f32> {
    let o = down13(i.uv, p.texel.xy);
    return vec4(rz11(o.rgb * clamp(p.a.w * o.a, 0.0, 1.0)), 1.0);
}

// UpsampleTent (pass 5)
fn up_tent(uv: vec2<f32>) -> vec4<f32> {
    let c = tent(uv) * p.a.z + textureSampleLevel(bloom, samp, uv, 0.0) * p.a.y;
    return vec4(rz11(c.rgb), 1.0);
}

@fragment
fn fs_up_tent(i: VsOut) -> @location(0) vec4<f32> {
    return up_tent(i.uv);
}

// UpsampleBox (pass 6, the mirror's LD effect): 4 taps at ±0.5·_SampleScale texels
fn up_box(uv: vec2<f32>) -> vec4<f32> {
    let b = p.texel.xyxy * vec4(-1.0, -1.0, 1.0, 1.0) * (0.5 * p.a.x);
    let bx = (tap(uv + b.xy) + tap(uv + b.zy) + tap(uv + b.xw) + tap(uv + b.zw)) * 0.25;
    let c = bx * p.a.z + textureSampleLevel(bloom, samp, uv, 0.0) * p.a.y;
    return vec4(rz11(c.rgb), 1.0);
}

@fragment
fn fs_up_box(i: VsOut) -> @location(0) vec4<f32> {
    return up_box(i.uv);
}

// The small levels of a chain as compute dispatches, one per level in one compute pass: the entries above at the texel
// centre (the rasterizer's uv; exact at the fog chains' power-of-two sizes), stored as rgba16float, which holds every
// rz11 value exactly.
@group(0) @binding(6) var level: texture_storage_2d<rgba16float, write>;

fn texel_uv(g: vec2<u32>) -> vec2<f32> {
    return (vec2<f32>(g) + 0.5) * p.texel.zw;
}

@compute @workgroup_size(8, 8)
fn cs_down4(@builtin(global_invocation_id) g: vec3<u32>) {
    if any(g.xy >= textureDimensions(level)) {
        return;
    }
    textureStore(level, g.xy, down4(texel_uv(g.xy)));
}

@compute @workgroup_size(8, 8)
fn cs_up_tent(@builtin(global_invocation_id) g: vec3<u32>) {
    if any(g.xy >= textureDimensions(level)) {
        return;
    }
    textureStore(level, g.xy, up_tent(texel_uv(g.xy)));
}

@compute @workgroup_size(8, 8)
fn cs_up_box(@builtin(global_invocation_id) g: vec3<u32>) {
    if any(g.xy >= textureDimensions(level)) {
        return;
    }
    textureStore(level, g.xy, up_box(texel_uv(g.xy)));
}

// UpsampleTentAndACESToneMappingGlobalIntensity (pass 13): auto exposure from the smallest down mip's luminance, then
// ACES
@fragment
fn fs_up_final(i: VsOut) -> @location(0) vec4<f32> {
    var c = tent(i.uv) * p.a.z + textureSampleLevel(bloom, samp, i.uv, 0.0) * p.a.y;
    let lum = dot(textureSampleLevel(global_intensity, samp, vec2(0.5, 0.5), 0.0).rgb, vec3(0.3, 0.59, 0.11));
    let cap = select(0.004 * p.b.x, lum * p.b.x, p.b.y > 0.5);
    let e = min(cap, 0.1 / sqrt(max(lum, 1e-6)));
    return vec4(rz11(aces(c.rgb * e)), 1.0);
}

fn aces(x: vec3<f32>) -> vec3<f32> {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3(0.0), vec3(1.0));
}

// Hidden/MainEffect pass 0: the scene (8-bit sRGB, already in [0, 1]) + the local self-glow from the bloom-mask alpha,
// saturated, + the screen bloom + the BlueNoise dither. No tone mapping. Its alpha is the scene's (the bloom mask), what a
// Vivify Blit after the MainEffect reads (p.d.z = 1); 1 into the canvas.
@fragment
fn fs_composite(i: VsOut) -> @location(0) vec4<f32> {
    return vec4(composite_color(i), select(1.0, tap(i.uv).a, p.d.z > 0.5));
}

// The composite's colour (Cinema's weight pass computes it again).
fn composite_color(i: VsOut) -> vec3<f32> {
    let t = p.texel.xy;
    let scene = tap(i.uv);
    // the game's taps at (−0.5, 0.5), (0.5, 0.5), (0, −0.5) texels in Unity's uv (v up): v flips here
    let a_sum = scene.a + tap(i.uv + t * vec2(-0.5, -0.5)).a + tap(i.uv + t * vec2(0.5, -0.5)).a + tap(i.uv + t * vec2(0.0, 0.5)).a;
    let a_avg = 0.25 * a_sum;
    let local_glow = a_avg * a_avg * p.b.w - p.c.x;
    let bl = textureSampleLevel(bloom, samp, i.uv, 0.0).rgb;
    // the noise lookup in Unity's screen uv (rows from the bottom), Point + Repeat
    let uv_u = vec2(i.uv.x, 1.0 - i.uv.y);
    let nuv = (uv_u + vec2(0.1, 0.2)) * p.c.zw + vec2(p.c.y);
    let dims = vec2<i32>(textureDimensions(noise));
    let ti = vec2<i32>(floor(nuv * vec2<f32>(dims)));
    // the repeat wrap; its size is a power of two
    let n = textureLoad(noise, ti & (dims - 1), 0).r;
    let dither = (n - 0.5) * (1.0 / 255.0);
    return clamp(scene.rgb + vec3(local_glow), vec3(0.0), vec3(1.0)) + bl * p.b.z + vec3(dither);
}

// NoPostProcessMainEffectSO (the Bloom off): the frame is the scene as drawn: no local glow, no screen bloom, no dither.
// Its alpha is kept for a Vivify Blit chain (p.d.z = 1), as the composite's.
@fragment
fn fs_no_post(i: VsOut) -> @location(0) vec4<f32> {
    let s = textureLoad(src, vec2<i32>(i.pos.xy), 0);
    return vec4(s.rgb, select(1.0, s.a, p.d.z > 0.5));
}
