// The wall stack: StretchableObstacle and its ParametricBox*Controller parts. The wall transform is the bottom centre of
// the near face; every part sits at local (0, h/2, l/2); sizes keep their sign (negative Noodle sizes mirror the box).
//   WALL_FRAME      Custom/ParametricBoxFrameHD: a constant-width band, unclamped (on an axis thinner than the band the
//                   inner ring crosses the opposite face, as in the game). Opaque; alpha 2a is the bloom mask, unclamped
//                   (the 8-bit target bounds it).
//   WALL_CORE_GRAB  Custom/ScreenDisplacementHD (ObstacleCoreHD): one displaced sample of the grab texture (the frame
//                   before queue 3003). Without a grab texture the undisplaced term runs in the blend unit as two passes,
//                   WALL_CORE_MUL then WALL_CORE_ADD, both Cull Back (the game's Cull Off only shows from inside a wall).
//   WALL_CORE_LW    Custom/ObstacleCoreLW, used without screen displacement effects: the bloom pre-pass, tinted; its
//                   cutout shrinks the box's x / y by 1 − _Cutout² in the vertex stage instead of discarding.
//   WALL_DEPTH      ObstacleCore/DepthWrite (Custom/CutoutShadowCaster): only its ShadowCaster pass draws, into the
//                   soft-depth pass with the core's cutout, so a dissolved wall casts only its shards.
//   WALL_FAKE_GLOW  Custom/ParametricBoxFakeGlow: hidden whenever the main effect runs, so always the variant without
//                   MAIN_EFFECT_ENABLED; the mesh has no normals, so the angle term is min(NaN, 1) = 1 on D3D.
//
// Instance: model = the wall transform, p[0] = _Color (linear rgb, raw a), p[1] = frame (w, h, l) + _Cutout,
// p[2] = core (w, h, l) + flags (1 = the frame draws: no zero dimension, else its vertices are 0/0 in the game),
// p[3] = _TintColor (linear lerp(color, white, 0.75), a unclamped), p[4] = _AddColor (linear color · 0.2, a 0),
// p[5] = frame _CutoutTexOffset, p[6] = core _CutoutTexOffset, p[7] = fake glow (w, h, l) + its _SizeParams.w,
// p[8] = the HD core's _CutoutTexOffset + _Cutout as its GPU-instanced batch reads them (instance 0's).

const EDGE_HALF = 0.025;           // StretchableObstacle _edgeSize 0.05, ParametricBoxFrameController: edgeSize / 2
const CORE_OFFSET = 0.01;          // _coreOffset (each axis)
const DISPLACEMENT_ALPHA_MUL = 0.75; // ObstacleCoreHD _DisplacementAlphaMul
const CUTOUT_TEX_SCALE = 0.2;      // ObstacleFrameHD / ObstacleCoreHD _CutoutTexScale
const DISPLACEMENT_STRENGTH = 250.0; // ObstacleCoreHD _DisplacementStrength (the shader scales it by 0.001)
const VIEW_ANGLE_DISTORTION = 1.0;   // ObstacleCoreHD _ViewAngleDistortionParam (shader default 4)
const MAIN_TEX_ST = vec4<f32>(0.3, 0.3, 0.0, 0.0); // ObstacleCoreHD _MainTex tiling
const FRAME_FOG_START = 7.0;         // ObstacleFrameHD _FogStartOffset (sqDist)
const CORE_FOG_START = 100.0;        // ObstacleCoreHD _FogStartOffset (sqDist)
const FAKE_GLOW_FOG_START = 0.0;     // ObstacleFakeGlowTextured _FogStartOffset (sqDist), _FogScale 1
const FOG_HEIGHT_SCALE = 2.5;        // both: _FogHeightScale (_FogHeightOffset 0)
const LW_TINT_ALPHA = 0.7;           // ObstacleCoreLW _TintColorAlpha (its _FogStartOffset / scale / height: the HD core's)

#ifdef WALL_CORE_GRAB
@group(2) @binding(0) var grab_tex: texture_2d<f32>;
@group(2) @binding(1) var grab_samp: sampler;
#endif

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) rel: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) inst: u32,
    @location(3) noise_uv: vec2<f32>,
    @location(4) to_cam: vec3<f32>,
    @location(5) normal: vec3<f32>,
    // ComputeGrabScreenPos stays homogeneous: the displacement is added before the divide
    @location(6) clip_w: f32,
    @location(7) world: vec3<f32>,
};

