use super::*;

/// The Unity layers of the game's renderers (not the shockwave's 17): a prefab camera seeing one
/// renders the game.
pub const GAME_LAYERS: u32 = (1 << 0)
    | (1 << 4)
    | (1 << 5)
    | (1 << 8)
    | (1 << 9)
    | (1 << 11)
    | (1 << 12)
    | (1 << 13)
    | (1 << 14)
    | (1 << 19)
    | (1 << 27)
    | (1 << 28);

/// No bloom fog: a prefab camera has no BloomPrePass (ENABLE_BLOOM_FOG is off for it).
pub trait GameLayers {
    fn write_frame(
        &self,
        queue: &wgpu::Queue,
        view: Mat4,
        proj: Mat4,
        eye: Vec3,
        size: [u32; 2],
        near: f32,
        far: f32,
        backward: Option<Vec3>,
    );
    fn segments(&self) -> &[(i32, i32)];
    /// Before the camera's Vivify draws of segment `k`.
    fn encode_segment<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>, k: usize, mask: u32);
    /// After them: an extension module's draws for `camera` ([`GameCamera::id`]).
    fn encode_module<'p>(
        &'p self,
        pass: &mut wgpu::RenderPass<'p>,
        k: usize,
        camera: (usize, usize),
    );
}

/// A prefab camera rendering the game's layers this frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct GameCamera {
    /// (instance, node)
    pub id: (usize, usize),
    pub view: Mat4,
    /// Reversed-Z, as its pass draws.
    pub view_proj: Mat4,
    pub position: Vec3,
    pub size: [u32; 2],
    pub culling_mask: u32,
}

/// A camera's pass: its view, projections (GL for Vivify's programs, reversed-Z for the game's),
/// viewport size and clip planes.
struct CameraSetup {
    view: Mat4,
    proj_gl: Mat4,
    proj: Mat4,
    position: Vec3,
    size: [u32; 2],
    near: f32,
    far: f32,
    /// unity_OrthoParams
    ortho: [f32; 4],
}

pub(in crate::vivify) struct GameTargets {
    msaa: Option<wgpu::TextureView>,
    pub(in crate::vivify) resolved: wgpu::TextureView,
    pub(in crate::vivify) depth: wgpu::TextureView,
    pub(in crate::vivify) used: f32,
}

pub(super) const GAME_COPY_WGSL: &str = "
@group(0) @binding(0) var src: texture_2d<f32>;
struct V { @builtin(position) p: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs(@builtin(vertex_index) i: u32) -> V {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    // (uv 0..1 over the viewport: the triangle reaches 3 in clip space, 2 in uv)
    return V(vec4<f32>(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0), vec2<f32>(x, y));
}
fn copied(v: V) -> vec4<f32> {
    let size = vec2<i32>(textureDimensions(src));
    // uv.y = 0 at the viewport's bottom (clip y -1): the RenderTexture's last rows hold the image's top, the pass's
    // first rows; at its top (the texture's row 0) the image's bottom
    let t = clamp(vec2<i32>(floor(v.uv * vec2<f32>(size))), vec2<i32>(0), size - 1);
    return textureLoad(src, t, 0);
}
@fragment fn fs(v: V) -> @location(0) vec4<f32> {
    return copied(v);
}
// into a float stand-in of a signed normalized RenderTexture: the format's range
@fragment fn fs_snorm(v: V) -> @location(0) vec4<f32> {
    return clamp(copied(v), vec4<f32>(-1.0), vec4<f32>(1.0));
}
";

pub(super) fn game_copy_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    snorm: bool,
) -> (wgpu::RenderPipeline, wgpu::BindGroupLayout) {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("vivify game camera copy"),
        source: wgpu::ShaderSource::Wgsl(GAME_COPY_WGSL.into()),
    });
    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("vivify game camera copy"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }],
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("vivify game camera copy"),
        bind_group_layouts: &[Some(&bgl)],
        ..Default::default()
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("vivify game camera copy"),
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
            entry_point: Some(if snorm { "fs_snorm" } else { "fs" }),
            compilation_options: Default::default(),
            targets: &[Some(format.into())],
        }),
        multiview_mask: None,
        cache: None,
    });
    (pipeline, bgl)
}

impl VivifyRenderer {
    /// Not modelled: Depth-only textures, Depth / Nothing clears, the VertexLit path.
    pub(in crate::vivify) fn camera_takes_game(&self, ii: usize, ni: usize) -> bool {
        let Some(cam) = self.instances[ii].nodes[ni].camera.as_ref() else {
            return false;
        };
        let Some(ti) = cam.target else { return false };
        let depth_only = self.pack.tables.textures[ti]
            .render_target
            .as_ref()
            .is_some_and(|r| r.color_format == 0 && r.depth_bits > 0);
        cam.culling_mask & GAME_LAYERS != 0
            && !depth_only
            && cam.rendering_path != 0
            && matches!(cam.clear, 1 | 2)
    }

