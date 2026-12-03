// The solid body of a tube light (its ParametricBoxController renderer): Custom/TransparentNeonLight, or
// Custom/OpaqueNeonLight with NEON_OPAQUE.
// TransparentNeonLight attenuates to black and never samples the bloom buffer; the vertex stage scales xz by
// _StartWidth / _EndWidth per end of the box. OpaqueNeonLight has no taper and a dual fog: one visibility dims the
// brightness, the second lerps toward the bloom buffer. Not ported: REFLECTION_PROBE (EnvLightGlass), collisions.
// NEON_MESH (with NEON_OPAQUE): a MaterialLightWithId renderer of its own mesh (kaleidoscope's ConeLight spirals, neon
// pieces): the plain MVP vertex stage, _Color = the light's color.

struct Params {
    fog: vec4<f32>,   // _FogScale, _FogStartOffset, _EnableHeightFog, ENABLE_WORLD_SPACE_FADE
    fog2: vec4<f32>,  // _FogHeightScale, _FogHeightOffset, _WorldSpaceFadePos, _WorldSpaceFadeSlope
    color: vec4<f32>, // _Color (linear rgb; NEON_MESH)
    wn: vec4<f32>,    // world noise: _WorldNoiseScale, _WorldNoiseIntensityScale, _WorldNoiseIntensityOffset, _NoiseWarpSkewStrength
    wn2: vec4<f32>,   // _WorldNoiseScrolling.xyz, _NoiseWarpZoomStrength
};
@group(1) @binding(0) var<uniform> m: Params;

struct VsIn {
    @location(0) position: vec3<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) along: f32,
    @location(2) @interpolate(flat) tube: u32,
    @location(3) noise: vec3<f32>,
};

