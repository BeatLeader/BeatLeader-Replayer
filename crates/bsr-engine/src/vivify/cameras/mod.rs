use super::*;

mod depth;
mod game;
mod layers;
#[cfg(test)]
mod tests;

pub(super) use depth::{depth_copy_pass, depth_copy_pipeline, DEPTH_TEXTURES};
pub(super) use game::GameTargets;
pub use game::{GameLayers, GAME_LAYERS};
pub(super) use layers::LayerCamera;

impl VivifyRenderer {
    /// The cameras rendering this frame (active, enabled, into a RenderTexture), in Camera.depth
    /// order: (instance, node).
    fn cameras_now(&self) -> Vec<(usize, usize)> {
        let mut list: Vec<(f32, usize, usize)> = Vec::new();
        for &(ii, ni) in &self.cameras {
            let inst = &self.instances[ii];
            if !self.active.get(ii).copied().unwrap_or(false)
                || !inst.active.get(ni).copied().unwrap_or(false)
            {
                continue;
            }
            let Some(cam) = inst.nodes[ni].camera.as_ref().filter(|c| c.enabled) else {
                continue;
            };
            let Some(t) = cam.target else { continue };
            if self
                .textures
                .get(t)
                .and_then(|g| g.as_ref())
                .is_none_or(|g| g.target.is_none())
            {
                continue;
            }
            list.push((cam.depth, ii, ni));
        }
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
        list.into_iter().map(|(_, ii, ni)| (ii, ni)).collect()
    }

    /// A stopped camera's texture keeps its last frame.
    pub(super) fn render_cameras(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        main: &FrameInputs,
        time: f32,
        main_height: u32,
        game: Option<&dyn GameLayers>,
    ) {
        self.camera_frames.clear();
        if self.cameras.is_empty() {
            return;
        }
        let list = self.cameras_now();
        for &(ii, ni) in &list {
            match game.filter(|_| self.camera_takes_game(ii, ni)) {
                Some(g) => self.render_camera_game(device, queue, main, ii, ni, time, g),
                None => self.render_camera(device, queue, main, ii, ni, time),
            }
        }
        if !list.is_empty() {
            queue.write_buffer(
                &self.frame_main,
                0,
                bytemuck::cast_slice(&[main_height as f32, 1.0, 0.0, 0.0]),
            );
        }
        if !self.game_targets.is_empty() {
            self.game_targets
                .retain(|_, t| (time - t.used).abs() <= GEO_IDLE);
        }
    }

    pub(super) fn camera_now(&self, ii: usize, ni: usize) -> Option<bsr_vivify::pack::Camera> {
        let mut c = self.instances[ii].nodes[ni].camera.clone()?;
        if let Some(v) = self.instances[ii].camera_values.get(ni) {
            for (k, f) in [&mut c.ortho_size, &mut c.fov, &mut c.near, &mut c.far]
                .into_iter()
                .enumerate()
            {
                if let Some(x) = v[k] {
                    *f = x;
                }
            }
        }
        Some(c)
    }

    pub(super) fn draw_reads_texture(&self, di: usize, ti: usize) -> bool {
        let d = &self.draws[di];
        let m = &self.pack.tables.materials[d.material];
        self.pack.tables.programs[d.program]
            .reflection
            .textures
            .iter()
            .flat_map(|t| t.names())
            .any(|n| {
                self.texture_overrides
                    .get(&(d.material, n.to_string()))
                    .copied()
                    .or_else(|| {
                        m.textures
                            .iter()
                            .find(|x| x.name == n)
                            .and_then(|x| x.texture)
                    })
                    == Some(ti)
            })
    }

