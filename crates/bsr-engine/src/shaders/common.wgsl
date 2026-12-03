// Prelude of every environment family shader (material.rs prepends it before preprocessing): frame / pass globals,
// per-draw data, scene lights and the game's shared chunks (BloomFog, BlueNoise dither, ACES).

// One per pass (main view, bloom pre-pass, mirror reflection, mirror pre-pass).
struct Frame {
    view_proj: mat4x4<f32>,
    view: mat4x4<f32>,
    // _WorldSpaceCameraPos (the pre-pass non-light draws see the view matrix's translation column instead)
    camera_pos: vec4<f32>,
    // x: _Time.y (the shader clock, s), y: song time (s)
    time: vec4<f32>,
    // width, height, 1/width, 1/height
    screen: vec4<f32>,
    // _CustomFogAttenuation, _CustomFogOffset, _CustomFogHeightFogStartY, _CustomFogHeightFogHeight
    fog: vec4<f32>,
    // _CustomFogTextureToScreenRatio.xy, ENABLE_BLOOM_FOG (1), inside the bloom pre-pass (1)
    fog_tex: vec4<f32>,
    // _GlobalBlueNoiseParams.xy (camera px / noise size), _GlobalRandomValue, 0
    noise: vec4<f32>,
    // mirror reflection plane (n, d), world space: fragments with dot(n, p) + d < 0 are clipped
    clip_plane: vec4<f32>,
    // x: clip plane on, y: _BaseColorBoost, z: _BaseColorBoostThreshold, w: the pre-pass line half width (px)
    misc: vec4<f32>,
    // the real camera position (the pre-pass light lines' fog distance is a view-space one)
    eye: vec4<f32>,
    inv_view_proj: mat4x4<f32>,
    // P00, P11, near, far
    proj: vec4<f32>,
    // SOFT_PARTICLES' _CameraDepthTexture: x = bound, y / z = A / B of the reversed-Z depth (ndc z = A + B / eye depth)
    soft: vec4<f32>,
    // orthographic view (side views): xyz = its unit backward axis, w = 1; zero otherwise
    ortho: vec4<f32>,
};
@group(0) @binding(0) var<uniform> frame: Frame;

// UnityWorldSpaceViewDir: camera_pos − p (not normalized), or an orthographic view's constant backward axis
// (UNITY_MATRIX_V[2].xyz). Distances (fog, the rim's camera distance) keep camera_pos.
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

struct DrawData {
    world: mat4x4<f32>,
    normal: mat4x4<f32>,
    // MaterialPropertyBlock colors of the properties extra.y / extra.z name (linear: SetColor converts the C# gamma
    // color in a linear-space project)
    color: vec4<f32>,
    color2: vec4<f32>,
    // per-renderer data (ParametricBoxFakeGlow: _SizeParams)
    params: vec4<f32>,
    // x: drawn, y: property code of `color`, z: of `color2`, w: the FX_* bits of the `fx` floats set
    extra: vec4<f32>,
    // FloatFx floats on the property block: x _TimeOffset, y _MaskStrength, z _EmissionMaskIntensity,
    // w _SecondaryEmissionMaskIntensity
    fx: vec4<f32>,
    // spectrogram rows: x _DistortionStrength, y _DisplacementStrength, z _SpectrogramData, w FireEffect's _StartTime
    fx2: vec4<f32>,
    // a Vector property on the block (its FX_* bit): _DisplacementAxisMultiplier or CustomParticles' _MainTex_ST
    vec4a: vec4<f32>,
};
// Each frame binding is declared only where the family's frame layout holds it (FRAME_B<binding> defines), so no module
// names a binding outside its pipeline layout.
#ifdef FRAME_B1
@group(0) @binding(1) var<storage, read> draws: array<DrawData>;
#endif

// DrawData.extra.y / .z property codes (= env.rs PROP_*)
const PROP_COLOR: f32 = 1.0;
const PROP_PPL_COLOR: f32 = 2.0;
const PROP_EMISSION_TEX_COLOR: f32 = 3.0;
const PROP_EMISSION_COLOR: f32 = 4.0;
const PROP_SPRITE_COLOR: f32 = 5.0;
const PROP_PARALLAX_COLOR: f32 = 6.0;
const PROP_SECONDARY_COLOR: f32 = 7.0;
const PROP_RIM_LIGHT_COLOR: f32 = 8.0;
// matVec4 FloatFx vectors: _MainTex_ST in vec4a, _CustomPadding in fx2.xy
const FX_MAIN_ST: u32 = 65536u;
const FX_CUSTOM_PADDING: u32 = 131072u;

