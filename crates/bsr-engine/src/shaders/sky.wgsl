// The environment background (BloomPrePassBackgroundColorsGradient) and the visible sky (Custom/BloomSkyboxQuad), as
// fullscreen triangles.
//  - AfterBlur (every environment's _executionTimeType 2): after the light buffer's blur, Hidden/SkyGradient with
//    USE_TONE_MAPPING adds saturate(ACES(gradient(t)·_Color.rgb)). The shader is stripped from the build; measured:
//    t = 0.5 + 0.5·sin(elevation) of the view ray, the sRGB gradient decoded per texel before the bilinear lerp.
//  - BeforeBlur: the same gradient without the tone mapping, into the light buffer before the blur.
//  - Custom/BloomSkyboxQuad: the blurred fog buffer + the BlueNoise dither; its clip position is written directly (the
//    far plane), so the mirror's clip plane never clips it. Alpha 0: not in the bloom mask.

struct Params {
    tint: vec4<f32>,  // _Color = tintColor (linear), w: tone mapped (AfterBlur)
};
@group(1) @binding(0) var<uniform> m: Params;
@group(1) @binding(1) var gradient: texture_2d<f32>;
@group(1) @binding(2) var gradient_samp: sampler;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    let p = vec2(f32((vi << 1u) & 2u), f32(vi & 2u)) * 2.0 - 1.0;
    var o: VsOut;
    // reversed Z: 0 = the far plane
    o.clip = vec4(p, 0.0, 1.0);
    o.ndc = p;
    return o;
}

fn view_ray(ndc: vec2<f32>) -> vec3<f32> {
    let a = frame.inv_view_proj * vec4(ndc, 1.0, 1.0);
    let b = frame.inv_view_proj * vec4(ndc, 0.5, 1.0);
    return normalize(b.xyz / b.w - a.xyz / a.w);
}

@fragment
fn fs_gradient(i: VsOut) -> @location(0) vec4<f32> {
    let d = view_ray(i.ndc);
    let t = clamp(d.y * 0.5 + 0.5, 0.0, 1.0);
    let g = textureSampleLevel(gradient, gradient_samp, vec2(t, 0.5), 0.0).rgb * m.tint.rgb;
    let c = select(g, aces(g), m.tint.w > 0.5);
    return vec4(c, 0.0);
}

@fragment
fn fs_skybox(i: VsOut) -> @location(0) vec4<f32> {
    var c = vec3(0.1);
    if fog_enabled() {
        c = fog_color(i.clip.xy);
    }
    // the dither TEXCOORD of a quad drawn straight in clip space (w = 1) at the world origin
    let sp = vec4(i.ndc, 0.0, 1.0);
    c += vec3(blue_noise_dither(noise_coord(sp, vec2(0.0))));
    return vec4(c, 0.0);
}