    /// The prefab cameras [`Self::finish_samples`] renders with the game's layers, in order; after
    /// [`Self::prepare_samples`].
    pub(crate) fn game_cameras(&self) -> Vec<GameCamera> {
        self.cameras_now()
            .into_iter()
            .filter(|&(ii, ni)| self.camera_takes_game(ii, ni))
            .filter_map(|(ii, ni)| {
                let cam = self.camera_now(ii, ni)?;
                let s = self.camera_setup(ii, ni, &cam)?;
                Some(GameCamera {
                    id: (ii, ni),
                    view: s.view,
                    view_proj: s.proj * s.view,
                    position: s.position,
                    size: s.size,
                    culling_mask: cam.culling_mask,
                })
            })
            .collect()
    }

    fn camera_setup(
        &self,
        ii: usize,
        ni: usize,
        cam: &bsr_vivify::pack::Camera,
    ) -> Option<CameraSetup> {
        let size = self.textures.get(cam.target?)?.as_ref()?.size;
        let (rot, pos) = (
            self.instances[ii].world_rotation(ni),
            self.instances[ii].world[ni].w_axis.truncate(),
        );
        let view = Mat4::from_rotation_translation(rot, pos).inverse();
        let (w, h) = (
            ((size[0] as f32 * cam.rect[2]).round() as u32).max(1),
            ((size[1] as f32 * cam.rect[3]).round() as u32).max(1),
        );
        let aspect = w as f32 / h as f32;
        let near = cam.near.max(1e-4);
        let far = cam.far.max(near * 1.001);
        let (proj_gl, proj) = if cam.orthographic {
            let s = cam.ortho_size.max(1e-6);
            (
                gl_ortho(s * aspect, s, near, far),
                crate::side_views::ortho_projection(s * aspect, s, near, far),
            )
        } else {
            let fy = 1.0 / (cam.fov.to_radians() * 0.5).tan();
            (
                gl_perspective(fy / aspect, fy, near, far),
                crate::camera::Camera {
                    position: pos,
                    rotation: rot,
                    fov_y: cam.fov,
                    near,
                    far,
                }
                .projection(aspect),
            )
        };
        let ortho = if cam.orthographic {
            [cam.ortho_size * aspect, cam.ortho_size, 0.0, 1.0]
        } else {
            [0.0; 4]
        };
        Some(CameraSetup {
            view,
            proj_gl,
            proj,
            position: pos,
            size: [w, h],
            near,
            far,
            ortho,
        })
    }

