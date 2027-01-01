use super::*;

/// BloomPrePassRendererSO.RenderAndSetData widens the projection to the fog fov; the ratio is
/// _CustomFogTextureToScreenRatio.
pub(super) fn fog_projection(p: Mat4) -> (Mat4, [f32; 2]) {
    let t = (FOG_FOV * 0.5).to_radians().tan();
    let rx = (1.0 / (t * p.x_axis.x)).min(1.0);
    let ry = (1.0 / (t * p.y_axis.y)).min(1.0);
    let mut q = p;
    q.x_axis.x *= rx;
    q.z_axis.x *= rx;
    q.y_axis.y *= ry;
    q.z_axis.y *= ry;
    (q, [rx, ry])
}

/// _WorldSpaceCameraPos = viewMatrix.GetColumn(3): Unity's view (camera space −Z forward) is ours
/// with z negated.
pub(super) fn view_column3(view: Mat4) -> Vec3 {
    Vec3::new(view.w_axis.x, view.w_axis.y, -view.w_axis.z)
}

impl Renderer {
    pub(super) fn next_random(&mut self) -> f32 {
        if let Some(v) = self.random_value {
            return v;
        }
        // xorshift: a per-frame stand-in for IRandom.NextFloat()
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }

    /// With a fullscreen side view the main view renders into its own quarter-size target, placed
    /// on a black canvas.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
        time: f32,
    ) {
        self.side_canvas = [width, height];
        let Some(rect) = self.side_views.main_rect(width, height) else {
            if let Some(main) = self.render_frame(device, queue, target, width, height, time) {
                if self.side_views.any() {
                    self.render_side_views(device, queue, target, width, height, &main);
                }
            }
            return;
        };
        let quarter = self
            .side_views
            .main_target(device, [rect[2], rect[3]], self.format);
        let Some(main) = self.render_frame(device, queue, &quarter, rect[2], rect[3], time) else {
            return;
        };
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("main view placement"),
        });
        self.side_views.place_main(&mut encoder, target, rect);
        queue.submit(Some(encoder.finish()));
        self.render_side_views(device, queue, target, width, height, &main);
    }

    pub(super) fn segment<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>, k: usize) {
        self.draw_segment(pass, 0, k);
        if !self.frame_groups.is_empty() {
            pass.set_bind_group(0, &self.frame_groups[SLOT_MAIN][VARIANT_OBJECTS], &[]);
            let (lo, hi) = MAIN_SEGMENTS[k];
            self.objects.encode_queues(pass, lo..hi);
        }
    }

    /// BloomPrePassRendererSO.RenderAndSetData: the BeforeBlur passes, the blur, the AfterBlur
    /// passes.
    pub(super) fn prepass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        env: &EnvScene,
        fog: &FogChain,
        mirror: bool,
    ) {
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("bloom pre-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &fog.light,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            self.draw_prepass(&mut pass, mirror, false);
        }
        fog.blur(encoder, &self.post);
        let after_gradient = self.background.as_ref().is_some_and(|b| b.exec == 2);
        if after_gradient || !env.prepass_after.is_empty() {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("bloom pre-pass after blur"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &fog.published,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            self.draw_prepass(&mut pass, mirror, true);
        }
    }
}

/// The `first` clears, the others load; all but the `last` store for the part after their grab.
pub(super) fn main_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    t: &'e Targets,
    first: bool,
    last: bool,
    keep_depth: bool,
    clear: [f64; 3],
) -> wgpu::RenderPass<'e> {
    let store = if last {
        wgpu::StoreOp::Discard
    } else {
        wgpu::StoreOp::Store
    };
    let depth_store = if keep_depth {
        wgpu::StoreOp::Store
    } else {
        store
    };
    // alpha 0: the empty bloom mask; reversed-Z far plane 0
    let load = if first {
        wgpu::LoadOp::Clear(wgpu::Color {
            r: clear[0],
            g: clear[1],
            b: clear[2],
            a: 0.0,
        })
    } else {
        wgpu::LoadOp::Load
    };
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(if first { "main" } else { "main after grab" }),
        color_attachments: &[Some(color_attachment(
            t.scene_msaa.as_ref(),
            &t.scene,
            load,
            store,
        ))],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: &t.depth,
            depth_ops: Some(wgpu::Operations {
                load: if first {
                    wgpu::LoadOp::Clear(0.0)
                } else {
                    wgpu::LoadOp::Load
                },
                store: depth_store,
            }),
            stencil_ops: Some(wgpu::Operations {
                load: if first {
                    wgpu::LoadOp::Clear(0)
                } else {
                    wgpu::LoadOp::Load
                },
                store: depth_store,
            }),
        }),
        ..Default::default()
    })
}
