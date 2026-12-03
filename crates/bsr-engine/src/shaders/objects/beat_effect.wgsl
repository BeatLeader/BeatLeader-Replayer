// The BeatEffect sprite: the GradientStripe sprite through BeatEffect.mat (Custom/CustomParticles, MAIN_TEXTURE
// VERTEX_COLOR _WHITEBOOSTTYPE_ALWAYS, no fog; Blend One One, alpha Zero One: the bloom mask untouched). The
// SpriteRenderer color reaches the shader as the vertex color (8 bit, built in the linear color space).
// Instance: model = Unity's Quad mapped onto the FullRect sprite under the effect root, p[0] = the vertex color (linear
// rgb, a).

const ALPHA_MULTIPLIER = 0.2;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) inst: u32,
    @location(2) world_pos: vec3<f32>,
};

@vertex
fn vs_main(v: MeshIn, @builtin(instance_index) ii: u32) -> VsOut {
    let inst = instances[ii];
    var o: VsOut;
    o.inst = ii;
    o.uv = v.uv;
    let wp = inst.model * vec4(v.position, 1.0);
    o.world_pos = wp.xyz;
    o.clip = frame.view_proj * wp;
    return o;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    mirror_clip(i.world_pos);
    let vc = instances[i.inst].p[0];
    let g = globals();
    let a = vc.a * textureSample(stripe_tex, stripe_samp, i.uv).a * ALPHA_MULTIPLIER;
    let rgb = clamp(vc.rgb * a + vec3(a * a * g.base_color_boost - g.base_color_boost_threshold), vec3(0.0), vec3(1.0));
    return vec4(rgb, a);
}
