// The saber trails: SaberTrailRenderer's mesh (rebuilt every frame) with the SlashTrail material (Custom/CustomParticles,
// MAIN_TEXTURE TEXTURE_COLOR VERTEX_COLOR, no fog, no white boost; Blend One One, alpha Zero One). The vertex color is
// the C# color as written: SaberModelController.Init linearizes it.
// trail_vertices holds a 70-row slot per trail (rows × 3 vertices: a = position xyz + uv y, color); non-indexed,
// instance = the slot, the indices built from the vertex index.

struct TrailVertex {
    a: vec4<f32>,
    color: vec4<f32>,
};
@group(1) @binding(20) var<storage, read> trail_vertices: array<TrailVertex>;
@group(1) @binding(21) var full_trail_tex: texture_2d<f32>;
@group(1) @binding(22) var full_trail_samp: sampler;

const ROW_VERTICES: u32 = 3u;
const TRAIL_VERTICES: u32 = 210u;
// SaberTrailRenderer.UpdateIndices' 12 indices per segment, as offsets from the row's first vertex
const SEGMENT: array<u32, 12> = array<u32, 12>(3u, 4u, 0u, 4u, 1u, 0u, 4u, 5u, 1u, 5u, 2u, 1u);

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) world_pos: vec3<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VsOut {
    let k = (vi / 12u) * ROW_VERTICES + SEGMENT[vi % 12u];
    let v = trail_vertices[ii * TRAIL_VERTICES + k];
    var o: VsOut;
    o.uv = vec2(f32(k % ROW_VERTICES) * 0.5, v.a.w);
    o.color = v.color;
    o.world_pos = v.a.xyz;
    o.clip = frame.view_proj * vec4(v.a.xyz, 1.0);
    return o;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    mirror_clip(i.world_pos);
    let t = textureSample(full_trail_tex, full_trail_samp, i.uv);
    let a = i.color.a * t.a;
    return vec4(i.color.rgb * t.rgb * a, a);
}
