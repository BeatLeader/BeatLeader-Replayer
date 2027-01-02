use super::*;

/// The changing state lives in the buffers the bundles read; `direct_draws` encodes the same lists
/// every frame.
pub(super) struct Bundles {
    pub(super) variants: Vec<u8>,
    pub(super) soft: bool,
    pub(super) side: bool,
    /// None: drawn directly
    pub(super) rec: Option<Recorded>,
}

/// One per stencil-reference run of a list.
pub(super) struct Recorded {
    /// by MAIN_SEGMENTS
    pub(super) main: Vec<Vec<(u32, wgpu::RenderBundle)>>,
    pub(super) mirror: Vec<Vec<(u32, wgpu::RenderBundle)>>,
    pub(super) pre: wgpu::RenderBundle,
    pub(super) mirror_pre: wgpu::RenderBundle,
    pub(super) soft: Option<wgpu::RenderBundle>,
    pub(super) after: wgpu::RenderBundle,
    pub(super) mirror_after: wgpu::RenderBundle,
    pub(super) side: Option<Vec<Vec<(u32, wgpu::RenderBundle)>>>,
}

impl Renderer {
    pub(super) fn rebuild_bundles(&mut self, device: &wgpu::Device) {
        let (Some(env), Some(sky), Some(sky_group)) =
            (&self.env, &self.sky_pipelines, &self.sky_group)
        else {
            self.bundles = None;
            return;
        };
        if self.env_pipelines.len() < env.pipelines.len() {
            self.bundles = None;
            return;
        }
        let frame_desc = |samples: u32| wgpu::RenderBundleEncoderDescriptor {
            label: Some("env bundle"),
            color_formats: &[Some(SCENE_FORMAT)],
            depth_stencil: Some(wgpu::RenderBundleDepthStencil {
                format: self.depth_format,
                depth_read_only: false,
                stencil_read_only: false,
            }),
            sample_count: samples,
            multiview: None,
        };
        let pre_desc = wgpu::RenderBundleEncoderDescriptor {
            label: Some("pre-pass bundle"),
            color_formats: &[Some(self.bloom_format)],
            depth_stencil: None,
            sample_count: 1,
            multiview: None,
        };
        let variants = env_variants(env);
        if self.direct_draws {
            self.bundles = Some(Bundles {
                variants,
                soft: !env.soft_depth.is_empty(),
                side: self.side_views.any(),
                rec: None,
            });
            return;
        }
        let sky_variant = frame_variant(Family::Sky.frame_bindings());
        // one bundle per stencil-reference run
        let record = |list: &[crate::env::Draw],
                      frame: &[wgpu::BindGroup],
                      samples: u32,
                      sky_pipeline: Option<&wgpu::RenderPipeline>|
         -> Vec<(u32, wgpu::RenderBundle)> {
            let mut out = Vec::new();
            let mut runs = env.stencil_runs(list);
            if runs.is_empty() {
                runs.push((0, 0..0));
            }
            for (k, (reference, range)) in runs.into_iter().enumerate() {
                let mut b = device.create_render_bundle_encoder(&frame_desc(samples));
                if k == 0 {
                    if let Some(p) = sky_pipeline {
                        b.set_bind_group(0, &frame[sky_variant], &[]);
                        b.set_bind_group(1, sky_group, &[]);
                        b.set_pipeline(p);
                        b.draw(0..3, 0..1);
                    }
                }
                env.encode_into(&mut b, &list[range], &self.env_pipelines, frame, &variants);
                out.push((
                    reference,
                    b.finish(&wgpu::RenderBundleDescriptor {
                        label: Some("env bundle"),
                    }),
                ));
            }
            out
        };
        // the beatmap objects draw between the segments
        let segments = |list: &[crate::env::Draw],
                        frame: &[wgpu::BindGroup],
                        sky_pipeline: Option<&wgpu::RenderPipeline>|
         -> Vec<Vec<(u32, wgpu::RenderBundle)>> {
            MAIN_SEGMENTS
                .iter()
                .map(|&(lo, hi)| {
                    let a = list.partition_point(|d| d.queue < lo);
                    let b = list.partition_point(|d| d.queue < hi);
                    let sky_first = sky_pipeline.filter(|_| lo == SKY_QUEUE);
                    if sky_first.is_some() || b > a {
                        record(&list[a..b], frame, self.samples, sky_first)
                    } else {
                        Vec::new()
                    }
                })
                .collect()
        };
        let main = segments(
            &env.main,
            &self.frame_groups[SLOT_MAIN],
            (self.backdrop.is_none() && self.flat_backdrop.is_none()).then_some(&sky.1),
        );
        let mirror = segments(&env.mirror, &self.frame_groups[SLOT_MIRROR], Some(&sky.2));
        let side = self
            .side_views
            .any()
            .then(|| segments(&env.main, &self.frame_groups[GROUP_SIDE], None));
        let pre = |frame: &[wgpu::BindGroup]| {
            let mut b = device.create_render_bundle_encoder(&pre_desc);
            self.encode_pre(&mut b, frame, &variants);
            b.finish(&wgpu::RenderBundleDescriptor {
                label: Some("pre-pass"),
            })
        };
        let after = |frame: &[wgpu::BindGroup]| {
            let mut b = device.create_render_bundle_encoder(&pre_desc);
            self.encode_after(&mut b, frame, &variants);
            b.finish(&wgpu::RenderBundleDescriptor {
                label: Some("after blur"),
            })
        };
        let soft = (!env.soft_depth.is_empty()).then(|| {
            let mut b = device.create_render_bundle_encoder(&wgpu::RenderBundleEncoderDescriptor {
                label: Some("soft depth bundle"),
                color_formats: &[],
                depth_stencil: Some(wgpu::RenderBundleDepthStencil {
                    format: SOFT_DEPTH_FORMAT,
                    depth_read_only: false,
                    stencil_read_only: true,
                }),
                sample_count: 1,
                multiview: None,
            });
            self.encode_soft(&mut b, &variants);
            b.finish(&wgpu::RenderBundleDescriptor {
                label: Some("soft depth"),
            })
        });
        let rec = Recorded {
            soft,
            main,
            mirror,
            pre: pre(&self.frame_groups[SLOT_PREPASS]),
            mirror_pre: pre(&self.frame_groups[SLOT_MIRROR_PREPASS]),
            after: after(&self.frame_groups[SLOT_PREPASS]),
            mirror_after: after(&self.frame_groups[SLOT_MIRROR_PREPASS]),
            side,
        };
        self.bundles = Some(Bundles {
            soft: rec.soft.is_some(),
            side: rec.side.is_some(),
            rec: Some(rec),
            variants,
        });
    }

