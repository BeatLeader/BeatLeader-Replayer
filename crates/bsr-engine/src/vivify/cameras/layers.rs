use super::*;

/// SecondaryCameraController: the main camera's view with its own culling; R16Float for Unity's
/// RFloat.
pub(in crate::vivify) struct LayerCamera {
    pub(in crate::vivify) k: usize,
    pub(in crate::vivify) size: [u32; 2],
    pub(in crate::vivify) texture: Option<String>,
    pub(in crate::vivify) depth_texture: Option<String>,
    pub(in crate::vivify) clear: wgpu::Color,
    _out_tex: wgpu::Texture,
    pub(in crate::vivify) out: wgpu::TextureView,
    _color_tex: wgpu::Texture,
    pub(in crate::vivify) color: wgpu::TextureView,
    depth_pass: Option<(wgpu::Texture, wgpu::TextureView)>,
    pub(in crate::vivify) depth: Option<(wgpu::Texture, wgpu::TextureView)>,
}

impl VivifyRenderer {
    /// Clear colour: SetCameraProperty's backgroundColor, else the main camera's (0, 0, 0, 0).
    pub(in crate::vivify) fn ensure_layer_cams(
        &mut self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
        t: f32,
    ) {
        let Some(skins) = self.skins.clone() else {
            return;
        };
        let live: Vec<usize> = skins
            .cameras
            .iter()
            .enumerate()
            .filter(|(_, c)| c.time <= t && c.destroyed.is_none_or(|d| t < d))
            .map(|(k, _)| k)
            .collect();
        let size = [width.max(1), height.max(1)];
        let same = live.len() == self.layer_cams.len()
            && live
                .iter()
                .zip(&self.layer_cams)
                .all(|(&k, c)| c.k == k && c.size == size);
        if !same {
            let tex = |label: &str, format: wgpu::TextureFormat| {
                let t = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: size[0],
                        height: size[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                });
                let v = t.create_view(&Default::default());
                (t, v)
            };
            self.layer_cams = live
                .iter()
                .map(|&k| {
                    let c = &skins.cameras[k];
                    let (out_tex, out) = tex("vivify camera out", self.out_format);
                    let (color_tex, color) = tex(
                        c.texture.as_deref().unwrap_or("vivify camera"),
                        self.out_format,
                    );
                    let depth = c.depth_texture.as_deref().map(|n| {
                        (
                            tex(
                                "vivify camera depth pass",
                                crate::renderer::SOFT_DEPTH_FORMAT,
                            ),
                            tex(n, wgpu::TextureFormat::R16Float),
                        )
                    });
                    let (depth_pass, depth) = match depth {
                        Some((a, b)) => (Some(a), Some(b)),
                        None => (None, None),
                    };
                    LayerCamera {
                        k,
                        size,
                        texture: c.texture.clone(),
                        depth_texture: c.depth_texture.clone(),
                        clear: wgpu::Color::TRANSPARENT,
                        _out_tex: out_tex,
                        out,
                        _color_tex: color_tex,
                        color,
                        depth_pass,
                        depth,
                    }
                })
                .collect();
            if self.layer_cams.iter().any(|c| c.depth.is_some()) && self.layer_depth_copy.is_none()
            {
                self.layer_depth_copy = Some(depth_copy_pipeline(
                    device,
                    "vivify camera layer depth copy",
                    "fs",
                    wgpu::TextureFormat::R16Float,
                ));
            }
            for i in 0..self.draws.len() {
                if self.draws[i].screen {
                    self.regroup(device, i);
                }
            }
        }
        let g = crate::env::gamma_to_linear;
        for c in self.layer_cams.iter_mut() {
            let cam = &skins.cameras[c.k];
            let p = skins.show.camera_props_at(&cam.id, t, Some(&cam.props));
            // Depth / Nothing would keep the last frame's colour: not modelled, cleared
            c.clear = match p.clear_flags.flatten() {
                Some(3) | Some(4) => wgpu::Color::TRANSPARENT,
                _ => p
                    .background_color
                    .flatten()
                    .map_or(wgpu::Color::TRANSPARENT, |b| wgpu::Color {
                        r: g(b[0]) as f64,
                        g: g(b[1]) as f64,
                        b: g(b[2]) as f64,
                        a: b[3] as f64,
                    }),
            };
        }
    }

    pub fn layer_cameras(
        &self,
    ) -> Vec<(
        usize,
        wgpu::Color,
        &wgpu::TextureView,
        Option<&wgpu::TextureView>,
    )> {
        self.layer_cams
            .iter()
            .filter(|c| self.layer_read(c))
            .map(|c| (c.k, c.clear, &c.out, c.depth_pass.as_ref().map(|d| &d.1)))
            .collect()
    }

    fn layer_read(&self, c: &LayerCamera) -> bool {
        let reads = |p: usize| {
            self.pack.tables.programs[p]
                .reflection
                .textures
                .iter()
                .any(|t| {
                    c.texture.as_deref() == Some(t.name.as_str())
                        || c.depth_texture.as_deref() == Some(t.name.as_str())
                })
        };
        self.draws
            .iter()
            .zip(&self.visible)
            .any(|(d, &v)| v && reads(d.program))
            || self
                .steps
                .iter()
                .flatten()
                .any(|s| s.draws.iter().any(|&bd| reads(self.blit_draws[bd].program)))
    }

    pub fn finish_layer(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        k: usize,
    ) {
        let Some(c) = self.layer_cams.iter().find(|c| c.k == k) else {
            return;
        };
        self.screen_pass(device, encoder, &self.flip_pipeline, &c.out, &c.color);
        if let (Some((_, src)), Some((_, dst)), Some(copy)) =
            (&c.depth_pass, &c.depth, &self.layer_depth_copy)
        {
            depth_copy_pass(
                device,
                encoder,
                "vivify camera layer depth copy",
                copy,
                src,
                dst,
            );
        }
    }
}
