use super::*;

pub(super) fn texture_entry(
    binding: u32,
    dim: wgpu::TextureViewDimension,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: dim,
            multisampled: false,
        },
        count: None,
    }
}

pub(super) fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

pub(super) fn storage_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

pub(super) const MESH_LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
    array_stride: VERTEX_STRIDE as u64,
    step_mode: wgpu::VertexStepMode::Vertex,
    attributes: &[
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x3,
            offset: 0,
            shader_location: 0,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x3,
            offset: 12,
            shader_location: 1,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 24,
            shader_location: 2,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x2,
            offset: 40,
            shader_location: 3,
        },
    ],
};

pub(super) fn blend(
    src: wgpu::BlendFactor,
    dst: wgpu::BlendFactor,
    src_a: wgpu::BlendFactor,
    dst_a: wgpu::BlendFactor,
) -> Option<wgpu::BlendState> {
    Some(wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: src,
            dst_factor: dst,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: src_a,
            dst_factor: dst_a,
            operation: wgpu::BlendOperation::Add,
        },
    })
}

pub(super) fn pipeline_desc(
    kind: Kind,
) -> (
    &'static str,
    &'static [&'static str],
    Option<wgpu::BlendState>,
    bool,
    Option<wgpu::Face>,
    bool,
) {
    use wgpu::BlendFactor as B;
    const NOTE: &str = include_str!("../shaders/objects/note.wgsl");
    const ARROW: &str = include_str!("../shaders/objects/arrow.wgsl");
    const GLOW: &str = include_str!("../shaders/objects/glow.wgsl");
    const OBSTACLE: &str = include_str!("../shaders/objects/obstacle.wgsl");
    const ARC: &str = include_str!("../shaders/objects/arc.wgsl");
    const SABER: &str = include_str!("../shaders/objects/saber.wgsl");
    const BEAT_EFFECT: &str = include_str!("../shaders/objects/beat_effect.wgsl");
    const TRAIL: &str = include_str!("../shaders/objects/trail.wgsl");
    const SHOCKWAVE: &str = include_str!("../shaders/objects/shockwave.wgsl");
    const HEADSET: &str = include_str!("../shaders/objects/headset.wgsl");
    const SABER_GLOW: &str = include_str!("../shaders/objects/saber_glow.wgsl");
    const OUTLINE: &str = include_str!("../shaders/objects/outline.wgsl");
    const SPARKLES: &str = include_str!("../shaders/objects/cut_sparkles.wgsl");
    let back = Some(wgpu::Face::Back);
    // Blend One Zero, Zero Zero (Handle.mat, NoteArrowHD, the LW notes and arrows) is
    // destination-independent: drawn without the blend unit, alpha 0 written by the program
    // (repeatable on D3D12 MSAA)
    match kind {
        Kind::SaberEdges => (SABER, &["SABER_EDGES"], None, true, back, true),
        Kind::SaberBlade => (SABER, &["SABER_BLADE"], None, true, back, true),
        Kind::SaberHandle => (SABER, &["SABER_HANDLE"], None, true, back, true),
        Kind::WallFrame => (OBSTACLE, &["WALL_FRAME"], None, true, back, true),
        // Custom/CutoutShadowCaster's ShadowCaster pass: Cull Off, ZWrite On
        Kind::WallDepth => (
            OBSTACLE,
            &["WALL_CORE", "WALL_DEPTH"],
            None,
            true,
            None,
            true,
        ),
        Kind::Arrow => (ARROW, &[], None, true, back, true),
        Kind::NoteCube => (NOTE, &[], None, true, back, true),
        Kind::Bomb | Kind::BombDebrisPS => (NOTE, &["NOTE_BOMB"], None, true, back, true),
        Kind::Debris => (NOTE, &["NOTE_DEBRIS"], None, true, None, true),
        Kind::NoteOutline => (OUTLINE, &[], None, true, Some(wgpu::Face::Front), true),
        Kind::SaberTrail => (
            TRAIL,
            &[],
            blend(B::One, B::One, B::Zero, B::One),
            false,
            None,
            false,
        ),
        Kind::CircleGlow => (
            GLOW,
            &["CIRCLE_GLOW"],
            blend(B::One, B::OneMinusSrcAlpha, B::Zero, B::One),
            false,
            None,
            true,
        ),
        Kind::BeatEffectSprite => (
            BEAT_EFFECT,
            &[],
            blend(B::One, B::One, B::Zero, B::One),
            false,
            None,
            true,
        ),
        Kind::WallCoreGrab => (
            OBSTACLE,
            &["WALL_CORE", "WALL_CORE_GRAB"],
            None,
            true,
            None,
            true,
        ),
        // without a grab texture: dst · _TintColor (alpha dst.a · _TintColor.a · 0.75), then +
        // _AddColor with ZWrite
        Kind::WallCoreMul => (
            OBSTACLE,
            &["WALL_CORE", "WALL_CORE_MUL"],
            blend(B::Zero, B::Src, B::Zero, B::SrcAlpha),
            false,
            back,
            true,
        ),
        Kind::WallCoreAdd => (
            OBSTACLE,
            &["WALL_CORE", "WALL_CORE_ADD"],
            blend(B::One, B::One, B::Zero, B::One),
            true,
            back,
            true,
        ),
        // alpha Zero Zero: the LW core clears the bloom mask behind it
        Kind::WallCoreLW => (
            OBSTACLE,
            &["WALL_CORE", "WALL_CORE_LW"],
            blend(B::SrcAlpha, B::OneMinusSrcAlpha, B::Zero, B::Zero),
            false,
            back,
            true,
        ),
        Kind::Shockwave => (SHOCKWAVE, &[], None, false, back, false),
        Kind::ArrowGlow => (
            GLOW,
            &["ARROW_GLOW"],
            blend(B::One, B::One, B::Zero, B::One),
            false,
            None,
            true,
        ),
        Kind::Arc => (
            ARC,
            &[],
            blend(B::One, B::One, B::Zero, B::One),
            false,
            None,
            false,
        ),
        Kind::WallFakeGlow => (
            OBSTACLE,
            &["WALL_FAKE_GLOW"],
            blend(B::One, B::One, B::Zero, B::One),
            false,
            None,
            true,
        ),
        // three.js NormalBlending, the bloom mask scaled by 1 - opacity; ZWrite only when opaque
        Kind::HeadsetOpaque => (
            HEADSET,
            &[],
            blend(
                B::SrcAlpha,
                B::OneMinusSrcAlpha,
                B::Zero,
                B::OneMinusSrcAlpha,
            ),
            true,
            None,
            false,
        ),
        Kind::HeadsetBlend => (
            HEADSET,
            &[],
            blend(
                B::SrcAlpha,
                B::OneMinusSrcAlpha,
                B::Zero,
                B::OneMinusSrcAlpha,
            ),
            false,
            None,
            false,
        ),
        Kind::NoteCubeLW => (NOTE, &["NOTE_LW"], None, true, back, true),
        Kind::BombLW => (NOTE, &["NOTE_BOMB", "NOTE_LW"], None, true, back, true),
        Kind::ArrowLW => (ARROW, &["ARROW_LW"], None, true, back, true),
        Kind::SaberEdgesLW => (
            SABER,
            &["SABER_EDGES", "SABER_EDGES_LW"],
            None,
            true,
            back,
            true,
        ),
        Kind::SaberBladeOff => (
            SABER,
            &["SABER_BLADE", "SABER_BLADE_NO_MAIN_EFFECT"],
            None,
            true,
            back,
            true,
        ),
        Kind::SaberTrailLW => (
            TRAIL,
            &[],
            blend(B::One, B::One, B::Zero, B::One),
            false,
            None,
            false,
        ),
        Kind::SaberFakeGlow => (
            SABER_GLOW,
            &[],
            blend(B::One, B::One, B::Zero, B::One),
            true,
            back,
            false,
        ),
        // Cull Back never meets a billboard's back
        Kind::NoteSparkles | Kind::BombSparkles => (
            SPARKLES,
            &[],
            blend(B::SrcAlpha, B::One, B::Zero, B::One),
            false,
            None,
            false,
        ),
    }
}

