// The classic note cubes (the classic environment's object style): the old JS player's look (beat.js, a metalness 0.98
// MeshStandardMaterial with emissive 0.3), out = color · (0.3 + env(reflect(-view, normal))) in its gamma space,
// linearized for the sRGB target. The environment is the game's NotesReflection cube (glossy mip 2, as gray). No ACES, no
// fog; alpha (the bloom mask) 0. Kept from NoteHD: the instance layout, Ghost notes' hidden cube, the Noodle dissolve's
// cutout and (NOTE_DEBRIS) the halves' plane cut.

const CUTOUT_TEX_SCALE = 0.5;
const ENV_MIP = 2.0;
#ifdef NOTE_DEBRIS
const NOTE_SIZE = 0.25;
#endif

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) refl: vec3<f32>,
    @location(2) @interpolate(flat) inst: u32,
    @location(3) object_pos: vec3<f32>,
};

@vertex
fn vs_main(v: MeshIn, @builtin(instance_index) ii: u32) -> VsOut {
    let inst = instances[ii];
    var o: VsOut;
    o.inst = ii;
    if (flags_of(inst.p[3].y) & FLAG_CUBE) == 0u {
        o.clip = HIDDEN;
        return o;
    }
    let wp = inst.model * vec4(v.position, 1.0);
    let n = normalize(world_normal(inst.model, v.normal));
    let view = normalize(to_camera(wp.xyz));
    o.refl = reflect(-view, n);
    o.world_pos = wp.xyz;
    o.object_pos = v.position;
    o.clip = frame.view_proj * wp;
    return o;
}

fn to_gamma(c: vec3<f32>) -> vec3<f32> {
    let x = max(c, vec3(0.0));
    return select(1.055 * pow(x, vec3(1.0 / 2.4)) - 0.055, x * 12.92, x <= vec3(0.0031308));
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let x = max(c, vec3(0.0));
    return select(pow((x + 0.055) / 1.055, vec3(2.4)), x / 12.92, x <= vec3(0.04045));
}

@fragment
fn fs_main(i: VsOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    mirror_clip(i.world_pos);
    let inst = instances[i.inst];
    let e = cutout_noise_at((i.world_pos - inst.model[3].xyz + inst.p[1].xyz) * CUTOUT_TEX_SCALE) - 1.1 * inst.p[1].w;
    if e + 0.1 < 0.0 {
        discard;
    }
#ifdef NOTE_DEBRIS
    let plane = inst.p[2];
    let pd = dot(i.object_pos, plane.xyz) + plane.w - inst.p[1].w * (NOTE_SIZE + plane.w);
    if pd < 0.0 {
        discard;
    }
#endif
    let dir = select(-i.refl, i.refl, front);
    let env = to_gamma(textureSampleLevel(reflection_cube, reflection_samp, dir, ENV_MIP).rgb);
    let gray = dot(env, vec3(0.299, 0.587, 0.114));
    let color = to_gamma(inst.p[0].rgb);
    var lin = to_linear(clamp(color * (0.3 + gray), vec3(0.0), vec3(1.0)));
#ifndef NOTE_DEBRIS
    // n·v from the reflection: dot(reflect(-v, n), v) = 2 (n·v)² - 1
    let tint_slot = hl_slot(inst.p[4].z);
    if tint_slot != 0u {
        let view = normalize(to_camera(i.world_pos));
        lin += highlight_tint(tint_slot, i.object_pos, sqrt(clamp((dot(normalize(i.refl), view) + 1.0) * 0.5, 0.0, 1.0)));
    }
#endif
    return vec4(lin, 0.0);
}
