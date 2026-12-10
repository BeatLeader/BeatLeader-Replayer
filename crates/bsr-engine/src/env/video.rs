use super::*;

/// SongTimeSyncedVideoPlayer + VideoProjectionEffect.
pub(super) struct VideoScreen {
    pub(super) light_id: i32,
    pub(super) event_type: i32,
    pub(super) slots: Vec<u32>,
    pub(super) groups: Vec<(u32, u32)>,
    pub(super) alpha: f32,
}

impl EnvScene {
    /// VideoProjectionEffect._videoEventType: the map's first basic event of that type picks a
    /// clip.
    pub fn video_event_type(&self) -> Option<i32> {
        self.video.as_ref().map(|v| v.event_type)
    }

    /// SetSpriteAndStopVideo: the cover into the screen block's _MainTex (_MainTex_ST stays the
    /// material's). `rgba`: rows top first; MediaAsyncLoader's texture: sRGB, full mip chain,
    /// bilinear, repeat. None: the material's own state. Video clips are not drawn.
    pub fn set_video_cover(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        image: Option<(&[u8], u32, u32)>,
    ) {
        let Some(v) = self.video.as_mut() else { return };
        let old = std::mem::take(&mut v.groups);
        let slots = v.slots.clone();
        for (own, cover) in &old {
            for list in [
                &mut self.main,
                &mut self.mirror,
                &mut self.prepass_before,
                &mut self.prepass_after,
                &mut self.soft_depth,
            ] {
                for d in list
                    .iter_mut()
                    .filter(|d| d.material == *cover && slots.contains(&d.instance))
                {
                    d.material = *own;
                }
            }
        }
        self.bundles_dirty = true;
        let Some((rgba, w, h)) =
            image.filter(|i| i.1 > 0 && i.2 > 0 && i.0.len() >= (i.1 * i.2 * 4) as usize)
        else {
            return;
        };
        let levels = runtime_mip_chain(rgba, w, h);
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("video cover"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: levels.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (mip, (data, lw, lh)) in levels.iter().enumerate() {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: mip as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(lw * 4),
                    rows_per_image: Some(*lh),
                },
                wgpu::Extent3d {
                    width: *lw,
                    height: *lh,
                    depth_or_array_layers: 1,
                },
            );
        }
        let ti = self.views.len() as u32;
        self.views.push(tex.create_view(&Default::default()));
        self._textures.push(tex);
        self.texture_records.push(Texture {
            file: "video cover".into(),
            format: bsr_pack::TexelFormat::Rgba8UnormSrgb,
            levels: levels
                .iter()
                .map(|(d, lw, lh)| bsr_pack::TextureLevel {
                    offset: 0,
                    size: d.len() as u64,
                    width: *lw,
                    height: *lh,
                })
                .collect(),
            game_data: false,
            srgb: true,
            filter: 1,
            aniso: 1,
            mip_bias: 0.0,
            wrap_u: 0,
            wrap_v: 0,
            source_format: None,
            faces: 1,
        });
        // CustomParticles: the _UseMainTex alpha multiplier and texture flag the empty slot had
        // turned off
        let mut own_groups: Vec<u32> = Vec::new();
        for list in [
            &self.main,
            &self.mirror,
            &self.prepass_before,
            &self.prepass_after,
            &self.soft_depth,
        ] {
            for d in list.iter().filter(|d| slots.contains(&d.instance)) {
                if !own_groups.contains(&d.material) {
                    own_groups.push(d.material);
                }
            }
        }
        let mut groups = Vec::new();
        for own in own_groups {
            let Some(res) = self.materials.iter().flatten().find(|r| r.group == own) else {
                continue;
            };
            let mut params = res.fm.params.clone();
            if res.family == Family::CustomParticles
                && params.len() >= std::mem::size_of::<material::CustomParticlesParams>()
            {
                let n = std::mem::size_of::<material::CustomParticlesParams>();
                let mut p: material::CustomParticlesParams =
                    bytemuck::pod_read_unaligned(&params[..n]);
                p.a[1] = material::param(&res.entry, "_AlphaMultiplier", 1.0);
                p.a[3] = if material::param(&res.entry, "_UseMainTex", 1.0) > 0.5 {
                    1.0
                } else {
                    0.0
                };
                params[..n].copy_from_slice(bytemuck::bytes_of(&p));
            }
            let slot = res
                .fm
                .slots
                .iter()
                .position(|s| *s == "_MainTex")
                .unwrap_or(0);
            let mut textures = res.textures.clone();
            if textures.len() <= slot {
                textures.resize(slot + 1, None);
            }
            textures[slot] = Some(ti);
            let cover = self.make_group(device, queue, "video cover", &params, &textures);
            groups.push((own, cover));
        }
        for (own, cover) in &groups {
            for list in [
                &mut self.main,
                &mut self.mirror,
                &mut self.prepass_before,
                &mut self.prepass_after,
                &mut self.soft_depth,
            ] {
                for d in list
                    .iter_mut()
                    .filter(|d| d.material == *own && slots.contains(&d.instance))
                {
                    d.material = *cover;
                }
            }
        }
        if let Some(v) = self.video.as_mut() {
            v.groups = groups;
        }
    }
}
