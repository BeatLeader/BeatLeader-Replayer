use std::collections::HashSet;

use bsr_vivify::pack::AddLight;
use glam::Vec2;

use super::*;
use crate::vivify::lights::{box_sphere, light_position, PixelLight};
use crate::vivify::probes::cube_face_view;

pub(in crate::vivify) const LOCAL_SHADOW_FACE: u8 = 64;

struct LocalMap {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    faces: Vec<wgpu::TextureView>,
    size: u32,
    generation: u64,
}

/// A spot or point light's receiver globals (SetLightShadowProps).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::vivify) struct LocalValues {
    pub(in crate::vivify) world_to_shadow: Mat4,
    pub(in crate::vivify) data: [f32; 4],
    pub(in crate::vivify) fade: [f32; 4],
    pub(in crate::vivify) position_range: [f32; 4],
    pub(in crate::vivify) projection_params: [f32; 4],
    pub(in crate::vivify) offsets: [[f32; 4]; 4],
}

#[derive(Default)]
pub(in crate::vivify) struct LocalShadows {
    pub(in crate::vivify) used: bool,
    pub(in crate::vivify) cube_used: bool,
    pub(in crate::vivify) cube_casters: HashSet<usize>,
    maps: Vec<Option<LocalMap>>,
    pub(in crate::vivify) values: [Option<LocalValues>; MAX_PIXEL_LIGHTS],
    sampler: Option<wgpu::Sampler>,
    generations: u64,
}

type MapBinding<'a> = ((&'a wgpu::TextureView, &'a wgpu::Sampler), TextureDimension);

impl LocalShadows {
    pub(in crate::vivify) fn binding(&self, k: usize) -> Option<MapBinding<'_>> {
        let m = self.maps.get(k)?.as_ref()?;
        let dim = if m.faces.len() == 6 {
            TextureDimension::Cube
        } else {
            TextureDimension::D2
        };
        Some(((&m.view, self.sampler.as_ref()?), dim))
    }

    pub(in crate::vivify) fn generation(&self, k: usize) -> u64 {
        self.maps
            .get(k)
            .and_then(|m| m.as_ref())
            .map_or(0, |m| m.generation)
    }

    fn ensure_map(&mut self, device: &wgpu::Device, k: usize, size: u32, cube: bool) {
        if self.maps.len() <= k {
            self.maps.resize_with(k + 1, || None);
        }
        let layers = if cube { 6 } else { 1 };
        if self.maps[k]
            .as_ref()
            .is_some_and(|m| m.size == size && m.faces.len() == layers)
        {
            return;
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vivify light shadow map"),
            size: wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: layers as u32,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SHADOW_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(if cube {
                wgpu::TextureViewDimension::Cube
            } else {
                wgpu::TextureViewDimension::D2
            }),
            ..Default::default()
        });
        let faces = (0..layers as u32)
            .map(|layer| {
                texture.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    base_array_layer: layer,
                    array_layer_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        self.sampler.get_or_insert_with(|| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("vivify light shadow compare"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                compare: Some(wgpu::CompareFunction::GreaterEqual),
                ..Default::default()
            })
        });
        self.generations += 1;
        self.maps[k] = Some(LocalMap {
            _texture: texture,
            view,
            faces,
            size,
            generation: self.generations,
        });
    }
}

/// CalculateShadowMapSize: nextPow2(rect, a spot's doubled) >> (3 - resolution), 16 to 1024 / 2048.
fn local_map_size(cube: bool, rect: f32, resolution: i64, custom: i64, device_max: u32) -> u32 {
    let cap = 16384u32.min(device_max);
    if custom > 0 {
        return (custom as u32).next_power_of_two().clamp(16, cap);
    }
    let (raw, quality_cap) = if cube {
        (rect, 1024)
    } else {
        (2.0 * rect, 2048)
    };
    ((raw as u32).max(1).next_power_of_two() >> (3 - resolution.clamp(0, 3)) as u32)
        .clamp(16, cap.min(quality_cap))
}

