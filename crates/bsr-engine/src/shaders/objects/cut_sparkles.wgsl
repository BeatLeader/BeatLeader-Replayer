// The cut sparkles: one ParticleSystem's stretched billboards through the "Sparkle" material (Custom/CustomParticles with
// CLOSE_TO_CAMERA_DISAPPEAR MAIN_TEXTURE SQUARE_ALPHA VERTEX_COLOR _WHITEBOOSTTYPE_ALWAYS, no fog; Blend SrcAlpha One,
// alpha Zero One). The renderer's vertex colors are the particles' Color32 as stored (applyActiveColorSpace off).
// A draw of n particles runs 6n vertices from instance `ii`: particle j sits in instance ii + j / 6 at vectors
// 2(j % 6) = (Unity world position, color rgb bytes as r + 256 g + 65536 b) and 2(j % 6) + 1 = (velocity with the
// noise's, color alpha byte) over model's columns then p[0..8]; every instance's p[8] = (size, lengthScale,
// velocityScale, 0).

const ALPHA_MULTIPLIER = 3.0;
const CLOSE_TO_CAMERA_OFFSET = 0.5;
const CLOSE_TO_CAMERA_FACTOR = 0.5;

// Sparkle: 256x16 Alpha8, one level, Bilinear, Clamp
@group(1) @binding(27) var sparkle_tex: texture_2d<f32>;
@group(1) @binding(28) var sparkle_samp: sampler;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) color: vec4<f32>,
    @location(2) eye: f32,
};

fn particle_vec(slot: u32, v: u32) -> vec4<f32> {
    if v < 4u {
        return instances[slot].model[v];
    }
    return instances[slot].p[v - 4u];
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VsOut {
    let j = vi / 6u;
    let slot = ii + j / 6u;
    let k = j % 6u;
    let a = particle_vec(slot, 2u * k);
    let b = particle_vec(slot, 2u * k + 1u);
    let params = instances[slot].p[8];
    let size = params.x;
    let center = a.xyz;
    // corners (along, across) in [0, 1]
    var corners = array<vec2<f32>, 6>(vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(1.0, 1.0), vec2(0.0, 0.0), vec2(1.0, 1.0), vec2(0.0, 1.0));
    let c = corners[vi % 6u];
    // stretched along the velocity, turned to the camera around it; the head 0.5 size ahead of the particle
    let speed = length(b.xyz);
    let to_cam = normalize(to_camera(center));
    var dir = b.xyz / max(speed, 1e-12);
    if speed <= 1e-6 {
        dir = vec3(0.0, 1.0, 0.0);
    }
    let right = normalize(cross(to_cam, dir));
    let h = size * params.y + speed * params.z;
    let along = (c.x - 0.5) * h - 0.5 * h + 0.5 * size;
    let across = (c.y - 0.5) * size;
    let wp = center + dir * along + right * across;
    var o: VsOut;
    o.clip = frame.view_proj * vec4(wp, 1.0);
    o.eye = o.clip.w;
    // the head (c.x = 1) at u = 0
    o.uv = vec2(1.0 - c.x, c.y);
    let rgb = u32(a.w + 0.5);
    o.color = vec4(f32(rgb & 255u), f32((rgb >> 8u) & 255u), f32(rgb >> 16u), b.w) / 255.0;
    return o;
}

@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> {
    let g = globals();
    let fade = clamp((i.eye - CLOSE_TO_CAMERA_OFFSET) * CLOSE_TO_CAMERA_FACTOR, 0.0, 1.0);
    var a = fade * i.color.a * ALPHA_MULTIPLIER * textureSample(sparkle_tex, sparkle_samp, i.uv).r;
    // SQUARE_ALPHA
    a = clamp(a, 0.0, 1.0) * a;
    let rgb = clamp(i.color.rgb * a + vec3(a * a * g.base_color_boost - g.base_color_boost_threshold), vec3(0.0), vec3(1.0));
    return vec4(rgb, a);
}