// DrawData.extra.w bits (= env.rs FX_*): which `fx` floats the property block sets. Floats sharing a slot are never
// set on the same material.
const FX_TIME_OFFSET: u32 = 1u;
const FX_MASK_STRENGTH: u32 = 2u;
const FX_EMISSION_MASK_INTENSITY: u32 = 4u;
const FX_SECONDARY_EMISSION_MASK_INTENSITY: u32 = 8u;
const FX_DISTORTION_STRENGTH: u32 = 16u;
const FX_DISPLACEMENT_STRENGTH: u32 = 32u;
const FX_SPECTROGRAM_DATA: u32 = 64u;
// FireEffect's _StartTime in fx2.w
const FX_START_TIME: u32 = 128u;
// SimpleLit's _OcclusionDetailIntensity in fx.y
const FX_OCCLUSION_DETAIL_INTENSITY: u32 = 256u;
// SimpleLit's _IridescenceColorInfluence in fx2.w
const FX_IRIDESCENCE_COLOR_INFLUENCE: u32 = 512u;
// coldplay: _EmissionGradientPosition in fx2.z, _SDFNoiseIntensity in fx.y, _SDFNoiseScale in fx2.w, _EmissionBrightness
// in fx.z; FX_ALPHA_GRADIENT_INTENSITY: the color setter's alpha drives _EmissionGradientIntensity (_EmissionTexColor.a)
const FX_GRADIENT_POSITION: u32 = 1024u;
const FX_SDF_NOISE_INTENSITY: u32 = 2048u;
const FX_SDF_NOISE_SCALE: u32 = 4096u;
const FX_EMISSION_BRIGHTNESS: u32 = 8192u;
const FX_ALPHA_GRADIENT_INTENSITY: u32 = 16384u;
// _DisplacementAxisMultiplier in vec4a
const FX_DISPLACEMENT_AXES: u32 = 32768u;
// SimpleLit's _DissolveProgress in fx2.x
const FX_DISSOLVE_PROGRESS: u32 = 262144u;

fn draw_fx(d: DrawData, bit: u32, value: f32, fallback: f32) -> f32 {
    return select(fallback, value, (u32(d.extra.w + 0.5) & bit) != 0u);
}

fn draw_prop(d: DrawData, code: f32, fallback: vec4<f32>) -> vec4<f32> {
    if abs(d.extra.y - code) < 0.5 {
        return d.color;
    }
    if abs(d.extra.z - code) < 0.5 {
        return d.color2;
    }
    return fallback;
}