/// The light's screen rect (inferred: a point light's range box, a spot's cone).
fn screen_fraction(clip: Mat4, eye: Vec3, l: &PixelLight) -> [f32; 2] {
    let r = l.range;
    let points: Vec<Vec3> = if l.kind == AddLight::Point {
        if eye.distance(l.position) <= r {
            return [1.0; 2];
        }
        (0..8)
            .map(|i| {
                let s = |bit: u32| if i & bit == 0 { -r } else { r };
                l.position + Vec3::new(s(1), s(2), s(4))
            })
            .collect()
    } else {
        let s = r * (l.spot_angle.min(179.0) * 0.5).to_radians().tan();
        let (f, x, y) = (
            l.rotation * Vec3::Z,
            l.rotation * Vec3::X,
            l.rotation * Vec3::Y,
        );
        let far = l.position + f * r;
        let mut v = vec![l.position];
        for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            v.push(far + x * (a * s) + y * (b * s));
        }
        v
    };
    let (mut lo, mut hi) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
    for p in points {
        let c = clip * p.extend(1.0);
        if c.w <= 1e-5 {
            return [1.0; 2];
        }
        let n = Vec2::new(c.x, c.y) / c.w;
        lo = lo.min(n);
        hi = hi.max(n);
    }
    let (lo, hi) = (
        lo.clamp(Vec2::NEG_ONE, Vec2::ONE),
        hi.clamp(Vec2::NEG_ONE, Vec2::ONE),
    );
    [
        ((hi.x - lo.x) * 0.5).max(0.0),
        ((hi.y - lo.y) * 0.5).max(0.0),
    ]
}

struct LocalView {
    views: Vec<Mat4>,
    proj_gl: Mat4,
    near: f32,
    far: f32,
}

/// RenderShadowMaps: a point light's far plane is 1.01 x range.
fn local_view(l: &PixelLight) -> LocalView {
    let near = (0.01 * l.range).min(0.1).max(l.shadow_near_plane);
    let flip = Mat4::from_scale(Vec3::new(1.0, 1.0, -1.0));
    if l.kind == AddLight::Point {
        let far = 1.01 * l.range;
        return LocalView {
            views: (0..6)
                .map(|f| flip * cube_face_view(f, l.position))
                .collect(),
            proj_gl: gl_perspective(1.0, 1.0, near, far),
            near,
            far,
        };
    }
    let cot = 1.0 / (l.spot_angle.min(179.0) * 0.5).to_radians().tan();
    LocalView {
        views: vec![flip * Mat4::from_rotation_translation(l.rotation, l.position).inverse()],
        proj_gl: gl_perspective(cot, cot, near, l.range),
        near,
        far: l.range,
    }
}

/// The maps are drawn upright: v = 0.5 + 0.5 y of the flipped (D3D) clip.
const TEXTURE_BIAS: Mat4 = Mat4::from_cols(
    Vec4::new(0.5, 0.0, 0.0, 0.0),
    Vec4::new(0.0, 0.5, 0.0, 0.0),
    Vec4::new(0.0, 0.0, 1.0, 0.0),
    Vec4::new(0.5, 0.5, 0.0, 1.0),
);

fn projection_params(l: &PixelLight, v: &LocalView) -> [f32; 4] {
    let (n, f) = (v.near, v.far);
    [f / (n - f), n * f / (n - f), l.shadow_bias, 0.97]
}

/// A spot caster's unity_LightShadowBias is negated, a point light's kept (the receivers' test).
fn caster_values(l: &PixelLight, v: &LocalView) -> [[f32; 4]; 3] {
    let range = [l.position.x, l.position.y, l.position.z, 1.0 / l.range];
    match l.kind {
        AddLight::Point => [
            [l.shadow_bias, 0.0, 0.0, 0.0],
            range,
            projection_params(l, v),
        ],
        _ => [[-l.shadow_bias, 0.0, 0.0, 0.0], [0.0; 4], [0.0; 4]],
    }
}

fn local_values(
    l: &PixelLight,
    v: &LocalView,
    size: u32,
    q: &Quality,
    main: &FrameInputs,
) -> LocalValues {
    let d = q.distance.max(1e-3);
    let fade_range = 0.2 * d;
    let texel = 0.5 / size as f32;
    let point = l.kind == AddLight::Point;
    LocalValues {
        world_to_shadow: if point {
            Mat4::IDENTITY
        } else {
            TEXTURE_BIAS * d3d_projection(v.proj_gl) * v.views[0]
        },
        data: [
            1.0 - l.shadow_strength,
            main.far / d,
            1.0 / fade_range,
            -(d - fade_range) / fade_range,
        ],
        fade: [main.eye.x, main.eye.y, main.eye.z, 1.0],
        position_range: if point {
            [l.position.x, l.position.y, l.position.z, 1.0 / l.range]
        } else {
            [0.0; 4]
        },
        projection_params: if point {
            projection_params(l, v)
        } else {
            [0.0; 4]
        },
        offsets: [
            [-texel, -texel, 0.0, 0.0],
            [texel, -texel, 0.0, 0.0],
            [-texel, texel, 0.0, 0.0],
            [texel, texel, 0.0, 0.0],
        ],
    }
}

