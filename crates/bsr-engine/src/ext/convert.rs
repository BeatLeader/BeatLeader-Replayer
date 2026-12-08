use super::*;

pub(super) fn texture_format(f: ext::TextureFormat) -> wgpu::TextureFormat {
    use ext::TextureFormat as F;
    use wgpu::TextureFormat as W;
    match f {
        F::R8Unorm => W::R8Unorm,
        F::Rg8Unorm => W::Rg8Unorm,
        F::Rgba8Unorm => W::Rgba8Unorm,
        F::Rgba8UnormSrgb => W::Rgba8UnormSrgb,
        F::R16Float => W::R16Float,
        F::Rg16Float => W::Rg16Float,
        F::Rgba16Float => W::Rgba16Float,
        F::R32Float => W::R32Float,
        F::Rg32Float => W::Rg32Float,
        F::Rgba32Float => W::Rgba32Float,
        F::R32Uint => W::R32Uint,
        F::Rg32Uint => W::Rg32Uint,
        F::Rgba32Uint => W::Rgba32Uint,
        F::Rg11b10Ufloat => W::Rg11b10Ufloat,
    }
}

pub(super) fn view_dimension(d: ext::TextureDim) -> wgpu::TextureViewDimension {
    match d {
        ext::TextureDim::D2 => wgpu::TextureViewDimension::D2,
        ext::TextureDim::D2Array => wgpu::TextureViewDimension::D2Array,
        ext::TextureDim::Cube => wgpu::TextureViewDimension::Cube,
        ext::TextureDim::CubeArray => wgpu::TextureViewDimension::CubeArray,
        ext::TextureDim::D3 => wgpu::TextureViewDimension::D3,
    }
}

pub(super) fn texture_usage(u: u8) -> wgpu::TextureUsages {
    let mut out = wgpu::TextureUsages::COPY_DST;
    if u & ext::texture_usage::SAMPLED != 0 {
        out |= wgpu::TextureUsages::TEXTURE_BINDING;
    }
    if u & ext::texture_usage::RENDER != 0 {
        out |= wgpu::TextureUsages::RENDER_ATTACHMENT;
    }
    if u & ext::texture_usage::STORAGE != 0 {
        out |= wgpu::TextureUsages::STORAGE_BINDING;
    }
    if u & ext::texture_usage::COPY_SRC != 0 {
        out |= wgpu::TextureUsages::COPY_SRC;
    }
    out
}

pub(super) fn buffer_usage(u: u8) -> wgpu::BufferUsages {
    use ext::buffer_usage as B;
    let mut out = wgpu::BufferUsages::COPY_DST;
    for (bit, usage) in [
        (B::VERTEX, wgpu::BufferUsages::VERTEX),
        (B::INDEX, wgpu::BufferUsages::INDEX),
        (B::UNIFORM, wgpu::BufferUsages::UNIFORM),
        (B::STORAGE, wgpu::BufferUsages::STORAGE),
        (B::INDIRECT, wgpu::BufferUsages::INDIRECT),
        (B::COPY_SRC, wgpu::BufferUsages::COPY_SRC),
    ] {
        if u & bit != 0 {
            out |= usage;
        }
    }
    out
}

pub(super) fn stages(v: u8) -> wgpu::ShaderStages {
    let mut out = wgpu::ShaderStages::NONE;
    if v & ext::stage::VERTEX != 0 {
        out |= wgpu::ShaderStages::VERTEX;
    }
    if v & ext::stage::FRAGMENT != 0 {
        out |= wgpu::ShaderStages::FRAGMENT;
    }
    if v & ext::stage::COMPUTE != 0 {
        out |= wgpu::ShaderStages::COMPUTE;
    }
    out
}

pub(super) fn layout_entry(e: &ext::LayoutEntry) -> wgpu::BindGroupLayoutEntry {
    let ty = match e.ty {
        ext::BindingType::Uniform => wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        ext::BindingType::Storage { read_only } => wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        ext::BindingType::Texture {
            sample,
            dim,
            multisampled,
        } => wgpu::BindingType::Texture {
            sample_type: match sample {
                ext::SampleType::Float => wgpu::TextureSampleType::Float { filterable: true },
                ext::SampleType::UnfilterableFloat => {
                    wgpu::TextureSampleType::Float { filterable: false }
                }
                ext::SampleType::Depth => wgpu::TextureSampleType::Depth,
                ext::SampleType::Sint => wgpu::TextureSampleType::Sint,
                ext::SampleType::Uint => wgpu::TextureSampleType::Uint,
            },
            view_dimension: view_dimension(dim),
            multisampled,
        },
        ext::BindingType::StorageTexture {
            format,
            access,
            dim,
        } => wgpu::BindingType::StorageTexture {
            access: match access {
                ext::StorageAccess::WriteOnly => wgpu::StorageTextureAccess::WriteOnly,
                ext::StorageAccess::ReadOnly => wgpu::StorageTextureAccess::ReadOnly,
                ext::StorageAccess::ReadWrite => wgpu::StorageTextureAccess::ReadWrite,
            },
            format: texture_format(format),
            view_dimension: view_dimension(dim),
        },
        ext::BindingType::Sampler(k) => wgpu::BindingType::Sampler(match k {
            ext::SamplerKind::Filtering => wgpu::SamplerBindingType::Filtering,
            ext::SamplerKind::NonFiltering => wgpu::SamplerBindingType::NonFiltering,
            ext::SamplerKind::Comparison => wgpu::SamplerBindingType::Comparison,
        }),
    };
    wgpu::BindGroupLayoutEntry {
        binding: e.binding,
        visibility: stages(e.visibility),
        ty,
        count: None,
    }
}

