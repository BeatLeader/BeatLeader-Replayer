// Custom/SliderNoteCrossedStrips: the arc (slider), the SliderCrossedStrips material's variant. Blend One One, alpha Zero
// One (no bloom mask), ZWrite Off, Cull Off.
// The game's mesh (SliderMeshConstructorCrossedStrips) puts four vertices on every path point (two along the frame
// normal, two along the binormal) with z flattened to 0; here they are generated from the point buffer, one instance
// per arc, 12 vertices per segment, segments past the arc's own count collapsed.
//
// Instance: model = the arc transform (SliderMovement position, the head's lane rotation), p[0] = the saber attraction
// point in arc-local space + _SaberAttractionMultiplier, p[1] = (_TimeSinceHeadNoteJump, _JumpSpeed, _JumpDistance,
// _SliderZLength), p[2] = _HeadNoteJumpData + _TailHeadNoteJumpOffsetDifference, p[3] = _TailNoteJumpData +
// _SliderLength, p[4] = (_HeadFadeLength, _TailFadeLength, _Random, _Cutout), p[5] = _Color (linear rgb of initColor ·
// intensity; a = initColor.a · intensity · _AlphaMultiplier), p[6] = (first point, point count).

// SliderCrossedStrips.mat
const WIDTH = 0.15;
const ATTRACTOR_ATTACK = 0.25;
const ATTRACTOR_FADE_LENGTH = 0.5;
const ATTRACTOR_FADE_OFFSET = 0.0;
const UV_PANNING = vec2<f32>(1.8, 0.17);
const MAIN_TEX_ST = vec4<f32>(0.1, 3.0, 0.0, 0.0);

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) across: f32,
    @location(2) alpha: f32,
    @location(3) @interpolate(flat) inst: u32,
    @location(4) world_pos: vec3<f32>,
};

const FOG_START = 100.0;
const FOG_SCALE = 0.5;

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VsOut {
    let inst = instances[ii];
    let g = globals();
    var o: VsOut;
    o.inst = ii;
    let segment = vi / 12u;
    let j = vi % 12u;
    let count = u32(inst.p[6].y + 0.5);
    if segment + 1u >= count {
        o.clip = HIDDEN;
        return o;
    }
    // per segment, strip 1 (vertices 0, 1, 4, 5) then strip 2 (+2)
    var triangles = array<u32, 6>(0u, 4u, 1u, 1u, 4u, 5u);
    let corner = triangles[j % 6u] + select(0u, 2u, j >= 6u);
    let point = arc_points[u32(inst.p[6].x + 0.5) + segment + corner / 4u];
    let k = corner % 4u;
    let normal = select(point.b.xyz, point.n.xyz, k < 2u);
    let side_uv = f32(k % 2u);
    let path_t = point.a.z;
    let z_norm = point.a.w;

    let saber = inst.p[0].xyz;
    let attraction = inst.p[0].w;
    let time_since_head = inst.p[1].x;
    let jump_speed = inst.p[1].y;
    let jump_distance = inst.p[1].z;
    let z_length = inst.p[1].w;
    let slider_length = inst.p[3].w;
    let vert_z = z_norm * z_length;

    // the saber attraction weight
    let z_a = saber.z;
    let z_ahead = max(vert_z - z_a, 0.0);
    var w = 1.0 - z_ahead / max(z_length - z_a, 1.0);
    let half_dist = jump_distance * 0.5;
    w *= 1.0 - min(half_dist, z_ahead) / half_dist;
    w *= clamp((z_a / jump_speed) / ATTRACTOR_ATTACK, 0.0, 1.0);
    w = w * w * attraction;

    // the jump: the baked y is the note's peak; subtract the remaining rise
    let t = max(time_since_head - vert_z / jump_speed, 0.0);
    let jd = mix(inst.p[2].xyz, inst.p[3].xyz, z_norm);
    let y_raw = inst.p[2].w * z_norm + point.a.y - (jd.z - (jd.y * t - jd.x * t * t * 0.5));

    // soft lane clamps (y into [width, 3], x into [-2.5, 2.5]); no y clamp without a track lane
    var sy = clamp((y_raw - WIDTH) * 0.666666687 / (3.0 - WIDTH) + 0.166666672, 0.0, 1.0);
    sy = sy * sy * (3.0 - 2.0 * sy);
    let y = select(sy * (3.0 - WIDTH) + WIDTH, y_raw, g.track_lane_y < 0.0);
    var sx = clamp((point.a.x + 2.5) * 0.13333334 + 0.166666672, 0.0, 1.0);
    sx = sx * sx * (3.0 - 2.0 * sx);
    let x = sx * 5.0 - 2.5;

    var p = mix(vec3(x, y, vert_z), saber, w);

    // the strip narrows to nothing just behind the cut plane
    let side = (side_uv - 0.5) * 2.0;
    let half_jump_duration = half_dist / jump_speed;
    let dist_to_cut = (half_jump_duration - t) * jump_speed;
    let width_scale = clamp(dist_to_cut * 4.0 + 2.0, 0.0, 1.0) * WIDTH;
    p += normal * side * width_scale;
    let fade_cut = clamp(dist_to_cut * 4.0, 0.0, 1.0);
    let fade_in = clamp(t / (half_jump_duration * 0.5), 0.0, 1.0);

    // the alpha dip around the saber contact point
    let d = (p - saber) / ATTRACTOR_FADE_LENGTH;
    var af = clamp(dot(d, d) - ATTRACTOR_FADE_OFFSET, 0.0, 1.0);
    af *= af;

    // _ROTATE_UV_90_CW: u runs along the path; panned on the shader clock
    let uv_r = vec2(path_t, 1.0 - side_uv);
    var uv = uv_r * (vec2(slider_length, 2.0 * width_scale) * MAIN_TEX_ST.xy) + MAIN_TEX_ST.zw + g.clock * UV_PANNING;
    uv.x += inst.p[4].z;
    o.uv = uv;
    o.across = uv_r.y;

    var head_fade = clamp(path_t * slider_length / inst.p[4].x, 0.0, 1.0);
    head_fade *= head_fade;
    var tail_fade = clamp((1.0 - path_t) * slider_length / inst.p[4].y, 0.0, 1.0);
    tail_fade *= tail_fade;
    o.alpha = af * head_fade * tail_fade * fade_in * fade_cut * (1.0 - inst.p[4].w);

    let wp = inst.model * vec4(p, 1.0);
    o.world_pos = wp.xyz;
    o.clip = frame.view_proj * wp;
    return o;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    mirror_clip(i.world_pos);
    let inst = instances[i.inst];
    let g = globals();
    // EDGE_FADE across the strip
    var edge = 1.0 - 2.0 * abs(i.across - 0.5);
    edge *= edge;
    // _FOGTYPE_ALPHA + PRECISE_FOG: per fragment
    let att = object_fog_vis(i.world_pos, FOG_START, FOG_SCALE, 0.0, 0.0);
    // _ALPHACHANNEL_RED: the MistNoise streaks
    let alpha = edge * textureSample(mist_tex, mist_samp, i.uv).r * i.alpha * inst.p[5].a * att;
    // _WHITEBOOSTTYPE_ALWAYS with PRECISE_FOG: (att² · alpha)²
    let wb = att * att * alpha;
    let boost = (wb * wb) * g.base_color_boost - g.base_color_boost_threshold;
    let rgb = clamp(inst.p[5].rgb * alpha + vec3(boost), vec3(0.0), vec3(1.0));
    return vec4(rgb, alpha);
}