/// SlashTrailLW's stencil (Greater, Replace, ref 200): each pixel takes the trails once per frame.
pub(super) const SLASH_TRAIL_LW_STENCIL_REF: u32 = 200;

pub(super) fn trail_lw_stencil() -> wgpu::StencilState {
    let face = wgpu::StencilFaceState {
        compare: wgpu::CompareFunction::Greater,
        fail_op: wgpu::StencilOperation::Keep,
        depth_fail_op: wgpu::StencilOperation::Keep,
        pass_op: wgpu::StencilOperation::Replace,
    };
    wgpu::StencilState {
        front: face,
        back: face,
        read_mask: 0xff,
        write_mask: 0xff,
    }
}

pub(super) type ClassicDesc = (
    &'static str,
    &'static [&'static str],
    Option<wgpu::BlendState>,
    bool,
    Option<wgpu::Face>,
);

/// The JS player's notes and walls: Some(None) for a kind it doesn't draw, None for a kind that
/// stays the game's.
pub(super) fn classic_desc(kind: Kind) -> Option<Option<ClassicDesc>> {
    use wgpu::BlendFactor as B;
    const NOTE: &str = include_str!("../shaders/objects/classic_note.wgsl");
    const WALL: &str = include_str!("../shaders/objects/classic_wall.wgsl");
    Some(match kind {
        Kind::NoteCube | Kind::NoteCubeLW => Some((NOTE, &[], None, true, Some(wgpu::Face::Back))),
        Kind::Debris => Some((NOTE, &["NOTE_DEBRIS"], None, true, None)),
        // NormalBlending, the frame alpha (bloom mask) kept, no depth write, double-sided
        Kind::WallCoreGrab | Kind::WallCoreAdd | Kind::WallCoreLW => Some((
            WALL,
            &[],
            blend(B::SrcAlpha, B::OneMinusSrcAlpha, B::Zero, B::One),
            false,
            None,
        )),
        Kind::WallFrame | Kind::WallCoreMul | Kind::WallFakeGlow | Kind::ArrowGlow => None,
        _ => return None,
    })
}

