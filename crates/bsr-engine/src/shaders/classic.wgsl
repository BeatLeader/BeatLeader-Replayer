// Classic/Stage: the classic environment (bsr-classic's pack), the old JS player's own stage (stageNormal.js,
// stageAdditive.js, floor-shader.js, twister.js, audio-columns.js) in one program with a runtime mode (_Mode):
//   0 stage      the atlas texel, fogged toward 0.8 × the back glow color around the corridor's far end and its axis
//   1 back glow  texel × the back glow color, the same fog; alpha blended
//   2 neon       texel × the light's color; additive
//   3 core       the lasers' white core × the light's brightness
//   4 floor      the plane's border and the floor reflection at 0.14
//   5 columns    the stage look on the audio columns; each box's half height = 14 + 9 × its bin's level
//   6 twister    the stage look on the twister's rings
// The old player rendered in gamma space: the math runs on the texels as stored (no sRGB decode) and on gamma colors,
// and the result is linearized for the sRGB target (so blends add in linear light, the old player's in gamma). Its three.js
// space = (x, y, -z) of this one. The light's color: the property block's _Color back to gamma times its brightness,
// else the material's. Alpha (the bloom mask) 0.

struct Params {
    color: vec4<f32>, // _Color (gamma rgb, a = brightness)
    a: vec4<f32>,     // _Mode, 0, 0, 0
};
@group(1) @binding(0) var<uniform> m: Params;
@group(1) @binding(1) var main_tex: texture_2d<f32>;
@group(1) @binding(2) var main_samp: sampler;

const MODE_BACKGLOW: u32 = 1u;
const MODE_NEON: u32 = 2u;
const MODE_CORE: u32 = 3u;
const MODE_FLOOR: u32 = 4u;
const MODE_COLUMNS: u32 = 5u;
const MODE_TWISTER: u32 = 6u;

// COLORS.NEON_BLUE #00708a
const BORDER_COLOR = vec3<f32>(0.0, 0.4392157, 0.5411765);

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) uv0: vec2<f32>,
    @location(4) uv1: vec2<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) draw: u32,
    @location(3) color: vec4<f32>,
};

fn mode() -> u32 {
    return u32(m.a.x + 0.5);
}

fn band(k: u32) -> f32 {
    return scene.spectrum[k / 4u][k % 4u];
}

// The old player's column level (AnalyserNode levels[bin] / 256) from the spectrogram: ProcessedSamples back to the
// game's magnitudes, scaled to the AnalyserNode's (0.47, fitted: bsr-classic's `columns` example), the two bands' power
// in its twice-as-wide bin, then getByteFrequencyData's 255 (dB + 100) / 70.
fn column_level(bin: u32) -> f32 {
    let i0 = 2u * bin;
    let s0 = (exp(max(band(i0), 0.0) / f32(i0 + 1u)) - 1.0) / 2.5;
    let s1 = (exp(max(band(i0 + 1u), 0.0) / f32(i0 + 2u)) - 1.0) / 2.5;
    let mag = 0.47 * sqrt(s0 * s0 + s1 * s1);
    let db = 20.0 * 0.30103 * log2(max(mag, 1e-12));
    return clamp(255.0 * (db + 100.0) / 70.0, 0.0, 255.0) / 256.0;
}

@vertex
fn vs_main(v: VsIn, @builtin(instance_index) draw: u32) -> VsOut {
    let d = draws[draw];
    var p = v.position;
    if mode() == MODE_COLUMNS {
        // uv1 = (the bin whose level the box shows, the side of its middle)
        p.y = v.uv1.y * (14.0 + 9.0 * column_level(u32(v.uv1.x + 0.5)));
    }
    let wp = d.world * vec4(p, 1.0);
    var o: VsOut;
    o.clip = frame.view_proj * wp;
    o.world_pos = wp.xyz;
    o.uv = v.uv0;
    o.draw = draw;
    o.color = v.color;
    if d.extra.x < 0.5 {
        o.clip = vec4(0.0);
    }
    return o;
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let x = max(c, vec3(0.0));
    return select(1.055 * pow(x, vec3(1.0 / 2.4)) - 0.055, x * 12.92, x <= vec3(0.0031308));
}

// stageNormal.js fogDensity (its point (0, 0, -55) in three.js space)
fn stage_fog(world: vec3<f32>) -> f32 {
    var f = 1.0 - pow(clamp(distance(world, vec3(0.0, 0.0, 55.0)) / 48.0, 0.0, 1.0), 1.5);
    f += clamp(0.2 - pow(length(world.xy) / 10.0, 2.0), 0.0, 1.0);
    return f;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    let d = draws[i.draw];
    var light = m.color;
    if abs(d.extra.y - PROP_COLOR) < 0.5 {
        light = vec4(linear_to_srgb(d.color.rgb), d.color.a);
    }
    let tint = light.rgb * light.a;
    let mo = mode();
    var col: vec3<f32>;
    var a = 0.0;
    if mo == MODE_FLOOR {
        let p = i.uv - 0.5;
        var border = vec3(smoothstep(0.49, 0.495, abs(p.x)) + smoothstep(0.49, 0.495, abs(p.y)));
        border += BORDER_COLOR * (smoothstep(0.475, 0.495, abs(p.x)) + smoothstep(0.475, 0.495, abs(p.y))) * 0.7;
        // the reflection in three.js space (flat floor normals)
        let to_frag = from_camera(i.world_pos);
        let r = reflect(normalize(vec3(to_frag.x, to_frag.y, -to_frag.z)), vec3(0.0, 1.0, 0.0));
        let refl = textureSample(main_tex, main_samp, r.xy * vec2(0.3, 1.0) + vec2(0.75, frame.camera_pos.z * 0.05)).rgb * 0.14;
        col = refl + border;
    } else {
        let tex = textureSample(main_tex, main_samp, i.uv);
        if mo == MODE_BACKGLOW {
            col = mix(tex.rgb * tint, tint * 0.8, stage_fog(i.world_pos));
            a = tex.a;
        } else if mo == MODE_NEON {
            col = tex.rgb * tint;
            a = tex.a;
        } else if mo == MODE_CORE {
            col = tex.rgb * light.a;
            a = tex.a;
        } else {
            // the columns' and the twister's texels come in the vertex color; GLSL mix extrapolates where the density
            // passes 1
            let base = select(tex.rgb, i.color.rgb, mo == MODE_COLUMNS || mo == MODE_TWISTER);
            col = mix(base, tint * 0.8, stage_fog(i.world_pos));
        }
    }
    clip_reflection(i.world_pos);
    return vec4(srgb_to_linear(clamp(col, vec3(0.0), vec3(1.0))), a);
}
