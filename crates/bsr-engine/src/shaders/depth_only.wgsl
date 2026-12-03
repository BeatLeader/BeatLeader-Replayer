// Custom/SetDepthOnly (ColorMask 0, ZTest LEqual, ZWrite [_ZWrite], Cull Back + the material's stencil write) and
// Custom/SimpleStencil (Blend Zero One: the color is kept, ZWrite Off, ZTest LEqual, Cull [_Cull] + its stencil
// write): invisible renderers whose depth / stencil writes mask what draws after them. The pipelines write no color
// (ColorMask 0); only the position stage matters.

struct VsIn {
    @location(0) position: vec3<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
};

@vertex
fn vs_main(v: VsIn, @builtin(instance_index) draw: u32) -> VsOut {
    let d = draws[draw];
    let wp = d.world * vec4(v.position, 1.0);
    var o: VsOut;
    o.clip = frame.view_proj * wp;
    o.world_pos = wp.xyz;
    if d.extra.x < 0.5 {
        o.clip = vec4(0.0);
    }
    return o;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    clip_reflection(i.world_pos);
    return vec4(0.0);
}