pub(super) fn shader_code(
    src: &str,
    defines: &[&str],
) -> Result<String, crate::preprocess::PreprocessError> {
    let set: BTreeSet<String> = defines.iter().map(|d| d.to_string()).collect();
    crate::preprocess::preprocess(
        &format!("{}\n{src}", include_str!("../shaders/objects/common.wgsl")),
        &set,
    )
}

pub(super) fn shader_module(
    device: &wgpu::Device,
    kind: Kind,
    src: &str,
    defines: &[&str],
    classic: bool,
) -> wgpu::ShaderModule {
    let style = if classic { " classic" } else { "" };
    let code =
        shader_code(src, defines).unwrap_or_else(|e| panic!("objects{style} shader {kind:?}: {e}"));
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(&format!("objects{style} {kind:?}")),
        source: wgpu::ShaderSource::Wgsl(code.into()),
    })
}

pub(super) struct PipelineSource {
    pub(super) modules: HashMap<(usize, Vec<&'static str>), wgpu::ShaderModule>,
    pub(super) pipeline_layout: wgpu::PipelineLayout,
    pub(super) grab_pipeline_layout: wgpu::PipelineLayout,
    pub(super) color_format: wgpu::TextureFormat,
    pub(super) depth_format: wgpu::TextureFormat,
    pub(super) samples: u32,
    pub(super) soft_depth_format: wgpu::TextureFormat,
}

pub(super) type KindPipelines = HashMap<Kind, wgpu::RenderPipeline>;

impl PipelineSource {
    /// The camera's (Cw fronts), the reflection's (GL.invertCulling: Ccw fronts) or the soft-depth
    /// pass's.
    pub(super) fn make(
        &self,
        device: &wgpu::Device,
        kind: Kind,
        front_face: wgpu::FrontFace,
        soft: bool,
    ) -> wgpu::RenderPipeline {
        let (src, defines, blend, depth_write, cull, mesh) = pipeline_desc(kind);
        let module = &self.modules[&(src.as_ptr() as usize, defines.to_vec())];
        let buffers: &[Option<wgpu::VertexBufferLayout>] =
            if mesh { &[Some(MESH_LAYOUT)] } else { &[] };
        let targets = [Some(wgpu::ColorTargetState {
            format: self.color_format,
            blend,
            write_mask: wgpu::ColorWrites::ALL,
        })];
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            // async priming finds a descriptor again by its label, hence the sample count in it
            label: Some(&format!(
                "objects {kind:?}{} x{}",
                if soft {
                    " soft depth"
                } else if front_face == wgpu::FrontFace::Ccw {
                    " mirror"
                } else {
                    ""
                },
                if soft { 1 } else { self.samples }
            )),
            layout: Some(if grabs(kind) {
                &self.grab_pipeline_layout
            } else {
                &self.pipeline_layout
            }),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers,
            },
            primitive: wgpu::PrimitiveState {
                front_face,
                cull_mode: cull,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: if soft {
                    self.soft_depth_format
                } else {
                    self.depth_format
                },
                depth_write_enabled: Some(depth_write || soft),
                // ZTest LEqual on a reversed-Z target
                depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                stencil: if kind == Kind::SaberTrailLW
                    && !soft
                    && self.depth_format.has_stencil_aspect()
                {
                    trail_lw_stencil()
                } else {
                    wgpu::StencilState::default()
                },
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: if soft { 1 } else { self.samples },
                ..Default::default()
            },
            // soft depth: an empty fs_none (Safari rejects a missing fragment stage in render
            // bundles)
            fragment: Some(if !soft {
                wgpu::FragmentState {
                    module,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &targets,
                }
            } else {
                wgpu::FragmentState {
                    module,
                    entry_point: Some(if kind == Kind::WallDepth {
                        "fs_depth"
                    } else {
                        "fs_none"
                    }),
                    compilation_options: Default::default(),
                    targets: &[],
                }
            }),
            multiview_mask: None,
            cache: None,
        })
    }

    pub(super) fn classic_pipelines(
        &mut self,
        device: &wgpu::Device,
    ) -> HashMap<Kind, Option<wgpu::RenderPipeline>> {
        let mut made: HashMap<(usize, Vec<&'static str>), wgpu::RenderPipeline> = HashMap::new();
        let mut out = HashMap::new();
        for kind in ALL_KINDS {
            let Some(desc) = classic_desc(kind) else {
                continue;
            };
            let Some((src, defines, blend, depth_write, cull)) = desc else {
                out.insert(kind, None);
                continue;
            };
            let key = (src.as_ptr() as usize, defines.to_vec());
            if !made.contains_key(&key) {
                let module = self
                    .modules
                    .entry(key.clone())
                    .or_insert_with(|| shader_module(device, kind, src, defines, true));
                let targets = [Some(wgpu::ColorTargetState {
                    format: self.color_format,
                    blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })];
                let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(&format!("objects classic {kind:?} x{}", self.samples)),
                    layout: Some(&self.pipeline_layout),
                    vertex: wgpu::VertexState {
                        module,
                        entry_point: Some("vs_main"),
                        compilation_options: Default::default(),
                        buffers: &[Some(MESH_LAYOUT)],
                    },
                    primitive: wgpu::PrimitiveState {
                        front_face: wgpu::FrontFace::Cw,
                        cull_mode: cull,
                        ..Default::default()
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: self.depth_format,
                        depth_write_enabled: Some(depth_write),
                        depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                        stencil: wgpu::StencilState::default(),
                        bias: Default::default(),
                    }),
                    multisample: wgpu::MultisampleState {
                        count: self.samples,
                        ..Default::default()
                    },
                    fragment: Some(wgpu::FragmentState {
                        module,
                        entry_point: Some("fs_main"),
                        compilation_options: Default::default(),
                        targets: &targets,
                    }),
                    multiview_mask: None,
                    cache: None,
                });
                made.insert(key.clone(), pipeline);
            }
            out.insert(kind, Some(made[&key].clone()));
        }
        out
    }

    pub(super) fn wireframe_wall_pipeline(
        &mut self,
        device: &wgpu::Device,
    ) -> Option<wgpu::RenderPipeline> {
        self.classic_pipelines(device)
            .remove(&Kind::WallCoreGrab)
            .flatten()
    }

    pub(super) fn ghost_note_pipelines(
        &mut self,
        device: &wgpu::Device,
    ) -> [wgpu::RenderPipeline; 3] {
        use wgpu::BlendFactor as B;
        const NOTE: &str = include_str!("../shaders/objects/note.wgsl");
        const ARROW: &str = include_str!("../shaders/objects/arrow.wgsl");
        let alpha_blend = blend(B::SrcAlpha, B::OneMinusSrcAlpha, B::Zero, B::One);
        let specs: [(Kind, &'static str, &'static [&'static str]); 3] = [
            (Kind::NoteCube, NOTE, &["NOTE_GHOST"]),
            (Kind::Bomb, NOTE, &["NOTE_BOMB", "NOTE_GHOST"]),
            (Kind::Arrow, ARROW, &["ARROW_GHOST"]),
        ];
        specs.map(|(kind, src, defines)| {
            let key = (src.as_ptr() as usize, defines.to_vec());
            let module = self
                .modules
                .entry(key)
                .or_insert_with(|| shader_module(device, kind, src, defines, false));
            let targets = [Some(wgpu::ColorTargetState {
                format: self.color_format,
                blend: alpha_blend,
                write_mask: wgpu::ColorWrites::ALL,
            })];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(&format!("objects ghost {kind:?} x{}", self.samples)),
                layout: Some(&self.pipeline_layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(MESH_LAYOUT)],
                },
                primitive: wgpu::PrimitiveState {
                    front_face: wgpu::FrontFace::Cw,
                    cull_mode: Some(wgpu::Face::Back),
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: self.depth_format,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: self.samples,
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &targets,
                }),
                multiview_mask: None,
                cache: None,
            })
        })
    }

    pub(super) fn pipelines(
        &self,
        device: &wgpu::Device,
    ) -> (KindPipelines, KindPipelines, KindPipelines) {
        let mut pipelines = HashMap::new();
        let mut mirror_pipelines = HashMap::new();
        let mut soft_pipelines = HashMap::new();
        let mut jobs = Vec::new();
        for kind in ALL_KINDS {
            jobs.push((kind, 0u8));
            // the cull-less kinds draw the reflection with their own pipeline
            if mirrored(kind) && pipeline_desc(kind).4.is_some() {
                jobs.push((kind, 1));
            }
            if SOFT_CASTERS.contains(&kind) {
                jobs.push((kind, 2));
            }
        }
        let made = crate::post::par_map(&jobs, |&(kind, which)| {
            self.make(
                device,
                kind,
                if which == 1 {
                    wgpu::FrontFace::Ccw
                } else {
                    wgpu::FrontFace::Cw
                },
                which == 2,
            )
        });
        for ((kind, which), p) in jobs.into_iter().zip(made) {
            match which {
                0 => pipelines.insert(kind, p),
                1 => mirror_pipelines.insert(kind, p),
                _ => soft_pipelines.insert(kind, p),
            };
        }
        (pipelines, mirror_pipelines, soft_pipelines)
    }
}

