// Custom/SimpleLit: the game's lit "uber" surface shader (environment structure, fixture bodies, emissive strips),
// the pass-0 variants. Unity space and Unity UVs; sRGB textures decode in the sampler, per texel before filtering, as
// in the game. There is no scene ambient: each material has its own. Alpha is the bloom mask: 0 for plain structure,
// the fogged emission term otherwise.
// Not ported: normal map, the vertex metal-smoothness source.

struct Params {
    color: vec4<f32>,           // _Color (linear)
    nominal_diffuse: vec4<f32>, // _NominalDiffuseLevel (linear; the float3 is read)
    ppl_color: vec4<f32>,       // _PrivatePointLightColor (linear)
    ppl_pos: vec4<f32>,         // _PrivatePointLightPosition (Unity space), w = POINT_LIGHT_IS_LOCAL
    diffuse_st: vec4<f32>,      // _DiffuseTexture_ST
    a: vec4<f32>,               // _Metallic, _Smoothness, _SpecularIntensity, _AmbientMinimalValue
    b: vec4<f32>,               // _AmbientMultiplier, _EnableDiffuse, _EnableSpecular, _EnableLightFalloff
    c: vec4<f32>,               // _PrivatePointLight, _PrivatePointLightIntensity, _InputUvMultiplier.xy
    d: vec4<f32>,               // _BothSidesDiffuseMultiplier, _GroundFadeScale, _GroundFadeOffset, _FogSoftenOffset
    e: vec4<f32>,               // _ReflectionProbeIntensity, _ReflectionProbeGrayscale, _ColoredMetalMultiplier, _WhiteOffset
    f: vec4<f32>,               // _ReflectionProbeBoxProjectionSizeOffset.xyz, _AntiflickerStrength
    g: vec4<f32>,               // _ReflectionProbeBoxProjectionPositionOffset.xyz, _AntiflickerDistanceScale
    h: vec4<f32>,               // _AntiflickerDistanceOffset, _OcclusionIntensity, _OcclusionDetailIntensity, _FogSoften
    fog: vec4<f32>,             // _FogScale, _FogStartOffset, _EnableHeightFog, FOG keyword (the fog variant)
    fog2: vec4<f32>,            // _FogHeightScale, _FogHeightOffset, _EnableNoiseDithering, live clock (1)
    em_tex_color: vec4<f32>,    // _EmissionTexColor (linear)
    em_tex_st: vec4<f32>,       // _EmissionTex_ST
    em_mask_st: vec4<f32>,      // _EmissionMask_ST
    em_speed: vec4<f32>,        // _EmissionTexSpeed.xy, _EmissionMaskSpeed.xy
    em_a: vec4<f32>,            // _EmissionBrightness, _EmissionMaskIntensity, _EmissionTexBloomIntensity, _EmissionTexWhiteboostMultiplier
    em_b: vec4<f32>,            // _MainEffectFogSuppression, _TimeOffset, has an emission mask, _SecondaryEmissionMaskIntensity
    em_color: vec4<f32>,        // _EmissionColor (linear; vertex emission)
    em_v: vec4<f32>,            // _EmissionThreshold, _EmissionStrength, _EmissionBloomIntensity, _VERTEX_WHITEBOOSTTYPE_ALWAYS
    em_sec_st: vec4<f32>,       // _SecondaryEmissionMask_ST
    em_sec_speed: vec4<f32>,    // _SecondaryEmissionMaskSpeed.xy, 0, 0
    color_fog: vec4<f32>,       // _ColorFogMultiplier, _ColorFogHighlightMultiplier (FOG_COLOR_HIGHLIGHT), _ColorFogInfluence, _ColorFogMax
    dirt_st: vec4<f32>,         // _DirtTex_ST
    dist_st: vec4<f32>,         // _DistortionTex_ST
    dist: vec4<f32>,            // _DistortionAxes.xy, _DistortionPanning.xy
    disp: vec4<f32>,            // _DisplacementAxisMultiplier.xyz, _DisplacementStrength
    disp2: vec4<f32>,           // _DistortionStrength, _SpectrogramData, _SphericalNormalOffsetIntensity, 0
    sph: vec4<f32>,             // _SphericalNormalOffsetCenter.xyz, 0
    mpm_st: vec4<f32>,          // _MetalSmoothnessTex_ST
    dd_st: vec4<f32>,           // _DirtDetailTex_ST
    sec_uv: vec4<f32>,          // _AdditiveUVOffset.xy (_SECONDARY_UVS_ADDITIVE_OFFSET), 0, 0
    par_st: vec4<f32>,          // _ParallaxMap_ST
    par_a: vec4<f32>,           // _ParallaxTexSpeed.xy, _Layers (at most 8), _StartOffset
    par_b: vec4<f32>,           // _OffsetStep, _ParallaxIntensity, _ParallaxIntensity_Step, _IridescenceTiling
    par_color: vec4<f32>,       // _ParallaxColor (linear)
    irid: vec4<f32>,            // _IridescenceAxesMultiplier.xyz, _IridescenceColorInfluence
    lk_a: vec4<f32>,            // _LookupMaxScale, _LookupRotationMultiplier, _LookupRadialDisplacementScale, _LookupXYZDisplacementScale
    lk_b: vec4<f32>,            // _LookupEmissiveModulationStrength, 0, 0, 0
    lk_scale_map: vec4<f32>,    // _LookupScaleMapping
    lk_rot_map: vec4<f32>,      // _LookupRotationMapping
    lk_radial_map: vec4<f32>,   // _LookupRadialDisplacementMapping
    lk_x_map: vec4<f32>,        // _LookupXDisplacementMapping
    lk_y_map: vec4<f32>,        // _LookupYDisplacementMapping
    lk_z_map: vec4<f32>,        // _LookupZDisplacementMapping
    lk_emis_map: vec4<f32>,     // _LookupEmissiveMapping
    sdf_a: vec4<f32>,           // _SDFPointIntensity, _SDFNegativeIntensity, _SDFNoiseIntensity, _SDFNoiseScale
    sdf_off: vec4<f32>,         // _SDFNoiseOffset.xyz
    sdf_pan: vec4<f32>,         // _SDFNoisePanning.xyz
    atl6: vec4<f32>,            // slot 6's Texture3D atlas: width, height, depth, tilesX
    atl6b: vec4<f32>,           // its atlas size in texels
    atl7: vec4<f32>,            // slot 7's
    atl7b: vec4<f32>,
    grad: vec4<f32>,            // _EmissionGradientPanningSpeed, _EmissionGradientPosition, _EmissionGradientIntensity, 0
    grad_st: vec4<f32>,         // _EmissionGradientTex_ST
    vd: vec4<f32>,              // _VertexDisplacementMaskMultiplier, _VertexDisplacementMaskOffset, _VertexDisplacement3DTexScale
    vd_st: vec4<f32>,           // _VertexDisplacementMask_ST
    vd_speed: vec4<f32>,        // _VertexDisplacementMaskSpeed.xy
    vd3_off: vec4<f32>,         // _VertexDisplacement3DTexOffset.xyz
    vd3_pan: vec4<f32>,         // _VertexDisplacement3DTexPanning.xyz
    rim: vec4<f32>,             // _RimOffset, _RimScale, _RimCameraDistanceOffset, _RimCameraDistanceScale
    rim2: vec4<f32>,            // _RimDarkening, _RimSmoothness
    rim_light: vec4<f32>,       // _RimLightColor (linear)
    rim_light2: vec4<f32>,      // _RimLightIntensity, _RimLightEdgeStart, _RimLightBloomIntensity
    dissolve: vec4<f32>,        // DISSOLVE: _DissolveAxisVector.xyz, _DissolveOffset
    dissolve2: vec4<f32>,       // _DissolveStartValue, _DissolveEndValue, _DissolveProgress, _InvertDissolve
    dissolve_color: vec4<f32>,  // _DissolveColor (linear; a = 0 without DISSOLVE_COLOR)
    dissolve3: vec4<f32>,       // _DissolveColorIntensity, _CutColorFalloff, _CutColorBacksideFalloff, space (0 object, 1 world,
                                // 2 world centered)
    em_angle: vec4<f32>,        // ENABLE_EMISSION_ANGLE_DISAPPEAR: _ThresholdAngle
    flipbook: vec4<f32>,        // _EMISSIONTEXTURE_FLIPBOOK: _FlipbookColumns, _FlipbookRows, _FlipbookNonloopableFrames, _FlipbookSpeed
    flipbook2: vec4<f32>,       // _StartTime
};
@group(1) @binding(0) var<uniform> m: Params;
@group(1) @binding(1) var diffuse_tex: texture_2d<f32>;
@group(1) @binding(2) var diffuse_samp: sampler;
@group(1) @binding(3) var emission_tex: texture_2d<f32>;
@group(1) @binding(4) var emission_samp: sampler;
@group(1) @binding(5) var emission_mask: texture_2d<f32>;
@group(1) @binding(6) var emission_mask_samp: sampler;
@group(1) @binding(7) var sec_emission_mask: texture_2d<f32>;
@group(1) @binding(8) var sec_emission_mask_samp: sampler;
@group(1) @binding(9) var dirt_tex: texture_2d<f32>;
@group(1) @binding(10) var dirt_samp: sampler;
@group(1) @binding(11) var distortion_tex: texture_2d<f32>;
@group(1) @binding(12) var distortion_samp: sampler;
#ifdef SL_EMISSION_SDF
@group(1) @binding(13) var sdf_noise_tex: texture_2d<f32>;
@group(1) @binding(14) var sdf_noise_samp: sampler;
#else
@group(1) @binding(13) var mpm_tex: texture_2d<f32>;
@group(1) @binding(14) var mpm_samp: sampler;
#endif
#if defined(SL_VDISP_MASK) || defined(SL_VDISP_MASK_3D)
@group(1) @binding(15) var vd_tex: texture_2d<f32>;
@group(1) @binding(16) var vd_samp: sampler;
#else
@group(1) @binding(15) var dirt_detail_tex: texture_2d<f32>;
@group(1) @binding(16) var dirt_detail_samp: sampler;
#endif
#ifdef SL_EMISSION_GRADIENT
@group(1) @binding(17) var grad_tex: texture_2d<f32>;
@group(1) @binding(18) var grad_samp: sampler;
#else
@group(1) @binding(17) var parallax_tex: texture_2d<f32>;
@group(1) @binding(18) var parallax_samp: sampler;
#endif

