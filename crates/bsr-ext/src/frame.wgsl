// Group 0 of an extension module's scene draws: the viewer's frame of the view being drawn (the main view, the floor
// mirror, a side view, a Vivify prefab camera), as the viewer's own object shaders read it. Unity space (left-handed, +Z forward), reversed-Z
// depth, the target Rgba8UnormSrgb (shaders write linear colors) with the bloom mask in alpha.
struct Frame {
    view_proj: mat4x4<f32>,
    view: mat4x4<f32>,
    camera_pos: vec4<f32>,
    // x: the environment shaders' clock (the game's _Time.y), y: song time
    time: vec4<f32>,
    // width, height, 1 / width, 1 / height
    screen: vec4<f32>,
    // the BloomFog params: x attenuation, y offset, z height offset, w height fog transition
    fog: vec4<f32>,
    // the fog texture's screen ratio xy, z 1 when bloom fog is on
    fog_tex: vec4<f32>,
    // the blue noise tiling xy, z a per-frame random
    noise: vec4<f32>,
    // the mirror's clip plane (when misc.x is 1)
    clip_plane: vec4<f32>,
    // x 1 in the mirror view, y the MainEffect's _BaseColorBoost
    misc: vec4<f32>,
    eye: vec4<f32>,
    inv_view_proj: mat4x4<f32>,
    // P00, P11, near, far
    proj: vec4<f32>,
    soft: vec4<f32>,
    // an orthographic view: xyz its backward axis, w 1; zero for a perspective view
    ortho: vec4<f32>,
};
@group(0) @binding(0) var<uniform> frame: Frame;
// _BloomPrePassTexture (this view's blurred fog buffer) and its bilinear clamp sampler
@group(0) @binding(6) var fog_texture: texture_2d<f32>;
@group(0) @binding(7) var fog_sampler: sampler;
