// The classic walls (the classic environment's object style): the old JS player's wallShader (wall-shader.js): per box
// face, 3 px lines along its UV borders lerped from the wall color to white, alpha 1; inside, the color at 0.4 with
// alpha 0.3; a wall without a frame (a zero dimension) has no lines. In its gamma space, linearized for the sRGB target.
// The output alpha only weights the blend: the frame alpha (the bloom mask) is kept.
// The box: Unity's Cube on the wall's core with the HD core's instance layout (obstacle.wgsl): p[0] = the color
// (linear), p[1].w = _Cutout, p[2] = (w, h, l) + flags (1 = the frame draws), p[6] = the core's _CutoutTexOffset.

const CUTOUT_TEX_SCALE = 0.2;
const THICKNESS = 3.0;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) rel: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) inst: u32,
    @location(3) world: vec3<f32>,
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
    o.world = wp.xyz;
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
    mirror_clip(i.world);
    let inst = instances[i.inst];
    let grid = abs(fract(i.uv - 0.5) - 0.5) / fwidth(i.uv);
    let a = min(grid.x, grid.y);
    if cutout_noise_at((i.rel + inst.p[6].xyz) * CUTOUT_TEX_SCALE) - inst.p[1].w * 1.1 + 0.1 < 0.0 {
        discard;
    }
    let color = to_gamma(inst.p[0].rgb);
    let framed = (flags_of(inst.p[2].w) & 1u) != 0u;
    if a < THICKNESS && framed {
        return vec4(to_linear(mix(color, vec3(1.0), 1.0 - sqrt(a / THICKNESS))), 1.0);
    }
    return vec4(to_linear(color * 0.4), 0.3);
}
