// Custom/WaterLit: billie's waterfall and gaga's Chromatica logo, the in-play pass-0 variants. No direct lighting: the
// surface is the reflection probe seen through a scrolling normal map. The normal map's z comes from the unscaled xy and
// its ST offset is unused; the interpolated vertex normal is never renormalized.

struct Params {
    color: vec4<f32>,   // _Color (linear)
    a: vec4<f32>,       // _Metallic, _Smoothness, _ReflectionProbeIntensity, _FallingFogStartOffset
    normal: vec4<f32>,  // _NormalTexture_ST.xy, _NormalTexScrolling.xy
    b: vec4<f32>,       // _NormalScale, _NormalScaleVertical, _DetailNormalTextureScale, _DetailNormalIntensity
    c: vec4<f32>,       // _DetailNormalTexScrolling.xy, _ZFadePosition, _ZFadeScale
    f: vec4<f32>,       // _ReflectionProbeBoxProjectionSizeOffset.xyz
    g: vec4<f32>,       // _ReflectionProbeBoxProjectionPositionOffset.xyz
    fog: vec4<f32>,     // _FogScale, _FogStartOffset, _FogHeightScale, _FogHeightOffset
};
@group(1) @binding(0) var<uniform> m: Params;
@group(1) @binding(1) var normal_tex: texture_2d<f32>;
@group(1) @binding(2) var normal_samp: sampler;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(3) uv0: vec2<f32>,
    @location(4) uv1: vec2<f32>,
    @location(5) tangent: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) tangent: vec3<f32>,
    @location(4) bitangent: vec3<f32>,
    @location(5) uv_lm: vec2<f32>,
    @location(6) noise: vec3<f32>,
    @location(7) @interpolate(flat) draw: u32,
};

@vertex
fn vs_main(v: VsIn, @builtin(instance_index) draw: u32) -> VsOut {
    let d = draws[draw];
    let wp = d.world * vec4(v.position, 1.0);
    var o: VsOut;
    o.clip = frame.view_proj * wp;
    o.world_pos = wp.xyz;
    o.world_normal = normalize((d.normal * vec4(v.normal, 0.0)).xyz);
    // the raw uv0 (no ST); B = cross(N, T)·tangent.w (unity_WorldTransformParams.w 1)
    o.uv = v.uv0;
    o.tangent = normalize((d.world * vec4(v.tangent.xyz, 0.0)).xyz);
    o.bitangent = cross(o.world_normal, o.tangent) * v.tangent.w;
    o.uv_lm = v.uv1 * d.params.xy + d.params.zw;
    o.noise = noise_coord(o.clip, d.world[3].xy);
    o.draw = draw;
    if d.extra.x < 0.5 {
        o.clip = vec4(0.0);
    }
    return o;
}