// A Texture3D from its exporter atlas (slice k in tile (k mod tilesX, k / tilesX), each tile with a one-texel repeat
// border): xy wraps inside the tile, the two nearest slices blend; level 0. The pack's atlas is upside down (envpack
// flips PNG rows), hence v = 1 − v; that lands on the tile grid since the atlas is exactly tilesY·(height + 2) rows.
fn atlas_slice(t: texture_2d<f32>, s: sampler, dims: vec4<f32>, atlas: vec2<f32>, z: f32, f: vec2<f32>) -> vec4<f32> {
    let ty = floor(z / dims.w);
    let tile = vec2(z - ty * dims.w, ty) * (dims.xy + 2.0);
    let uv = (tile + 1.0 + f * dims.xy) / atlas;
    return textureSampleLevel(t, s, vec2(uv.x, 1.0 - uv.y), 0.0);
}
fn atlas3d(t: texture_2d<f32>, s: sampler, dims: vec4<f32>, atlas: vec2<f32>, uvw: vec3<f32>) -> vec4<f32> {
    let f = fract(uvw.xy);
    let zf = uvw.z * dims.z - 0.5;
    let z0 = floor(zf);
    let tz = zf - z0;
    let za = z0 - floor(z0 / dims.z) * dims.z;
    let zb = za + 1.0 - floor((za + 1.0) / dims.z) * dims.z;
    return mix(atlas_slice(t, s, dims, atlas, za, f), atlas_slice(t, s, dims, atlas, zb, f), tz);
}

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
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(4) ppl_world: vec3<f32>,
    @location(5) @interpolate(flat) draw: u32,
    @location(6) noise: vec3<f32>,
#ifdef SL_LIGHTMAP
    @location(7) uv_lm: vec2<f32>,
#endif
#if defined(SL_DIRT_OCC_SEC_UV) || defined(SL_EM_MASK_UV2) || defined(SL_SEC_EM_MASK_UV2)
    @location(8) uv2: vec2<f32>,
