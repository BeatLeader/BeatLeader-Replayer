use super::*;

pub struct FogChain {
    /// RGB111110Float, cleared black.
    pub light: wgpu::TextureView,
    pub published: wgpu::TextureView,
    pub size: u32,
    pub(super) chain: Chain,
    /// Their `b`: auto exposure limit, legacy.
    pub(super) up_slots: Vec<u64>,
    pub(super) exposure: (f32, bool),
}

/// Levels up to this size are compute dispatches, one compute pass per chain: a render pass each
/// costs the browser more than their texels.
pub(super) const COMPUTE_MAX: u32 = 64;

impl FogChain {
    /// BloomFogSO.SetParams' autoExposureLimit / legacyAutoExposure (Chroma's FogAnimatorV2 changes
    /// them).
    pub fn set_auto_exposure(&mut self, queue: &wgpu::Queue, limit: f32, legacy: bool) {
        if self.exposure == (limit, legacy) {
            return;
        }
        self.exposure = (limit, legacy);
        let b = [limit, if legacy { 1.0 } else { 0.0 }, 0.0, 0.0];
        for &s in &self.up_slots {
            queue.write_buffer(
                &self.chain.params,
                s * STRIDE + std::mem::offset_of!(PassParams, b) as u64,
                bytemuck::bytes_of(&b),
            );
        }
    }

    /// BloomPrePass{HD,LD}BloomTextureEffect; `box_up`: the LD effect's UpsampleBox for the
    /// intermediate upsamples.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pp: &PostPipelines,
        size: u32,
        box_up: bool,
        auto_exposure_limit: f32,
        legacy: bool,
        noise: &wgpu::TextureView,
    ) -> FogChain {
        let format = pp.bloom_format;
        let light = target(device, "bloom pre-pass light buffer", size, size, format);
        let published = target(device, "bloom pre-pass texture", size, size, format);
        let exposure = (auto_exposure_limit, legacy);
        let (chain, up_slots) = Blur {
            light: &light,
            published: &published,
            size,
            box_up,
            exposure,
        }
        .chain(device, queue, pp, noise, COMPUTE_MAX);
        FogChain {
            light,
            published,
            size,
            chain,
            up_slots,
            exposure,
        }
    }

    pub fn blur(&self, enc: &mut wgpu::CommandEncoder, pp: &PostPipelines) {
        self.chain.run(enc, pp, None);
    }
}

pub(super) struct Blur<'a> {
    pub light: &'a wgpu::TextureView,
    pub published: &'a wgpu::TextureView,
    pub size: u32,
    pub box_up: bool,
    pub exposure: (f32, bool),
}

impl Blur<'_> {
    /// The chain and its upsamples' parameter slots; levels up to `compute_max` px are compute
    /// dispatches.
    pub fn chain(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pp: &PostPipelines,
        noise: &wgpu::TextureView,
        compute_max: u32,
    ) -> (Chain, Vec<u64>) {
        let (size, (auto_exposure_limit, legacy)) = (self.size, self.exposure);
        // _radius, _intensity
        let (radius, intensity) = (10.0f32, 0.75f32);
        // downsampleOnFirstPass: level 0 is half the source
        let b0 = (size >> 1).max(1);
        let (n, sample_scale) = pyramid(b0, b0, radius);
        let PyramidTargets {
            mut targets,
            compute: computed,
            down,
            up,
        } = pyramid_targets(
            device,
            ["fog down", "fog up"],
            b0,
            b0,
            n,
            pp.bloom_format,
            compute_max,
        );
        let published_idx = targets.len();
        targets.push(self.published.clone());
        let mut params = Vec::new();
        // kind, src (MAX: light), bloom, global, dst
        let mut plan: Vec<(u8, usize, usize, usize, usize)> = Vec::new();
        let mut sw = size;
        for i in 0..n {
            let tw = (b0 >> i).max(1);
            params.push(PassParams {
                texel: [
                    1.0 / sw as f32,
                    1.0 / sw as f32,
                    1.0 / tw as f32,
                    1.0 / tw as f32,
                ],
                ..Default::default()
            });
            plan.push((
                PASS_DOWN4,
                if i == 0 { usize::MAX } else { down[i - 1] },
                0,
                0,
                down[i],
            ));
            sw = tw;
        }
        let mut source = down[n - 1];
        let mut source_w = (b0 >> (n - 1)).max(1);
        if n >= 2 {
            for k in (0..n - 1).rev() {
                // non-uniform weights: _pyramidWeightsParam 1, _downBloomIntensityOffset 1, then
                // _finalUpsampleBrightness 0.25 / _firstUpsampleBrightness 1.2
                let mut csrc = ((intensity * (k as f32 + 1.0)) / (n as f32 - 1.0))
                    .powf(1.0)
                    .min(1.0);
                let mut cdst = (1.0 + 1.0 - csrc).min(1.0);
                let bright = if k == 0 {
                    0.25
                } else if k == n - 2 {
                    1.2
                } else {
                    1.0
                };
                csrc *= bright;
                cdst *= bright;
                let kind = if k == 0 {
                    PASS_UP_FINAL
                } else if self.box_up {
                    PASS_UP_BOX
                } else {
                    PASS_UP_TENT
                };
                let tw = if k == 0 { size } else { (b0 >> k).max(1) };
                params.push(PassParams {
                    texel: [
                        1.0 / source_w as f32,
                        1.0 / source_w as f32,
                        1.0 / tw as f32,
                        1.0 / tw as f32,
                    ],
                    a: [sample_scale, csrc, cdst, 0.0],
                    b: [
                        auto_exposure_limit,
                        if legacy { 1.0 } else { 0.0 },
                        0.0,
                        0.0,
                    ],
                    ..Default::default()
                });
                let dst = if k == 0 { published_idx } else { up[k] };
                plan.push((kind, source, down[k], down[n - 1], dst));
                source = dst;
                source_w = tw;
            }
        }
        let buf = write_params(device, queue, "post params", &params);
        let mut steps = Vec::new();
        let mut up_slots = Vec::new();
        for (i, (kind, src, bloom, global, dst)) in plan.into_iter().enumerate() {
            let a = if src == usize::MAX {
                self.light
            } else {
                &targets[src]
            };
            // the downsamples read one texture (the others bind a stand-in, never their own target)
            let (b, c) = if kind == PASS_DOWN4 {
                (noise, noise)
            } else {
                (&targets[bloom], &targets[global])
            };
            let compute = dst != published_idx && computed[dst];
            let g = if compute {
                level_group(device, pp, &buf, i as u64, [a, b, c], &targets[dst])
            } else {
                group(device, pp, &buf, i as u64, [a, b, c], noise)
            };
            if kind != PASS_DOWN4 {
                up_slots.push(i as u64);
            }
            steps.push(Step {
                kind,
                group: g,
                target: dst,
                compute,
            });
        }
        (
            Chain {
                targets,
                steps,
                params: buf,
            },
            up_slots,
        )
    }
}