    /// Skybox and SolidColor clear to the background colour, Depth keeps the colour, Nothing keeps
    /// both.
    fn render_camera(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        main: &FrameInputs,
        ii: usize,
        ni: usize,
        time: f32,
    ) {
        let t0 = clock_ms();
        let Some(cam) = self.camera_now(ii, ni) else {
            return;
        };
        let Some(ti) = cam.target else { return };
        let Some((color, depth, size)) =
            self.textures
                .get(ti)
                .and_then(|g| g.as_ref())
                .and_then(|g| {
                    g.target
                        .as_ref()
                        .map(|rt| (rt.color.clone(), rt.depth.clone(), g.size))
                })
        else {
            return;
        };
        let (inp, pos, vw, vh) = self.camera_inputs(main, ii, ni, &cam, size);
        let (sel, depth_only) = self.camera_draws(&cam, ti, pos);
        self.fill_draws(queue, &sel, &inp, [vw as u32, vh as u32]);
        let target = match (&depth, depth_only) {
            (Some(d), true) => TargetKind::CameraDepth(d.format()),
            _ => TargetKind::Camera(color.format(), depth.as_ref().map(|d| d.format())),
        };
        let pipes = self.camera_pipelines(device, &sel, target, 1, time);
        let shown: Vec<usize> = pipes.iter().map(|&(di, _)| di).collect();
        let geo = self.geo_ready(device, queue, &shown);
        queue.write_buffer(
            &self.frame_main,
            0,
            bytemuck::cast_slice(&[size[1] as f32, -1.0, 0.0, 0.0]),
        );
        let cview = color.create_view(&Default::default());
        let dview = depth.as_ref().map(|d| d.create_view(&Default::default()));
        let stencil = depth
            .as_ref()
            .is_some_and(|d| d.format().has_stencil_aspect());
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("vivify camera"),
        });
        self.encode_geo(&mut enc, &geo, None);
        {
            let g = crate::env::gamma_to_linear;
            let bg = cam.background;
            let load = if matches!(cam.clear, 1 | 2) {
                wgpu::LoadOp::Clear(wgpu::Color {
                    r: g(bg[0]) as f64,
                    g: g(bg[1]) as f64,
                    b: g(bg[2]) as f64,
                    a: bg[3] as f64,
                })
            } else {
                wgpu::LoadOp::Load
            };
            let keep = cam.clear == 4;
            let color_attachments = [Some(wgpu::RenderPassColorAttachment {
                view: &cview,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })];
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vivify camera"),
                color_attachments: if depth_only { &[] } else { &color_attachments },
                depth_stencil_attachment: dview.as_ref().map(|v| {
                    wgpu::RenderPassDepthStencilAttachment {
                        view: v,
                        depth_ops: Some(wgpu::Operations {
                            load: if keep {
                                wgpu::LoadOp::Load
                            } else {
                                wgpu::LoadOp::Clear(0.0)
                            },
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: stencil.then_some(wgpu::Operations {
                            load: if keep {
                                wgpu::LoadOp::Load
                            } else {
                                wgpu::LoadOp::Clear(0)
                            },
                            store: wgpu::StoreOp::Store,
                        }),
                    }
                }),
                ..Default::default()
            });
            if cam.rect != [0.0, 0.0, 1.0, 1.0] {
                // Unity's rect is from the bottom-left: the GL-oriented rows put the image's bottom
                // at row 0
                pass.set_viewport(
                    cam.rect[0] * size[0] as f32,
                    cam.rect[1] * size[1] as f32,
                    vw,
                    vh,
                    0.0,
                    1.0,
                );
            }
            let mut last = (usize::MAX, usize::MAX);
            for &(di, pi) in &pipes {
                self.encode_draw(&mut pass, di, pi, &mut last);
            }
        }
        if let (true, Some(dv)) = (depth_only, dview.as_ref()) {
            let copy = self.camera_depth_copy.get_or_insert_with(|| {
                depth_copy_pipeline(
                    device,
                    "vivify camera depth copy",
                    "fs_same",
                    wgpu::TextureFormat::R16Float,
                )
            });
            depth_copy_pass(
                device,
                &mut enc,
                "vivify camera depth copy",
                copy,
                dv,
                &cview,
            );
        }
        queue.submit(Some(enc.finish()));
        self.camera_content.insert(ti, time);
        self.camera_frames
            .push((ii, ni, pipes.len(), clock_ms() - t0));
    }

    fn camera_inputs(
        &self,
        main: &FrameInputs,
        ii: usize,
        ni: usize,
        cam: &bsr_vivify::pack::Camera,
        size: [u32; 2],
    ) -> (FrameInputs, Vec3, f32, f32) {
        // a Camera's view is Transform.position and .rotation: a parent's scale never skews it
        let (rot, pos) = (
            self.instances[ii].world_rotation(ni),
            self.instances[ii].world[ni].w_axis.truncate(),
        );
        let view = Mat4::from_rotation_translation(rot, pos).inverse();
        let vw = (size[0] as f32 * cam.rect[2]).max(1.0);
        let vh = (size[1] as f32 * cam.rect[3]).max(1.0);
        let aspect = vw / vh;
        let near = cam.near.max(1e-4);
        let far = cam.far.max(near * 1.001);
        let proj_gl = if cam.orthographic {
            let s = cam.ortho_size.max(1e-6);
            gl_ortho(s * aspect, s, near, far)
        } else {
            let fy = 1.0 / (cam.fov.to_radians() * 0.5).tan();
            gl_perspective(fy / aspect, fy, near, far)
        };
        let ortho = if cam.orthographic {
            [cam.ortho_size * aspect, cam.ortho_size, 0.0, 1.0]
        } else {
            [0.0; 4]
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
        (inp, pos, vw, vh)
    }

    fn camera_draws(
        &self,
        cam: &bsr_vivify::pack::Camera,
        ti: usize,
        pos: Vec3,
    ) -> (Vec<usize>, bool) {
        let mask = cam.culling_mask;
        // a VertexLit camera (m_RenderingPath 0) picks from every draw: the main order holds no
        // "Vertex" pass
        let vlit_cam = cam.rendering_path == 0;
        self.vertex_lit_now.set(vlit_cam);
        let depth_only = self.pack.tables.textures[ti]
            .render_target
            .as_ref()
            .is_some_and(|r| r.color_format == 0 && r.depth_bits > 0);
        let pool: Vec<usize> = if vlit_cam {
            (0..self.draws.len()).collect()
        } else {
            self.order.clone()
        };
        let mut sel: Vec<usize> = self.with_plain_camera(|| {
            pool.into_iter()
                .filter(|&di| {
                    let d = &self.draws[di];
                    let layer = self.instances[d.instance].nodes[d.node].layer.min(31);
                    !d.caster
                        && !d.screen
                        && !self.add_draws.contains(&di)
                        && (mask >> layer) & 1 != 0
                        && self.draw_shows(di, &[], true)
                        && !self.reads_depth_texture(d.program)
                        && (depth_only || !self.draw_reads_texture(di, ti))
                })
                .collect()
        });
        self.vertex_lit_now.set(false);
        self.sort_by_queue(&mut sel, |di| (self.draw_origin(di) - pos).length_squared());
        (sel, depth_only)
    }

    fn camera_pipelines(
        &mut self,
        device: &wgpu::Device,
        sel: &[usize],
        target: TargetKind,
        samples: u32,
        time: f32,
    ) -> Vec<(usize, usize)> {
        let mut pipes: Vec<(usize, usize)> = Vec::with_capacity(sel.len());
        for &di in sel {
            let k = PipeKey {
                program: self.draws[di].program,
                state: self.draws[di].key_state(),
                target,
                samples,
            };
            if !self.pipelines.contains_key(&k) {
                self.note_late(&k, time);
            }
            if let Some(pi) = self.pipeline_for(device, &k) {
                pipes.push((di, pi));
            }
        }
        pipes
    }

    pub(super) fn camera_active_spans(&mut self, ii: usize, ni: usize) -> &[(f32, f32)] {
        if !self.camera_spans.contains_key(&(ii, ni)) {
            let mut spans: Vec<(f32, f32)> = Vec::new();
            let enabled = self.instances[ii].nodes[ni]
                .camera
                .as_ref()
                .is_some_and(|c| c.enabled);
            if let (true, Some(ev)) = (enabled, self.show.prefabs.get(ii)) {
                let (start, end) = (
                    ev.time,
                    ev.destroyed.unwrap_or(ev.time + 1.0e4).min(ev.time + 1.0e4),
                );
                let mut t = start;
                let mut prev = start;
                let mut open: Option<f32> = None;
                let refine = |r: &Self, a: f32, b: f32, on: bool| {
                    let (mut lo, mut hi) = (a, b);
                    while hi - lo > 1.0 / 120.0 {
                        let mid = 0.5 * (lo + hi);
                        if r.node_active_at(ii, ni, mid) == on {
                            hi = mid;
                        } else {
                            lo = mid;
                        }
                    }
                    hi
                };
                while t < end {
                    let on = self.node_active_at(ii, ni, t);
                    match (on, open) {
                        (true, None) => {
                            open = Some(if t > prev {
                                refine(self, prev, t, true)
                            } else {
                                t
                            })
                        }
                        (false, Some(s)) => {
                            spans.push((
                                s,
                                if t > prev {
                                    refine(self, prev, t, false)
                                } else {
                                    t
                                },
                            ));
                            open = None;
                        }
                        _ => {}
                    }
                    prev = t;
                    t += if t - start < 2.0 { 1.0 / 60.0 } else { 0.25 };
                }
                if let Some(s) = open {
                    spans.push((s, end));
                }
            }
            self.camera_spans.insert((ii, ni), spans);
        }
        &self.camera_spans[&(ii, ni)]
    }

    pub(super) fn render_textures_read(&mut self, t: f32) -> std::collections::HashSet<usize> {
        if self.rt_reads.is_none() {
            let mut v: Vec<(usize, usize)> = Vec::new();
            for d in &self.draws {
                for tv in &self.pack.tables.materials[d.material].textures {
                    if let Some(ti) = tv.texture.filter(|&ti| {
                        self.textures
                            .get(ti)
                            .and_then(|g| g.as_ref())
                            .is_some_and(|g| g.target.is_some())
                    }) {
                        v.push((d.instance, ti));
                    }
                }
            }
            v.sort();
            v.dedup();
            self.rt_reads = Some(v);
        }
        let mut out = std::collections::HashSet::new();
        for (m, prop) in &self.texture_events {
            let Some(asset) = self.material_asset.get(*m).cloned().flatten() else {
                continue;
            };
            if let Some(PropValue::Texture(name)) =
                self.show.value(&Target::Material(asset), prop, t)
            {
                if let Some(&ti) = self.pack.tables.texture_names.get(&name) {
                    out.insert(ti);
                }
            }
        }
        let reads = self.rt_reads.as_deref().unwrap_or(&[]);
        if !reads.is_empty() {
            let alive: std::collections::HashSet<usize> = self.show.active_prefabs(t).collect();
            out.extend(
                reads
                    .iter()
                    .filter(|(i, _)| alive.contains(i))
                    .map(|&(_, ti)| ti),
            );
        }
        out
    }
}
