// Cinema / BeatSaberTheater's video screen:
//  - fs_screen: Theater's VideoShader on the picture (its colour chain and vignette), Blend OneMinusDstColor One in the
//    linear frame, alpha 0 (no bloom mask), ZWrite On.
//  - fs_body: ScreenManager's black OpaqueNeonLight body behind the screen: it hides the environment and writes no
//    bloom mask.
// Vertices: the screen's CurvedSurface in its local space, uv as Unity's (v up).

struct Screen {
    // clip from the screen's local space
    mvp: mat4x4<f32>,
    // vignette: elliptical (1) / rectangular (0), radius, softness; k (the colour's linear scale)
    vig: vec4<f32>,
    // colorCorrection: exposure, 1 / gamma, contrast, brightness - 1
    cc0: vec4<f32>,
    // saturation, cos(hue), sin(hue)
    cc1: vec4<f32>,
    // world from the mesh's local space (fs_body's fog distance)
    model: mat4x4<f32>,
};
@group(0) @binding(0) var<uniform> u: Screen;
// fs_screen: the video's frame or its still, sRGB
@group(1) @binding(1) var video: texture_2d<f32>;
@group(1) @binding(2) var video_sampler: sampler;
// fs_body: the bloom pre-pass's fog buffer
@group(1) @binding(3) var fog_buffer: texture_2d<f32>;
@group(1) @binding(4) var fog_sampler: sampler;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) local: vec3<f32>,
};

@vertex
fn vs_main(@location(0) p: vec3<f32>, @location(1) uv: vec2<f32>) -> VsOut {
    var o: VsOut;
    o.clip = u.mvp * vec4(p, 1.0);
    o.uv = uv;
    o.local = p;
    return o;
}

// saturate(x / s) as the shader's division (s 0: a step; 0 / 0 -> 0)
fn ramp(x: f32, s: f32) -> f32 {
    if s <= 0.0 {
        return select(0.0, 1.0, x > 0.0);
    }
    return clamp(x / s, 0.0, 1.0);
}

// The vignette of Theater's compiled VideoShader, then smoothstep. The elliptical edge touches the screen's sides at
// radius 1 and the axes at any radius.
fn vignette(uv: vec2<f32>) -> f32 {
    var t: f32;
    if u.vig.x > 0.5 {
        let r = clamp(u.vig.y, 0.05, 1.0);
        let q = (uv - vec2(0.5)) * sqrt(r) + vec2(0.5);
        let f = q.x * (1.0 - q.x) * q.y * (1.0 - q.y) - (1.0 - r) * 0.0625;
        t = ramp(f, 0.0125 * u.vig.z);
    } else {
        let p = abs(uv - vec2(0.5)) * 2.0;
        let m = max(p.x, p.y);
        let l = length(p);
        let d = l + m * (m - l);
        t = ramp(u.vig.y - d, u.vig.z);
    }
    return t * t * (3.0 - 2.0 * t);
}

// VideoShader's fragment chain on the linear texel (the shader samples the video's sRGB render texture). The texture's
// rows run top-down, Unity's v up.
@fragment
fn fs_screen(i: VsOut) -> @location(0) vec4<f32> {
    let tex = textureSample(video, video_sampler, vec2(i.uv.x, 1.0 - i.uv.y)).rgb;
    // _Color, exposure (Shadows 1: no lift), gamma (Midtones 1), contrast (Highlights 1), brightness
    var c = tex * u.vig.w * u.cc0.x;
    c = pow(max(c, vec3(0.0)), vec3(u.cc0.y));
    c = (c - vec3(0.5)) * u.cc0.z + vec3(0.5 + u.cc0.w);
    let luma = dot(c, vec3(0.299, 0.587, 0.114));
    c = vec3(luma) + u.cc1.x * (c - vec3(luma));
    // the hue: Rodrigues about (1, 1, 1) / sqrt(3)
    let k = vec3(0.57735);
    c = c * u.cc1.y + cross(k, c) * u.cc1.z + k * (dot(k, c) * (1.0 - u.cc1.y));
    return vec4(clamp(c * vignette(i.uv), vec3(0.0), vec3(1.0)), 0.0);
}