fn unpack_normal(uv: vec2<f32>) -> vec3<f32> {
    let t = textureSample(normal_tex, normal_samp, uv);
    let nxy = vec2(t.x * t.w, t.y) * 2.0 - 1.0;
    return vec3(nxy, sqrt(1.0 - min(dot(nxy, nxy), 1.0)));
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    // a Chroma BillieWater light sets _Color on the renderer's property block
    let m_color = draw_prop(draws[i.draw], PROP_COLOR, m.color);
    var n_out = i.world_normal;
#ifdef WL_NORMAL_MAP
    {
        let tw = frame.time.x * 0.05;
        var n = unpack_normal((m.normal.zw * tw + i.uv) * m.normal.xy);
#ifdef WL_DETAIL_NORMAL_MAP
        let nd = unpack_normal((m.c.xy * tw + i.uv) * m.normal.xy * m.b.z);
        n = mix(n, nd, m.b.w);
#endif
        let sxy = n.xy * (m.b.y * (1.0 - i.world_normal.y) + 1.0);
        let p = sxy.x * i.tangent + sxy.y * i.bitangent + n.z * i.world_normal;
        n_out = normalize(mix(i.world_normal, p, m.b.x));
    }
#endif
    let to_frag = from_camera(i.world_pos);
    let view = to_frag * inverseSqrt(dot(to_frag, to_frag));
    let r = view - 2.0 * dot(view, n_out) * n_out;
    let metallic = m.a.x;
    let s = m.a.y;
    var col = vec3(0.0);
#ifdef WL_PROBE
    {
#ifdef WL_PROBE_BOX
#ifdef WL_PROBE_BOX_OFFSET
        let pb_min = scene.probe_min.xyz - m.f.xyz;
        let pb_max = scene.probe_max.xyz + m.f.xyz;
        let pb_origin = scene.probe_pos.xyz + m.g.xyz;
#else
        let pb_min = scene.probe_min.xyz;
        let pb_max = scene.probe_max.xyz;
        let pb_origin = scene.probe_pos.xyz;
#endif
        let pb_bound = select(pb_min, pb_max, r > vec3(0.0));
        let pb_t3 = (pb_bound - i.world_pos) / r;
        let sample_dir = r * min(pb_t3.z, min(pb_t3.y, pb_t3.x)) + (i.world_pos - pb_origin);
#else
        let sample_dir = r;
#endif
        let pr = 1.0 - s;
        let p_mip = pr * (1.7 - 0.7 * pr) * 6.0;
        let pc1 = textureSampleLevel(probe_cube1, probe_samp, sample_dir, p_mip).rgb;
        let pc2 = textureSampleLevel(probe_cube2, probe_samp, sample_dir, p_mip).rgb;
        var p_low = min(pc1, vec3(0.5));
        var p_hi = max(pc1 - 0.5, vec3(0.0));
        var p_sq = vec3(p_hi.x * scene.probe_bake[0].w, p_hi.y * scene.probe_bake[1].w, p_hi.z * scene.probe_bake[2].w);
        p_sq *= p_sq;
        var probe = p_low.x * scene.probe_bake[0].rgb + vec3(p_sq.x);
        probe += p_low.y * scene.probe_bake[1].rgb + vec3(p_sq.y);
        probe += p_low.z * scene.probe_bake[2].rgb + vec3(p_sq.z);
        p_low = min(pc2, vec3(0.5));
        p_hi = max(pc2 - 0.5, vec3(0.0));
        p_sq = vec3(p_hi.x * scene.probe_bake[3].w, p_hi.y * scene.probe_bake[4].w, p_hi.z * scene.probe_bake[5].w);
        p_sq *= p_sq;
        probe += p_low.x * scene.probe_bake[3].rgb + vec3(p_sq.x);
        probe += p_low.y * scene.probe_bake[4].rgb + vec3(p_sq.y);
        probe += p_low.z * scene.probe_bake[5].rgb + vec3(p_sq.z);
        probe = clamp(probe * 2.0, vec3(0.0), vec3(1.0)) * m.a.z;
        probe *= mix(vec3(1.0), m_color.rgb, metallic);
        col = probe * (2.0 * s * (0.8 * metallic + 0.2));
    }
#endif
#ifdef WL_LIGHTMAP
    col += baked_lightmap(i.uv_lm) * m_color.rgb * (1.0 - metallic);
#endif
    // ACES before the fog
    col = aces(col);
#ifdef WL_FOG
    if fog_enabled() && !in_prepass() {
        let f_start = m.a.w * (1.0 - clamp(n_out.y, 0.0, 1.0)) + m.fog.y;
        let fx = max(dot(to_frag, to_frag) - f_start, 0.0);
        var vis = 1.0 / (1.0 + max(fx * m.fog.x - frame.fog.y, 0.0) * frame.fog.x);
#ifdef WL_HEIGHT_FOG
        vis *= height_fog(i.world_pos.y, m.fog.z, m.fog.w);
#endif
        col = mix(col, fog_color(i.clip.xy), 1.0 - vis);
    }
#endif
#ifdef WL_DITHER
    col += vec3(blue_noise_dither(i.noise));
#endif
    var alpha = m_color.a;
#ifdef WL_Z_FADE
    alpha *= clamp(m.c.w * (m.c.z - i.world_pos.z), 0.0, 1.0);
#endif
    clip_reflection(i.world_pos);
    return blend_fold(vec4(col, alpha));
}
