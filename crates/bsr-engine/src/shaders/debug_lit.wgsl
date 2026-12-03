// Placeholder for environment materials whose shader is not ported yet: the material's color times its base
// texture, with a fixed directional term so the geometry reads. Not a game shader. Alpha 0: not a bloom source.

struct MaterialData {
    color: vec4<f32>,
    // x: has texture, y: alpha cutoff (unused yet)
    flags: vec4<f32>,
};
@group(1) @binding(0) var<uniform> material: MaterialData;
@group(1) @binding(1) var base_tex: texture_2d<f32>;
@group(1) @binding(2) var base_samp: sampler;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) uv0: vec2<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv0: vec2<f32>,
    @location(3) world: vec3<f32>,
};

@vertex
fn vs_main(v: VsIn, @builtin(instance_index) draw: u32) -> VsOut {
    let d = draws[draw];
    let world = d.world * vec4(v.position, 1.0);
    var o: VsOut;
    o.clip = frame.view_proj * world;
    o.normal = normalize((d.normal * vec4(v.normal, 0.0)).xyz);
    o.color = v.color;
    o.uv0 = v.uv0;
    o.world = world.xyz;
    if d.extra.x < 0.5 {
        o.clip = vec4(0.0);
    }
    return o;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    var c = material.color;
    if material.flags.x > 0.5 {
        c = c * textureSample(base_tex, base_samp, i.uv0);
    }
    let n = normalize(i.normal);
    let l = normalize(vec3(0.3, 0.8, -0.5));
    let shade = 0.35 + 0.65 * max(dot(n, l), 0.0);
    // distance haze so depth reads in the debug view
    let dist = length(i.world - frame.camera_pos.xyz);
    let haze = 1.0 - exp(-dist * 0.004);
    let rgb = mix(c.rgb * shade, vec3(0.02, 0.02, 0.03), haze * 0.6);
    clip_reflection(i.world);
    return vec4(rgb, 0.0);
}
