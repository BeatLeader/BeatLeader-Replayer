// Custom/NoteHD: the note cube, the chain head and link cubes, and (NOTE_BOMB) the bomb, which compiles the same body
// without rim-dim and height fog. The whole lighting model is the static NotesReflection cube at a roughness-driven mip:
// no scene lights, no ambient, no probe. Back faces (only seen with Cull Off, the debris) sample -dir × 0.259259. The
// dissolve edge band is a flat _Color.rgb with alpha 1 (it blooms).
//
// Instance: model = the cube's world matrix, p[0] = _Color (linear rgb, a = _defaultColorAlpha 1; the bomb:
// _SimpleColor), p[1] = _CutoutTexOffset xyz + _Cutout (Noodle: 1 - dissolve), p[3].y = flags, p[4].z = the viewer's
// highlight tint slot (0 none).
//
// NOTE_DEBRIS: NoteDebrisHD.mat, whose in-game variant compiles no fog: the saber plane cut in the mesh's object space
// advances with _Cutout and joins the dissolve edge band. Instance: model = the NoteDebrisMesh renderer, p[0] = _Color,
// p[1] = _CutoutTexOffset xyz + _Cutout, p[2] = _CutPlane, p[3].y = flags.

#ifdef NOTE_DEBRIS
// NoteDebrisHD.mat
const SMOOTHNESS = 0.95;
const RIM_SCALE = 1.0;
const RIM_OFFSET = -0.2;
const RIM_CAMERA_DISTANCE_OFFSET = 7.0;
const RIM_CAMERA_DISTANCE_SCALE = 0.03;
const RIM_DARKENING = 0.2;
const NOTE_SIZE = 0.25;
const CUT_PLANE_EDGE_GLOW_WIDTH = 0.05;
#elif NOTE_BOMB
// BombNoteHD.mat
const SMOOTHNESS = 1.0;
const RIM_SCALE = 2.0;
const RIM_OFFSET = -0.3;
const RIM_CAMERA_DISTANCE_OFFSET = 4.0;
const RIM_CAMERA_DISTANCE_SCALE = 0.01;
#else
// NoteHD.mat = BurstSliderNoteHD.mat = BurstSliderHeadNoteHD.mat
const SMOOTHNESS = 0.95;
const RIM_SCALE = 2.0;
const RIM_OFFSET = -0.1;
const RIM_CAMERA_DISTANCE_OFFSET = 5.0;
const RIM_CAMERA_DISTANCE_SCALE = 0.03;
const RIM_DARKENING = 0.2;
#endif
const FINAL_COLOR_MUL = 1.0;
const CUTOUT_TEX_SCALE = 0.5;
const FOG_START = 100.0;
const FOG_SCALE = 0.5;
#ifdef NOTE_BOMB
#ifdef NOTE_LW
// BombNoteLW.mat: HEIGHT_FOG (_EnableHeightFog 1, _FogHeightScale 2.5)
const FOG_HEIGHT_SCALE = 2.5;
#else
const FOG_HEIGHT_SCALE = 0.0;
#endif
#else
const FOG_HEIGHT_SCALE = 2.5;
#endif

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) refl: vec3<f32>,
    @location(2) dist: f32,
    @location(3) rim: f32,
    @location(4) @interpolate(flat) inst: u32,
    @location(5) object_pos: vec3<f32>,
    @location(6) ndv: f32,
};

@vertex
fn vs_main(v: MeshIn, @builtin(instance_index) ii: u32) -> VsOut {
    let inst = instances[ii];
    var o: VsOut;
    o.inst = ii;
    // DisappearingArrowControllerBase: Ghost notes disable the cube renderer
    if (flags_of(inst.p[3].y) & FLAG_CUBE) == 0u {
        o.clip = HIDDEN;
        return o;
    }
    let wp = inst.model * vec4(v.position, 1.0);
    let n = normalize(world_normal(inst.model, v.normal));
    let view = normalize(to_camera(wp.xyz));
    o.refl = spawn_rotate(reflect(-view, n));
    o.dist = length(wp.xyz - frame.camera_pos.xyz);
    o.rim = clamp((1.0 + RIM_OFFSET - dot(view, n)) * RIM_SCALE + max(o.dist - RIM_CAMERA_DISTANCE_OFFSET, 0.0) * RIM_CAMERA_DISTANCE_SCALE, 0.0, 1.0);
    o.world_pos = wp.xyz;
    o.object_pos = v.position;
    o.ndv = dot(view, n);
#ifdef NOTE_LW
    // Custom/NoteLW's cutout shrinks the drawn mesh toward its origin; the reflection, rim and fog keep the full size
    o.clip = frame.view_proj * (inst.model * vec4(v.position * (1.0 - inst.p[1].w), 1.0));
#else
    o.clip = frame.view_proj * wp;
#endif
    return o;
}