    /// The main view's mirror and shadow mask are not this camera's (mirrors show black).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_camera_game(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        main: &FrameInputs,
        ii: usize,
        ni: usize,
        time: f32,
        game: &dyn GameLayers,
    ) {
        let t0 = clock_ms();
        let Some(cam) = self.camera_now(ii, ni) else {
            return;
        };
        let Some(ti) = cam.target else { return };
        let Some((color, size)) = self
            .textures
            .get(ti)
            .and_then(|g| g.as_ref())
            .and_then(|g| g.target.as_ref().map(|rt| (rt.color.clone(), g.size)))
        else {
            return;
        };
        let Some(CameraSetup {
            view,
            proj_gl,
            proj,
            position: pos,
            size: [w, h],
            near,
            far,
            ortho,
        }) = self.camera_setup(ii, ni, &cam)
        else {
            return;
        };
        let inp = FrameInputs {
            view_rh: Mat4::from_scale(Vec3::new(1.0, 1.0, -1.0)) * view,
            proj_gl,
            eye: pos,
            near,
            far,
            ortho,
            ..*main
        };
        let mask = cam.culling_mask;
        let sel = self.game_camera_draws(mask, ti, pos);
        self.fill_draws(queue, &sel, &inp, [w, h]);
        let pipes = self.camera_pipelines(device, &sel, TargetKind::Main, self.samples, time);
        let shown: Vec<usize> = pipes.iter().map(|&(di, _)| di).collect();
        let geo = self.geo_ready(device, queue, &shown);
        queue.write_buffer(
            &self.frame_main,
            0,
            bytemuck::cast_slice(&[h as f32, 1.0, 0.0, 0.0]),
        );
        let backward = cam
            .orthographic
            .then(|| -Vec3::new(view.x_axis.z, view.y_axis.z, view.z_axis.z).normalize());
        game.write_frame(queue, view, proj, pos, [w, h], near, far, backward);
        let snorm = self.snorm_target(ti, color.format());
        self.ensure_game_pass(device, [w, h], color.format(), snorm);
        if let Some(t) = self.game_targets.get_mut(&[w, h]) {
            t.used = time;
        }
        let targets = &self.game_targets[&[w, h]];
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("vivify game camera"),
        });
        self.encode_geo(&mut enc, &geo, None);
        self.encode_game_camera_pass(&mut enc, &cam, (ii, ni), targets, game, &pipes);
        // Unity's rect is from the bottom-left, as the GL-oriented rows
        if let Some((pipeline, bgl)) = self.game_copy.get(&(color.format(), snorm)) {
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("vivify game camera copy"),
                layout: bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&targets.resolved),
                }],
            });
            let cview = color.create_view(&Default::default());
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vivify game camera copy"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &cview,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_viewport(
                cam.rect[0] * size[0] as f32,
                cam.rect[1] * size[1] as f32,
                w as f32,
                h as f32,
                0.0,
                1.0,
            );
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit(Some(enc.finish()));
        self.camera_content.insert(ti, time);
        self.camera_frames
            .push((ii, ni, pipes.len(), clock_ms() - t0));
    }

    fn game_camera_draws(&self, mask: u32, ti: usize, pos: Vec3) -> Vec<usize> {
        let mut sel: Vec<usize> = self.with_plain_camera(|| {
            self.order
                .iter()
                .copied()
                .filter(|&di| {
                    let d = &self.draws[di];
                    let layer = self.instances[d.instance].nodes[d.node].layer.min(31);
                    !d.caster
                        && !d.screen
                        && !self.add_draws.contains(&di)
                        && (mask >> layer) & 1 != 0
                        && self.draw_shows(di, &[], true)
                        && !self.reads_depth_texture(d.program)
                        && !self.draw_reads_texture(di, ti)
                })
                .collect()
        });
        self.sort_by_queue(&mut sel, |di| (self.draw_origin(di) - pos).length_squared());
        sel
    }

    fn encode_game_camera_pass(
        &self,
        enc: &mut wgpu::CommandEncoder,
        cam: &bsr_vivify::pack::Camera,
        id: (usize, usize),
        targets: &GameTargets,
        game: &dyn GameLayers,
        pipes: &[(usize, usize)],
    ) {
        let mask = cam.culling_mask;
        let g = crate::env::gamma_to_linear;
        let bg = cam.background;
        let clear = wgpu::Color {
            r: g(bg[0]) as f64,
            g: g(bg[1]) as f64,
            b: g(bg[2]) as f64,
            a: bg[3] as f64,
        };
        let (view_att, resolve) = match &targets.msaa {
            Some(m) => (m, Some(&targets.resolved)),
            None => (&targets.resolved, None),
        };
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("vivify game camera"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: view_att,
                depth_slice: None,
                resolve_target: resolve,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(clear),
                    store: if resolve.is_some() {
                        wgpu::StoreOp::Discard
                    } else {
                        wgpu::StoreOp::Store
                    },
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &targets.depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: self
                    .depth_format
                    .has_stencil_aspect()
                    .then_some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0),
                        store: wgpu::StoreOp::Discard,
                    }),
            }),
            ..Default::default()
        });
        let segments = game.segments();
        let mut next = 0;
        for (k, &(lo, hi)) in segments.iter().enumerate() {
            game.encode_segment(&mut pass, k, mask);
            let mut last = (usize::MAX, usize::MAX);
            while next < pipes.len() && self.encode_queue(pipes[next].0) < hi {
                let (di, pi) = pipes[next];
                if self.encode_queue(di) >= lo {
                    self.encode_draw(&mut pass, di, pi, &mut last);
                }
                next += 1;
            }
            game.encode_module(&mut pass, k, id);
        }
    }

    fn ensure_game_pass(
        &mut self,
        device: &wgpu::Device,
        size: [u32; 2],
        format: wgpu::TextureFormat,
        snorm: bool,
    ) {
        let samples = self.samples;
        if self
            .game_targets
            .get(&size)
            .is_none_or(|t| t.msaa.is_some() != (samples > 1))
        {
            let tex = |label: &str, format: wgpu::TextureFormat, samples: u32, sampled: bool| {
                device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some(label),
                        size: wgpu::Extent3d {
                            width: size[0],
                            height: size[1],
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: samples,
                        dimension: wgpu::TextureDimension::D2,
                        format,
                        usage: if sampled {
                            wgpu::TextureUsages::RENDER_ATTACHMENT
                                | wgpu::TextureUsages::TEXTURE_BINDING
                        } else {
                            wgpu::TextureUsages::RENDER_ATTACHMENT
                        },
                        view_formats: &[],
                    })
                    .create_view(&Default::default())
            };
            let t = GameTargets {
                msaa: (samples > 1)
                    .then(|| tex("vivify game camera msaa", self.scene_format, samples, false)),
                resolved: tex("vivify game camera", self.scene_format, 1, true),
                depth: tex(
                    "vivify game camera depth",
                    self.depth_format,
                    samples,
                    false,
                ),
                used: f32::NAN,
            };
            self.game_targets.insert(size, t);
        }
        if !self.game_copy.contains_key(&(format, snorm)) {
            self.game_copy
                .insert((format, snorm), game_copy_pipeline(device, format, snorm));
        }
    }

    /// GraphicsFormat 28 (R16G16B16A16_SNorm), drawn as float.
    fn snorm_target(&self, ti: usize, format: wgpu::TextureFormat) -> bool {
        format == wgpu::TextureFormat::Rgba16Float
            && self
                .pack
                .tables
                .textures
                .get(ti)
                .and_then(|t| t.render_target.as_ref())
                .is_some_and(|r| r.color_format == 28)
    }
}
