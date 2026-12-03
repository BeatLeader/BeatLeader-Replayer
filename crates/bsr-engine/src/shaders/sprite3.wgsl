// Custom/Parametric3SliceSprite: a TubeBloomPrePassLight's baked glow (its _dynamic3SliceSprite controller), drawn when
// !_mainEffectPostProcessEnabled || _forceUseBakedGlow. The 8-vertex 3-slice mesh: 4 rows × 2 sides, the cap rows
// extending by the width beyond the body; ENABLE_Y_AXIS_BILLBOARD turns each sprite rigidly about its local Y axis
// toward the object-space camera.

struct Params {
    fog: vec4<f32>,   // _FogScale, _FogStartOffset, _EnableHeightFog, billboard (ENABLE_Y_AXIS_BILLBOARD)
    fog2: vec4<f32>,  // _FogHeightScale, _FogHeightOffset, _WorldSpaceFadePos, _WorldSpaceFadeSlope
    color: vec4<f32>, // (neon.wgsl's _Color, unused here)
    wn: vec4<f32>,    // world noise: _WorldNoiseScale, _WorldNoiseIntensityScale, _WorldNoiseIntensityOffset, _NoiseWarpSkewStrength
    wn2: vec4<f32>,   // _WorldNoiseScrolling.xyz, _NoiseWarpZoomStrength
};
@group(1) @binding(0) var<uniform> m: Params;
// the sprite's _MainTex: the tube's glowTex
@group(1) @binding(1) var glow_tex: texture_2d<f32>;
@group(1) @binding(2) var glow_samp: sampler;

struct VsIn {
    // x: side (−1 / +1), y: row (0..3)
    @location(0) position: vec3<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    // (uv.x·wRow, uv.y, wRow): the fragment divides x by z (u across the trapezoid's width)
    @location(1) uvq: vec3<f32>,
    @location(2) along: f32,
    @location(3) @interpolate(flat) tube: u32,
    @location(4) noise: vec3<f32>,
    @location(5) angle_fade: f32,
    // (_AlphaStart, _AlphaEnd) after the collision clip
    @location(6) @interpolate(flat) alphas: vec2<f32>,
};

