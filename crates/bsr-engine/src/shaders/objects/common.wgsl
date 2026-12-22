// Shared by the beatmap-object shaders (prepended to each family's source before preprocessing). Unity space
// (left-handed, +Z forward); sRGB textures decode in the sampler, per texel before filtering, as in the game.

// = the environment prelude's Frame (shaders/common.wgsl), field for field.
struct Frame {
    view_proj: mat4x4<f32>,
    view: mat4x4<f32>,
    camera_pos: vec4<f32>,
    time: vec4<f32>,
    screen: vec4<f32>,
    fog: vec4<f32>,
    fog_tex: vec4<f32>,
    noise: vec4<f32>,
    clip_plane: vec4<f32>,
    misc: vec4<f32>,
    eye: vec4<f32>,
    inv_view_proj: mat4x4<f32>,
    proj: vec4<f32>,
    soft: vec4<f32>,
    ortho: vec4<f32>,
    editor: vec4<f32>,
};
@group(0) @binding(0) var<uniform> frame: Frame;

// As shaders/common.wgsl's to_camera / from_camera.
fn to_camera(p: vec3<f32>) -> vec3<f32> {
    if frame.ortho.w > 0.5 {
        return frame.ortho.xyz;
    }
    return frame.camera_pos.xyz - p;
}

fn from_camera(p: vec3<f32>) -> vec3<f32> {
    if frame.ortho.w > 0.5 {
        return -frame.ortho.xyz;
    }
    return p - frame.camera_pos.xyz;
}
// _BloomPrePassTexture (this view's blurred fog buffer) and its bilinear clamp sampler
@group(0) @binding(6) var fog_texture: texture_2d<f32>;
@group(0) @binding(7) var fog_samp: sampler;

fn editor_fade_on() -> bool {
    return frame.editor.y > frame.editor.x;
}

fn editor_fade(world_pos: vec3<f32>) -> f32 {
    let d = world_pos - frame.camera_pos.xyz;
    let distance = select(length(d), dot(d, -frame.ortho.xyz), frame.ortho.w > 0.5);
    let t = clamp((distance - frame.editor.x) / (frame.editor.y - frame.editor.x), 0.0, 1.0);
    return (1.0 - t) * (1.0 - t);
}

// The BloomFog visibility of the object materials' ENABLE_BLOOM_FOG variants: the neon-family form at brightness 1;
// HEIGHT_FOG when height_scale > 0. 1 without bloom fog.
fn object_fog_vis(world_pos: vec3<f32>, start: f32, scale: f32, height_scale: f32, height_offset: f32) -> f32 {
    if editor_fade_on() {
        return editor_fade(world_pos);
    }
    if frame.fog_tex.z < 0.5 {
        return 1.0;
    }
    let d = world_pos - frame.camera_pos.xyz;
    let x = max(dot(d, d) - start, 0.0);
    var vis = 1.0 / (1.0 + max(x * scale - frame.fog.y, 0.0) * frame.fog.x);
    if height_scale > 0.0 {
        let t = clamp((world_pos.y * height_scale + height_offset - frame.fog.z - frame.fog.w) / frame.fog.w, 0.0, 1.0);
        vis *= t * t * (3.0 - 2.0 * t);
    }
    return vis;
}

fn object_fog_color(frag_xy: vec2<f32>) -> vec3<f32> {
    if frame.fog_tex.z < 0.5 {
        return vec3(0.0);
    }
    let uv = (frag_xy * frame.screen.zw - 0.5) * frame.fog_tex.xy + 0.5;
    return textureSampleLevel(fog_texture, fog_samp, uv, 0.0).rgb;
}

// One drawn object: Unity localToWorld and parameter vectors (meaning per family). Instance 0 holds the frame's
// globals.
struct Instance {
    model: mat4x4<f32>,
    p: array<vec4<f32>, 9>,
};
@group(1) @binding(0) var<storage, read> instances: array<Instance>;

// An arc mesh's path point (SliderMeshConstructorCrossedStrips input): a = (x, y, path t (uv y), z / z distance
// (uv z)), n = the frame normal, b = the binormal cross(normal, tangent).
struct ArcPoint {
    a: vec4<f32>,
    n: vec4<f32>,
    b: vec4<f32>,
};
@group(1) @binding(1) var<storage, read> arc_points: array<ArcPoint>;

// Custom/NoteHD _EnvironmentReflectionCube: 512² sRGB, the game's 10 stored glossy-convolved levels
@group(1) @binding(2) var reflection_cube: texture_cube<f32>;
// the global _CutoutTex (Noise3DTexturesGenerator: 16³ Alpha8, repeat, linear)
@group(1) @binding(3) var cutout_noise: texture_3d<f32>;
@group(1) @binding(4) var arrow_glow_tex: texture_2d<f32>;    // ArrowGlow (NoteArrowGlow _MainTex)
@group(1) @binding(5) var circle_glow_tex: texture_2d<f32>;   // NoteCircleBakedGlow (NoteCircleGlow _MainTex)
@group(1) @binding(6) var mist_tex: texture_2d<f32>;          // MistNoise red (SliderCrossedStrips _MainTex)
@group(1) @binding(7) var displacement_tex: texture_2d<f32>;  // DisplacementNoise0 (ObstacleCoreHD _MainTex)
@group(1) @binding(8) var fake_glow_tex: texture_2d<f32>;     // ObstacleFakeGlow (ObstacleFakeGlowTextured _MainTex)
@group(1) @binding(9) var saber_noise_tex: texture_2d<f32>;   // GrayscalePixelatedNoise (SaberBlade _MainTex)
// each texture's own Unity sampler state (filter, aniso, wrap), same order
@group(1) @binding(10) var reflection_samp: sampler;
@group(1) @binding(11) var cutout_samp: sampler;
@group(1) @binding(12) var arrow_glow_samp: sampler;
@group(1) @binding(13) var circle_glow_samp: sampler;
@group(1) @binding(14) var mist_samp: sampler;
@group(1) @binding(15) var displacement_samp: sampler;
@group(1) @binding(16) var fake_glow_samp: sampler;
@group(1) @binding(17) var saber_noise_samp: sampler;
// GradientStripe (BeatEffect.mat _MainTex)
@group(1) @binding(18) var stripe_tex: texture_2d<f32>;
@group(1) @binding(19) var stripe_samp: sampler;

