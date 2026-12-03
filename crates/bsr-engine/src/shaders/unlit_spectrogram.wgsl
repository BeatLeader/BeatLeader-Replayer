// Custom/UnlitSpectrogram: the audio-reactive unlit bar overlay (linkinpark's TunnelSpectrogram, interscope's
// Spectrogram): no vertex displacement, a fragment band test against the 64-band _SpectrogramData.

struct Params {
    color: vec4<f32>, // _Color (linear rgb, alpha)
    a: vec4<f32>,     // _SpectrogramScale, _FogStartOffset, _FogScale, 0
};
@group(1) @binding(0) var<uniform> m: Params;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(3) uv0: vec2<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
};

@vertex
fn vs_main(v: VsIn, @builtin(instance_index) draw: u32) -> VsOut {
    let d = draws[draw];
    let wp = d.world * vec4(v.position, 1.0);
    var o: VsOut;
    o.clip = frame.view_proj * wp;
    o.world_pos = wp.xyz;
    o.uv = v.uv0;
    if d.extra.x < 0.5 {
        o.clip = vec4(0.0);
    }
    return o;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    // ftou of the band: a negative uv reads band 0
    let band = min(u32(max(i.uv.x * 63.0, 0.0)), 63u);
    let s = scene.spectrum[band / 4u][band % 4u];
    let on = select(0.0, 1.0, 1.0 - i.uv.y >= 1.0 - (s + 0.05) * m.a.x);
    var c = vec4(m.color.rgb, on * m.color.a);
    if fog_enabled() && !in_prepass() {
        let t = max(0.0, max(0.0, fog_sq_dist(i.world_pos) - m.a.y) * m.a.z - frame.fog.y);
        let fog = 1.0 - 1.0 / (1.0 + t * frame.fog.x);
        c = mix(c, vec4(fog_color(i.clip.xy), 0.0), fog);
    }
    clip_reflection(i.world_pos);
    return c;
}
