// Custom/ParametricBoxFakeGlow: the RectangleFakeGlow border (the platform outline), a double-shell mesh (inner shell
// ±1, outer ±2) whose outer shell the vertex stage pushes a constant world edge width beyond the inner one; _MainTex
// alpha² shapes the falloff. _SizeParams = (_size.x/2, _size.y/2, 1, _edgeSize/2) per renderer in DrawData.params.

struct Params {
    color: vec4<f32>,  // _Color (linear; the property block overrides it)
    a: vec4<f32>,      // _AngleDisappearParam, _FogScale, _FogStartOffset, white boost ALWAYS
    b: vec4<f32>,      // has _MainTex, 0, 0, 0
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
    @location(0) world_pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) angle: f32,
    @location(3) @interpolate(flat) draw: u32,
};

@vertex
fn vs_main(v: VsIn, @builtin(instance_index) draw: u32) -> VsOut {
    let d = draws[draw];
    let sp = d.params;
    // the size floor keeps its sign (a negative _SizeParams axis expands the shell toward the other side)
    let sz = select(min(sp.xyz, vec3(-1e-5)), max(sp.xyz, vec3(1e-5)), sp.xyz >= vec3(0.0));
    let s = sign(v.position);
    let p = clamp((v.position - s) * 2.0 * sp.w / sz, vec3(-2.0), vec3(2.0)) + s;
    let wp = (d.world * vec4(p, 1.0)).xyz;
    var o: VsOut;
    o.clip = frame.view_proj * vec4(wp, 1.0);
    o.world_pos = wp;
    let n = normalize((d.normal * vec4(v.normal, 0.0)).xyz);
    o.angle = min(1.0, abs(dot(normalize(from_camera(wp)), n)) * m.a.x);
    o.uv = v.uv0;
    o.draw = draw;
    if d.extra.x < 0.5 {
        o.clip = vec4(0.0);
    }
    return o;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    let c = draw_prop(draws[i.draw], PROP_COLOR, m.color);
    // the height band always applies (global params only)
    var vis = height_fog(i.world_pos.y, 1.0, 0.0);
    if fog_enabled() && !in_prepass() {
        let sq = fog_sq_dist(i.world_pos);
        vis *= 1.0 / (1.0 + max(0.0, max(0.0, (sq - m.a.z) * m.a.y - frame.fog.y) * frame.fog.x));
    }
    var a = clamp(c.a * i.angle * vis, 0.0, 1.0);
    let ta = select(1.0, textureSample(main_tex, main_samp, i.uv).a, m.b.x > 0.5);
    a *= ta * ta;
    var rgb = c.rgb * a;
    if m.a.w > 0.5 {
        rgb = clamp(rgb + vec3(a * a * frame.misc.y - frame.misc.z), vec3(0.0), vec3(1.0));
    }
    clip_reflection(i.world_pos);
    return vec4(rgb, a);
}
