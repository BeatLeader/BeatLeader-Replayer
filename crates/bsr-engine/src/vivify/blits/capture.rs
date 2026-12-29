use super::*;

impl VivifyRenderer {
    pub fn after_input(
        &mut self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
    ) -> &wgpu::TextureView {
        if self
            .chain
            .as_ref()
            .is_none_or(|c| c.size != [width, height])
        {
            let mk = |label| {
                device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.out_format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
            };
            let tex = [mk("vivify chain a"), mk("vivify chain b")];
            let view = [
                tex[0].create_view(&Default::default()),
                tex[1].create_view(&Default::default()),
            ];
            self.chain = Some(Chain {
                size: [width, height],
                _tex: tex,
                view,
            });
        }
        &self.chain.as_ref().unwrap().view[1]
    }

    /// After a seek, the earlier song time whose frame refills the sampled textures (the last Blit
    /// into them, a stopped camera's last frame, an OnAwake probe's first frame).
    pub fn pending_capture(&mut self, t: f32, dt: f32) -> Option<f32> {
        if self.captures.0 != t {
            self.captures = (t, Vec::new());
        }
        let mut best: Option<f32> = None;
        let live: Vec<usize> = self
            .show
            .screen_textures
            .iter()
            .enumerate()
            .filter(|(_, s)| s.time <= t && s.destroyed.is_none_or(|d| t < d))
            .map(|(i, _)| i)
            .collect();
        for ev in live {
            let content = self
                .named
                .iter()
                .find(|n| n.event == ev)
                .map_or(f32::NAN, |n| n.content);
            let id = &self.show.screen_textures[ev].id;
            let read = self.pack.tables.programs.iter().any(|p| {
                p.reflection
                    .textures
                    .iter()
                    .any(|x| x.names().any(|n| n == id))
            }) || self.steps.iter().flatten().any(|s| s.source == *id);
            if !read {
                continue;
            }
            let last = self
                .show
                .blits
                .iter()
                .filter(|b| b.destinations.iter().any(|d| d == id) && b.time <= t)
                .map(|b| {
                    if b.duration > 0.0 {
                        (b.time + b.duration - 1e-3).min(t)
                    } else {
                        b.time
                    }
                })
                .fold(f32::NEG_INFINITY, f32::max);
            if !last.is_finite()
                || t - last < dt.max(1e-4)
                || last < self.show.screen_textures[ev].time
            {
                continue;
            }
            // never written, written after t (a seek back) or before its last write (a lasting Blit
            // ends within 50 ms of its last frame)
            let stale = content.is_nan() || content > t + 1e-4 || content < last - 0.05;
            if stale && !self.captures.1.contains(&last) {
                best = Some(best.map_or(last, |b: f32| b.min(last)));
            }
        }
        if !self.cameras.is_empty() {
            let read = self.render_textures_read(t);
            for (ii, ni) in self.cameras.clone() {
                let Some(ti) = self.instances[ii].nodes[ni]
                    .camera
                    .as_ref()
                    .and_then(|c| c.target)
                else {
                    continue;
                };
                if !read.contains(&ti) || ii >= self.show.prefabs.len() {
                    continue;
                }
                let Some((s, e)) = self
                    .camera_active_spans(ii, ni)
                    .iter()
                    .rev()
                    .find(|(s, _)| *s <= t)
                    .copied()
                else {
                    continue;
                };
                if e > t {
                    continue;
                }
                let last = (e - 1.0 / 120.0).max(s);
                let content = self.camera_content.get(&ti).copied().unwrap_or(f32::NAN);
                let stale = content.is_nan() || content > t + 1e-4 || content < last - 0.05;
                if stale && !self.captures.1.contains(&last) {
                    best = Some(best.map_or(last, |b: f32| b.min(last)));
                }
            }
        }
        let awake = self.stale_awake_probes(t, dt);
        for &(_, at) in &awake {
            if !self.captures.1.contains(&at) {
                best = Some(best.map_or(at, |b: f32| b.min(at)));
            }
        }
        if let Some(b) = best {
            for &(k, at) in &awake {
                if at == b {
                    self.probes[k].rendered = f32::NAN;
                }
            }
            self.captures.1.push(b);
        }
        best
    }

    /// Video feedback depends on every frame since its Blit began: after a seek the host redraws
    /// from there.
    pub fn feedback_from(&self, t: f32, dt: f32) -> Option<f32> {
        let mut from: Option<f32> = None;
        for (ev, s) in self.show.screen_textures.iter().enumerate() {
            if !(s.time <= t && s.destroyed.is_none_or(|d| t < d)) {
                continue;
            }
            let id = &s.id;
            if !self.pack.tables.programs.iter().any(|p| {
                p.reflection
                    .textures
                    .iter()
                    .any(|x| x.names().any(|n| n == id))
            }) {
                continue;
            }
            let start = self
                .show
                .blits
                .iter()
                .filter(|b| {
                    b.duration > 0.0
                        && b.time <= t
                        && t < b.time + b.duration
                        && b.source == "_Main"
                        && b.destinations.iter().any(|d| d == id)
                })
                .map(|b| b.time)
                .reduce(f32::min);
            let Some(start) = start else { continue };
            let content = self
                .named
                .iter()
                .find(|n| n.event == ev)
                .map_or(f32::NAN, |n| n.content);
            if content <= t + 1e-4 && content >= t - 2.0 * dt {
                continue;
            }
            from = Some(from.map_or(start, |f: f32| f.min(start)));
        }
        from
    }
}
