// Custom/Glowing: Chroma's Glowing geometry preset (and the >= 1.40.8 Standard / BTSPillar empty-keywords material), the
// _CUTOUT_NONE variant. Opaque; the alpha only reaches the bloom mask. Chroma's preset sets _FogStartOffset = +inf: in
// D3D11 float semantics the product is -inf (a > 0) or NaN (a = 0) and max() returns its non-NaN operand, so x = 0 for
// a >= 0.

struct Params {
    color: vec4<f32>, // _Color (linear rgb, alpha as set)
    a: vec4<f32>,     // _FogStartOffset (finite), 1 = _FogStartOffset is +inf, _FogScale, 0
};
@group(1) @binding(0) var<uniform> m: Params;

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
    var c = m.color;
    if fog_enabled() && !in_prepass() {
        let k = c.a * (m.a.z - 1.0) + 1.0;
        var fog: f32;
        if m.a.y > 0.5 {
            if c.a < 0.0 && k > 0.0 {
                // x = +inf -> t = +inf
                fog = 1.0;
            } else {
                // x = 0 (a >= 0), or x = +inf with k <= 0 (-inf / NaN: max gives 0)
                let t0 = select(max(-frame.fog.y, 0.0), 0.0, c.a < 0.0);
                fog = 1.0 - 1.0 / (t0 * frame.fog.x + 1.0);
            }
        } else {
            let x = max(fog_sq_dist(i.world_pos) - c.a * m.a.x, 0.0);
            let t = max(x * k - frame.fog.y, 0.0);
            fog = 1.0 - 1.0 / (t * frame.fog.x + 1.0);
        }
        c = mix(c, vec4(fog_color(i.clip.xy), 0.0), fog);
    }
    clip_reflection(i.world_pos);
    return c;
}
