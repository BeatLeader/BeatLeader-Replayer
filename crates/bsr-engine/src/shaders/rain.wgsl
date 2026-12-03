// Custom/Rain: billie's falling rain sheet. The mesh is ~1000 thin drop triangles parked around y = 20; the vertex stage
// drops each along −normal on a looping clock. COLOR0: r = fall-phase seed, g = brightness seed, a = 1. The fades use
// the local y plus the object's translation only.

struct Params {
    color: vec4<f32>,   // _Color (linear)
    a: vec4<f32>,       // _Intensity, _AlphaMultiplier, _AlphaFromFog, _Speed
    b: vec4<f32>,       // _Height, _TopEnd, _TopFadeScale, _BottomEnd
    c: vec4<f32>,       // _BottomFadeScale, _UvPanning.xy, 0
    main_st: vec4<f32>, // _MainTex_ST
};
@group(1) @binding(0) var<uniform> m: Params;
@group(1) @binding(1) var main_tex: texture_2d<f32>;
@group(1) @binding(2) var main_samp: sampler;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) uv0: vec2<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) @interpolate(flat) draw: u32,
    @location(3) world_pos: vec3<f32>,
};

@vertex
fn vs_main(v: VsIn, @builtin(instance_index) draw: u32) -> VsOut {
    let d = draws[draw];
    let t = frame.time.x;
    let phase = fract((t / 20.0) * -m.a.w + v.color.r);
    let lp = v.position - v.normal * (phase * m.b.x);
    let wp = d.world * vec4(lp, 1.0);
    var o: VsOut;
    o.clip = frame.view_proj * wp;
    o.world_pos = wp.xyz;
    o.uv = v.uv0 * m.main_st.xy + m.main_st.zw + (m.c.yz * t) * m.main_st.xy;
    let y = lp.y + d.world[3].y;
    var bottom = clamp((y - m.b.w) / m.c.x, 0.0, 1.0);
    bottom = bottom * bottom * (3.0 - 2.0 * bottom);
    let top = clamp((y - m.b.y) / -m.b.z, 0.0, 1.0);
    o.color = vec4(v.color.rgb, v.color.a * bottom * top);
    o.draw = draw;
    if d.extra.x < 0.5 {
        o.clip = vec4(0.0);
    }
    return o;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    let dd = draws[i.draw];
    let c = draw_prop(dd, PROP_COLOR, m.color);
    // ENABLE_BLOOM_FOG: the fog buffer brightens the drops (the pre-pass binds black)
    let bl = select(fog_color(i.clip.xy), vec3(0.0), in_prepass());
    let fog_a = (max(bl.r, max(bl.g, bl.b)) * 3.0 - 0.1) * m.a.z;
    let tex = textureSample(main_tex, main_samp, i.uv).rgb;
    let rgb = c.rgb * m.a.x * tex;
    var a = c.a * tex.r * (i.color.g * 0.4 + 0.7) * (i.color.a * i.color.a);
    a = a * m.a.y + fog_a;
    clip_reflection(i.world_pos);
    return vec4(rgb * a, a);
}