// LightManager.OnCameraPreRender: _DirectionalLightDirections (-forward), _DirectionalLightColors
// ((color * intensity).linear), _DirectionalLightPositions, _DirectionalLightRadii; unused slots black.
struct Scene {
    dir_direction: array<vec4<f32>, 5>,
    dir_color: array<vec4<f32>, 5>,
    dir_pos_radius: array<vec4<f32>, 5>,
    // _ReflectionProbePosition / BoundsMin / BoundsMax (Unity space)
    probe_pos: vec4<f32>,
    probe_min: vec4<f32>,
    probe_max: vec4<f32>,
    // _LightProbeLightBakeIdA..F: one bake group per cube channel (cube 1 rgb = A-C, cube 2 rgb = D-F)
    probe_bake: array<vec4<f32>, 6>,
    // _LightmapLightBakeIdA..F: one bake group per lightmap channel (map 1 rgb = A-C, map 2 rgb = D-F), linear rgb
    lightmap_bake: array<vec4<f32>, 6>,
    // _SpectrogramData: BasicSpectrogramData.ProcessedSamples (64 bands)
    spectrum: array<vec4<f32>, 16>,
    // SDFArrayManager's _SDFPointArray: (world position, sqrtRadius)
    sdf_points: array<vec4<f32>, 4>,
    // every ColorArrayLightWithIds' _ColorsArray (linear), back to back; DrawData.params.y names a renderer's first
    color_arrays: array<vec4<f32>, 256>,
};
#ifdef FRAME_B2
@group(0) @binding(2) var<uniform> scene: Scene;
#endif
// _ReflectionProbeTexture1/2 (black when absent). sRGB cubes decode in the sampler, per texel before filtering, as the
// game's hardware sRGB read.
#ifdef FRAME_B3
@group(0) @binding(3) var probe_cube1: texture_cube<f32>;
#endif
#ifdef FRAME_B4
@group(0) @binding(4) var probe_cube2: texture_cube<f32>;
#endif
// trilinear, clamp (the probe cubes, the BloomPrePassLine profile)
#ifdef FRAME_B5
@group(0) @binding(5) var probe_samp: sampler;
#endif
// _BloomPrePassTexture: this view's blurred fog buffer (the pre-pass itself binds _blackTexture)
#ifdef FRAME_B6
@group(0) @binding(6) var fog_texture: texture_2d<f32>;
#endif
#ifdef FRAME_B7
@group(0) @binding(7) var linear_clamp: sampler;
#endif
// _GlobalBlueNoiseTex: 128² R8 linear, Point, Repeat, one level
#ifdef FRAME_B8
@group(0) @binding(8) var blue_noise: texture_2d<f32>;
#endif
// Custom/Mirror's _ReflectionTex: this frame's resolved reflection
#ifdef FRAME_B10
@group(0) @binding(10) var reflection_tex: texture_2d<f32>;
#endif
// BloomPrePassLine's _MainTex: 32² RGBA32 linear, 6 border mips, Trilinear, Clamp
#ifdef FRAME_B11
@group(0) @binding(11) var line_mask: texture_2d<f32>;
#endif
// _LightMap1 / _LightMap2: Bakery RGB24 sRGB, decoded in the sampler; black without
#ifdef FRAME_B13
@group(0) @binding(13) var lightmap1: texture_2d<f32>;
#endif
#ifdef FRAME_B14
@group(0) @binding(14) var lightmap2: texture_2d<f32>;
#endif
// the global _CutoutTex (Noise3DTexturesGenerator's 16³ Alpha8 volume) + its Repeat / Bilinear sampler
#ifdef FRAME_B18
@group(0) @binding(18) var cutout_tex: texture_3d<f32>;
#endif
#ifdef FRAME_B19
@group(0) @binding(19) var repeat_linear: sampler;
#endif

// ENABLE_WORLD_NOISE brightness factor (_Time.x = shader clock / 20). wn = (_WorldNoiseScale, _WorldNoiseIntensityScale,
// _WorldNoiseIntensityOffset, _NoiseWarpSkewStrength), wn2 = (_WorldNoiseScrolling.xyz, _NoiseWarpZoomStrength).
// WORLD_NOISE_WARP skews xy by the crossed axes and zooms it by depth first.
#if defined(FRAME_B18) && defined(FRAME_B19)
fn world_noise(world_pos: vec3<f32>, wn: vec4<f32>, wn2: vec4<f32>, warp: bool) -> f32 {
    var p = world_pos;
    if warp {
        let zoom = abs(p.z * wn2.w) + 1.0;
        p = vec3((p.x + wn.w * (p.y / zoom)) / zoom, (p.y - wn.w * (p.x / zoom)) / zoom, p.z);
    }
    let n = textureSampleLevel(cutout_tex, repeat_linear, (wn2.xyz * (frame.time.x / 20.0) + p) * wn.x, 0.0).r;
    return n * wn.y + wn.z;
}
#endif

// LIGHTMAP variants: every channel a bake group weighted by its _LightmapLightBakeId, times 2^2.2.
#if defined(FRAME_B13) && defined(FRAME_B14) && defined(FRAME_B5) && defined(FRAME_B2)
fn baked_lightmap(uv_lm: vec2<f32>) -> vec3<f32> {
    let l1 = textureSample(lightmap1, probe_samp, uv_lm).rgb;
    let l2 = textureSample(lightmap2, probe_samp, uv_lm).rgb;
    var lm = l1.r * scene.lightmap_bake[0].rgb + l1.g * scene.lightmap_bake[1].rgb + l1.b * scene.lightmap_bake[2].rgb;
    lm += l2.r * scene.lightmap_bake[3].rgb + l2.g * scene.lightmap_bake[4].rgb + l2.b * scene.lightmap_bake[5].rgb;
    return lm * 4.59479332;
}
#endif

