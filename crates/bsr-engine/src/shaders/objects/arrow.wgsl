// Custom/GlowingInstancedHD on the note arrow (NoteArrowHD.mat): flat _Color (the material's white: nothing instances a
// color onto the arrow) with its own noise cutout whose 0 .. 0.05 edge band ADDS (1, 0, 0, 1). The arrow writes alpha 0,
// clearing the bloom mask (hard-edged white arrows in game frames; only the ArrowGlow quad glows).
//
// Instance = the note's: p[2] = the arrow CutoutEffect's _CutoutTexOffset xyz + _Cutout (DisappearingArrowController:
// 1 - arrow transparency), p[3].y = flags, p[4].y = the viewer's arrow paint slot (in place of the white).

#ifdef ARROW_CUSTOM
const ARROW_OFFSET = vec3<f32>(0.0);
#else
const ARROW_OFFSET = vec3<f32>(0.0, 0.108, -0.2535);
#endif
const ARROW_COLOR = vec4<f32>(1.0, 1.0, 1.0, 1.0);
const CUTOUT_TEX_SCALE = 2.0;
const FOG_START = 49.0;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    // world position relative to the arrow renderer's origin
    @location(0) rel: vec3<f32>,
    @location(1) @interpolate(flat) inst: u32,
    @location(2) world: vec3<f32>,
    @location(3) across: f32,
};

fn arrow_color(inst: Instance, across: f32) -> vec4<f32> {
#ifdef ARROW_CUSTOM
    return inst.p[0];
#else
    let slot = hl_slot(inst.p[4].y);
    if slot == 0u {
        return ARROW_COLOR;
    }
    return vec4(paint_at(slot, across / 0.3 + 0.5 + hl_phase()), 1.0);
#endif
}

@vertex
fn vs_main(v: MeshIn, @builtin(instance_index) ii: u32) -> VsOut {
    let inst = instances[ii];
    var o: VsOut;
    o.inst = ii;
    // ColorNoteVisuals: the arrow renderers switch off at 3/4 of the jump
    if (flags_of(inst.p[3].y) & FLAG_DECALS) == 0u {
        o.clip = HIDDEN;
        return o;
    }
#ifdef ARROW_LW
    // NoteArrowLW (the main effect off): the mesh shrinks toward -_CutoutTexOffset; no noise
    let local = (v.position + inst.p[2].xyz) * (1.0 - inst.p[2].w) - inst.p[2].xyz;
    let wp = inst.model * vec4(local + ARROW_OFFSET, 1.0);
#else
    let wp = inst.model * vec4(v.position + ARROW_OFFSET, 1.0);
#endif
    o.rel = (inst.model * vec4(v.position, 0.0)).xyz;
    o.world = wp.xyz;
    o.across = v.position.x;
    o.clip = frame.view_proj * wp;
    return o;
}

@fragment
fn fs_cutout_depth(i: VsOut) {
    let inst = instances[i.inst];
    if cutout_noise_at((i.rel + inst.p[2].xyz) * CUTOUT_TEX_SCALE) - 1.1 * inst.p[2].w + 0.1 < 0.0 {
        discard;
    }
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    let inst = instances[i.inst];
#ifdef ARROW_LW
    // GlowingInstancedLW without MAIN_EFFECT_ENABLED: the white boost from the fogged alpha, alpha not written
    let g = globals();
    let lw_vis = object_fog_vis(i.world, FOG_START, 1.0, 0.0, 0.0);
    let lw = mix(vec4(object_fog_color(i.clip.xy), 0.0), arrow_color(inst, i.across), lw_vis);
    // Blend One Zero, Zero Zero drawn without the blend unit: the alpha it stored, 0
    return vec4(clamp(lw.rgb + vec3(lw.a * lw.a * g.base_color_boost - g.base_color_boost_threshold), vec3(0.0), vec3(1.0)), 0.0);
#else
    let e = cutout_noise_at((i.rel + inst.p[2].xyz) * CUTOUT_TEX_SCALE) - 1.1 * inst.p[2].w + 0.1;
    if e < 0.0 {
        discard;
    }
    // max(1 - roundEven(|e| + 0.45), 0): 1 inside the 0 .. 0.05 edge band
    let edge = max(1.0 - round(abs(e) + 0.45), 0.0);
    let c = arrow_color(inst, i.across) + edge * vec4(1.0, 0.0, 0.0, 1.0);
    let vis = object_fog_vis(i.world, FOG_START, 1.0, 0.0, 0.0);
#ifdef ARROW_TRANSLUCENT
    return vec4(mix(object_fog_color(i.clip.xy), c.rgb, vis), inst.p[3].w);
#else
    // Blend One Zero, Zero Zero drawn without the blend unit: the alpha it stored, 0
    return vec4(mix(object_fog_color(i.clip.xy), c.rgb, vis), 0.0);
#endif
#endif
}