impl VivifyRenderer {
    pub(in crate::vivify) fn render_local_shadows(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        main: &FrameInputs,
        time: f32,
        size: [u32; 2],
        main_height: u32,
    ) {
        self.local_shadows.values = Default::default();
        if !self.local_shadows.used {
            return;
        }
        let mut needed = [false; MAX_PIXEL_LIGHTS];
        for (di, ks) in &self.add_lit {
            if self
                .adds
                .kinds
                .get(di)
                .is_some_and(|a| a.1 != bsr_vivify::pack::AddShadow::None)
            {
                for &k in ks {
                    needed[k as usize] = true;
                }
            }
        }
        if !needed.contains(&true) {
            return;
        }
        let q = self.shadow_quality(time);
        let device_max = device.limits().max_texture_dimension_2d;
        let clip = main.proj_gl * main.view_rh;
        for (k, _) in needed.iter().enumerate().filter(|(_, &n)| n) {
            let l = self.vertex_lights.pixel[k];
            let cube = l.kind == AddLight::Point;
            let fraction = screen_fraction(clip, main.eye, &l);
            let rect = (size[0] as f32 * fraction[0]).max(size[1] as f32 * fraction[1]);
            let map = local_map_size(cube, rect, q.resolution, l.shadow_resolution, device_max);
            self.local_shadows.ensure_map(device, k, map, cube);
            let view = local_view(&l);
            self.render_local_map(device, queue, main, time, k, &l, &view, map);
            self.local_shadows.values[k] = Some(local_values(&l, &view, map, &q, main));
        }
        queue.write_buffer(
            &self.frame_main,
            0,
            bytemuck::cast_slice(&[main_height as f32, 1.0, 0.0, 0.0]),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn render_local_map(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        main: &FrameInputs,
        time: f32,
        k: usize,
        l: &PixelLight,
        view: &LocalView,
        size: u32,
    ) {
        let cube = view.views.len() == 6;
        let sel: Vec<usize> = (0..self.draws.len())
            .filter(|&di| {
                let d = &self.draws[di];
                let layer = self.instances[d.instance].nodes[d.node].layer.min(31);
                self.casts_shadows(di)
                    && self.local_shadows.cube_casters.contains(&di) == cube
                    && (l.culling_mask >> layer) & 1 != 0
                    && self.draw_live(di, &[], true)
                    && self
                        .draw_bounds(di)
                        .is_none_or(|(c, e, _)| box_sphere(c, e, l.position, l.range))
            })
            .collect();
        let mut pipes: Vec<(usize, usize)> = Vec::with_capacity(sel.len());
        for &di in &sel {
            let key = self.shadow_key(di);
            if !self.pipelines.contains_key(&key) {
                self.note_late(&key, time);
            }
            if let Some(pi) = self.pipeline_for(device, &key) {
                pipes.push((di, pi));
            }
        }
        let first = LOCAL_SHADOW_FACE + 6 * k as u8;
        let drawn: Vec<usize> = pipes.iter().map(|&(di, _)| di).collect();
        for &di in &drawn {
            for f in 0..view.views.len() as u8 {
                self.ensure_probe_group(device, di, first + f);
            }
        }
        let inps: Vec<FrameInputs> = view
            .views
            .iter()
            .map(|&view_rh| FrameInputs {
                view_rh,
                proj_gl: view.proj_gl,
                eye: l.position,
                near: view.near,
                far: view.far,
                ..*main
            })
            .collect();
        let [bias, range, params] = caster_values(l, view);
        let face_lighting = |lt: &mut Lighting, _: usize| {
            lt.light = Some((light_position(l), l.color));
            lt.shadow[0] = bias;
            lt.shadow[3] = range;
            lt.shadow[4] = params;
        };
        self.fill_probe_faces(queue, &drawn, &inps, [size, size], first, &face_lighting);
        queue.write_buffer(
            &self.frame_main,
            0,
            bytemuck::cast_slice(&[size as f32, 1.0, 0.0, 0.0]),
        );
        let Some(map) = self.local_shadows.maps.get(k).and_then(|m| m.as_ref()) else {
            return;
        };
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("vivify light shadow map"),
        });
        for (f, face) in map.faces.iter().enumerate() {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vivify light shadow map"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: face,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            let mut last = (usize::MAX, usize::MAX);
            for &(di, pi) in &pipes {
                let group = &self.probe_groups[&(di, first + f as u8)].1;
                self.encode_draw_with(&mut pass, di, pi, &mut last, group);
            }
        }
        queue.submit(Some(enc.finish()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light(kind: AddLight) -> PixelLight {
        PixelLight {
            kind,
            position: Vec3::new(0.0, 3.0, 0.0),
            rotation: Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
            range: 20.0,
            spot_angle: 90.0,
            shadow_strength: 1.0,
            shadow_bias: 0.05,
            shadow_near_plane: 0.2,
            ..Default::default()
        }
    }

    #[test]
    fn map_sizes_follow_the_game() {
        assert_eq!(local_map_size(true, 1920.0, 3, -1, 8192), 1024);
        assert_eq!(local_map_size(false, 1920.0, 3, -1, 8192), 2048);
        assert_eq!(local_map_size(true, 1920.0, 2, -1, 8192), 1024);
        assert_eq!(local_map_size(true, 300.0, 2, -1, 8192), 256);
        assert_eq!(local_map_size(false, 300.0, 0, -1, 8192), 128);
        assert_eq!(local_map_size(false, 1.0, 0, -1, 8192), 16);
        assert_eq!(local_map_size(true, 10.0, 2, 3000, 8192), 4096);
    }

    #[test]
    fn spot_receiver_matrix_meets_the_caster_depth() {
        let l = light(AddLight::Spot);
        let v = local_view(&l);
        assert!((v.near - 0.2).abs() < 1e-6 && v.far == 20.0);
        let main = FrameInputs {
            view_rh: Mat4::IDENTITY,
            proj_gl: Mat4::IDENTITY,
            eye: Vec3::ZERO,
            shader_time: 0.0,
            dt: 0.0,
            near: 0.1,
            far: 1000.0,
            ortho: [0.0; 4],
        };
        let values = local_values(&l, &v, 1024, &GAME_QUALITY, &main);
        let p = Vec3::new(0.0, -2.0, 0.0);
        let c = values.world_to_shadow * p.extend(1.0);
        let (u, w, z) = (c.x / c.w, c.y / c.w, c.z / c.w);
        assert!((u - 0.5).abs() < 1e-5 && (w - 0.5).abs() < 1e-5, "{u} {w}");
        let clip = d3d_projection(v.proj_gl) * v.views[0] * p.extend(1.0);
        assert!((z - clip.z / clip.w).abs() < 1e-6 && z > 0.0 && z < 1.0);
        let q = values.world_to_shadow * Vec3::new(0.0, 1.0, 0.0).extend(1.0);
        assert!(q.z / q.w > z);
    }

    #[test]
    fn point_receiver_depth_matches_the_faces() {
        let l = light(AddLight::Point);
        let v = local_view(&l);
        let lpp = projection_params(&l, &v);
        let p = l.position + Vec3::new(0.3, -5.0, 0.2);
        let clip = d3d_projection(v.proj_gl) * v.views[3] * p.extend(1.0);
        let stored = clip.z / clip.w;
        let m = 5.0f32;
        let d = (m - lpp[2]).max(1e-5) * lpp[3];
        let reference = 1.0 - (lpp[1] / d - lpp[0]);
        let at = |m: f32| 1.0 - (lpp[1] / m - lpp[0]);
        assert!((at(m) - stored).abs() < 1e-5, "{} {stored}", at(m));
        assert!(reference > stored);
    }

    #[test]
    fn rects_cover_the_light() {
        let l = light(AddLight::Point);
        let clip = gl_perspective(1.0, 1.0, 0.1, 1000.0)
            * Mat4::from_translation(Vec3::new(0.0, -3.0, -200.0));
        let f = screen_fraction(clip, Vec3::new(0.0, 3.0, 200.0), &l);
        assert!(
            f[0] > 0.05 && f[0] < 0.2 && (f[0] - f[1]).abs() < 1e-4,
            "{f:?}"
        );
        assert_eq!(screen_fraction(clip, l.position, &l), [1.0; 2]);
    }
}