    /// RenderAllLights' light types by rendering priority (Add, then Max), the BeforeBlur gradient,
    /// then the BeforeBlur list.
    pub(super) fn encode_pre<'a, E: wgpu::util::RenderEncoder<'a>>(
        &'a self,
        enc: &mut E,
        frame: &'a [wgpu::BindGroup],
        variants: &[u8],
    ) {
        let (Some(env), Some(sky), Some(sky_group)) =
            (&self.env, &self.sky_pipelines, &self.sky_group)
        else {
            return;
        };
        enc.set_bind_group(1, Some(sky_group), &[]);
        env.encode_lines_into(enc, &self.env_pipelines, frame, variants);
        if self.background.as_ref().is_some_and(|b| b.exec == 1) {
            enc.set_bind_group(
                0,
                Some(&frame[frame_variant(Family::Sky.frame_bindings())]),
                &[],
            );
            enc.set_pipeline(&sky.0);
            enc.draw(0..3, 0..1);
        }
        env.encode_into(
            enc,
            &env.prepass_before,
            &self.env_pipelines,
            frame,
            variants,
        );
    }

    pub(super) fn encode_after<'a, E: wgpu::util::RenderEncoder<'a>>(
        &'a self,
        enc: &mut E,
        frame: &'a [wgpu::BindGroup],
        variants: &[u8],
    ) {
        let (Some(env), Some(sky), Some(sky_group)) =
            (&self.env, &self.sky_pipelines, &self.sky_group)
        else {
            return;
        };
        if self.background.as_ref().is_some_and(|b| b.exec == 2) {
            enc.set_bind_group(
                0,
                Some(&frame[frame_variant(Family::Sky.frame_bindings())]),
                &[],
            );
            enc.set_bind_group(1, Some(sky_group), &[]);
            enc.set_pipeline(&sky.0);
            enc.draw(0..3, 0..1);
        }
        env.encode_into(
            enc,
            &env.prepass_after,
            &self.env_pipelines,
            frame,
            variants,
        );
    }

    pub(super) fn encode_soft<'a, E: wgpu::util::RenderEncoder<'a>>(
        &'a self,
        enc: &mut E,
        variants: &[u8],
    ) {
        if let Some(env) = &self.env {
            env.encode_into(
                enc,
                &env.soft_depth,
                &self.env_pipelines,
                &self.frame_groups[GROUP_SOFT_DEPTH],
                variants,
            );
        }
    }