@vertex
fn vs_main(v: VsIn, @builtin(instance_index) tube: u32) -> VsOut {
    let ts = tube_static[tube];
    let td = tube_dyn[tube];
    let side = v.position.x;
    let row = i32(v.position.y + 0.5);
    // the controller's length = (_length [+ width])·_multiplyLengthByAlphaMultiplier
    let num = tube_clipped(td, tube_child_length(ts, td, ts.spr_c.x) * td.mults.x);
    let center = ts.spr_c.y;
    let hw0 = ts.spr_b.z;
    let y_min = -num * center;
    let y_max = num * (1.0 - center);
    var local_y: f32;
    var uv_y: f32;
    let cap_uv = ts.spr_b.w;
    switch row {
        case 0: { local_y = y_min - hw0 * td.mults.z; uv_y = 0.0; }
        case 1: { local_y = y_min; uv_y = cap_uv; }
        case 2: { local_y = y_max; uv_y = 1.0 - cap_uv; }
        default: { local_y = y_max + hw0 * td.mults.z; uv_y = 1.0; }
    }
    let along = select(0.0, 1.0, row >= 2);
    // Refresh: _AlphaEnd follows the clipped length
    let full = tube_child_length(ts, td, ts.spr_c.x) * td.mults.x;
    let a_start = tube_child_alpha_start(ts, td, ts.spr_a.x);
    let a_end = mix(a_start, ts.spr_a.y, inverse_lerp0(full, num));
    // _EndWidth: the tube's, or the controller's widthEnd a FloatFx target set
    let end_w = select(ts.spr_a.w, td.ovr.w, td.ovr.w >= 0.0);
    var w_row: f32;
    if row == 0 {
        w_row = max(mix(end_w, ts.spr_a.z, 1.3333), 0.01 * ts.spr_a.z);
    } else if row == 3 {
        w_row = max(mix(ts.spr_a.z, end_w, 1.3333), 0.01 * end_w);
    } else {
        w_row = mix(ts.spr_a.z, end_w, along);
    }
    var hw = hw0 * td.mults.z * w_row;
#ifdef SPR_ALPHA_WIDTH_SCALE
    let ws = clamp(max(a_start, a_end) * max(td.color.a * td.ovr.y, ts.spr_b.y), 0.0, 1.0);
    let wt = clamp((ws - 0.02) / max(ws, 1e-5), 0.0, 1.0);
    hw *= wt * wt * (3.0 - 2.0 * wt);
#endif
    let world = td.world * ts.sprite_local;
    var obj: vec3<f32>;
    if m.fog.w > 0.5 {
        // the object-space camera (unity_WorldToObject · _WorldSpaceCameraPos).xz, normalized
        let a = world[0].xyz;
        let b = world[1].xyz;
        let c = world[2].xyz;
        let rel = to_camera(world[3].xyz);
        let det = dot(a, cross(b, c));
        let cam = vec2(dot(cross(b, c), rel), dot(cross(a, b), rel)) / det;
        let dl = length(cam);
        let d = select(vec2(0.0, 1.0), cam / dl, dl > 1e-6);
        obj = vec3(-d.y * (side * hw), local_y, d.x * (side * hw));
    } else {
        obj = vec3(side * hw, local_y, 0.0);
    }
    let wp = world * vec4(obj, 1.0);
    var o: VsOut;
    o.clip = frame.view_proj * wp;
    o.world_pos = wp.xyz;
    o.uvq = vec3(select(0.0, 1.0, side > 0.0) * w_row, uv_y, w_row);
    o.along = along;
    o.alphas = vec2(a_start, a_end);
    o.tube = tube;
    o.noise = noise_coord(o.clip, world[3].xy);
    o.angle_fade = 1.0;
#ifdef SPR_ANGLE_DISAPPEAR
    // fades as the camera nears the tube's axis
    {
        let axis = normalize(world[1].xyz);
        let axis_pt = (world * vec4(0.0, local_y, 0.0, 1.0)).xyz;
        let to_cam = to_camera(axis_pt);
        let dl = length(to_cam);
        let ax = dot(to_cam, axis);
        let perp = sqrt(max(dl * dl - ax * ax, 0.0));
        let t_ad = clamp((perp / max(dl, 1e-5) - 0.05) * 2.22222, 0.0, 1.0);
        o.angle_fade = t_ad * t_ad * (3.0 - 2.0 * t_ad);
    }
#endif
    if !tube_part_on(td, 4u) {
        o.clip = vec4(0.0);
    }
    return o;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    let ts = tube_static[i.tube];
    let td = tube_dyn[i.tube];
    let color = srgb_to_linear(td.color.rgb);
    let w1 = mix(i.alphas.x, i.alphas.y, i.along);
    let ia = max(td.color.a * td.ovr.y, ts.spr_b.y);
    let b = w1 * w1 * w1 * ia;
    var vis = 1.0;
    if fog_enabled() && !in_prepass() {
        vis = neon_vis(fog_sq_dist(i.world_pos), b, m.fog.x, m.fog.y);
        if m.fog.z > 0.5 {
            vis *= height_fog(i.world_pos.y, m.fog2.x, m.fog2.y);
        }
    }
    var a = vis * b;
#ifdef SPR_SQUARE_BRIGHTNESS
    a = a * a;
#endif
    a *= i.angle_fade;
    // the world noise sits between the angle fade and the world-space fade
#ifdef SPR_WORLD_NOISE
#ifdef SPR_WORLD_NOISE_WARP
    a *= world_noise(i.world_pos, m.wn, m.wn2, true);
#else
    a *= world_noise(i.world_pos, m.wn, m.wn2, false);
#endif
#endif
#ifdef SPR_WORLD_SPACE_FADE
    a *= clamp((i.world_pos.y - m.fog2.z) * m.fog2.w, 0.0, 1.0);
#endif
    // every variant squares the texture alpha
    let ta = textureSample(glow_tex, glow_samp, vec2(i.uvq.x / i.uvq.z, i.uvq.y)).a;
    a *= ta * ta;
    var c = color * a;
#ifdef SPR_WHITE_BOOST
    let wb = a * a * ts.spr_c.z;
    c += vec3(wb * wb * frame.misc.y - frame.misc.z);
#endif
#ifdef SPR_NOISE_DITHERING
    c += vec3(select(0.0, 1.0, a >= 0.001) * blue_noise_dither(i.noise));
#endif
#ifdef SPR_WHITE_BOOST
    c = clamp(c, vec3(0.0), vec3(1.0));
#endif
    clip_reflection(i.world_pos);
    return vec4(c, a * ts.spr_c.w);
}
