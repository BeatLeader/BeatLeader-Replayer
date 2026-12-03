// Custom/Spectrogram: the audio-spectrum bar fields, a lit, fogged, opaque mesh whose vertex stage collapses each bar
// toward its base by the 64-band _SpectrogramData (0 = bars at rest). The world normal is the undisplaced one; the
// lighting is SimpleLit's lobe at half the width; the height band always applies.

struct Params {
    color: vec4<f32>,     // _Color (linear)
    peak: vec4<f32>,      // _PeakOffset.xyz (object space)
    a: vec4<f32>,         // _Metallic, _Smoothness, _SpecularIntensity, _FogScale
    b: vec4<f32>,         // _FogStartOffset, DIFFUSE, SPECULAR, LIGHT_FALLOFF
};
@group(1) @binding(0) var<uniform> m: Params;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) uv0: vec2<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) noise: vec3<f32>,
};

@vertex
fn vs_main(v: VsIn, @builtin(instance_index) draw: u32) -> VsOut {
    let d = draws[draw];
    let band = min(u32(max(v.uv0.x * 63.0, 0.0)), 63u);
    let s = scene.spectrum[band / 4u][band % 4u];
    let op = v.position - (1.0 - s) * m.peak.xyz * v.uv0.y;
    let wp = d.world * vec4(op, 1.0);
    var o: VsOut;
    o.clip = frame.view_proj * wp;
    o.world_pos = wp.xyz;
    o.world_normal = normalize((d.normal * vec4(v.normal, 0.0)).xyz);
    o.noise = noise_coord(o.clip, d.world[3].xy);
    if d.extra.x < 0.5 {
        o.clip = vec4(0.0);
    }
    return o;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    var col = vec3(0.0);
    if m.b.y > 0.5 {
        let n = normalize(i.world_normal);
        let view = normalize(from_camera(i.world_pos));
        let r = view - 2.0 * dot(view, n) * n;
        let s2 = m.a.y * m.a.y;
        let s4 = s2 * s2;
        var diff = vec3(0.0);
        var spec = vec3(0.0);
        for (var k = 0; k < 5; k++) {
            var fall = 1.0;
            if m.b.w > 0.5 {
                let dp = i.world_pos - scene.dir_pos_radius[k].xyz;
                let rad = scene.dir_pos_radius[k].w;
                fall = 1.0 / (dot(dp, dp) / max(rad * rad, 1e-6) * 25.0 + 1.0);
            }
            let dir = scene.dir_direction[k].xyz;
            diff += max(dot(n, dir), 0.0) * scene.dir_color[k].rgb * fall;
            let dd = dir - r;
            var w = clamp(1.0 - dot(dd, dd) * 500.0 * s4 * 0.5, 0.0, 1.0);
            w = w * w;
            w = w * w;
            w = w * w;
            spec += scene.dir_color[k].rgb * w * fall * s4 * 500.0;
        }
        if m.b.z > 0.5 {
            let f0 = mix(vec3(0.04), diff * m.color.rgb, m.a.x) * m.a.z;
            col = diff * m.color.rgb * (0.96 - 0.96 * m.a.x) + f0 * spec;
        } else {
            col = diff * m.color.rgb * (1.0 - m.a.x);
        }
    }
    col = aces(col);
    var fog: f32;
    var fog_target: vec3<f32>;
    if fog_enabled() {
        let vis = neon_vis(fog_sq_dist(i.world_pos), 1.0, m.a.w, m.b.x) * height_fog(i.world_pos.y, 1.0, 0.0);
        fog = 1.0 - vis;
        fog_target = select(fog_color(i.clip.xy), vec3(0.0), in_prepass());
    } else {
        // the keyword-less fog: lerp toward 0.1 by 1 − smoothstep(h)
        fog = 1.0 - height_fog(i.world_pos.y, 1.0, 0.0);
        fog_target = vec3(0.1);
    }
    col = mix(col, fog_target, fog) + vec3(blue_noise_dither(i.noise));
    clip_reflection(i.world_pos);
    return blend_fold(vec4(col, 0.0));
}
