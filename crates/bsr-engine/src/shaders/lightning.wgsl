// Custom/SimpleLightning: metallica's background bolts and gaga's tesla-tower bolts (LightningWithTarget / Thin), the
// ENABLE_TARGET_POINT variants. The bolt is a strip (uv2.y = t along it, 0 at the origin, 1 at the target) displaced
// toward _TargetPoint (MaterialPropertyBlockPositionUpdater; object space in DrawData.params.xyz). The noise phase is
// the bolt's world x + z (DrawData.params.w) plus the clock. No fog in the compiled variant.

struct Params {
    color: vec4<f32>,  // _Color (as serialized: not a declared property, no linearization)
    a: vec4<f32>,      // _NoiseSmallScale, _SmallScaleNoiseStrength, _SmallScaleNoiseScrollingSpeed, _NoiseBigScale
    b: vec4<f32>,      // _BigScaleNoiseStrength, _BigScaleNoiseScrollingSpeed, _Extrude, _EdgeFadeStrength
    c: vec4<f32>,      // _XNoiseOffsetStrength, _ColorBoost, _WhiteBoost, ENABLE_TIME_OFFSET
    d: vec4<f32>,      // _TimeOffset, 0, 0, 0
};
@group(1) @binding(0) var<uniform> m: Params;
@group(1) @binding(1) var main_tex: texture_2d<f32>;
@group(1) @binding(2) var main_samp: sampler;
@group(1) @binding(3) var noise_tex: texture_2d<f32>;
@group(1) @binding(4) var noise_samp: sampler;
@group(1) @binding(5) var timing_tex: texture_2d<f32>;
@group(1) @binding(6) var timing_samp: sampler;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(3) uv0: vec2<f32>,
    // TEXCOORD1: x = across the strip, y = t along the bolt
    @location(4) uv2: vec2<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) alpha: f32,
    @location(2) @interpolate(flat) draw: u32,
    @location(3) world_pos: vec3<f32>,
};

@vertex
fn vs_main(v: VsIn, @builtin(instance_index) draw: u32) -> VsOut {
    let d = draws[draw];
    let t = v.uv2.y;
    let base = d.params.xyz * t;
    let y = v.position.y * m.b.z + base.y;
    let e = 1.0 - 2.0 * abs(t - 0.5);
    let k = clamp(e * e * m.b.w, 0.0, 1.0);
    // ENABLE_TIME_OFFSET: _TimeOffset, else _Time.x
    let clock = select(frame.time.x * 0.05, draw_fx(d, FX_TIME_OFFSET, d.fx.x, m.d.x), m.c.w > 0.5);
    let phase = d.params.w + clock;
    let timing = textureSampleLevel(timing_tex, timing_samp, vec2(phase, 0.0), 0.0).x;
    let sm = textureSampleLevel(noise_tex, noise_samp, vec2(v.uv2.x, t * m.a.x + phase * m.a.z + timing), 0.0).xy;
    let bg = textureSampleLevel(noise_tex, noise_samp, vec2(v.uv2.x, t * m.a.w + phase * m.b.y + timing), 0.0).xy;
    let disp = (sm - 0.5) * k * m.a.y + (bg - 0.5) * k * m.b.x;
    let p = vec3(base.x + disp.x * m.c.x, y + disp.y, base.z);
    let wp = d.world * vec4(p, 1.0);
    var o: VsOut;
    o.clip = frame.view_proj * wp;
    o.world_pos = wp.xyz;
    o.uv = v.uv0;
    o.alpha = clamp(e * m.b.w, 0.0, 1.0);
    o.draw = draw;
    if d.extra.x < 0.5 {
        o.clip = vec4(0.0);
    }
    return o;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    let dd = draws[i.draw];
    var c = textureSample(main_tex, main_samp, i.uv.yx);
    c.a *= i.alpha;
    c *= draw_prop(dd, PROP_COLOR, m.color);
    let a2 = c.a * c.a;
    let wb = clamp(a2 * m.c.z, 0.0, 1.0);
    clip_reflection(i.world_pos);
    return vec4(mix(c.rgb * (a2 * m.c.y), vec3(1.0), wb), a2);
}
