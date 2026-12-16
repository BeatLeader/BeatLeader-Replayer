//! Unity's directional shadows (UnityPlayer's RenderShadowMaps / SetLightShadowProps, the
//! Hidden/Internal-ScreenSpaceShadows collect). Not modelled: Close Fit (drawn as Stable Fit), soft
//! shadows' PCF, prefab cameras' and probes' own collect (they sample the main view's mask).

use super::*;

mod render;

pub(super) use render::{SHADOW_FACE, SHADOW_MASK_NAME};

use glam::{Mat4, Vec3, Vec4};

/// Unity's ShadowAuto on D3D11.
pub(super) const SHADOW_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth16Unorm;

/// The casters' (depth bias, slope-scaled depth bias) on top of the pass's Offset.
pub(super) const CASTER_DEPTH_BIAS: (f32, f32) = (1.0, 1.0);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Quality {
    /// ShadowQuality: 0 disable, 1 hard only, 2 all
    pub shadows: i64,
    /// ShadowResolution: 0 low .. 3 very high
    pub resolution: i64,
    /// ShadowProjection: 0 close fit, 1 stable fit
    pub projection: i64,
    pub cascades: usize,
    pub distance: f32,
    pub near_offset: f32,
    pub split2: f32,
    pub split4: [f32; 3],
}

/// The game's only quality level ("Default"): hard shadows, High, Stable Fit, one cascade, 30 m.
pub(super) const GAME_QUALITY: Quality = Quality {
    shadows: 1,
    resolution: 2,
    projection: 1,
    cascades: 1,
    distance: 30.0,
    near_offset: 1.0,
    split2: 0.4582,
    split4: [0.2793, 0.4771, 0.7431],
};

/// Unity's CalculateShadowMapSize.
pub(super) fn map_size(max_dim: u32, resolution: i64, custom: i64, device_max: u32) -> u32 {
    let cap = 16384u32.min(device_max);
    let s = if custom > 0 {
        (custom as u32).next_power_of_two().min(cap)
    } else {
        let raw = ((max_dim as f32) * 3.8) as u32;
        (raw.max(1).next_power_of_two() >> (3 - resolution.clamp(0, 3)) as u32).min(cap.min(4096))
    };
    s.max(32)
}

/// Unity's view: right-handed, looking down -Z.
pub(super) struct View {
    pub view_rh: Mat4,
    pub eye: Vec3,
    pub tan: [f32; 2],
    pub near: f32,
    pub far: f32,
}

#[derive(Clone, Debug)]
pub(super) struct Cascade {
    pub view_rh: Mat4,
    pub proj_gl: Mat4,
    pub eye: Vec3,
    pub near: f32,
    pub far: f32,
    pub tile: [u32; 2],
    pub sphere: [f32; 4],
    pub bias: [f32; 4],
}

#[derive(Clone, Debug)]
pub(super) struct ShadowFrame {
    pub cascades: Vec<Cascade>,
    pub atlas: [u32; 2],
    pub tile: u32,
    pub strength: f32,
    /// `_LightShadowData`
    pub data: [f32; 4],
    /// `unity_ShadowFadeCenterAndType`
    pub fade: [f32; 4],
    pub mask: u32,
    pub soft: bool,
}

fn slice_sphere(a: f32, b: f32, k2: f32) -> (f32, f32) {
    let c = ((a + b) * (1.0 + k2) * 0.5).min(b);
    let r2 = ((c - a) * (c - a) + a * a * k2).max((b - c) * (b - c) + b * b * k2);
    (c, r2)
}

