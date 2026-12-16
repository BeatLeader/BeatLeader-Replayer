use super::*;

impl ExtRenderer {
    /// Those touching anything made at or after the oldest pipeline still building are held, in
    /// order.
    pub fn encode_work(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let oldest = self.oldest_building();
        let mut errors = Vec::new();
        let mut held = Vec::new();
        for (w, call) in std::mem::take(&mut self.work) {
            if oldest.is_some_and(|from| self.work_young(&w, from)) {
                held.push((w, call));
                continue;
            }
            match w {
                Work::Dispatch {
                    pipeline,
                    groups,
                    count,
                } => {
                    let Some(p) = self.computes.get(&pipeline) else {
                        errors.push(format!("dispatch: no compute pipeline {pipeline}"));
                        continue;
                    };
                    let Some(bound) = groups
                        .iter()
                        .map(|g| self.groups.get(g))
                        .collect::<Option<Vec<_>>>()
                    else {
                        errors.push(format!("dispatch {pipeline}: a missing bind group"));
                        continue;
                    };
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("ext dispatch"),
                        timestamp_writes: None,
                    });
                    pass.set_pipeline(p);
                    for (i, g) in bound.into_iter().enumerate() {
                        pass.set_bind_group(i as u32, g, &[]);
                    }
                    pass.dispatch_workgroups(count[0], count[1], count[2]);
                }
                Work::Copy {
                    src,
                    src_offset,
                    dst,
                    dst_offset,
                    size,
                } => match (self.buffers.get(&src), self.buffers.get(&dst)) {
                    (Some(s), Some(d)) => {
                        encoder.copy_buffer_to_buffer(s, src_offset, d, dst_offset, Some(size))
                    }
                    _ => errors.push(format!("copy: no buffer {src} or {dst}")),
                },
                Work::Offscreen {
                    color,
                    clear,
                    draws,
                } => {
                    let Some(view) = self.views.get(&color) else {
                        errors.push(format!("offscreen pass: no view {color}"));
                        continue;
                    };
                    let load = clear.map_or(wgpu::LoadOp::Load, |c| {
                        wgpu::LoadOp::Clear(wgpu::Color {
                            r: c[0] as f64,
                            g: c[1] as f64,
                            b: c[2] as f64,
                            a: c[3] as f64,
                        })
                    });
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("ext offscreen"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load,
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        ..Default::default()
                    });
                    for d in &draws {
                        if let Err(e) = self.draw(&mut pass, d, Host::Offscreen) {
                            errors.push(e);
                        }
                    }
                }
            }
        }
        self.work = held;
        for e in errors {
            self.error(e);
        }
    }

    /// The draws of the last frame's view of `kind` (one Main, one Mirror).
    pub fn encode_scene<'p>(
        &'p self,
        pass: &mut wgpu::RenderPass<'p>,
        queues: Range<i32>,
        orders: Range<i32>,
        kind: ext::ViewKind,
        frame: &'p wgpu::BindGroup,
    ) {
        if let Some(index) = self.frame_views.iter().position(|v| v.kind == kind) {
            self.encode_view(pass, queues, orders, index, frame);
        }
    }

    /// The draws of the last frame's view `index` (its position in the frame's views) in `queues`,
    /// the transparent ones of the sorting orders `orders` only.
    pub(crate) fn encode_view<'p>(
        &'p self,
        pass: &mut wgpu::RenderPass<'p>,
        queues: Range<i32>,
        orders: Range<i32>,
        index: usize,
        frame: &'p wgpu::BindGroup,
    ) {
        let Some(view) = self
            .frame_views
            .get(index)
            .filter(|_| self.failed.is_none())
        else {
            return;
        };
        for d in scene_draws(&self.draws, queues, orders, view.bit()) {
            let _ = self.draw(pass, d, Host::Scene(view.kind, frame));
        }
    }

    pub fn has_screen_pass(&self) -> bool {
        let oldest = self.oldest_building();
        let ready = |d: &ext::Draw| {
            self.pipelines.contains_key(&d.pipeline)
                && !oldest.is_some_and(|from| self.draw_young(d, from))
        };
        self.failed.is_none()
            && self.screen.as_ref().is_some_and(|(draws, composite)| {
                !draws.is_empty() && draws.iter().chain(composite).all(ready)
            })
    }

    pub fn screen_layout(&self) -> &wgpu::BindGroupLayout {
        &self.screen_layout
    }

    pub fn encode_screen_draws<'p>(
        &'p self,
        pass: &mut wgpu::RenderPass<'p>,
        frame: &'p wgpu::BindGroup,
    ) {
        for d in self.screen.iter().flat_map(|(draws, _)| draws) {
            let _ = self.draw(pass, d, Host::Scene(ext::ViewKind::Main, frame));
        }
    }

    pub fn encode_screen_composite<'p>(
        &'p self,
        pass: &mut wgpu::RenderPass<'p>,
        screen: &'p wgpu::BindGroup,
    ) {
        for d in self.screen.iter().flat_map(|(_, composite)| composite) {
            let _ = self.draw(pass, d, Host::Screen(screen));
        }
    }

    pub(super) fn draw<'p>(
        &'p self,
        pass: &mut wgpu::RenderPass<'p>,
        d: &ext::Draw,
        host: Host<'p>,
    ) -> Result<(), String> {
        let p = self
            .pipelines
            .get(&d.pipeline)
            .ok_or_else(|| format!("draw: no pipeline {}", d.pipeline))?;
        let pipeline = match host {
            Host::Scene(ext::ViewKind::Mirror, _) => p
                .mirror
                .as_ref()
                .ok_or_else(|| format!("draw: pipeline {} isn't a scene pipeline", d.pipeline))?,
            Host::Scene(..) => {
                if p.mirror.is_none() {
                    return Err(format!(
                        "draw: pipeline {} isn't a scene pipeline",
                        d.pipeline
                    ));
                }
                &p.main
            }
            Host::Screen(_) => {
                if !p.screen {
                    return Err(format!(
                        "draw: pipeline {} isn't a screen pipeline",
                        d.pipeline
                    ));
                }
                &p.main
            }
            Host::Offscreen => &p.main,
        };
        if d.groups.len() != p.groups {
            return Err(format!(
                "draw: pipeline {} takes {} groups, not {}",
                d.pipeline,
                p.groups,
                d.groups.len()
            ));
        }
        let groups = d
            .groups
            .iter()
            .map(|g| {
                self.groups
                    .get(g)
                    .ok_or_else(|| format!("draw: no bind group {g}"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let vertex = d
            .vertex
            .iter()
            .map(|s| {
                self.buffers
                    .get(&s.buffer)
                    .map(|b| b.slice(s.offset..))
                    .ok_or_else(|| format!("draw: no buffer {}", s.buffer))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let index = match d.index {
            Some(ix) => Some((
                self.buffers
                    .get(&ix.buffer)
                    .ok_or_else(|| format!("draw: no index buffer {}", ix.buffer))?
                    .slice(ix.offset..),
                ix.format,
            )),
            None => None,
        };
        pass.set_pipeline(pipeline);
        let first = match host {
            Host::Scene(_, group) | Host::Screen(group) => {
                pass.set_bind_group(0, group, &[]);
                1
            }
            Host::Offscreen => 0,
        };
        for (i, g) in groups.into_iter().enumerate() {
            pass.set_bind_group(first + i as u32, g, &[]);
        }
        for (i, s) in vertex.into_iter().enumerate() {
            pass.set_vertex_buffer(i as u32, s);
        }
        let instances = d.first_instance..d.first_instance + d.instances;
        match index {
            Some((slice, format)) => {
                pass.set_index_buffer(slice, index_format(format));
                pass.draw_indexed(d.first..d.first + d.count, d.base_vertex, instances);
            }
            None => pass.draw(d.first..d.first + d.count, instances),
        }
        Ok(())
    }
}
