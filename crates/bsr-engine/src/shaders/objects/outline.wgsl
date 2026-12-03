// The viewer's highlight outline (not a game feature): the marked note's mesh grown outward and drawn with its back
// faces only (Cull Front) after the cubes, an inverted hull seen as a rim around the silhouette; depth as the note.
// Box meshes grow per axis along the signs of each vertex's offset from the box centre (the same width on every face,
// the bevels kept round); the faceted bomb grows radially. The width is fixed in the world, so a far note's outline
// shrinks with the note. Cutout and fog are the cube's. Alpha is the bloom mask: 1 with "Outline glow", else 0.
// Instance = the note's copy: model, p[1] = _CutoutTexOffset xyz + _Cutout, p[4] = (outline slot, -, -, mesh code:
// 0 cube, 1 chain head, 2 chain link, 3 bomb); the style in instances[0].p[2] = (gradient speed, width, glow 0 / 1, -).

// the world width of one unit of the width setting
const OUTLINE_UNIT = 0.006;
const CUTOUT_TEX_SCALE = 0.5;
const FOG_START = 100.0;
const FOG_SCALE = 0.5;
const FOG_HEIGHT_SCALE = 2.5;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    // the object-space position about the mesh's centre (the gradient's angle)
    @location(1) centred: vec3<f32>,
    @location(2) @interpolate(flat) inst: u32,
};

// The chain head's top part spans y -0.04 .. 0.2474; the other boxes are centred.
fn box_centre(code: u32) -> vec3<f32> {
    if code == 1u {
        return vec3(0.0, 0.1037, 0.0);
    }
    return vec3(0.0);
}

@vertex
fn vs_main(v: MeshIn, @builtin(instance_index) ii: u32) -> VsOut {
    let inst = instances[ii];
    var o: VsOut;
    o.inst = ii;
    let m = inst.model;
    let code = hl_slot(inst.p[4].w);
    let w = instances[0].p[2].y * OUTLINE_UNIT;
    // the object-space grow of a world width w along each model axis (a scaled or Noodle-stretched note)
    let axis = vec3(length(m[0].xyz), length(m[1].xyz), length(m[2].xyz));
    let grow = w / max(axis, vec3(1e-6));
    let c = box_centre(code);
    var p = v.position;
    if code == 3u {
        let l = length(p);
        if l > 1e-6 {
            p += p / l * grow;
        }
    } else {
        p += sign(p - c) * grow;
    }
    let wp = m * vec4(p, 1.0);
    o.world_pos = wp.xyz;
    o.centred = v.position - c;
    o.clip = frame.view_proj * wp;
    return o;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    mirror_clip(i.world_pos);
    let inst = instances[i.inst];
    let e = cutout_noise_at((i.world_pos - inst.model[3].xyz + inst.p[1].xyz) * CUTOUT_TEX_SCALE) - 1.1 * inst.p[1].w;
    if e + 0.1 < 0.0 {
        discard;
    }
    // around the note, from its top, clockwise as seen by the player
    let around = 0.25 - atan2(i.centred.y, i.centred.x) / 6.2831853;
    let col = paint_at(hl_slot(inst.p[4].x), around + hl_phase());
    let fog = 1.0 - object_fog_vis(i.world_pos, FOG_START, FOG_SCALE, FOG_HEIGHT_SCALE, 0.0);
    return vec4(mix(col, object_fog_color(i.clip.xy), fog), instances[0].p[2].z);
}