/// Stable Fit: a sphere per split, its projection centered on it and snapped to its texels.
pub(super) fn fit(
    view: &View,
    light_world: Mat4,
    l: &bsr_vivify::pack::Light,
    q: &Quality,
    size: u32,
) -> ShadowFrame {
    let z = light_world.z_axis.truncate().normalize_or(Vec3::Z);
    let x = (light_world.x_axis.truncate() - z * light_world.x_axis.truncate().dot(z))
        .normalize_or(z.any_orthonormal_vector());
    let y = z.cross(x);
    let n = match q.cascades {
        4 => 4,
        2 => 2,
        _ => 1,
    };
    let (atlas, tile) = match n {
        1 => ([size, size], size),
        2 => ([size, size / 2], size / 2),
        _ => ([size, size], size / 2),
    };
    let tile = tile.max(1);
    let d = q.distance.max(1e-3);
    let mut bounds = vec![view.near];
    match n {
        2 => bounds.push(q.split2 * d),
        4 => bounds.extend(q.split4.iter().map(|s| s * d)),
        _ => {}
    }
    bounds.push(d);
    let inv = view.view_rh.inverse();
    let forward = -inv.z_axis.truncate().normalize_or(Vec3::Z);
    let k2 = view.tan[0] * view.tan[0] + view.tan[1] * view.tan[1];
    let mut cascades = Vec::with_capacity(n);
    for i in 0..n {
        let (a, b) = (
            bounds[i].max(view.near),
            bounds[i + 1].max(bounds[i].max(view.near) + 1e-3),
        );
        let (c, r2) = slice_sphere(a, b, k2);
        let r = r2.sqrt();
        let center = view.eye + forward * c;
        let texel = 2.0 * r / tile as f32;
        let (lx, ly) = (center.dot(x), center.dot(y));
        let snapped = center
            + x * ((lx / texel).floor() * texel - lx)
            + y * ((ly / texel).floor() * texel - ly);
        let back = r + q.near_offset.max(0.0);
        let eye = snapped - z * back;
        // Unity's worldToCamera: rows x, y, z (left-handed) with z negated (right-handed, looking
        // down -Z)
        let view_lh = Mat4::from_cols(
            Vec4::new(x.x, y.x, z.x, 0.0),
            Vec4::new(x.y, y.y, z.y, 0.0),
            Vec4::new(x.z, y.z, z.z, 0.0),
            Vec4::new(-x.dot(eye), -y.dot(eye), -z.dot(eye), 1.0),
        );
        let view_rh = Mat4::from_scale(Vec3::new(1.0, 1.0, -1.0)) * view_lh;
        let (near, far) = (0.0, back + r);
        let proj_gl = super::gl_ortho(r, r, near, far);
        let tile_xy = match (n, i) {
            (1, _) => [0, 0],
            (2, i) => [i as u32 * tile, 0],
            (_, i) => [(i as u32 % 2) * tile, (i as u32 / 2) * tile],
        };
        // the GPU projection's m22 (reversed Z): 1 / (far - near)
        let bias = [
            -l.shadow_bias / (far - near),
            1.0,
            l.shadow_normal_bias * texel,
            0.0,
        ];
        cascades.push(Cascade {
            view_rh,
            proj_gl,
            eye,
            near,
            far,
            tile: tile_xy,
            sphere: [center.x, center.y, center.z, r2],
            bias,
        });
    }
    let strength = l.shadow_strength.clamp(0.0, 1.0);
    let fade_range = 0.2 * d;
    ShadowFrame {
        cascades,
        atlas,
        tile,
        strength,
        data: [
            1.0 - strength,
            view.far / d,
            1.0 / fade_range,
            -(d - fade_range) / fade_range,
        ],
        // Stable Fit: the fade by the distance from the camera
        fade: [view.eye.x, view.eye.y, view.eye.z, 1.0],
        mask: l.culling_mask,
        soft: l.shadows == 2 && q.shadows == 2,
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct CollectParams {
    inv_view: [f32; 16],
    proj: [f32; 4],
    vp: [[f32; 16]; 4],
    tiles: [[f32; 4]; 4],
    spheres: [[f32; 4]; 4],
    misc: [f32; 4],
}

impl CollectParams {
    pub(super) fn new(f: &ShadowFrame, view: &View, d3d_vp: &[Mat4]) -> CollectParams {
        let mut p = CollectParams {
            inv_view: view.view_rh.inverse().to_cols_array(),
            proj: [1.0 / view.tan[0], 1.0 / view.tan[1], view.near, view.far],
            vp: [[0.0; 16]; 4],
            tiles: [[0.0; 4]; 4],
            spheres: [[0.0; 4]; 4],
            misc: [1.0 - f.strength, f.cascades.len() as f32, 0.0, 0.0],
        };
        let (w, h) = (f.atlas[0] as f32, f.atlas[1] as f32);
        for (i, c) in f.cascades.iter().enumerate().take(4) {
            p.vp[i] = d3d_vp[i].to_cols_array();
            p.tiles[i] = [
                c.tile[0] as f32 / w,
                c.tile[1] as f32 / h,
                f.tile as f32 / w,
                f.tile as f32 / h,
            ];
            p.spheres[i] = c.sphere;
        }
        p
    }
}

/// Unity's screen-space shadow collect (hard shadows, split spheres).
const COLLECT_WGSL: &str = "
struct Params {
    inv_view: mat4x4<f32>,
    proj: vec4<f32>,
    vp: array<mat4x4<f32>, 4>,
    tiles: array<vec4<f32>, 4>,
    spheres: array<vec4<f32>, 4>,
    misc: vec4<f32>,
};
@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var depth: texture_2d<f32>;
@group(0) @binding(2) var map: texture_depth_2d;
@group(0) @binding(3) var cmp: sampler_comparison;
@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
}
@fragment fn fs(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(depth));
    let d = textureLoad(depth, vec2<i32>(p.xy), 0).r;
    let ndc = vec2<f32>(p.x / size.x * 2.0 - 1.0, p.y / size.y * 2.0 - 1.0);
    let n = P.proj.z;
    let f = P.proj.w;
    let zv = f * n / (n + d * (f - n));
    let w = P.inv_view * vec4<f32>(ndc.x * zv / P.proj.x, ndc.y * zv / P.proj.y, -zv, 1.0);
    var c = -1;
    for (var i = 0; i < i32(P.misc.y); i = i + 1) {
        let o = w.xyz - P.spheres[i].xyz;
        if (c < 0 && dot(o, o) < P.spheres[i].w) {
            c = i;
        }
    }
    if (c < 0) {
        return vec4<f32>(1.0);
    }
    let clip = P.vp[c] * w;
    // the casters' programs undo Unity's render-texture flip on this pass (vivify_frame.y = 1: the map is upright),
    // so the flipped clip y of the D3D projection is the tile's v directly
    let uv = vec2<f32>(clip.x * 0.5 + 0.5, 0.5 + clip.y * 0.5);
    let t = P.tiles[c];
    let s = textureSampleCompareLevel(map, cmp, t.xy + clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)) * t.zw, clip.z);
    return vec4<f32>(mix(P.misc.x, 1.0, s));
}
";