// Theater's CustomBloomPrePass glow: the screen drawn into the bloom pre-pass, KawaseBlurRendererSO.Blur's passes of
// Hidden/HM/KawaseBlur (1 KawaseBlur, 5 KawaseBlurGamma, 6 KawaseBlurAddGamma: Blend SrcAlpha One) and Hidden/BlitAdd
// onto the published _BloomPrePassTexture.
struct Kawase {
    // _MainTex_TexelSize.xy (the source's), the kernel offset (kernel[i] + 0.5)
    texel: vec4<f32>,
    // _Boost, _AdditiveAlpha
    p: vec4<f32>,
};
@group(0) @binding(5) var<uniform> kw: Kawase;
@group(0) @binding(6) var kw_tex: texture_2d<f32>;
@group(0) @binding(7) var kw_sampler: sampler;

struct FullOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

// a fullscreen triangle, uv rows top-down as every texture here
@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> FullOut {
    let x = f32(i32(i & 1u) * 4 - 1);
    let y = f32(i32(i >> 1u) * 4 - 1);
    var o: FullOut;
    o.clip = vec4(x, y, 0.0, 1.0);
    o.uv = vec2((x + 1.0) * 0.5, (1.0 - y) * 0.5);
    return o;
}

// the four diagonal taps at uv ± _Offset·_MainTex_TexelSize, × (0.25 + _Boost)
fn kawase(uv: vec2<f32>) -> vec3<f32> {
    let d = kw.texel.xy * kw.texel.z;
    let s = textureSampleLevel(kw_tex, kw_sampler, uv + d, 0.0).rgb + textureSampleLevel(kw_tex, kw_sampler, uv - d, 0.0).rgb
        + textureSampleLevel(kw_tex, kw_sampler, uv + vec2(-d.x, d.y), 0.0).rgb + textureSampleLevel(kw_tex, kw_sampler, uv + vec2(d.x, -d.y), 0.0).rgb;
    return s * (0.25 + kw.p.x);
}

@fragment
fn fs_kawase(i: FullOut) -> @location(0) vec4<f32> {
    return vec4(kawase(i.uv), kw.p.y);
}

// the gamma passes: Unity's GammaToLinearSpace polynomial on the blurred value
@fragment
fn fs_kawase_gamma(i: FullOut) -> @location(0) vec4<f32> {
    let c = kawase(i.uv);
    return vec4(c * (c * (c * 0.305306017 + vec3(0.682171106)) + vec3(0.0125228781)), kw.p.y);
}

@fragment
fn fs_blit_add(i: FullOut) -> @location(0) vec4<f32> {
    return vec4(textureSampleLevel(kw_tex, kw_sampler, i.uv, 0.0).rgb, 1.0);
}

@fragment
fn fs_body(i: VsOut) -> @location(0) vec4<f32> {
    // Custom/OpaqueNeonLight at colour 0 (a `new Material`: _FogScale 1, _FogStartOffset 1, no height fog): only
    // bloom × fog2 remains (the dither left out). The body slot's uniforms: vig = (_CustomFogAttenuation,
    // _CustomFogOffset, the fog texture's screen ratio), cc0 = (the camera, fog on), cc1 = 1 / the target's size.
    if u.cc0.w < 0.5 {
        return vec4(0.0);
    }
    let wp = (u.model * vec4(i.local, 1.0)).xyz;
    let d = wp - u.cc0.xyz;
    let t = max(max(dot(d, d) - 1.0, 0.0) - u.vig.y, 0.0);
    let fog2 = 1.0 - 1.0 / (1.0 + t * u.vig.x);
    let uv = (i.clip.xy * u.cc1.xy - vec2(0.5)) * u.vig.zw + vec2(0.5);
    let bloom = textureSampleLevel(fog_buffer, fog_sampler, uv, 0.0).rgb;
    return vec4(bloom * fog2, 0.0);
}