impl ObjectRenderer {
    pub fn recreate_pipelines(&mut self, device: &wgpu::Device) {
        let (pipelines, mirror_pipelines, soft_pipelines) = self.pipeline_source.pipelines(device);
        self.pipelines = pipelines;
        self.mirror_pipelines = mirror_pipelines;
        self.soft_pipelines = soft_pipelines;
    }

    pub fn set_samples(&mut self, device: &wgpu::Device, samples: u32) {
        if self.pipeline_source.samples == samples {
            return;
        }
        self.pipeline_source.samples = samples;
        self.recreate_pipelines(device);
        if self.classic.is_some() {
            self.classic = Some(self.pipeline_source.classic_pipelines(device));
        }
        if self.wireframe_wall.is_some() {
            self.wireframe_wall = self.pipeline_source.wireframe_wall_pipeline(device);
        }
        if self.ghost_wall_pipeline.is_some() {
            self.ghost_wall_pipeline = self.pipeline_source.wireframe_wall_pipeline(device);
        }
        if self.ghost_note_pipelines.is_some() {
            self.ghost_note_pipelines = Some(self.pipeline_source.ghost_note_pipelines(device));
        }
    }

    pub fn set_classic(&mut self, device: &wgpu::Device, on: bool) {
        self.classic = if on {
            Some(self.pipeline_source.classic_pipelines(device))
        } else {
            None
        };
    }