@vertex
fn vs_main(v: MeshIn, @builtin(instance_index) ii: u32) -> VsOut {
    let inst = instances[ii];
    var o: VsOut;
    o.inst = ii;
    o.uv = v.uv;
#ifdef WALL_FRAME
    if (flags_of(inst.p[2].w) & 1u) == 0u {
        o.clip = HIDDEN;
        return o;
    }
    let dims = inst.p[1].xyz;
    let half = dims * 0.5;
    let s = sign(v.position);
    let q = s + (v.position - s) * (2.0 * EDGE_HALF) / half;
    let offset = vec3(0.0, half.y, half.z);
    let local = q * half;
#endif
#ifdef WALL_FAKE_GLOW
    let dims = inst.p[7].xyz;
    let half = dims * 0.5;
    let s = sign(v.position);
    let q = s + (v.position - s) * (2.0 * inst.p[7].w) / half;
    let offset = vec3(0.0, inst.p[1].y * 0.5, inst.p[1].z * 0.5);
    let local = q * half;
#endif
#ifdef WALL_CORE
    let dims = inst.p[2].xyz;
    let offset = vec3(0.0, dims.y * 0.5, dims.z * 0.5);
    // the core's localScale = _UVScale = size − _coreOffset, signed
    let uv_scale = dims - vec3(CORE_OFFSET);
#ifdef WALL_CORE_LW
    let shrink = 1.0 - inst.p[1].w * inst.p[1].w;
    let local = v.position * vec3(shrink, shrink, 1.0) * uv_scale;
#else
    let local = v.position * uv_scale;
#endif
#endif
    let origin = inst.model * vec4(offset, 1.0);
    let wp = inst.model * vec4(offset + local, 1.0);
    o.rel = wp.xyz - origin.xyz;
    o.world = wp.xyz;
#ifdef WALL_CORE_GRAB
    // SCALE_UV: the face's noise-uv extents are the _UVScale components along its tangent and T×N (signed)
    let b = cross(v.tangent.xyz, v.normal);
    o.noise_uv = vec2(dot(uv_scale, v.tangent.xyz), dot(uv_scale, b)) * (v.uv * MAIN_TEX_ST.xy + MAIN_TEX_ST.zw);
    let core = inst.model * mat4x4<f32>(vec4(uv_scale.x, 0.0, 0.0, 0.0), vec4(0.0, uv_scale.y, 0.0, 0.0), vec4(0.0, 0.0, uv_scale.z, 0.0), vec4(offset, 1.0));
    o.normal = world_normal(core, v.normal);
    o.to_cam = to_camera(wp.xyz);
#endif
    o.clip = frame.view_proj * wp;
    o.clip_w = o.clip.w;
    return o;
}

fn cutout(rel: vec3<f32>, offset: vec3<f32>, value: f32) {
    if cutout_noise_at((rel + offset) * CUTOUT_TEX_SCALE) - value * 1.1 + 0.1 < 0.0 {
        discard;
    }
}

#ifdef WALL_DEPTH
@fragment
fn fs_depth(i: VsOut) {
    let inst = instances[i.inst];
    cutout(i.rel, inst.p[6].xyz, inst.p[1].w);
}
#endif

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    mirror_clip(i.world);
    let inst = instances[i.inst];
#ifdef WALL_FAKE_GLOW
    // no cutout: the fake glow's _Cutout is never set
    let vis = object_fog_vis(i.world, FAKE_GLOW_FOG_START, 1.0, FOG_HEIGHT_SCALE, 0.0);
    let t = textureSample(fake_glow_tex, fake_glow_samp, i.uv).a;
    let a = clamp(inst.p[0].a * vis, 0.0, 1.0) * t * t;
    let g = globals();
    return vec4(clamp(inst.p[0].rgb * a + vec3(a * a * g.base_color_boost - g.base_color_boost_threshold), vec3(0.0), vec3(1.0)), a);
#else
#ifdef WALL_FRAME
    cutout(i.rel, inst.p[5].xyz, inst.p[1].w);
    let fog = 1.0 - object_fog_vis(i.world, FRAME_FOG_START, 1.0, FOG_HEIGHT_SCALE, 0.0);
    return mix(vec4(inst.p[0].rgb, inst.p[0].a * 2.0), vec4(object_fog_color(i.clip.xy), 0.0), fog);
#endif
#ifdef WALL_CORE_MUL
    cutout(i.rel, inst.p[6].xyz, inst.p[1].w);
    // the Cube has no vertex color (white): alpha = _TintColor.a, unclamped
    return vec4(inst.p[3].rgb, inst.p[3].a * DISPLACEMENT_ALPHA_MUL);
#endif
#ifdef WALL_CORE_ADD
    cutout(i.rel, inst.p[6].xyz, inst.p[1].w);
    return vec4(inst.p[4].rgb, 0.0);
#endif
#ifdef WALL_CORE_LW
    // the fragment program has no cutout discard
    let vis = object_fog_vis(i.world, CORE_FOG_START, 1.0, FOG_HEIGHT_SCALE, 0.0);
    return vec4(object_fog_color(i.clip.xy) * inst.p[3].rgb + inst.p[4].rgb, vis * LW_TINT_ALPHA);
#endif
#ifdef WALL_DEPTH
    // the forward pass always discards; the soft-depth pass draws fs_depth
    discard;
    return vec4(0.0);
#endif
#ifdef WALL_CORE_GRAB
    let k = inst.p[3].a;
    var d = (textureSample(displacement_tex, displacement_samp, i.noise_uv).rg - 0.5) * (DISPLACEMENT_STRENGTH * 0.001) * k;
    d *= clamp(sqrt(abs(dot(normalize(i.to_cam), normalize(i.normal)))) * VIEW_ANGLE_DISTORTION, 0.0, 1.0);
    // the shift is d / w (far cores scramble less); the game's grab uv runs bottom-up (an RT: Unity flips the
    // projection), so its +y displacement is -y in the top-down uv here
    let grab = textureSample(grab_tex, grab_samp, i.clip.xy * frame.screen.zw + vec2(d.x, -d.y) / i.clip_w);
    // the instanced HD core reads its batch's instance-0 noise offset and cutout
    cutout(i.rel, inst.p[8].xyz, inst.p[8].w);
    var o = grab * inst.p[3] + vec4(inst.p[4].rgb, 0.0);
    o.a *= DISPLACEMENT_ALPHA_MUL;
    let vis = object_fog_vis(i.world, CORE_FOG_START, 1.0, FOG_HEIGHT_SCALE, 0.0);
    return mix(o, vec4(object_fog_color(i.clip.xy), 0.0), 1.0 - vis);
#endif
#endif
}
