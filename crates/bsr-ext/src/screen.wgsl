// Group 0 of an extension module's screen draws (Target::Screen, the composite of a ScreenPass): the main view's frame
// as it stood before the pass, and what the pass's draws wrote, both resolved, at the frame's size and format
// (Rgba8UnormSrgb: they read linear, alpha the bloom mask), with a bilinear clamp sampler.
@group(0) @binding(0) var screen_grab: texture_2d<f32>;
@group(0) @binding(1) var screen_pass: texture_2d<f32>;
@group(0) @binding(2) var screen_sampler: sampler;