// What TubeBloomPrePassLight hands its three renderers (Refresh / FillInputData): static per tube ...
struct TubeStatic {
    // the ParametricBoxController pose under the tube: rotation about the box centre
    box_local: mat4x4<f32>,
    // the Parametric3SliceSpriteController node relative to the tube node
    sprite_local: mat4x4<f32>,
    // tube _length, _center, box width (_width), box length
    geom: vec4<f32>,
    // the line: _startAlpha, _endAlpha, _startWidth, _endWidth
    line_a: vec4<f32>,
    // _bloomFogIntensityMultiplier, _lightWidthMultiplier, _boostToWhite, 0
    line_b: vec4<f32>,
    // the box: alphaStart, alphaEnd, widthStart, widthEnd
    box_a: vec4<f32>,
    // alphaMultiplier (_colorAlphaMultiplier), minAlpha, 0, 0
    box_b: vec4<f32>,
    // the sprite: alphaStart, alphaEnd, widthStart, widthEnd
    spr_a: vec4<f32>,
    // alphaMultiplier (_colorAlphaMultiplier x _fakeBloomIntensityMultiplier), minAlpha, half width, _CapUVSize
    spr_b: vec4<f32>,
    // sprite length, _center, _WhiteBoostMultiplier, _BloomMultiplier
    spr_c: vec4<f32>,
};
#ifdef FRAME_B9
@group(0) @binding(9) var<storage, read> tube_static: array<TubeStatic>;
#endif

// ... and per frame
struct TubeDyn {
    world: mat4x4<f32>,
    // TubeBloomPrePassLight.color: the C# gamma rgb, a = the brightness
    color: vec4<f32>,
    // _multiplyLengthByAlphaMultiplier, _multiplyLengthByAlphaBloomFogMultiplier, the _thickenWithDistance width
    // multiplier, drawn parts (1 line, 2 box / sprite)
    mults: vec4<f32>,
    // what Chroma changes at runtime: the box's alphaMultiplier, the baked sprite's, the line's
    // _bloomFogIntensityMultiplier; w: the sprite's widthEnd from a FloatFx target (< 0: the tube's own _EndWidth)
    ovr: vec4<f32>,
    // TubeBloomPrePassLight(Collision|Reflection)Effect: x the current _length, y collisionLength, z flags
    // (1 useCollision, 2 x replaces _length, 4 w replaces _startAlpha), w the current _startAlpha
    coll: vec4<f32>,
};
#ifdef FRAME_B12
@group(0) @binding(12) var<storage, read> tube_dyn: array<TubeDyn>;
#endif

fn tube_part_on(td: TubeDyn, bit: u32) -> bool {
    return (u32(td.mults.w) & bit) != 0u;
}

fn tube_coll_flag(td: TubeDyn, bit: u32) -> bool {
    return (u32(td.coll.z) & bit) != 0u;
}

// TubeBloomPrePassLight._length now: the serialized one, or what a reflection effect's SetData wrote
fn tube_length_now(ts: TubeStatic, td: TubeDyn) -> f32 {
    return select(ts.geom.x, td.coll.x, tube_coll_flag(td, 2u));
}

// A child controller's length after the tube's Refresh: follows the tube's current _length under
// _overrideChildrenLength (box_b.z bit 1)
fn tube_child_length(ts: TubeStatic, td: TubeDyn, own: f32) -> f32 {
    if (u32(ts.box_b.z) & 1u) != 0u && tube_coll_flag(td, 2u) {
        return own - ts.geom.x + td.coll.x;
    }
    return own;
}

// A child controller's alphaStart: the tube's current _startAlpha under _overrideChildrenAlpha (box_b.z bit 2)
fn tube_child_alpha_start(ts: TubeStatic, td: TubeDyn, own: f32) -> f32 {
    if (u32(ts.box_b.z) & 2u) != 0u && tube_coll_flag(td, 4u) {
        return td.coll.w;
    }
    return own;
}

// ParametricBoxController / Parametric3SliceSpriteController.Refresh's collision clip
fn tube_clipped(td: TubeDyn, length: f32) -> f32 {
    return select(length, min(td.coll.y, length), tube_coll_flag(td, 1u));
}

