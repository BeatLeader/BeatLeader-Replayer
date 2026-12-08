use super::*;

/// `content` NaN: never written; a seek past a one-frame Blit into it re-renders that frame.
pub(super) struct NamedTexture {
    pub(super) event: usize,
    pub(super) size: [u32; 2],
    pub(super) format: wgpu::TextureFormat,
    pub(super) _tex: wgpu::Texture,
    pub(super) view: wgpu::TextureView,
    pub(super) sampler: wgpu::Sampler,
    pub(super) content: f32,
    /// Vivify: a temporary render texture
    pub(super) scratch: Option<(wgpu::Texture, wgpu::TextureView)>,
}

impl VivifyRenderer {
    pub(super) fn named_format(&self, name: &str) -> wgpu::TextureFormat {
        self.named
            .iter()
            .find(|n| self.show.screen_textures[n.event].id == name)
            .map_or(self.out_format, |n| n.format)
    }

    /// CreateDeclaredTextures: the camera's size over the ratios, or `width` / `height`.
    pub(super) fn ensure_named(&mut self, device: &wgpu::Device, width: u32, height: u32, t: f32) {
        let (width, height) = self.screen_base.map_or((width, height), |b| (b[0], b[1]));
        let live: Vec<usize> = self
            .show
            .screen_textures
            .iter()
            .enumerate()
            .filter(|(_, s)| s.time <= t && s.destroyed.is_none_or(|d| t < d))
            .map(|(i, _)| i)
            .collect();
        let size_of = |s: &bsr_game::vivify::ScreenTextureEvent| -> [u32; 2] {
            [
                ((s.width.unwrap_or(width) as f32 / s.x_ratio.max(1e-3)) as u32).max(1),
                ((s.height.unwrap_or(height) as f32 / s.y_ratio.max(1e-3)) as u32).max(1),
            ]
        };
        let same = live.len() == self.named.len()
            && live
                .iter()
                .zip(&self.named)
                .all(|(&i, n)| n.event == i && n.size == size_of(&self.show.screen_textures[i]));
        if same {
            return;
        }
        let mut old = std::mem::take(&mut self.named);
        for i in live {
            let s = &self.show.screen_textures[i];
            let size = size_of(s);
            if let Some(k) = old.iter().position(|n| n.event == i && n.size == size) {
                self.named.push(old.swap_remove(k));
                continue;
            }
            let format = screen_texture_format(s, self.out_format);
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(&s.id),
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
            let view = tex.create_view(&Default::default());
            let filter = if s.filter.as_deref() == Some("Point") {
                wgpu::FilterMode::Nearest
            } else {
                wgpu::FilterMode::Linear
            };
            let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("vivify screen texture"),
                mag_filter: filter,
                min_filter: filter,
                ..Default::default()
            });
            self.named.push(NamedTexture {
                event: i,
                size,
                format,
                _tex: tex,
                view,
                sampler,
                content: f32::NAN,
                scratch: None,
            });
            self.chain_pipelines(device, format);
        }
        for i in 0..self.draws.len() {
            if !self.draws[i].screen {
                continue;
            }
            self.regroup(device, i);
        }
    }

    /// Material.SetTexture on the asset; a name the bundle lacks changes nothing.
    pub(super) fn update_textures(&mut self, device: &wgpu::Device, t: f32) {
        if self.texture_events.is_empty() {
            return;
        }
        let mut now: HashMap<(usize, String), usize> = HashMap::new();
        for (m, prop) in &self.texture_events {
            let Some(asset) = self.material_asset.get(*m).cloned().flatten() else {
                continue;
            };
            if let Some(PropValue::Texture(name)) =
                self.show.value(&Target::Material(asset), prop, t)
            {
                if let Some(&ti) = self.pack.tables.texture_names.get(&name) {
                    now.insert((*m, prop.clone()), ti);
                }
            }
        }
        if now == self.texture_overrides {
            return;
        }
        let changed: std::collections::HashSet<usize> = now
            .keys()
            .chain(self.texture_overrides.keys())
            .filter(|k| now.get(*k) != self.texture_overrides.get(*k))
            .map(|k| k.0)
            .collect();
        self.texture_overrides = now;
        for i in 0..self.draws.len() {
            if !changed.contains(&self.draws[i].material) {
                continue;
            }
            self.regroup(device, i);
        }
    }

    pub(super) fn named_texels(&self) -> Vec<[f32; 4]> {
        let mut v = vec![[0.0; 4]; self.show.screen_textures.len()];
        for n in &self.named {
            let id = &self.show.screen_textures[n.event].id;
            let first = self
                .show
                .screen_textures
                .iter()
                .position(|s| &s.id == id)
                .unwrap_or(n.event);
            v[first] = [
                1.0 / n.size[0] as f32,
                1.0 / n.size[1] as f32,
                n.size[0] as f32,
                n.size[1] as f32,
            ];
        }
        v
    }

    pub(super) fn named_texture(&self, name: &str) -> Option<(&wgpu::TextureView, &wgpu::Sampler)> {
        self.named
            .iter()
            .find(|n| self.show.screen_textures[n.event].id == name)
            .map(|n| (&n.view, &n.sampler))
    }
}