    /// `list`: 0 the main view, 1 the reflection, 2 a side view.
    pub(super) fn draw_segment<'p>(
        &'p self,
        pass: &mut wgpu::RenderPass<'p>,
        list: usize,
        k: usize,
    ) {
        let Some(b) = self.bundles.as_ref().filter(|_| !self.debug_hide_env) else {
            return;
        };
        if let Some(rec) = &b.rec {
            let runs = match list {
                0 => rec.main.get(k),
                1 => rec.mirror.get(k),
                _ => rec.side.as_ref().and_then(|s| s.get(k)),
            };
            if let Some(runs) = runs {
                run_bundles(pass, runs, &self.stencil_ref_pipeline);
            }
            return;
        }
        let (Some(env), Some(sky), Some(sky_group)) =
            (&self.env, &self.sky_pipelines, &self.sky_group)
        else {
            return;
        };
        let (draws, frame, sky_pipeline) = match list {
            0 => (&env.main, &self.frame_groups[SLOT_MAIN], &sky.1),
            1 => (&env.mirror, &self.frame_groups[SLOT_MIRROR], &sky.2),
            _ => (&env.main, &self.frame_groups[GROUP_SIDE], &sky.1),
        };
        let (lo, hi) = MAIN_SEGMENTS[k];
        let sky_quad = match list {
            0 => self.backdrop.is_none() && self.flat_backdrop.is_none(),
            1 => true,
            _ => false,
        };
        if lo == SKY_QUEUE && sky_quad {
            pass.set_bind_group(0, &frame[frame_variant(Family::Sky.frame_bindings())], &[]);
            pass.set_bind_group(1, sky_group, &[]);
            pass.set_pipeline(sky_pipeline);
            pass.draw(0..3, 0..1);
        }
        let a = draws.partition_point(|d| d.queue < lo);
        let e = draws.partition_point(|d| d.queue < hi);
        if e > a {
            env.encode(pass, &draws[a..e], &self.env_pipelines, frame, &b.variants);
        }
    }

    pub(super) fn draw_soft<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>) {
        let Some(b) = self.bundles.as_ref().filter(|_| !self.debug_hide_env) else {
            return;
        };
        match &b.rec {
            Some(rec) => {
                if let Some(soft) = &rec.soft {
                    pass.execute_bundles(std::iter::once(soft));
                }
            }
            None => self.encode_soft(pass, &b.variants),
        }
    }

    pub(super) fn draw_prepass<'p>(
        &'p self,
        pass: &mut wgpu::RenderPass<'p>,
        mirror: bool,
        after: bool,
    ) {
        let Some(b) = self.bundles.as_ref().filter(|_| !self.debug_hide_env) else {
            return;
        };
        match (&b.rec, after) {
            (Some(rec), false) => pass.execute_bundles(std::iter::once(if mirror {
                &rec.mirror_pre
            } else {
                &rec.pre
            })),
            (Some(rec), true) => pass.execute_bundles(std::iter::once(if mirror {
                &rec.mirror_after
            } else {
                &rec.after
            })),
            (None, false) => self.encode_pre(
                pass,
                &self.frame_groups[if mirror {
                    SLOT_MIRROR_PREPASS
                } else {
                    SLOT_PREPASS
                }],
                &b.variants,
            ),
            (None, true) => self.encode_after(
                pass,
                &self.frame_groups[if mirror {
                    SLOT_MIRROR_PREPASS
                } else {
                    SLOT_PREPASS
                }],
                &b.variants,
            ),
        }
    }

    pub fn set_direct_draws(&mut self, device: &wgpu::Device, on: bool) {
        if self.direct_draws != on {
            self.direct_draws = on;
            self.rebuild_bundles(device);
        }
    }

    pub fn direct_draws(&self) -> bool {
        self.direct_draws
    }
}

/// Natively wgpu-core applies the stencil reference only at a pass-level set_pipeline of a
/// stencil-testing pipeline (never a bundle's): a never-drawing one is set before each run, else
/// every bundled stencil test ran against 0. Browsers apply it as WebGPU specifies.
pub(super) fn run_bundles(
    pass: &mut wgpu::RenderPass<'_>,
    runs: &[(u32, wgpu::RenderBundle)],
    carrier: &wgpu::RenderPipeline,
) {
    for (reference, b) in runs {
        pass.set_pipeline(carrier);
        pass.set_stencil_reference(*reference);
        pass.execute_bundles(std::iter::once(b));
    }
}