// Mathf.InverseLerp(0, b, v)
fn inverse_lerp0(b: f32, v: f32) -> f32 {
    return select(0.0, clamp(v / b, 0.0, 1.0), b != 0.0);
}

fn fog_enabled() -> bool {
    return frame.fog_tex.z > 0.5;
}

fn in_prepass() -> bool {
    return frame.fog_tex.w > 0.5;
}

fn fog_sq_dist(world_pos: vec3<f32>) -> f32 {
    let d = world_pos - frame.camera_pos.xyz;
    return dot(d, d);
}

// BloomFog's height band (ENABLE_HEIGHT_FOG)
fn height_fog(world_y: f32, height_scale: f32, height_offset: f32) -> f32 {
    let yr = world_y * height_scale + height_offset;
    let t = clamp((yr - frame.fog.z - frame.fog.w) / frame.fog.w, 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

// The neon-family fog visibility (TransparentNeonLight / OpaqueNeonLight / BloomPrePassLine / SimpleLit / Mirror
// ENABLE_BLOOM_FOG variants).
fn neon_vis(sq_dist: f32, brightness: f32, scale: f32, start: f32) -> f32 {
    let x = max(sq_dist - start, 0.0);
    let t = max(x * scale / max(brightness, 1.0) - frame.fog.y, 0.0);
    return 1.0 / (1.0 + t * frame.fog.x);
}

// The screen position cropped by _CustomFogTextureToScreenRatio.
fn fog_uv(frag_xy: vec2<f32>) -> vec2<f32> {
    let uv = frag_xy * frame.screen.zw;
    return (uv - 0.5) * frame.fog_tex.xy + 0.5;
}

#if defined(FRAME_B6) && defined(FRAME_B7)
fn fog_color(frag_xy: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(fog_texture, linear_clamp, fog_uv(frag_xy), 0.0).rgb;
}
#endif

// The dither TEXCOORD of the game's vertex stages: ComputeScreenPos(clip).xy·_GlobalBlueNoiseParams +
// clip.w·_GlobalRandomValue + unity_ObjectToWorld[3].xy, w; screen rows from the bottom.
fn noise_coord(clip: vec4<f32>, origin: vec2<f32>) -> vec3<f32> {
    let sp = vec2((clip.x + clip.w) * 0.5, (clip.y + clip.w) * 0.5);
    return vec3(sp * frame.noise.xy + vec2(clip.w * frame.noise.z) + origin, clip.w);
}

#ifdef FRAME_B8
fn blue_noise_dither(coord: vec3<f32>) -> f32 {
    let uv = coord.xy / coord.z;
    let dims = vec2<i32>(textureDimensions(blue_noise));
    let t = vec2<i32>(floor(uv * vec2<f32>(dims)));
    let texel = ((t % dims) + dims) % dims;
    return (textureLoad(blue_noise, texel, 0).r - 0.5) * (1.0 / 255.0);
}
#endif

// ACES_TONE_MAPPING (global keyword, on in gameplay) and the fog chain's pass 13: fitted ACES per linear channel.
fn aces(x: vec3<f32>) -> vec3<f32> {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3(0.0), vec3(1.0));
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3(2.4)), c / 12.92, c <= vec3(0.04045));
}

// A destination-independent blend drawn with blending off (material.rs gpu_blend): the value it would store.
// BLEND_FOLD_A0: Blend One Zero, Zero Zero; BLEND_FOLD_A2: Blend One Zero, SrcAlpha Zero (alpha clamped to UNORM first).
fn blend_fold(c: vec4<f32>) -> vec4<f32> {
#ifdef BLEND_FOLD_A0
    return vec4(c.rgb, 0.0);
#elif defined(BLEND_FOLD_A2)
    let a = clamp(c.a, 0.0, 1.0);
    return vec4(c.rgb, a * a);
#else
    return c;
#endif
}

// MirrorRendererSO's oblique near plane: the reflection pass keeps what lies above the reflection plane.
fn clip_reflection(world_pos: vec3<f32>) {
    if frame.misc.x > 0.5 && dot(frame.clip_plane.xyz, world_pos) + frame.clip_plane.w < 0.0 {
        discard;
    }
}

// The soft-depth pass's fragment stage: writes nothing (Safari 26 rejects a pipeline without a fragment stage in a
// render bundle).
@fragment
fn fs_none() {}
