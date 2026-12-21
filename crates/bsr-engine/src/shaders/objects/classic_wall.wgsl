// The classic walls (the classic environment's object style): the old JS player's wallShader (wall-shader.js): per box
// face, 3 px lines along its UV borders lerped from the wall color to white, alpha 1; inside, the color at 0.4 with
// alpha 0.3; a wall without a frame (a zero dimension) has no lines. In its gamma space, linearized for the sRGB target.
// The output alpha only weights the blend: the frame alpha (the bloom mask) is kept.
// The box: Unity's Cube on the wall's core with the HD core's instance layout (obstacle.wgsl): p[0] = the color
// (linear), p[1].w = _Cutout, p[2] = (w, h, l) + flags (1 = the frame draws), p[6] = the core's _CutoutTexOffset.

const CUTOUT_TEX_SCALE = 0.2;
const THICKNESS = 3.0;
#ifdef EDITOR_WALL
// NoteMovement._zOffset: walls' front face sits 0.25m closer to the player than the note cut plane.
const BEAT_Z = 0.25;
const BEAT_LINE = vec3(1.0, 0.25, 0.30);
const BEAT_LINE_PX = 2.2;
const SELECTED = vec3(0.22, 0.65, 1.0);
#endif

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) rel: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) inst: u32,
#ifdef EDITOR_WALL
    @location(3) local_z: f32,
#endif
};

@vertex
fn vs_main(v: MeshIn, @builtin(instance_index) ii: u32) -> VsOut {
    let inst = instances[ii];
    var o: VsOut;
    o.inst = ii;
    o.uv = v.uv;
    let dims = inst.p[2].xyz;
    let offset = vec3(0.0, dims.y * 0.5, dims.z * 0.5);
    let origin = inst.model * vec4(offset, 1.0);
    let wp = inst.model * vec4(offset + v.position * dims, 1.0);
    o.rel = wp.xyz - origin.xyz;
#ifdef EDITOR_WALL
    o.local_z = (v.position.z + 0.5) * dims.z;
#endif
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
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    let inst = instances[i.inst];
    let grid = abs(fract(i.uv - 0.5) - 0.5) / fwidth(i.uv);
#ifdef EDITOR_WALL
    let fw_z = fwidth(i.local_z);
#endif
    let a = min(grid.x, grid.y);
    if cutout_noise_at((i.rel + inst.p[6].xyz) * CUTOUT_TEX_SCALE) - inst.p[1].w * 1.1 + 0.1 < 0.0 {
        discard;
    }
    let color = to_gamma(inst.p[0].rgb);
    let flags = flags_of(inst.p[2].w);
    let framed = (flags & 1u) != 0u;
#ifdef EDITOR_WALL
    if framed && inst.p[2].z > BEAT_Z && fw_z > 1e-5 {
        let d = abs(i.local_z - BEAT_Z) / fw_z;
        if d < BEAT_LINE_PX {
            return vec4(to_linear(mix(BEAT_LINE, vec3(1.0), 1.0 - sqrt(d / BEAT_LINE_PX))), 1.0);
        }
    }
    let edge = select(color, SELECTED, (flags & 2u) != 0u);
#else
    let edge = color;
#endif
    if a < THICKNESS && framed {
        return vec4(to_linear(mix(edge, vec3(1.0), 1.0 - sqrt(a / THICKNESS))), 1.0);
    }
    return vec4(to_linear(color * 0.4), 0.3);
}