// ShadowCaster (ENABLE_CUTOUT): the cut plane without the _Cutout advance
@fragment
fn fs_cutout_depth(i: VsOut) {
    let inst = instances[i.inst];
#ifdef NOTE_DEBRIS
    if dot(i.object_pos, inst.p[2].xyz) + inst.p[2].w < 0.0 {
        discard;
    }
#endif
    if cutout_noise_at((i.world_pos - inst.model[3].xyz + inst.p[1].xyz) * CUTOUT_TEX_SCALE) - 1.1 * inst.p[1].w + 0.1 < 0.0 {
        discard;
    }
}

@fragment
fn fs_main(i: VsOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let inst = instances[i.inst];
    let color = inst.p[0];
#ifdef NOTE_LW
    // no dissolve noise and no glowing edge
    var edge = 0.0;
#else
    // world-space noise around the renderer's origin
    let e = cutout_noise_at((i.world_pos - inst.model[3].xyz + inst.p[1].xyz) * CUTOUT_TEX_SCALE) - 1.1 * inst.p[1].w;
    if e + 0.1 < 0.0 {
        discard;
    }
    // saturate(1 - roundEven(e + 0.55)): 1 inside the -0.1 .. -0.05 band
    var edge = clamp(1.0 - round(e + 0.55), 0.0, 1.0);
#endif
#ifdef NOTE_DEBRIS
    // the cut face recedes with _Cutout; its last 5 mm glow like the dissolve edge
    let plane = inst.p[2];
    let pd = dot(i.object_pos, plane.xyz) + plane.w - inst.p[1].w * (NOTE_SIZE + plane.w);
    if pd < 0.0 {
        discard;
    }
    let pt = clamp((pd - (CUT_PLANE_EDGE_GLOW_WIDTH + 0.005)) / -0.005, 0.0, 1.0);
    edge = min(pt * pt * (3.0 - 2.0 * pt) + edge, 1.0);
#endif
#ifdef NOTE_BOMB
    let rim = 0.0;
    let rim_dim = 1.0;
#else
    let rim = i.rim;
    let rim_dim = 1.0 - rim * RIM_DARKENING;
#endif
    let x = (1.0 - SMOOTHNESS) + rim + clamp(i.dist * 0.01 - 0.3, 0.0, 1.0);
    let mip = (1.7 - 0.7 * x) * x * 6.0;
    let dir = select(-i.refl, i.refl, front);
    let back_dim = select(0.259259254, 1.0, front);
    let refl = textureSampleLevel(reflection_cube, reflection_samp, dir, mip).rgb;
    var lit = (rim_dim * FINAL_COLOR_MUL * back_dim) * color.rgb * refl;
#ifndef NOTE_DEBRIS
    let tint_slot = hl_slot(inst.p[4].z);
    if tint_slot != 0u {
        lit += highlight_tint(tint_slot, i.object_pos, i.ndv);
    }
#endif
    // ACES right after the edge mix, before the fog lerp; the fog leaves the alpha (the edge) alone
    let col = aces(mix(lit * color.a, color.rgb, edge));
#ifdef NOTE_DEBRIS
    return vec4(col, edge);
#else
    let fog = 1.0 - object_fog_vis(i.world_pos, FOG_START, FOG_SCALE, FOG_HEIGHT_SCALE, 0.0);
#ifdef NOTE_TRANSLUCENT
    let alpha = inst.p[3].z;
#else
    let alpha = edge;
#endif
    return vec4(mix(col, object_fog_color(i.clip.xy), fog), alpha);
#endif
}