struct Globals {
    // _Time.y: the environment's shader clock (the frame's time.x), not the song time; _Time.x = clock / 20
    clock: f32,
    clock20: f32,
    // _TrackLaneYPosition (EnvironmentSceneSetup: -100 for TrackLaneType.None, else 0)
    track_lane_y: f32,
    // PyramidBloomMainEffectSO's _BaseColorBoost / _BaseColorBoostThreshold
    base_color_boost: f32,
    base_color_boost_threshold: f32,
    // EnvironmentSpawnRotation's _SpawnRotation = Matrix4x4.Rotate(Euler(0, yaw, 0)): the yaw in radians
    spawn_yaw: f32,
};

fn globals() -> Globals {
    let g = instances[0].p[0];
    let h = instances[0].p[1];
    return Globals(frame.time.x, frame.time.x / 20.0, g.y, h.x, h.y, h.z);
}

// _SpawnRotation · v: Unity's Euler(0, yaw, 0) about +Y (left-handed)
fn spawn_rotate(v: vec3<f32>) -> vec3<f32> {
    let a = globals().spawn_yaw;
    let c = cos(a);
    let s = sin(a);
    return vec3(v.x * c + v.z * s, v.y, -v.x * s + v.z * c);
}

// A disabled renderer: every vertex at one point outside the clip volume.
const HIDDEN = vec4<f32>(0.0, 0.0, -1.0, 1.0);

// Instance flag bits (Instance.p[3].y for notes)
const FLAG_CUBE: u32 = 1u;      // the cube renderer is on (GN hides it)
const FLAG_DECALS: u32 = 2u;    // arrow / circle renderers on (off from 3/4 of the jump)
const FLAG_LINK: u32 = 4u;      // a chain link (its Circle decal: z -0.2478, scale 0.1)

fn flags_of(v: f32) -> u32 {
    return u32(v + 0.5);
}

// mul(n, (float3x3)unity_WorldToObject): the inverse transpose as the cofactor matrix with the determinant's sign.
fn world_normal(m: mat4x4<f32>, n: vec3<f32>) -> vec3<f32> {
    let c0 = m[0].xyz;
    let c1 = m[1].xyz;
    let c2 = m[2].xyz;
    let cof = mat3x3<f32>(cross(c1, c2), cross(c2, c0), cross(c0, c1));
    return (cof * n) * sign(dot(c0, cross(c1, c2)));
}

fn cutout_noise_at(p: vec3<f32>) -> f32 {
    return textureSampleLevel(cutout_noise, cutout_samp, p, 0.0).r;
}

// ACES_TONE_MAPPING (global keyword, on in gameplay)
fn aces(x: vec3<f32>) -> vec3<f32> {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3(0.0), vec3(1.0));
}

struct MeshIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
};

// The viewer's highlight paints (not a game feature): a marked note's p[4] = (outline slot, arrow / dot slot, tint slot,
// mesh code). A slot (0: none) is an instance whose p[0..8] are the stops (C# gamma rgb) and p[8].x their count (1: a
// color, more: a cyclic gradient). Instance 0's p[2] = (cycles per second of song time, outline px at 1080p, -, -).
fn hl_slot(v: f32) -> u32 {
    return u32(max(v, 0.0) + 0.5);
}

// GammaToLinearSpace (the exact sRGB curve)
fn hl_linear(c: vec3<f32>) -> vec3<f32> {
    let x = max(c, vec3(0.0));
    return select(pow((x + 0.055) / 1.055, vec3(2.4)), x / 12.92, x <= vec3(0.04045));
}

fn hl_phase() -> f32 {
    return instances[0].p[0].x * instances[0].p[2].x;
}

// The stops mix in gamma space, then linearize.
fn paint_at(slot: u32, t: f32) -> vec3<f32> {
    let n = max(u32(instances[slot].p[8].x + 0.5), 1u);
    var c = instances[slot].p[0].rgb;
    if n > 1u {
        let x = fract(t) * f32(n);
        let i = min(u32(x), n - 1u);
        let j = (i + 1u) % n;
        c = mix(instances[slot].p[i].rgb, instances[slot].p[j].rgb, x - f32(i));
    }
    return hl_linear(c);
}

// Linear rgb added to the note's lit color before tone mapping: a rim, so faces toward the viewer keep the note's own
// color. The gradient runs along object x sin 45° + y cos 45°, one cycle across the cube's diagonal.
fn highlight_tint(slot: u32, object_pos: vec3<f32>, ndv: f32) -> vec3<f32> {
    let along = (object_pos.x + object_pos.y) * 0.70710678 / 0.7 + 0.5;
    let rim = 1.0 - clamp(ndv, 0.0, 1.0);
    return paint_at(slot, along + hl_phase()) * (pow(rim, 1.5) * 2.5);
}

// The soft-depth casters' fragment stage: writes nothing (Safari 26 rejects a pipeline without a fragment stage in a
// render bundle).
@fragment
fn fs_none() {}