#endif
#ifdef SL_TEX3D_EMISSION
    @location(9) lk_emis: f32,
#endif
#ifdef SL_COLOR_ARRAY
    // this vertex's _ColorsArray slot (uv2 is constant per segment)
    @location(10) array_color: vec4<f32>,
#endif
#ifdef SL_RIM_DIM
    @location(11) rim_dim: f32,
#endif
#ifdef SL_EMISSION_ANGLE
    @location(12) em_angle: f32,
#endif
#ifdef SL_EMISSION_FLIPBOOK
    // the tile uv and the sub-frame weights
    @location(13) fb_uv: vec2<f32>,
    @location(14) fb_w: vec4<f32>,
#endif
};

@vertex
fn vs_main(v: VsIn, @builtin(instance_index) draw: u32) -> VsOut {
    let d = draws[draw];
    var op = v.position;
#ifdef SL_DISPLACEMENT
    let disp_s = draw_fx(d, FX_DISPLACEMENT_STRENGTH, d.fx2.y, m.disp.w);
    let disp_axes = select(m.disp.xyz, d.vec4a.xyz, (u32(d.extra.w) & FX_DISPLACEMENT_AXES) != 0u);
    // VERTEXDISPLACEMENT_MASK pans on _TimeOffset alone: every masked material compiles _CUSTOM_TIME_FREEZE
#ifdef SL_VDISP_MASK
    let t_vd = draw_fx(d, FX_TIME_OFFSET, d.fx.x, m.em_b.y);
    let uv_vm = v.uv1 * m.vd_st.xy + m.vd_st.zw + (m.vd_speed.xy * (0.05 * t_vd)) * m.vd_st.xy;
    let vd_m = textureSampleLevel(vd_tex, vd_samp, uv_vm, 0.0).xyz * m.vd.x + m.vd.y;
#elif defined(SL_VDISP_MASK_3D)
    let t_vd = draw_fx(d, FX_TIME_OFFSET, d.fx.x, m.em_b.y);
    let uvw_vm = (d.world * vec4(v.position, 1.0)).xyz * m.vd.z + m.vd3_pan.xyz * (0.1 * t_vd) + m.vd3_off.xyz;
    let vd_m = atlas3d(vd_tex, vd_samp, m.atl7, m.atl7b.xy, uvw_vm).xyz * m.vd.x + m.vd.y;
#else
    let vd_m = vec3(1.0);
#endif
#ifdef SL_DISPLACEMENT_SPATIAL
#ifdef SL_DISPLACEMENT_BIDIR
    let disp_v = v.color.xyz * 2.0 - 1.0;
#else
    let disp_v = v.color.xyz * disp_s;
#endif
    op += disp_v * vd_m * disp_axes * disp_s;
#else
    var disp_k = v.color.z * disp_s;
#ifdef SL_SPECTRO_FLAT
    disp_k *= draw_fx(d, FX_SPECTROGRAM_DATA, d.fx2.z, m.disp2.y);
#endif
    op += disp_k * vd_m * disp_axes * v.normal;
#endif
#endif
    var on = v.normal;
#ifdef SL_TEX3D_LOOKUP
    // the grid cell's TextureProcessor3D texel (params.x: its scene-store entry), channels A-D remapped to [-1, 1]
    let lk_t = scene.color_arrays[u32(d.params.x + 0.5)] * 2.0 - 1.0;
    let lk_scl = pow(m.lk_a.x, dot(m.lk_scale_map, lk_t));
    let lk_ang = 6.28318977 * m.lk_a.y * dot(m.lk_rot_map, lk_t);
    let lk_s = sin(lk_ang);
    let lk_c = cos(lk_ang);
    let lk_p = op * lk_scl;
    op = vec3(lk_c * lk_p.x - lk_s * lk_p.y, lk_s * lk_p.x + lk_c * lk_p.y, lk_p.z);
    on = vec3(lk_c * on.x - lk_s * on.y, lk_s * on.x + lk_c * on.y, on.z);
    // radial: from _LookupGridObjectSpacePivot (params.yzw) toward the object origin (the game's 1e-3)
    let lk_pv = vec3(0.001) - d.params.yzw;
    let lk_pd = length(lk_pv);
    let lk_pn = select(vec3(0.0), lk_pv / lk_pd, lk_pd > 1e-8);
    let lk_rad = lk_pd * pow(m.lk_a.z, dot(m.lk_radial_map, lk_t)) - lk_pd;
    op += lk_pn * lk_rad + m.lk_a.w * vec3(dot(m.lk_x_map, lk_t), dot(m.lk_y_map, lk_t), dot(m.lk_z_map, lk_t));
#endif
#ifdef SL_SPH_NORMAL
    on = on * (1.0 - m.disp2.z) + (op + m.sph.xyz) * m.disp2.z;
#endif
    let wp = d.world * vec4(op, 1.0);
    var o: VsOut;
    o.clip = frame.view_proj * wp;
    o.world_pos = wp.xyz;
    // normalized per vertex; without PRECISE_NORMAL the fragment takes the interpolated (shorter) vector as it is
    o.world_normal = normalize((d.normal * vec4(on, 0.0)).xyz);
#ifdef SL_RIM_DIM
    {
        let rd_nv = dot(normalize(to_camera(wp.xyz)), o.world_normal);
#ifdef SL_RIM_DIM_INVERT
        o.rim_dim = clamp(m.rim.x + rd_nv, 0.0, 1.0);
#else
        o.rim_dim = clamp(1.0 + m.rim.x - rd_nv, 0.0, 1.0);
#endif
    }
#endif
#ifdef SL_EMISSION_ANGLE
    {
        let ea_nv = abs(dot(normalize(to_camera(wp.xyz)), o.world_normal));
        let ea_t = clamp((ea_nv - 0.05) * (1.0 / (m.em_angle.x - 0.05)), 0.0, 1.0);
        o.em_angle = ea_t * ea_t * (3.0 - 2.0 * ea_t);
    }
#endif
#ifdef SL_EMISSION_FLIPBOOK
    {
        // the CustomParticles flipbook form on the song clock: the first playthrough runs to the end, then loops past
        // the nonloopable frames
        let cols = m.flipbook.x;
        let rows = m.flipbook.y;
        let nonloop = m.flipbook.z;
        let total = trunc(cols * rows);
        let loop_n = trunc(total - nonloop);
        let tt = frame.time.y + draw_fx(d, FX_TIME_OFFSET, d.fx.x, m.em_b.y) - draw_fx(d, FX_START_TIME, d.fx2.w, m.flipbook2.x);
        let ft = m.flipbook.w * tt;
        let x = ft - nonloop;
        let sd = select(-loop_n, loop_n, loop_n * x >= -(loop_n * x));
        let fr = select(sd * fract(x / sd) + nonloop, ft, ft < total);
        let q = floor(fr) / cols;
        let col = select(-fract(abs(q)), fract(abs(q)), q >= -q) * cols;
        let row = rows - 1.0 - floor(fr / cols);
        o.fb_uv = (vec2(col, row) + v.uv0) / vec2(cols, rows);
        let f = fract(fr);
#ifdef SL_EMISSION_FLIPBOOK_BLEND
        // no SimpleLit material blends: the CustomParticles variant's tents
        let w = vec4(max(1.0 - 3.0 * f, 0.0), max(1.0 - abs(3.0 * f - 1.0), 0.0), max(1.0 - abs(3.0 * f - 2.0), 0.0), max(3.0 * f - 2.0, 0.0));
#else
        let w = select(select(select(vec4(0.0, 0.0, 0.0, 1.0), vec4(0.0, 0.0, 1.0, 0.0), f < 0.75), vec4(0.0, 1.0, 0.0, 0.0), f < 0.5), vec4(1.0, 0.0, 0.0, 0.0), f < 0.25);
#endif
        o.fb_w = select(w, vec4(0.0), 0.01 >= v.uv0.x + v.uv0.y);
    }
#endif
    o.uv = v.uv0;
    o.color = v.color;
    o.ppl_world = select(m.ppl_pos.xyz, (d.world * vec4(m.ppl_pos.xyz, 1.0)).xyz, m.ppl_pos.w > 0.5);
    o.draw = draw;
    o.noise = noise_coord(o.clip, d.world[3].xy);
#ifdef SL_LIGHTMAP
    // unity_LightmapST: the renderer's m_LightmapTilingOffset
    o.uv_lm = v.uv1 * d.params.xy + d.params.zw;
#endif
#if defined(SL_DIRT_OCC_SEC_UV) || defined(SL_EM_MASK_UV2) || defined(SL_SEC_EM_MASK_UV2)
    o.uv2 = v.uv1;
#endif
#ifdef SL_TEX3D_EMISSION
    o.lk_emis = 0.5 * m.lk_b.x * (1.0 + dot(m.lk_emis_map, lk_t));
#endif
#ifdef SL_COLOR_ARRAY
    {
        // params: y = the array's first scene-store entry, z = _ColorsArrayOffset, w = the length (0: no
        // ColorArrayLightWithIds, every slot zero)
        let ca_n = i32(d.params.w);
        if ca_n > 0 {
            let ca_i = clamp(i32(floor(v.uv1.x * 10.0 + v.uv1.y + d.params.z + 0.5)), 0, ca_n - 1);
            o.array_color = scene.color_arrays[u32(d.params.y) + u32(ca_i)];
        } else {
            o.array_color = vec4(0.0);
        }
    }
#endif
    if d.extra.x < 0.5 {
        o.clip = vec4(0.0);
    }
#ifdef SL_MESH_PACKING
    // renderers share one packed mesh: vertices of another _MeshPackingId (uv2.y) collapse
    if d.params.x >= 0.0 && abs(v.uv1.y - d.params.x) > 0.1 {
        o.clip = vec4(0.0);
    }
#endif
    return o;
}

