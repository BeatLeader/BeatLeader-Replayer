use super::*;

/// PyramidBloomMainEffectSO + Hidden/MainEffect
pub struct ScreenChain {
    pub width: u32,
    pub height: u32,
    pub(super) chain: Chain,
    pub(super) composite_slot: u64,
    pub(super) no_post: Chain,
}

pub struct CompositeFrame {
    /// _GlobalRandomValue (the dither).
    pub random: f32,
}

impl ScreenChain {
    /// PyramidBloomMainEffect: _bloomRadius 5, _bloomTextureWidth 928, final pass plain tent.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pp: &PostPipelines,
        scene: &wgpu::TextureView,
        width: u32,
        height: u32,
        noise: &wgpu::TextureView,
        noise_size: u32,
    ) -> ScreenChain {
        let format = pp.bloom_format;
        // the game's 928 on the long side: a portrait canvas would get a level 0 taller than itself
        let across = |side: u32, long: u32| {
            ((928.0 * side as f64) / long.max(1) as f64)
                .floor()
                .max(1.0) as u32
        };
        let (b0w, b0h) = if height > width {
            (across(width, height), 928)
        } else {
            (928, across(height, width))
        };
        let (n, sample_scale) = pyramid(b0w, b0h, 5.0);
        let PyramidTargets {
            mut targets,
            down,
            up,
            ..
        } = pyramid_targets(device, ["bloom down", "bloom up"], b0w, b0h, n, format, 0);
        // RenderBloom's dest, level-0 sized
        let published = targets.len();
        targets.push(target(device, "bloom texture", b0w, b0h, format));
        let mut params = Vec::new();
        let mut plan: Vec<(u8, usize, usize, usize)> = Vec::new();
        let (mut sw, mut sh) = (width, height);
        for i in 0..n {
            // _alphaWeights 4
            params.push(PassParams {
                texel: [1.0 / sw as f32, 1.0 / sh as f32, 0.0, 0.0],
                a: [0.0, 0.0, 0.0, 4.0],
                ..Default::default()
            });
            plan.push((
                if i == 0 {
                    PASS_PREFILTER13
                } else {
                    PASS_DOWN13
                },
                if i == 0 { usize::MAX } else { down[i - 1] },
                0,
                down[i],
            ));
            sw = (b0w >> i).max(1);
            sh = (b0h >> i).max(1);
        }
        let mut source = down[n - 1];
        let (mut source_w, mut source_h) = ((b0w >> (n - 1)).max(1), (b0h >> (n - 1)).max(1));
        if n >= 2 {
            for k in (0..n - 1).rev() {
                // uniform weights: _CombineSrc = _bloomIntensity, _CombineDst = 1
                params.push(PassParams {
                    texel: [1.0 / source_w as f32, 1.0 / source_h as f32, 0.0, 0.0],
                    a: [sample_scale, 1.0, 1.0, 0.0],
                    ..Default::default()
                });
                let dst = if k == 0 { published } else { up[k] };
                plan.push((PASS_UP_TENT, source, down[k], dst));
                source = dst;
                source_w = if k == 0 { b0w } else { (b0w >> k).max(1) };
                source_h = if k == 0 { b0h } else { (b0h >> k).max(1) };
            }
        } else {
            plan.push((PASS_UP_TENT, down[0], down[0], published));
            params.push(PassParams {
                texel: [1.0 / b0w as f32, 1.0 / b0h as f32, 0.0, 0.0],
                a: [sample_scale, 0.0, 1.0, 0.0],
                ..Default::default()
            });
        }
        let composite_slot = params.len() as u64;
        params.push(Self::composite_params(width, height, noise_size, 0.0));
        let buf = write_params(device, queue, "screen bloom params", &params);
        let mut steps = Vec::new();
        for (i, (kind, src, bloom, dst)) in plan.into_iter().enumerate() {
            let a = if src == usize::MAX {
                scene
            } else {
                &targets[src]
            };
            let b = if kind == PASS_UP_TENT {
                &targets[bloom]
            } else {
                noise
            };
            let g = group(device, pp, &buf, i as u64, [a, b, noise], noise);
            steps.push(Step {
                kind,
                group: g,
                target: dst,
                compute: false,
            });
        }
        let g = group(
            device,
            pp,
            &buf,
            composite_slot,
            [scene, &targets[published], &targets[published]],
            noise,
        );
        steps.push(Step {
            kind: PASS_COMPOSITE,
            group: g,
            target: usize::MAX,
            compute: false,
        });
        let no_post_group = group(
            device,
            pp,
            &buf,
            composite_slot,
            [scene, noise, noise],
            noise,
        );
        let no_post = Chain {
            targets: Vec::new(),
            steps: vec![Step {
                kind: PASS_NO_POST,
                group: no_post_group,
                target: usize::MAX,
                compute: false,
            }],
            params: buf.clone(),
        };
        ScreenChain {
            width,
            height,
            chain: Chain {
                targets,
                steps,
                params: buf,
            },
            composite_slot,
            no_post,
        }
    }

    /// NoPostProcessMainEffectSO's frame; `keep_alpha`: the scene's alpha (a Vivify Blit chain
    /// reads `output`), else 1.
    pub fn run_no_post(
        &self,
        enc: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        pp: &PostPipelines,
        output: &wgpu::TextureView,
        keep_alpha: bool,
    ) {
        let at = self.composite_slot * STRIDE + std::mem::offset_of!(PassParams, d) as u64 + 8;
        queue.write_buffer(
            &self.chain.params,
            at,
            bytemuck::bytes_of(&(keep_alpha as u32 as f32)),
        );
        self.no_post.run(enc, pp, Some(output));
    }

    pub(super) fn composite_params(
        width: u32,
        height: u32,
        noise_size: u32,
        random: f32,
    ) -> PassParams {
        PassParams {
            texel: [1.0 / width as f32, 1.0 / height as f32, 0.0, 0.0],
            a: [0.0; 4],
            // _bloomBlendFactor 0.3, _BaseColorBoost 1
            b: [0.0, 0.0, 0.3, 1.0],
            // _BaseColorBoostThreshold 0, _GlobalRandomValue, _GlobalBlueNoiseParams = camera px /
            // noise size
            c: [
                0.0,
                random,
                width as f32 / noise_size as f32,
                height as f32 / noise_size as f32,
            ],
            d: [width as f32, height as f32, 0.0, 0.0],
        }
    }

    /// `keep_alpha`: the scene's alpha (Hidden/MainEffect's own: a Vivify Blit chain reads
    /// `output`), else 1.
    pub fn run(
        &self,
        enc: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        pp: &PostPipelines,
        output: &wgpu::TextureView,
        frame: &CompositeFrame,
        noise_size: u32,
        keep_alpha: bool,
    ) {
        let mut p = Self::composite_params(self.width, self.height, noise_size, frame.random);
        p.d[2] = keep_alpha as u32 as f32;
        queue.write_buffer(
            &self.chain.params,
            self.composite_slot * STRIDE,
            bytemuck::bytes_of(&p),
        );
        self.chain.run(enc, pp, Some(output));
    }
}