@vertex
fn vs_main(v: VsIn, @builtin(instance_index) tube: u32) -> VsOut {
    let p = v.position;
#ifdef NEON_MESH
    // `tube` is the renderer's draw slot here
    let d = draws[tube];
    let wp = d.world * vec4(p, 1.0);
    var o: VsOut;
    o.clip = frame.view_proj * wp;
    o.world_pos = wp.xyz;
    o.along = 0.0;
    o.tube = tube;
    o.noise = noise_coord(o.clip, d.world[3].xy);
    if d.extra.x < 0.5 {
        o.clip = vec4(0.0);
    }
    return o;
#else
    let ts = tube_static[tube];
    let td = tube_dyn[tube];
#ifdef NEON_GEOMETRY
    // a Chroma geometry light: ParametricBoxControllerTransformOverride keeps the GameObject's transform, so the mesh
    // draws as it is
    let wp = td.world * vec4(p, 1.0);
    var o: VsOut;
    o.clip = frame.view_proj * wp;
    o.world_pos = wp.xyz;
    o.along = clamp(p.y + 0.5, 0.0, 1.0);
    o.tube = tube;
    o.noise = noise_coord(o.clip, td.world[3].xy);
    if !tube_part_on(td, 2u) {
        o.clip = vec4(0.0);
    }
    return o;
#else
    // ParametricBoxController.height = (_length [+ _width])·_multiplyLengthByAlphaMultiplier
    let num = tube_clipped(td, tube_child_length(ts, td, ts.geom.w) * td.mults.x);
    let center = ts.geom.y;
#ifdef NEON_OPAQUE
    let end_w = 1.0;
#else
    let end_w = select(ts.box_a.z, ts.box_a.w, p.y > 0.5);
#endif
    let hw = ts.geom.z * 0.5 * td.mults.z * end_w;
    // localScale.y = num / 2, localPosition.y = (0.5 − heightCenter)·num; the node's own rotation about its centre
    let offset = vec4(0.0, num * (0.5 - center), 0.0, 0.0);
    let local = vec3(p.x * hw, p.y * 0.5 * num, p.z * hw);
    let wp = td.world * (offset + ts.box_local * vec4(local, 1.0));
    var o: VsOut;
    o.clip = frame.view_proj * wp;
    o.world_pos = wp.xyz;
    o.along = clamp(p.y * 0.5 + 0.5, 0.0, 1.0);
    o.tube = tube;
    // the dither origin: the box GameObject at the box centre
    let centre = td.world * (offset + vec4(0.0, 0.0, 0.0, 1.0));
    o.noise = noise_coord(o.clip, centre.xy);
    if !tube_part_on(td, 2u) {
        o.clip = vec4(0.0);
    }
    return o;
#endif
#endif
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
#ifdef NEON_MESH
    let c = draw_prop(draws[i.tube], PROP_COLOR, m.color);
    let color = c.rgb;
    let ia = c.a;
#else
    let ts = tube_static[i.tube];
    let td = tube_dyn[i.tube];
    // MaterialPropertyBlock.SetColor(_Color): rgb sRGB -> linear, the alpha (the brightness) as is
    let color = srgb_to_linear(td.color.rgb);
    let ia = max(td.color.a * td.ovr.x, ts.box_b.y);
#endif
    let sq = fog_sq_dist(i.world_pos);
    var hf = 1.0;
    if m.fog.z > 0.5 {
        hf = height_fog(i.world_pos.y, m.fog2.x, m.fog2.y);
    }
#ifdef NEON_OPAQUE
    var vis1 = 1.0;
    var fog2 = 0.0;
    if fog_enabled() && !in_prepass() {
        vis1 = hf * neon_vis(sq, ia, m.fog.x, m.fog.y);
        let a1 = vis1 * ia * ia;
        fog2 = 1.0 - hf * neon_vis(sq, a1, m.fog.x, m.fog.y);
    }
    let a = vis1 * ia * ia;
    let bloom = select(fog_color(i.clip.xy), vec3(0.0), in_prepass());
    let dbl = select(2.0 - fog2, 1.0, in_prepass());
    // the always-on dither joins the color before the x2 / bloom lerp
    let dn = select(blue_noise_dither(i.noise), 0.0, in_prepass());
    clip_reflection(i.world_pos);
#ifdef NEON_WHITE_BOOST
    // MAIN_EFFECT_ENABLED off: the white boost before the dither
    let lit = clamp(color * a + vec3(a * a * frame.misc.y - frame.misc.z), vec3(0.0), vec3(1.0));
    return blend_fold(vec4((lit + vec3(dn)) * dbl + bloom * fog2, a));
#else
    return blend_fold(vec4((color * a + vec3(dn)) * dbl + bloom * fog2, a));
#endif
#else
    // Refresh: _AlphaEnd follows the box clipped at the collision; alphaStart is the tube's current _startAlpha under
    // _overrideChildrenAlpha
#ifdef NEON_GEOMETRY
    let w1 = mix(ts.box_a.x, ts.box_a.y, i.along);
#else
    let height = tube_child_length(ts, td, ts.geom.w) * td.mults.x;
    let a_start = tube_child_alpha_start(ts, td, ts.box_a.x);
    let a_end = mix(a_start, ts.box_a.y, inverse_lerp0(height, tube_clipped(td, height)));
    let w1 = mix(a_start, a_end, i.along);
#endif
    var b = pow(max(w1, 0.0), 3.0) * ia;
    var vis = 1.0;
    if fog_enabled() && !in_prepass() {
        vis = hf * neon_vis(sq, b, m.fog.x, m.fog.y);
    }
    // the world noise and the world-space fade come after the fog coupling, before the squaring
#ifdef NEON_WORLD_NOISE
#ifdef NEON_WORLD_NOISE_WARP
    b *= world_noise(i.world_pos, m.wn, m.wn2, true);
#else
    b *= world_noise(i.world_pos, m.wn, m.wn2, false);
#endif
#endif
    if m.fog.w > 0.5 {
        b *= clamp((i.world_pos.y - m.fog2.z) * m.fog2.w, 0.0, 1.0);
    }
    let r = b * b * vis;
    clip_reflection(i.world_pos);
#ifdef NEON_WHITE_BOOST
    return blend_fold(vec4(clamp(color * r + vec3(r * r * frame.misc.y - frame.misc.z), vec3(0.0), vec3(1.0)), r));
#else
    return blend_fold(vec4(color * r, r));
#endif
#endif
}
