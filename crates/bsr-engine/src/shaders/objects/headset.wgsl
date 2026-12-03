// The viewer's headset model (the game draws no headset), drawn as an object so the main view, the mirror and the side
// views all show it: light grey under a fixed key light plus ambient, both faces lit by their own side.
// headset_vertices = the triangles' vertices in model space (position xyz 1, face normal xyz 0). Instance: model = the
// head pose, p[0] = color (linear rgb, a = opacity). The bloom mask is scaled by 1 - a: the headset never glows.

struct HeadsetVertex {
    position: vec4<f32>,
    normal: vec4<f32>,
};
@group(1) @binding(40) var<storage, read> headset_vertices: array<HeadsetVertex>;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) @interpolate(flat) inst: u32,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VsOut {
    let v = headset_vertices[vi];
    let m = instances[ii].model;
    let world = m * vec4(v.position.xyz, 1.0);
    var o: VsOut;
    o.world_pos = world.xyz;
    o.normal = world_normal(m, v.normal.xyz);
    o.inst = ii;
    o.clip = frame.view_proj * world;
    return o;
}

@fragment
fn fs_main(i: VsOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    mirror_clip(i.world_pos);
    var n = normalize(i.normal);
    if (!front) { n = -n; }
    let l = normalize(vec3(0.3, 0.8, -0.5));
    let k = 0.45 + 0.55 * max(dot(n, l), 0.0);
    let c = instances[i.inst].p[0];
    return vec4(c.rgb * k, c.a);
}
