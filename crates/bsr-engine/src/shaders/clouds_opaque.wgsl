// Custom/CloudsOpaque: the CloudsMeshGenerator sky rings (BTS Low / HighCloudsGenerator). The mesh is not world-shaped:
// the generator bakes every cloud sprite into one strip with x = arc length along the ring, y = height, z = ring radius;
// the vertex stage wraps it into the rotating ring each frame. The fog point is the ring point before the world noise
// lifts it; INVERT_DIFFUSE_NORMAL: the normal is normalize(W), interpolated as is. Alpha 0.

struct Params {
    main_st: vec4<f32>,  // _MainTex_ST
    noise_st: vec4<f32>, // _NoiseTex_ST
    a: vec4<f32>,        // _WorldNoiseScrolling.xy, _Speed, _HeightFogOffset
    b: vec4<f32>,        // _WorldNoiseIntensityOffset, _WorldNoiseIntensityScale, _FogScale, _FogStartOffset
};
@group(1) @binding(0) var<uniform> m: Params;
@group(1) @binding(1) var main_tex: texture_2d<f32>;
@group(1) @binding(2) var main_samp: sampler;
@group(1) @binding(3) var noise_tex: texture_2d<f32>;
@group(1) @binding(4) var noise_samp: sampler;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) uv0: vec2<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) fog_pos: vec3<f32>,
    @location(1) nrm: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(4) noise: vec3<f32>,
};

@vertex
fn vs_main(v: VsIn, @builtin(instance_index) draw: u32) -> VsOut {
    let d = draws[draw];
    let t = frame.time.x;
    let r = v.position.z;
    let s = sin(r * 12.345);
    let speed = (s * 0.5 + 1.0) * m.a.z * sign(s);
    let theta = (speed * t + v.position.x) / r;
    let ring = vec2(sin(theta) * r, cos(theta) * r);
    let w = (d.world * vec4(ring.x, v.position.y, ring.y, 1.0)).xyz;
    var y = v.position.y;
#ifdef CO_WORLD_NOISE
    let nuv = w.xz * m.noise_st.xy + m.noise_st.zw + m.a.xy * (t / 20.0);
    y += textureSampleLevel(noise_tex, noise_samp, nuv, 0.0).r * m.b.y + m.b.x;
#endif
    let wp = d.world * vec4(ring.x, y, ring.y, 1.0);
    var o: VsOut;
    o.clip = frame.view_proj * wp;
    o.fog_pos = w;
    o.nrm = normalize(w);
    o.uv = v.uv0 * m.main_st.xy + m.main_st.zw;
    o.color = v.color;
    o.noise = noise_coord(o.clip, d.world[3].xy);
    if d.extra.x < 0.5 {
        o.clip = vec4(0.0);
    }
    return o;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    var col = textureSample(main_tex, main_samp, i.uv).rgb * i.color.rgb;
#ifdef CO_DIFFUSE
    var light = vec3(0.0);
    for (var k = 0; k < 5; k++) {
        light += max(dot(i.nrm, scene.dir_direction[k].xyz), 0.0) * scene.dir_color[k].rgb;
    }
    col = clamp(col * light, vec3(0.0), vec3(1.0));
#endif
    col = aces(col);
#ifdef CO_FOG
    if fog_enabled() && !in_prepass() {
        let h = height_fog(i.fog_pos.y, 1.0, m.a.w);
        let vis = neon_vis(fog_sq_dist(i.fog_pos), 1.0, m.b.z, m.b.w);
        col = mix(col, fog_color(i.clip.xy), 1.0 - h * vis);
    }
#endif
#ifdef CO_DITHER
    col += vec3(blue_noise_dither(i.noise));
#endif
    clip_reflection(i.fog_pos);
    return vec4(col, 0.0);
}
