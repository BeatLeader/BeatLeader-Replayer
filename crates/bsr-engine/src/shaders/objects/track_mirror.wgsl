// CustomNotes' trackmirror_replace: Custom/Mirror (shaders/mirror.wgsl) with a TrackMirror material, on a custom
// note's mesh. No TrackMirror has DIFFUSE or LIGHTMAP. The material's textures are the environment's (glTF V rows),
// sampled at Unity UVs.

struct Params {
    a: vec4<f32>,          // _ReflectionIntensity, _BumpIntensity, has _NormalTex, DETAIL_NORMAL_MAP
    normal_st: vec4<f32>,  // _NormalTex_ST
    scroll: vec4<f32>,     // _TextureScrolling.xy, _DetailNormalTexScrolling.xy
    b: vec4<f32>,          // _DetailNormalTextureScale, _DetailNormalIntensity, ENABLE_DIRT, _DirtIntensity
    dirt_st: vec4<f32>,    // _DirtTex_ST
    fog: vec4<f32>,        // _FogScale, _FogStartOffset, DIFFUSE, _Metallic
    tint: vec4<f32>,       // _TintColor (linear)
};
@group(2) @binding(0) var<uniform> m: Params;
@group(2) @binding(1) var normal_tex: texture_2d<f32>;
@group(2) @binding(2) var normal_samp: sampler;
@group(2) @binding(3) var dirt_tex: texture_2d<f32>;
@group(2) @binding(4) var dirt_samp: sampler;
@group(3) @binding(0) var mirror_tex: texture_2d<f32>;
@group(3) @binding(1) var mirror_samp: sampler;
@group(3) @binding(2) var mirror_noise: texture_2d<f32>;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) noise: vec3<f32>,
};

@vertex
fn vs_main(v: MeshIn, @builtin(instance_index) ii: u32) -> VsOut {
    let model = instances[ii].model;
    let wp = model * vec4(v.position, 1.0);
    var o: VsOut;
    o.clip = frame.view_proj * wp;
    o.world_pos = wp.xyz;
    o.uv = v.uv;
    let sp = vec2((o.clip.x + o.clip.w) * 0.5, (o.clip.y + o.clip.w) * 0.5);
    o.noise = vec3(sp * frame.noise.xy + vec2(o.clip.w * frame.noise.z) + model[3].xy, o.clip.w);
    return o;
}

fn rows(uv: vec2<f32>) -> vec2<f32> {
    return vec2(uv.x, 1.0 - uv.y);
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    let t20 = frame.time.x / 20.0;
    let uv_n = i.uv * m.normal_st.xy + m.normal_st.zw + m.scroll.xy * t20;
    let uv_dn = (uv_n + m.scroll.zw * t20) * m.b.x;
    let uv_d = i.uv * m.dirt_st.xy + m.dirt_st.zw;
    var suv = i.clip.xy * frame.screen.zw;
    let nt = textureSample(normal_tex, normal_samp, rows(uv_n));
    let ndt = textureSample(normal_tex, normal_samp, rows(uv_dn));
    if m.a.z > 0.5 {
        var n = vec2(nt.x * nt.w, nt.y) * 2.0 - 1.0;
        if m.a.w > 0.5 {
            n = mix(n, vec2(ndt.x * ndt.w, ndt.y) * 2.0 - 1.0, m.b.y);
        }
        let vv = from_camera(i.world_pos);
        suv += vec2(n.x, -n.y) * m.a.y * (-(vv.y / max(length(vv), 1e-4)));
    }
    var refl = textureSampleLevel(mirror_tex, mirror_samp, suv, 0.0) * (m.a.x * m.a.x);
    let dt = textureSample(dirt_tex, dirt_samp, rows(uv_d));
    if m.b.z > 0.5 {
        refl *= vec4(m.b.w) * (dt - 1.0) + 1.0;
    }
    var f = 0.0;
    if frame.fog_tex.z > 0.5 && frame.fog_tex.w < 0.5 {
        let d = i.world_pos - frame.camera_pos.xyz;
        let t = max(max(dot(d, d) - m.fog.y, 0.0) * m.fog.x - frame.fog.y, 0.0);
        f = 1.0 - 1.0 / (1.0 + t * frame.fog.x);
    }
    let haze = object_fog_color(i.clip.xy);
    let o = vec4(mix(refl.rgb, haze, f), refl.a * (1.0 - f));
    let uv = i.noise.xy / i.noise.z;
    let dims = vec2<i32>(textureDimensions(mirror_noise));
    let texel = ((vec2<i32>(floor(uv * vec2<f32>(dims))) % dims) + dims) % dims;
    let dither = (textureLoad(mirror_noise, texel, 0).r - 0.5) * (1.0 / 255.0);
    return vec4(o.rgb + vec3(dither), o.a);
}
