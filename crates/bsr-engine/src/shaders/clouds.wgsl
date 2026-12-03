// Custom/CloudsLitTransparent: billie's cloud cards (~100 alpha-blended cards in three rotating layers), the material's
// own variant; its fog / main-effect variants are byte-identical: no fog term. The vertex wave reads the un-yawed x;
// the interpolated normal is used as is. The diffuse texture: .g back-light mask, .b shade, .a coverage.

struct Params {
    color: vec4<f32>,       // _Color (linear)
    a: vec4<f32>,           // _RotateLayerSpeeds.xyz, _BackLightingBoost
    b: vec4<f32>,           // _VertexWaveFrequency, _VertexWaveAmplitude, _FadeBottomMin, _FadeBottomMax
    c: vec4<f32>,           // _RunwayFadeOffset, _RunwayFadeScale, _DistortAmount, 0
    d: vec4<f32>,           // _DistortTexSpeed.xy, 0, 0
    diffuse_st: vec4<f32>,  // _DiffuseTexture_ST
    distort_st: vec4<f32>,  // _DistortTex_ST
};
@group(1) @binding(0) var<uniform> m: Params;
@group(1) @binding(1) var diffuse_tex: texture_2d<f32>;
@group(1) @binding(2) var diffuse_samp: sampler;
@group(1) @binding(3) var distort_tex: texture_2d<f32>;
@group(1) @binding(4) var distort_samp: sampler;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) uv0: vec2<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

@vertex
fn vs_main(v: VsIn, @builtin(instance_index) draw: u32) -> VsOut {
    let d = draws[draw];
    let t = frame.time.x;
    let ang = dot(m.a.xyz * v.color.xyz, vec3(t / 20.0)) * 0.0174532942;
    let s = sin(ang);
    let c = cos(ang);
    let w = (d.world * vec4(v.position, 1.0)).xyz;
    var r: vec3<f32>;
    r.x = c * w.x - s * w.z;
    r.z = s * w.x + c * w.z;
    r.y = sin(w.x * m.b.x + t * 2.0) * m.b.y + w.y;
    var o: VsOut;
    o.world_pos = r;
    o.clip = frame.view_proj * vec4(r, 1.0);
    // ALIGN_NORMALS_TO_WORLD_ORIGIN: mul(WorldToObject, dir) and mul(n, WorldToObject) through the adjugate of the model
    // 3x3 (the determinant cancels under the normalizes)
    let m0 = d.world[0].xyz;
    let m1 = d.world[1].xyz;
    let m2 = d.world[2].xyz;
    let c0 = cross(m1, m2);
    let c1 = cross(m2, m0);
    let c2 = cross(m0, m1);
    let dir = vec3(-r.x, 0.0, -r.z);
    let no = normalize(vec3(dot(c0, dir), dot(c1, dir), dot(c2, dir)));
    o.normal = normalize(c0 * no.x + c1 * no.y + c2 * no.z);
    o.uv = v.uv0;
    if d.extra.x < 0.5 {
        o.clip = vec4(0.0);
    }
    return o;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    let t = frame.time.x;
    let d_uv = (i.uv + m.d.xy * (t / 20.0)) * m.distort_st.xy + m.distort_st.zw;
    let dist = textureSample(distort_tex, distort_samp, d_uv);
    var a_uv = i.uv * m.diffuse_st.xy + m.diffuse_st.zw;
    a_uv = m.c.z * (dist.xw - a_uv) + a_uv;
    let alb = textureSample(diffuse_tex, diffuse_samp, a_uv);
    var front = vec3(0.0);
    var back = vec3(0.0);
    for (var k = 0; k < 5; k++) {
        let nl = dot(i.normal, scene.dir_direction[k].xyz);
        front += max(nl, 0.0) * scene.dir_color[k].rgb;
        back += max(-nl, 0.0) * scene.dir_color[k].rgb;
    }
    let light = back * alb.g * m.a.w + front;
    var f = clamp((i.world_pos.y - m.b.z) / (m.b.w - m.b.z), 0.0, 1.0);
    f *= f;
    let side = select(0.0, 1.0, i.world_pos.z > 0.0);
    let q = vec3(i.world_pos.x, i.world_pos.y - 1.0, side);
    let runway = clamp(side * inverseSqrt(dot(q, q)) * m.c.y + m.c.x, 0.0, 1.0);
    let rgb = aces(m.color.rgb * f * light * alb.b);
    clip_reflection(i.world_pos);
    return vec4(rgb, m.color.a * alb.a * f * (1.0 - runway));
}