    pub fn set_wireframe_walls(&mut self, device: &wgpu::Device, on: bool) {
        self.wireframe_wall = if on {
            self.pipeline_source.wireframe_wall_pipeline(device)
        } else {
            None
        };
    }

    pub fn wireframe_walls(&self) -> bool {
        self.wireframe_wall.is_some()
    }

    /// For async priming to capture their descriptors.
    pub fn prime_classic(&mut self, device: &wgpu::Device) {
        let _ = self.pipeline_source.classic_pipelines(device);
    }

    pub fn classic(&self) -> bool {
        self.classic.is_some()
    }

    pub fn layout_entries() -> (
        Vec<wgpu::BindGroupLayoutEntry>,
        Vec<wgpu::BindGroupLayoutEntry>,
    ) {
        let mut entries = vec![storage_entry(0), storage_entry(1)];
        for (k, _) in TEXTURE_NAMES.iter().enumerate() {
            let dim = match k {
                0 => wgpu::TextureViewDimension::Cube,
                1 => wgpu::TextureViewDimension::D3,
                _ => wgpu::TextureViewDimension::D2,
            };
            let (tb, sb) = texture_bindings(k);
            entries.push(texture_entry(tb, dim));
            entries.push(sampler_entry(sb));
        }
        entries.push(storage_entry(20));
        entries.push(texture_entry(21, wgpu::TextureViewDimension::D2));
        entries.push(sampler_entry(22));
        entries.push(storage_entry(HEADSET_BINDING));
        // _GrabTexture1
        let grab = vec![
            texture_entry(0, wgpu::TextureViewDimension::D2),
            sampler_entry(1),
        ];
        (entries, grab)
    }
}