@fragment
fn fs_main(i: VsOut
#ifdef SL_DISSOLVE
    , @builtin(front_facing) front_facing: bool
#endif
) -> @location(0) vec4<f32> {
    let dd = draws[i.draw];
#ifdef SL_DISSOLVE
    // SimpleLit materials use world-centered space only; the rest are the CustomParticles forms
    let ds_axis = m.dissolve.xyz * inverseSqrt(dot(m.dissolve.xyz, m.dissolve.xyz));
#ifdef SL_DISSOLVE_PROGRESS
    let ds_prog = draw_fx(dd, FX_DISSOLVE_PROGRESS, dd.fx2.x, m.dissolve2.z);
    let ds_dir = ds_axis * select(1.0, -1.0, ds_prog < -0.001);
    let ds_off = abs(ds_prog) * (m.dissolve2.y - m.dissolve2.x) + m.dissolve2.x;
#else
    let ds_dir = ds_axis;
    let ds_off = m.dissolve.w;
#endif
    let ds_origin = dd.world[3].xyz;
    let ds_obj = transpose(mat3x3<f32>(dd.normal[0].xyz, dd.normal[1].xyz, dd.normal[2].xyz)) * (i.world_pos - ds_origin);
    let ds_p = select(select(ds_obj, i.world_pos, m.dissolve3.w > 0.5), i.world_pos - ds_origin, m.dissolve3.w > 1.5);
    let dissolve_d = (dot(ds_p, ds_dir) - ds_off) * select(1.0, -1.0, m.dissolve2.w > 0.5);
    if dissolve_d < 0.0 {
        discard;
    }
#endif
#ifdef SL_PRECISE_NORMAL
    let n = normalize(i.world_normal);
#else
    let n = i.world_normal;
#endif
    let metallic = m.a.x;
    let uv_base = i.uv * m.c.zw;
#ifdef SL_MPM
    let mpm = textureSample(mpm_tex, mpm_samp, uv_base * m.mpm_st.xy + m.mpm_st.zw);
#endif
#ifdef SL_MPM_SMOOTH_A
    let s = mpm.a * m.a.y;
#else
#ifdef SL_MPM_SMOOTH_G
    let s = (1.0 - mpm.g) * m.a.y;
#else
    let s = m.a.y;
#endif
#endif
    let s2 = s * s;
    let s4 = s2 * s2;
    let enable_diffuse = m.b.y > 0.5;
    let enable_specular = m.b.z > 0.5;
    let falloff = m.b.w > 0.5;
    var diffuse_sum = vec3(0.0);
    var spec_sum = vec3(0.0);
    let view = normalize(from_camera(i.world_pos));
    let r = view - 2.0 * dot(view, n) * n; // reflect(view, N), the decompiled form
    for (var k = 0; k < 5; k++) {
        let dir = scene.dir_direction[k].xyz;
        let col = scene.dir_color[k].rgb;
        var fall = 1.0;
        if falloff {
            let dp = i.world_pos - scene.dir_pos_radius[k].xyz;
            let rad = scene.dir_pos_radius[k].w;
            fall = 1.0 / (dot(dp, dp) / max(rad * rad, 1e-6) * 25.0 + 1.0);
        }
        if enable_diffuse {
            var dnl = dot(n, dir);
#ifdef SL_BOTH_SIDES
            dnl = select(dnl, dnl * -m.d.x, dnl < 0.0);
#else
            dnl = max(0.0, dnl);
#endif
            diffuse_sum += dnl * col * fall;
        }
        if enable_specular {
            let ddv = dir - r;
            var w = clamp(1.0 - dot(ddv, ddv) * 250.0 * s4, 0.0, 1.0);
            w = w * w;
            w = w * w;
            w = w * w; // ^8: the decompiled spherical-gaussian lobe
            spec_sum += col * (w * 500.0 * s4) * fall;
        }
    }
    // a light's MaterialPropertyBlockColorSetter replaces the colors on the renderer's block
    let ppl_color = draw_prop(dd, PROP_PPL_COLOR, m.ppl_color).rgb;
    let base_color = draw_prop(dd, PROP_COLOR, m.color).rgb;
    if m.c.x > 0.5 {
        let l = i.ppl_world - i.world_pos;
        let d2 = max(1e-5, dot(l, l));
#ifdef SL_BOTH_SIDES
        diffuse_sum += (abs(dot(n, l * inverseSqrt(d2))) / d2) * ppl_color * m.c.y;
#else
        diffuse_sum += (max(0.0, dot(n, l * inverseSqrt(d2))) / d2) * ppl_color * m.c.y;
#endif
    }
#ifdef SL_LIGHTMAP
    // the lightmap is the diffuse: no LIGHTMAP material enables DIFFUSE or SPECULAR
    diffuse_sum += baked_lightmap(i.uv_lm);
#endif
    var albedo = base_color;
#ifdef SL_VERTEX_COLOR
    albedo *= i.color.rgb;
#endif
    var dif_tint = vec3(1.0);
#ifdef SL_DIFFUSE_TEX
    let uv_dif = uv_base * m.diffuse_st.xy + m.diffuse_st.zw;
    dif_tint = textureSample(diffuse_tex, diffuse_samp, uv_dif).rgb;
    albedo *= dif_tint;
#endif
#ifdef SL_GROUND_FADE
    let g_fade = 1.0 - clamp(-i.world_pos.y * m.d.y + m.d.z, 0.0, 1.0);
    albedo *= g_fade;
#endif
#ifdef SL_DIRT_OCCLUSION
#ifdef SL_DIRT_OCC_SEC_UV
    let uv_do = i.uv2 * m.dirt_st.xy + m.dirt_st.zw;
#else
    let uv_do = uv_base * m.dirt_st.xy + m.dirt_st.zw;
#endif
    let dirt_occ = mix(1.0, textureSample(dirt_tex, dirt_samp, uv_do).r, m.h.y);
#endif
    var col: vec3<f32>;
    if enable_specular {
        var f0 = mix(vec3(0.04), select(albedo, albedo * diffuse_sum, enable_diffuse), metallic) * m.a.z;
#ifdef SL_GROUND_FADE
        // the fade reaches the dielectric 0.04 too
        f0 *= g_fade;
#endif
#ifdef SL_DIRT_OCC_SPEC
        f0 *= dirt_occ;
#endif
        col = albedo * diffuse_sum * (0.96 * (1.0 - metallic)) + f0 * spec_sum;
    } else {
        col = albedo * (1.0 - metallic) * diffuse_sum;
    }
#ifdef SL_REFLECTION_PROBE
    // the probe term adds after the ambient; every probe material has MULTIPLY_REFLECTIONS (the metallic tint)
    var probe_amb_scale = 1.0;
    var probe_add = vec3(0.0);
    {
#ifdef SL_PROBE_STATIC
        // REFLECTION_STATIC: the game's ray is worldPos + worldNormal, unnormalized (view-independent)
        let pd = i.world_pos + n;
#else
        let pd = r;
#endif
#ifdef SL_PROBE_BOX
#ifdef SL_PROBE_BOX_OFFSET
        let pb_min = scene.probe_min.xyz - m.f.xyz;
        let pb_max = scene.probe_max.xyz + m.f.xyz;
        let pb_origin = scene.probe_pos.xyz + m.g.xyz;
#else
        let pb_min = scene.probe_min.xyz;
        let pb_max = scene.probe_max.xyz;
        let pb_origin = scene.probe_pos.xyz;
#endif
        let pb_bound = select(pb_min, pb_max, pd > vec3(0.0));
        let pb_t3 = (pb_bound - i.world_pos) / pd;
        let sample_dir = pd * min(pb_t3.z, min(pb_t3.y, pb_t3.x)) + (i.world_pos - pb_origin);
#else
        let sample_dir = pd;
#endif
#ifdef SL_ANTIFLICKER
        // within the distance band, screen-space normal variance raises the roughness (cube LOD and probe scale)
        let aff = clamp((m.h.x - length(i.world_pos - frame.camera_pos.xyz)) * m.g.w, 0.0, 1.0) * m.f.w;
        let af_m = min(max(dot(dpdx(n), dpdx(n)), dot(dpdy(n), dpdy(n))), 1.0);
        var p_s = mix(s, min(1.0 - pow(af_m, 0.333), s), aff);
#else
        var p_s = s;
#endif
#ifdef SL_RIM_DIM
        let rim_f = (max(0.0, length(i.world_pos - frame.camera_pos.xyz) - m.rim.z) * m.rim.w + m.rim.y) * i.rim_dim;
        p_s = clamp(p_s - m.rim2.y * rim_f, 0.0, 1.0);
        let rim_dim_k = 1.0 - m.rim2.x * rim_f;
#endif
        let pr = 1.0 - p_s;
        let p_mip = pr * (1.7 - 0.7 * pr) * 6.0;
        let pc1 = textureSampleLevel(probe_cube1, probe_samp, sample_dir, p_mip).rgb;
        let pc2 = textureSampleLevel(probe_cube2, probe_samp, sample_dir, p_mip).rgb;
        // bake-group decode per channel: min(c, .5)·bakeId.rgb + (max(c − .5, 0)·bakeId.w)², summed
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
        probe = clamp(probe * 2.0, vec3(0.0), vec3(1.0)) * m.e.x;
        // the probe variants tint by _Color × the vertex color × the diffuse texture
        var p_base = base_color;
#ifdef SL_VERTEX_COLOR
        p_base *= i.color.rgb;
#endif
#ifdef SL_DIFFUSE_TEX
        p_base *= dif_tint;
#endif
#ifdef SL_PROBE_PRECISE
        let p_luma = dot(vec3(0.33), probe);
        let p_k = metallic * metallic * 2.5 + 1.0;
        let p_t = clamp(metallic - (p_luma * p_k) * (p_luma * p_k) * 0.1, 0.0, 1.0);
        let p_cmax = max(p_base.r, max(p_base.g, p_base.b));
        let p_sat = (p_cmax - min(p_base.r, min(p_base.g, p_base.b))) / max(p_cmax, 1e-5);
        let p_g = p_sat * metallic;
        probe = mix(probe, vec3(p_luma * p_k), max(p_g, m.e.y));
        probe *= (p_t * max(p_sat, 0.95)) * (p_base * (p_g * m.e.z + 1.0) - 1.0) + 1.0;
        probe *= max((1.0 - p_sat) * m.e.w * max(m.e.z, 1.0) * p_base * metallic, vec3(1.0));
        probe_amb_scale = (1.0 + p_sat) * (1.0 - metallic);
#else
        // MULTIPLY_REFLECTIONS
#ifdef SL_GROUND_FADE
        let p_col = p_base * g_fade;
#else
        let p_col = p_base;
#endif
        probe *= mix(vec3(1.0), p_col, metallic) * (2.0 * (0.2 + 0.8 * metallic));
#endif
#ifdef SL_RIM_DIM
        probe *= rim_dim_k;
#endif
        probe *= p_s;
#ifdef SL_GROUND_FADE
        probe *= g_fade;
#endif
        probe_add = probe;
    }
    col += albedo * max(vec3(m.a.w), m.nominal_diffuse.rgb * m.b.x) * probe_amb_scale;
    col += probe_add;
#else
    col += albedo * max(vec3(m.a.w), m.nominal_diffuse.rgb * m.b.x);
#endif
    var rim_bloom = 0.0;
#if defined(SL_RIMLIGHT_LERP) || defined(SL_RIMLIGHT_ADDITIVE)
    {
        let rim_c = draw_prop(dd, PROP_RIM_LIGHT_COLOR, m.rim_light);
        let rim_d = 1.0 - abs(dot(n, view));
        var rim_k = clamp((rim_d - m.rim_light2.y) * (1.0 / (1.0 - m.rim_light2.y)), 0.0, 1.0);
        rim_k = rim_k * rim_k * (3.0 - 2.0 * rim_k);
        let rim_i = m.rim_light2.x * rim_c.a;
#ifdef SL_RIMLIGHT_ADDITIVE
        col += rim_c.rgb * (rim_k * rim_i * rim_i);
#else
        col = mix(col, rim_c.rgb * rim_i, rim_k);
#endif
        rim_bloom = rim_i * rim_k * m.rim_light2.z;
    }
#endif
    let uv_sec = uv_base + m.sec_uv.xy;
#ifdef SL_MPM_OCCLUSION
    col *= mix(1.0, mpm.b, m.h.y);
#endif
#ifdef SL_OCCL_DETAIL
#ifdef SL_OCCL_DETAIL_SEC_UV
    let uv_dd = uv_sec * m.dd_st.xy + m.dd_st.zw;
#else
    let uv_dd = uv_base * m.dd_st.xy + m.dd_st.zw;
#endif
    let det_occ = mix(1.0, textureSample(dirt_detail_tex, dirt_detail_samp, uv_dd).r, draw_fx(dd, FX_OCCLUSION_DETAIL_INTENSITY, dd.fx.y, m.h.z));
#ifdef SL_OCCL_BEFORE_EMISSION
    col *= det_occ;
#endif
#endif
#ifdef SL_DIRT_OCCLUSION
#ifdef SL_OCCL_BEFORE_EMISSION
#ifndef SL_DIRT_OCC_SPEC
    col *= dirt_occ;
#endif
#endif
#endif
#ifdef SL_ACES_BEFORE_EMISSIVE
    col = aces(col);
#endif
    var bloom_a = rim_bloom;
    var fog_scale_mul = 1.0;
    // the pan clock: _Time.y + _TimeOffset (_TimeOffset alone with _CUSTOM_TIME_FREEZE, fog2.w = 0); the emission
    // chain runs on _Time.x = t / 20
    let t_pan = draw_fx(dd, FX_TIME_OFFSET, dd.fx.x, m.em_b.y) + frame.time.x * m.fog2.w;
    let t_e = 0.05 * t_pan;
#ifdef SL_EMISSION
    // the in-play variant (+ENABLE_BLOOM_FOG+MAIN_EFFECT_ENABLED): added unclamped unless
    // _EMISSIONCOLORTYPE_WHITEBOOST, and the emission locally suppresses the distance fog
#ifdef SL_DISTORTION
    let uv_d = uv_base * m.dist_st.xy + m.dist_st.zw + (m.dist.zw * t_pan) * m.dist_st.xy * 0.1;
    let d_tex = textureSample(distortion_tex, distortion_samp, uv_d).xy;
    let dist_s = draw_fx(dd, FX_DISTORTION_STRENGTH, dd.fx2.x, m.disp2.x);
    let uv_e0 = uv_base + (d_tex * (dist_s * 0.1) * m.dist.xy) * 2.0 - 1.0;
#else
    let uv_e0 = uv_base;
#endif
#ifdef SL_MPM_EMISSION
    var e_tex = vec2(mpm.g);
#elif defined(SL_EMISSION_SDF)
    var sdf_add = 0.0;
    var sdf_neg = 1.0;
    for (var k = 0; k < 4; k++) {
        let p_s = scene.sdf_points[k];
        let d_s = i.world_pos - p_s.xyz;
        let s_s = max(abs(p_s.w) - pow(max(dot(d_s, d_s), 1e-12), 0.25), 0.0);
        if p_s.w < 0.0 {
            sdf_neg *= clamp(1.0 - s_s * m.sdf_a.y, 0.0, 1.0);
        } else {
            sdf_add += s_s * m.sdf_a.x;
        }
    }
    let uvw_s = i.world_pos * draw_fx(dd, FX_SDF_NOISE_SCALE, dd.fx2.w, m.sdf_a.w) + m.sdf_pan.xyz * t_pan + m.sdf_off.xyz;
    var e_tex = vec2(sdf_add * sdf_neg + atlas3d(sdf_noise_tex, sdf_noise_samp, m.atl6, m.atl6b.xy, uvw_s).x * draw_fx(dd, FX_SDF_NOISE_INTENSITY, dd.fx.y, m.sdf_a.z));
#else
#ifdef SL_EMISSION_SEC_UV
    let uv_t = uv_sec * m.em_tex_st.xy + m.em_tex_st.zw + (m.em_speed.xy * t_e) * m.em_tex_st.xy;
#else
    let uv_t = uv_e0 * m.em_tex_st.xy + m.em_tex_st.zw + (m.em_speed.xy * t_e) * m.em_tex_st.xy;
#endif
    var e_tex = textureSample(emission_tex, emission_samp, uv_t).xy;
#endif
#ifdef SL_EM_MASK_UV2
    let uv_m = i.uv2 * m.em_mask_st.xy + m.em_mask_st.zw + (m.em_speed.zw * t_e) * m.em_mask_st.xy;
#else
    let uv_m = uv_base * m.em_mask_st.xy + m.em_mask_st.zw + (m.em_speed.zw * t_e) * m.em_mask_st.xy;
#endif
    let m_tex = textureSample(emission_mask, emission_mask_samp, uv_m).xy;
    let mask_i = draw_fx(dd, FX_EMISSION_MASK_INTENSITY, dd.fx.z, m.em_a.y);
#ifdef SL_EMISSION_MASK_ADD
    var m_e = vec2(1.0);
    if m.em_b.z > 0.5 {
        e_tex += m_tex * mask_i;
    }
#else
    var m_e = select(vec2(1.0), m_tex * mask_i + (1.0 - mask_i), m.em_b.z > 0.5);
#endif
#ifdef SL_SEC_EMISSION_MASK
#ifdef SL_SEC_EM_MASK_UV2
    let uv_sm = i.uv2 * m.em_sec_st.xy + m.em_sec_st.zw + (m.em_sec_speed.xy * t_e) * m.em_sec_st.xy;
#else
    let uv_sm = uv_base * m.em_sec_st.xy + m.em_sec_st.zw + (m.em_sec_speed.xy * t_e) * m.em_sec_st.xy;
#endif
    let s_tex = textureSample(sec_emission_mask, sec_emission_mask_samp, uv_sm).xy;
    let sec_i = draw_fx(dd, FX_SECONDARY_EMISSION_MASK_INTENSITY, dd.fx.w, m.em_b.w);
    m_e *= s_tex * sec_i + (1.0 - sec_i);
#endif
    var e_e = e_tex * m_e * draw_fx(dd, FX_EMISSION_BRIGHTNESS, dd.fx.z, m.em_a.x);
#ifdef SL_EMISSION_ANGLE
    e_e *= i.em_angle;
#endif
#ifdef SL_VE_MULT_ADD
    e_e *= i.color.a;
#endif
#ifdef SL_COLOR_ARRAY
    var e_tint = i.array_color;
#else
    var e_tint = draw_prop(dd, PROP_EMISSION_TEX_COLOR, m.em_tex_color);
#endif
#ifdef SL_TEX3D_EMISSION
    e_tint.a *= i.lk_emis;
#endif
    let wb_e = e_e.y * e_e.y * e_tint.a;
#ifdef SL_EMISSION_GRADIENT
    let grad_v = fract(draw_fx(dd, FX_GRADIENT_POSITION, dd.fx2.z, m.grad.y) + m.grad.x * t_e);
    let grad_c = textureSample(grad_tex, grad_samp, vec2(e_e.y * m.grad_st.x, grad_v * m.grad_st.y)).rgb;
    let tint_blk = draw_prop(dd, PROP_EMISSION_TEX_COLOR, vec4(-1.0));
    let grad_i = select(m.grad.z, tint_blk.a, (u32(dd.extra.w + 0.5) & FX_ALPHA_GRADIENT_INTENSITY) != 0u && tint_blk.a >= 0.0);
    col += clamp(e_e.x * grad_c, vec3(0.0), vec3(1.0)) * grad_i;
    bloom_a = m.em_a.z * grad_i;
    fog_scale_mul = 1.0 - m.em_b.x * e_e.x * e_tint.a;
#else
#ifdef SL_EMISSION_WB
    let wb_t = wb_e * m.em_a.w;
    col += clamp(e_tint.rgb * (e_e.x * e_tint.a) + vec3(wb_t * wb_t * frame.misc.y - frame.misc.z), vec3(0.0), vec3(1.0));
#else
    col += e_tint.rgb * (e_e.x * e_tint.a);
#endif
    bloom_a = wb_e * 3.5 * m.em_a.z;
    fog_scale_mul = 1.0 - m.em_b.x * e_e.x * e_tint.a;
#endif
#endif
#ifdef SL_EMISSION_FLIPBOOK
    {
        let fb_t = textureSample(emission_tex, emission_samp, i.fb_uv * m.em_tex_st.xy + m.em_tex_st.zw);
        let fb_e = dot(fb_t, i.fb_w) * draw_fx(dd, FX_EMISSION_BRIGHTNESS, dd.fx.z, m.em_a.x);
        let fb_tint = draw_prop(dd, PROP_EMISSION_TEX_COLOR, m.em_tex_color);
        col += fb_tint.rgb * (fb_e * fb_tint.a);
        bloom_a = fb_e * fb_e * fb_tint.a * 3.5 * m.em_a.z;
        fog_scale_mul = 1.0 - m.em_b.x * fb_e * fb_tint.a;
    }
#endif
#ifdef SL_VERTEX_EMISSION
    let em_color = draw_prop(dd, PROP_EMISSION_COLOR, m.em_color);
    var k_e = clamp((i.color.g - m.em_v.x) / max(1e-5, 1.0 - m.em_v.x), 0.0, 1.0);
    k_e = k_e * k_e * (3.0 - 2.0 * k_e) * m.em_v.y;
    let c_e = em_color * em_color.a;
    let b_e = k_e * c_e.a;
    let wb_a = b_e * i.color.a * m.em_v.w;
    col += clamp(c_e.rgb * k_e + vec3(wb_a * wb_a * frame.misc.y - frame.misc.z), vec3(0.0), vec3(1.0));
#ifdef SL_VE_MULT_ADD
    bloom_a += i.color.g * i.color.g * em_color.a * m.em_v.z;
#else
    bloom_a += i.color.a * i.color.a * em_color.a * m.em_v.z;
#endif
    fog_scale_mul -= m.em_b.x * b_e;
#endif
#ifdef SL_PARALLAX
    // _PARALLAX_FLEXIBLE: _Layers samples along the (reflected) view; PARALLAX_IRIDESCENCE cycles a rainbow's RGB
    // permutations per layer
    {
        let uv_par = uv_base * m.par_st.xy + m.par_st.zw + ((0.05 * t_pan) * m.par_a.xy) * m.par_st.xy;
#ifdef SL_PARALLAX_REFL
        let dir_p = r.xy;
#else
        let dir_p = view.xy;
#endif
        let par_color = draw_prop(dd, PROP_PARALLAX_COLOR, m.par_color);
#ifdef SL_PARALLAX_IRID
        let ph = fract(dot(r, m.irid.xyz) * m.par_b.w);
        let k_ir = clamp(abs(fract(vec3(ph) + vec3(0.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0) - 1.0, vec3(0.0), vec3(1.0));
        let rainbow = k_ir * k_ir * (3.0 - 2.0 * k_ir);
        var acc = vec3(0.0);
#else
        var acc = 0.0;
#endif
        for (var ip = 0; ip < 8; ip++) {
            let fi = f32(ip);
            if fi >= m.par_a.z {
                break;
            }
            let s_p = textureSample(parallax_tex, parallax_samp, uv_par + (m.par_b.x * fi + m.par_a.w) * dir_p).r;
            let w_p = m.par_b.z * fi + m.par_b.y;
#ifdef SL_PARALLAX_IRID
            var c_l = rainbow.brg;
            switch ip {
                case 0: { c_l = rainbow.rgb; }
                case 1: { c_l = rainbow.gbr; }
                case 2: { c_l = rainbow.bgr; }
                case 3: { c_l = rainbow.rbg; }
                case 4: { c_l = rainbow.grb; }
                default: {}
            }
            acc += (w_p * s_p) * c_l;
#else
            acc += w_p * s_p;
#endif
        }
#ifdef SL_PARALLAX_IRID
        let lum = (acc.r + acc.g + acc.b) * 0.5;
        let influence = draw_fx(dd, FX_IRIDESCENCE_COLOR_INFLUENCE, dd.fx2.w, m.irid.w);
        col += mix(acc, vec3(lum) * par_color.rgb, influence) * par_color.a;
#else
#ifdef SL_PARALLAX_MASK_VCOL
        acc *= i.color.g;
#endif
        col += acc * par_color.rgb;
#endif
    }
#endif
#ifdef SL_DIRT_OCCLUSION
#ifndef SL_OCCL_BEFORE_EMISSION
    col *= dirt_occ;
    bloom_a *= dirt_occ;
#endif
#endif
#ifdef SL_OCCL_DETAIL
#ifndef SL_OCCL_BEFORE_EMISSION
    col *= det_occ;
    bloom_a *= det_occ;
#endif
#endif
#ifndef SL_ACES_BEFORE_EMISSIVE
    col = aces(col);
#endif
    // A variant without the FOG keyword has no fog at all (Chroma's Standard geometry, halloween's GroundFog); inside
    // the pre-pass the fog goes toward the black buffer the pre-pass binds.
    var fog_s = 0.0;
    if fog_enabled() && m.fog.w > 0.5 {
        let sq_f = fog_sq_dist(i.world_pos);
        var vis = neon_vis(sq_f, 1.0, m.fog.x * fog_scale_mul, m.fog.y);
        if m.fog.z > 0.5 {
#ifdef SL_FOG_SOFTEN
            let d_f = sqrt(sq_f);
            vis *= height_fog(i.world_pos.y, m.fog2.x / (0.01 * m.h.w * d_f), m.fog2.y - 0.001 * m.d.w * d_f);
#else
            vis *= height_fog(i.world_pos.y, m.fog2.x, m.fog2.y);
#endif
        }
        fog_s = 1.0 - vis;
    }
    let haze = select(fog_color(i.clip.xy), vec3(0.0), in_prepass());
#ifdef SL_COLOR_BY_FOG
    let m_f = max(haze.r, max(haze.g, haze.b));
    let hl_f = min(m.color_fog.w, m_f * m_f * m_f * m.color_fog.y * m_f);
    let fog_c = min(vec3(m.color_fog.w), haze * m.color_fog.x * (1.0 + hl_f));
    col = mix(col * m.color_fog.z + fog_c, fog_c, fog_s);
#else
    col = mix(col, haze, fog_s);
#endif
    bloom_a *= 1.0 - fog_s; // the fog lerp targets w = 0
    col += vec3(blue_noise_dither(i.noise) * m.fog2.z);
#ifdef SL_DISSOLVE
    {
        // DISSOLVE_COLOR's cut edge, after the fog and the dither
        let k0 = clamp(1.0 - dissolve_d * m.dissolve3.y * select(m.dissolve3.z, 1.0, front_facing), 0.0, 1.0);
        let k = k0 * k0 * k0 * m.dissolve_color.a;
        col = mix(col, m.dissolve3.x * m.dissolve_color.rgb, k);
        bloom_a += k;
    }
#endif
    clip_reflection(i.world_pos);
    return blend_fold(vec4(col, bloom_a));
}
