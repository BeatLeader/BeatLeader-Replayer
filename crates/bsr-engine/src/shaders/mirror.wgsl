// Custom/Mirror: the planar mirror surface (Mirror + MirrorRendererSO). The reflection is rendered with the MIRRORED view
// (GL.invertCulling), so it is sampled at the fragment's plain screen position; its alpha is the reflected scene's bloom
// mask. The BlueNoise dither comes last in every variant.
// DIFFUSE: + ACES(lit · _TintColor·(1 − _Metallic)) with the unscaled normal; LIGHTMAP: the same with the baked
// lightmap, under the reflection, before the dirt and the fog.

struct Params {
    a: vec4<f32>,          // _ReflectionIntensity, _BumpIntensity, has _NormalTex, DETAIL_NORMAL_MAP
    normal_st: vec4<f32>,  // _NormalTex_ST
    scroll: vec4<f32>,     // _TextureScrolling.xy, _DetailNormalTexScrolling.xy
    b: vec4<f32>,          // _DetailNormalTextureScale, _DetailNormalIntensity, ENABLE_DIRT, _DirtIntensity
    dirt_st: vec4<f32>,    // _DirtTex_ST
    fog: vec4<f32>,        // _FogScale, _FogStartOffset, DIFFUSE, _Metallic
    tint: vec4<f32>,       // _TintColor (linear)
};
@group(1) @binding(0) var<uniform> m: Params;
@group(1) @binding(1) var normal_tex: texture_2d<f32>;
@group(1) @binding(2) var normal_samp: sampler;
@group(1) @binding(3) var dirt_tex: texture_2d<f32>;
@group(1) @binding(4) var dirt_samp: sampler;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) uv0: vec2<f32>,
    @location(4) uv1: vec2<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) uv_n: vec2<f32>,
    @location(2) uv_dn: vec2<f32>,
    @location(3) uv_d: vec2<f32>,
    @location(4) noise: vec3<f32>,
#ifdef MIRROR_LIGHTMAP
    @location(5) uv_lm: vec2<f32>,
#endif
};

@vertex
fn vs_main(v: VsIn, @builtin(instance_index) draw: u32) -> VsOut {
    let d = draws[draw];
    let wp = d.world * vec4(v.position, 1.0);
    var o: VsOut;
    o.clip = frame.view_proj * wp;
    o.world_pos = wp.xyz;
    // _Time.x = t / 20
    let t20 = frame.time.x / 20.0;
    o.uv_n = v.uv0 * m.normal_st.xy + m.normal_st.zw + m.scroll.xy * t20;
    // affine, so it interpolates exactly
    o.uv_dn = (o.uv_n + m.scroll.zw * t20) * m.b.x;
    o.uv_d = v.uv0 * m.dirt_st.xy + m.dirt_st.zw;
    o.noise = noise_coord(o.clip, d.world[3].xy);
#ifdef MIRROR_LIGHTMAP
    o.uv_lm = v.uv1 * d.params.xy + d.params.zw;
#endif
    if d.extra.x < 0.5 {
        o.clip = vec4(0.0);
    }
    return o;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    var suv = i.clip.xy * frame.screen.zw;
    let nt = textureSample(normal_tex, normal_samp, i.uv_n);
    let ndt = textureSample(normal_tex, normal_samp, i.uv_dn);
    var n = vec2(0.0);
    if m.a.z > 0.5 {
        // AG-packed normal decode (x·w); plain RGB normals have w = 1
        n = vec2(nt.x * nt.w, nt.y) * 2.0 - 1.0;
        if m.a.w > 0.5 {
            n = mix(n, vec2(ndt.x * ndt.w, ndt.y) * 2.0 - 1.0, m.b.y);
        }
        let vv = from_camera(i.world_pos);
        // shifted by n·_BumpIntensity·(−viewDir.y); Unity's uv runs up, this target's down
        suv += vec2(n.x, -n.y) * m.a.y * (-(vv.y / max(length(vv), 1e-4)));
    }
    var refl = textureSampleLevel(reflection_tex, linear_clamp, suv, 0.0) * (m.a.x * m.a.x);
    if m.fog.z > 0.5 {
        let nn = vec3(n, sqrt(1.0 - min(1.0, dot(n, n))));
        var lit = vec3(0.0);
        for (var k = 0; k < 5; k++) {
            lit += max(0.0, dot(nn, scene.dir_direction[k].xyz)) * scene.dir_color[k].rgb;
        }
        refl = vec4(refl.rgb + aces(lit * m.tint.rgb * (1.0 - m.fog.w)), refl.a);
    }
#ifdef MIRROR_LIGHTMAP
    refl = vec4(refl.rgb + aces(baked_lightmap(i.uv_lm) * m.tint.rgb * (1.0 - m.fog.w)), refl.a);
#endif
    let dt = textureSample(dirt_tex, dirt_samp, i.uv_d);
    if m.b.z > 0.5 {
        refl *= vec4(m.b.w) * (dt - 1.0) + 1.0;
    }
    var f = 0.0;
    if fog_enabled() && !in_prepass() {
        let sq = fog_sq_dist(i.world_pos);
        let t = max(max(sq - m.fog.y, 0.0) * m.fog.x - frame.fog.y, 0.0);
        f = 1.0 - 1.0 / (1.0 + t * frame.fog.x);
    }
    let haze = fog_color(i.clip.xy);
    var o = vec4(mix(refl.rgb, haze, f), refl.a * (1.0 - f));
    o = vec4(o.rgb + vec3(blue_noise_dither(i.noise)), o.a);
    clip_reflection(i.world_pos);
    return o;
}
