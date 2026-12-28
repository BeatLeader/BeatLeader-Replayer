use super::pipelines::{sampler_entry, storage_entry, texture_entry};
use super::*;

/// The groups after the frame's of a TrackMirror draw: the instances (alone, to stay within 16
/// sampled textures), the material, and _ReflectionTex with the blue noise.
pub(super) struct TrackMirrorGroups {
    pub(super) instances: Option<wgpu::BindGroup>,
    material: wgpu::BindGroup,
    live: wgpu::BindGroup,
    black: wgpu::BindGroup,
    white: wgpu::BindGroup,
}

pub(super) struct TrackMirrorLayouts {
    pub(super) instances: wgpu::BindGroupLayout,
    reflection: wgpu::BindGroupLayout,
    white: wgpu::TextureView,
}

impl TrackMirrorLayouts {
    pub(super) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> TrackMirrorLayouts {
        let (instances, reflection) = ObjectRenderer::track_mirror_layout_entries();
        let white = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("TrackMirror _ReflectionTex default"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &[255; 4],
        );
        TrackMirrorLayouts {
            instances: device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("objects instances"),
                entries: &instances,
            }),
            reflection: device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("TrackMirror reflection"),
                entries: &reflection,
            }),
            white: white.create_view(&Default::default()),
        }
    }

    pub(super) fn pipeline_layout(
        &self,
        device: &wgpu::Device,
        frame_layout: &wgpu::BindGroupLayout,
        material_layout: &wgpu::BindGroupLayout,
    ) -> wgpu::PipelineLayout {
        device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("objects TrackMirror"),
            bind_group_layouts: &[
                Some(frame_layout),
                Some(&self.instances),
                Some(material_layout),
                Some(&self.reflection),
            ],
            ..Default::default()
        })
    }
}

impl ObjectRenderer {
    pub fn track_mirror_layout_entries() -> (
        Vec<wgpu::BindGroupLayoutEntry>,
        Vec<wgpu::BindGroupLayoutEntry>,
    ) {
        let d2 = wgpu::TextureViewDimension::D2;
        (
            vec![storage_entry(0)],
            vec![texture_entry(0, d2), sampler_entry(1), texture_entry(2, d2)],
        )
    }

    /// `material`: the environment's group for CustomNotes' TrackMirror; `reflection`: the main
    /// view's resolved reflection.
    pub fn set_track_mirror(
        &mut self,
        device: &wgpu::Device,
        material: wgpu::BindGroup,
        reflection: &wgpu::TextureView,
        black: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
        blue_noise: &wgpu::TextureView,
    ) {
        let l = &self.track_mirror_layouts;
        let group = |view: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("TrackMirror reflection"),
                layout: &l.reflection,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(blue_noise),
                    },
                ],
            })
        };
        let instances = self.track_mirror.take().and_then(|g| g.instances);
        self.track_mirror = Some(TrackMirrorGroups {
            instances,
            material,
            live: group(reflection),
            black: group(black),
            white: group(&l.white),
        });
        if self
            .track_mirror
            .as_ref()
            .is_some_and(|g| g.instances.is_none())
        {
            self.rebuild_instances_group(device);
        }
    }

    /// Whether this frame renders the reflection: else _ReflectionTex is never set (white).
    pub fn set_track_mirror_live(&mut self, live: bool) {
        self.track_mirror_live = live;
    }

    pub(super) fn rebuild_instances_group(&mut self, device: &wgpu::Device) {
        let Some(g) = self.track_mirror.as_mut() else {
            return;
        };
        g.instances = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("objects instances"),
            layout: &self.track_mirror_layouts.instances,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: self.instance_buffer.as_entire_binding(),
            }],
        }));
    }

    /// False: not drawn (no environment yet).
    pub(super) fn bind_track_mirror<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        main: bool,
    ) -> bool {
        let Some(g) = &self.track_mirror else {
            return false;
        };
        let Some(instances) = &g.instances else {
            return false;
        };
        pass.set_bind_group(1, instances, &[]);
        pass.set_bind_group(2, &g.material, &[]);
        let reflection = match (self.track_mirror_live, main) {
            (false, _) => &g.white,
            (true, true) => &g.live,
            // the reflection's own pass and the other views
            (true, false) => &g.black,
        };
        pass.set_bind_group(3, reflection, &[]);
        true
    }
}