pub(super) struct Collect {
    pub pipeline: wgpu::RenderPipeline,
    pub bind_group_layout: wgpu::BindGroupLayout,
    pub params: wgpu::Buffer,
    pub sampler: wgpu::Sampler,
}

pub(super) const MASK_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;

impl Collect {
    pub(super) fn new(device: &wgpu::Device) -> Collect {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vivify shadow collect"),
            source: wgpu::ShaderSource::Wgsl(COLLECT_WGSL.into()),
        });
        let fragment = wgpu::ShaderStages::FRAGMENT;
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vivify shadow collect"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: fragment,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: fragment,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: fragment,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: fragment,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vivify shadow collect"),
            bind_group_layouts: &[Some(&bgl)],
            ..Default::default()
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vivify shadow collect"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(MASK_FORMAT.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vivify shadow collect"),
            size: std::mem::size_of::<CollectParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // Unity's shadow maps: bilinear compare
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("vivify shadow compare"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::GreaterEqual),
            ..Default::default()
        });
        Collect {
            pipeline,
            bind_group_layout: bgl,
            params,
            sampler,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_size_follows_the_game() {
        // High (2) at 1920 x 1080: 1920 x 3.8 = 7296 -> 8192 >> 1
        assert_eq!(map_size(1920, 2, -1, 8192), 4096);
        assert_eq!(map_size(800, 2, -1, 8192), 2048);
        // Low (0): >> 3; Very High: capped at 4096
        assert_eq!(map_size(1920, 0, -1, 8192), 1024);
        assert_eq!(map_size(1920, 3, -1, 8192), 4096);
        // a custom resolution: its power of two, the device's limit
        assert_eq!(map_size(1920, 2, 3000, 8192), 4096);
        assert_eq!(map_size(1920, 2, 10000, 8192), 8192);
        assert_eq!(map_size(4, 0, -1, 8192), 32);
    }

    #[test]
    fn cascades_cover_their_slices() {
        let light = bsr_vivify::pack::Light {
            kind: 1,
            enabled: true,
            color: [1.0; 4],
            intensity: 1.0,
            range: 10.0,
            spot_angle: 30.0,
            render_mode: 0,
            shadows: 1,
            culling_mask: u32::MAX,
            shadow_strength: 0.8,
            shadow_bias: 0.05,
            shadow_normal_bias: 0.4,
            shadow_near_plane: 0.2,
            shadow_custom_resolution: -1,
            draw_halo: false,
            area_size: [1.0; 2],
        };
        let eye = Vec3::new(0.0, 1.7, 0.0);
        let view_lh = Mat4::from_translation(-eye);
        let view = View {
            view_rh: Mat4::from_scale(Vec3::new(1.0, 1.0, -1.0)) * view_lh,
            eye,
            tan: [0.577 * 16.0 / 9.0, 0.577],
            near: 0.1,
            far: 1000.0,
        };
        let light_world = Mat4::from_rotation_x(0.9) * Mat4::from_rotation_y(0.4);
        let q = Quality {
            cascades: 2,
            distance: 100.0,
            ..GAME_QUALITY
        };
        let f = fit(&view, light_world, &light, &q, 4096);
        assert_eq!((f.atlas, f.tile, f.cascades.len()), ([4096, 2048], 2048, 2));
        assert_eq!(f.cascades[1].tile, [2048, 0]);
        let bounds = [0.1, 45.82, 100.0];
        for (i, c) in f.cascades.iter().enumerate() {
            let center = Vec3::new(c.sphere[0], c.sphere[1], c.sphere[2]);
            for &dist in &bounds[i..i + 2] {
                for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    let p = eye + Vec3::new(sx * view.tan[0] * dist, sy * view.tan[1] * dist, dist);
                    assert!(
                        (p - center).length_squared() <= c.sphere[3] * 1.0001,
                        "cascade {i} corner {p}"
                    );
                    let clip = c.proj_gl * c.view_rh * p.extend(1.0);
                    assert!(
                        clip.x.abs() <= 1.0 && clip.y.abs() <= 1.0 && clip.z.abs() <= 1.0,
                        "cascade {i} clip {clip}"
                    );
                }
            }
            assert!(c.bias[0] < 0.0 && c.bias[1] == 1.0 && c.bias[2] > 0.0);
        }
        // the fade: 0 at 0.8 x distance, 1 at the distance
        let fade = |z: f32| (z * f.data[2] + f.data[3]).clamp(0.0, 1.0);
        assert!(fade(80.0).abs() < 1e-5 && (fade(100.0) - 1.0).abs() < 1e-5);
        assert!((f.data[0] - 0.2).abs() < 1e-6);
    }

    #[test]
    fn collect_wgsl_validates() {
        let src = COLLECT_WGSL;
        let module = naga::front::wgsl::parse_str(src)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(src)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::default(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(src)));
    }
}
