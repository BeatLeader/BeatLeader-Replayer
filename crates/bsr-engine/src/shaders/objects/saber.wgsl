// BasicSaberModel: SaberGlowingEdges, SaberBlade and SaberHandle (each R_x(-90)), all opaque. The glow comes from the
// screen bloom reading the alpha the edges and the blade write; the fake glows are inactive with post-processing on.
//   SABER_EDGES  Custom/GlowingInstancedHD: out = _Color, a full-strength bloom source.
//   SABER_BLADE  Custom/SaberBlade (the variant compiles no fog): a view rim around the blade axis from the OBJECT origin;
//                alpha n + rim unclamped (the target bounds it at 1).
//   SABER_HANDLE Custom/SimpleLit (Handle.mat, _RIMLIGHT_LERP, ACES): no diffuse, specular or probe.
//
// Colors: SetSaberGlowColor's MaterialPropertyBlock.SetColor(saberColor × tint), the product in gamma space, linearized.
// Instance: model = the controller pose × R_x(-90), p[0] = blade / edges color (linear), p[1] = handle _Color (color ×
// (0.5019608, 0.5019608, 0.5019608, 0)), p[2] = handle _RimLightColor.

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) rim: f32,
    @location(4) @interpolate(flat) inst: u32,
};

@vertex
fn vs_main(v: MeshIn, @builtin(instance_index) ii: u32) -> VsOut {
    let inst = instances[ii];
    var o: VsOut;
    o.inst = ii;
    let wp = inst.model * vec4(v.position, 1.0);
    o.world_pos = wp.xyz;
    o.uv = v.uv;
    // the normals and the rim axis transform as normals
    o.normal = normalize(world_normal(inst.model, v.normal));
#ifdef SABER_BLADE
    let axis = normalize(world_normal(inst.model, vec3(0.0, 1.0, 0.0)));
    let to_cam = to_camera(inst.model[3].xyz);
    let perp = normalize(to_cam - axis * dot(axis, to_cam));
    // _LightRimOffset -0.01, _LightRimScale 40
    o.rim = clamp((1.0 + -0.01 - dot(perp, o.normal)) * 40.0, 0.0, 1.0);
#else
    o.rim = 0.0;
#endif
    o.clip = frame.view_proj * wp;
    return o;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    mirror_clip(i.world_pos);
    let inst = instances[i.inst];
#ifdef SABER_EDGES
#ifdef SABER_EDGES_LW
    // GlowSaberInstancedLW (the main effect off): fogged (start 0, scale 0.5), then the white boost; alpha kept
    let g = globals();
    let lw = mix(vec4(object_fog_color(i.clip.xy), 0.0), inst.p[0], object_fog_vis(i.world_pos, 0.0, 0.5, 0.0, 0.0));
    return vec4(clamp(lw.rgb + vec3(lw.a * lw.a * g.base_color_boost - g.base_color_boost_threshold), vec3(0.0), vec3(1.0)), lw.a);
#else
    return inst.p[0];
#endif
#endif
#ifdef SABER_BLADE
    let g = globals();
    // _MainTexSpeed (0, 6), _MainTex_ST (1, 1, 0, 0), _Brightness 1
    let uv = (vec2(0.0, 6.0) * g.clock20 + i.uv) * vec2(1.0, 1.0) + vec2(0.0, 0.0);
    let n = textureSample(saber_noise_tex, saber_noise_samp, uv).r * 1.0;
    let tint = inst.p[0];
#ifdef SABER_BLADE_NO_MAIN_EFFECT
    // without MAIN_EFFECT_ENABLED the base keeps _TintColor.a and lerps toward white
    let base_off = clamp(vec4(vec3(n), 0.0) + tint, vec4(0.0), vec4(1.0));
    return mix(base_off, vec4(1.0), n + i.rim);
#else
    let base = vec4(clamp(vec3(n) + tint.rgb, vec3(0.0), vec3(1.0)), 0.0);
    return mix(base, tint, n + i.rim);
#endif
#endif
#ifdef SABER_HANDLE
    let view_dir = normalize(from_camera(i.world_pos));
    // the interpolated normal is not re-normalized per fragment (as the game)
    var t = clamp((1.0 - abs(dot(i.normal, view_dir)) - 0.0) / (1.0 - 0.0), 0.0, 1.0);
    t = t * t * (3.0 - 2.0 * t);
    let base = inst.p[1].rgb * max(vec3(0.0), vec3(1.0) * 1.0);
    let rim_color = inst.p[2];
    let k = rim_color.a * 1.0;
    let lit = aces(mix(base, rim_color.rgb * k, t));
    // Handle.mat's Blend One Zero, Zero Zero drawn without the blend unit: the alpha it stored, 0
    return vec4(lit, 0.0);
#endif
}