pub(super) fn address_mode(a: ext::AddressMode) -> wgpu::AddressMode {
    match a {
        ext::AddressMode::ClampToEdge => wgpu::AddressMode::ClampToEdge,
        ext::AddressMode::Repeat => wgpu::AddressMode::Repeat,
        ext::AddressMode::MirrorRepeat => wgpu::AddressMode::MirrorRepeat,
    }
}

pub(super) fn filter_mode(f: ext::FilterMode) -> wgpu::FilterMode {
    match f {
        ext::FilterMode::Nearest => wgpu::FilterMode::Nearest,
        ext::FilterMode::Linear => wgpu::FilterMode::Linear,
    }
}

pub(super) fn mipmap_filter_mode(f: ext::FilterMode) -> wgpu::MipmapFilterMode {
    match f {
        ext::FilterMode::Nearest => wgpu::MipmapFilterMode::Nearest,
        ext::FilterMode::Linear => wgpu::MipmapFilterMode::Linear,
    }
}

pub(super) fn compare(c: ext::Compare) -> wgpu::CompareFunction {
    use ext::Compare as C;
    use wgpu::CompareFunction as W;
    match c {
        C::Never => W::Never,
        C::Less => W::Less,
        C::Equal => W::Equal,
        C::LessEqual => W::LessEqual,
        C::Greater => W::Greater,
        C::NotEqual => W::NotEqual,
        C::GreaterEqual => W::GreaterEqual,
        C::Always => W::Always,
    }
}

pub(super) fn vertex_format(f: ext::VertexFormat) -> wgpu::VertexFormat {
    use ext::VertexFormat as F;
    use wgpu::VertexFormat as W;
    match f {
        F::Float32 => W::Float32,
        F::Float32x2 => W::Float32x2,
        F::Float32x3 => W::Float32x3,
        F::Float32x4 => W::Float32x4,
        F::Uint32 => W::Uint32,
        F::Uint32x2 => W::Uint32x2,
        F::Uint32x3 => W::Uint32x3,
        F::Uint32x4 => W::Uint32x4,
        F::Sint32 => W::Sint32,
        F::Sint32x2 => W::Sint32x2,
        F::Sint32x3 => W::Sint32x3,
        F::Sint32x4 => W::Sint32x4,
        F::Unorm8x4 => W::Unorm8x4,
        F::Uint8x4 => W::Uint8x4,
        F::Float16x2 => W::Float16x2,
        F::Float16x4 => W::Float16x4,
        F::Uint16x2 => W::Uint16x2,
        F::Uint16x4 => W::Uint16x4,
        F::Unorm16x2 => W::Unorm16x2,
        F::Unorm16x4 => W::Unorm16x4,
    }
}

pub(super) fn topology(t: ext::Topology) -> wgpu::PrimitiveTopology {
    match t {
        ext::Topology::TriangleList => wgpu::PrimitiveTopology::TriangleList,
        ext::Topology::TriangleStrip => wgpu::PrimitiveTopology::TriangleStrip,
        ext::Topology::LineList => wgpu::PrimitiveTopology::LineList,
        ext::Topology::LineStrip => wgpu::PrimitiveTopology::LineStrip,
        ext::Topology::PointList => wgpu::PrimitiveTopology::PointList,
    }
}

pub(super) fn index_format(f: ext::IndexFormat) -> wgpu::IndexFormat {
    match f {
        ext::IndexFormat::Uint16 => wgpu::IndexFormat::Uint16,
        ext::IndexFormat::Uint32 => wgpu::IndexFormat::Uint32,
    }
}

pub(super) fn blend_state(b: ext::Blend) -> wgpu::BlendState {
    let factor = |f: ext::BlendFactor| {
        use ext::BlendFactor as F;
        use wgpu::BlendFactor as W;
        match f {
            F::Zero => W::Zero,
            F::One => W::One,
            F::Src => W::Src,
            F::OneMinusSrc => W::OneMinusSrc,
            F::SrcAlpha => W::SrcAlpha,
            F::OneMinusSrcAlpha => W::OneMinusSrcAlpha,
            F::Dst => W::Dst,
            F::OneMinusDst => W::OneMinusDst,
            F::DstAlpha => W::DstAlpha,
            F::OneMinusDstAlpha => W::OneMinusDstAlpha,
            F::SrcAlphaSaturated => W::SrcAlphaSaturated,
        }
    };
    let component = |c: ext::BlendComponent| wgpu::BlendComponent {
        src_factor: factor(c.src),
        dst_factor: factor(c.dst),
        operation: match c.op {
            ext::BlendOp::Add => wgpu::BlendOperation::Add,
            ext::BlendOp::Subtract => wgpu::BlendOperation::Subtract,
            ext::BlendOp::ReverseSubtract => wgpu::BlendOperation::ReverseSubtract,
            ext::BlendOp::Min => wgpu::BlendOperation::Min,
            ext::BlendOp::Max => wgpu::BlendOperation::Max,
        },
    };
    wgpu::BlendState {
        color: component(b.color),
        alpha: component(b.alpha),
    }
}
