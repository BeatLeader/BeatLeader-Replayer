use crate::wire::{Reader, Wire};
use crate::{Error, Result};

wire_enum!(
    /// The id namespaces.
    Kind { Shader = 0, Layout = 1, RenderPipeline = 2, ComputePipeline = 3, Buffer = 4, Texture = 5, View = 6, Sampler = 7, BindGroup = 8 }
);

wire_enum!(
    TextureFormat {
        R8Unorm = 0, Rg8Unorm = 1, Rgba8Unorm = 2, Rgba8UnormSrgb = 3, R16Float = 4, Rg16Float = 5, Rgba16Float = 6,
        R32Float = 7, Rg32Float = 8, Rgba32Float = 9, R32Uint = 10, Rg32Uint = 11, Rgba32Uint = 12, Rg11b10Ufloat = 13,
    }
);

impl TextureFormat {
    pub fn texel_size(self) -> u32 {
        use TextureFormat::*;
        match self {
            R8Unorm => 1,
            Rg8Unorm | R16Float => 2,
            Rgba8Unorm | Rgba8UnormSrgb | Rg16Float | R32Float | R32Uint | Rg11b10Ufloat => 4,
            Rgba16Float | Rg32Float | Rg32Uint => 8,
            Rgba32Float | Rgba32Uint => 16,
        }
    }
}

wire_enum!(TextureDim { D2 = 0, D2Array = 1, Cube = 2, CubeArray = 3, D3 = 4 });

/// COPY_DST always.
pub mod texture_usage {
    pub const SAMPLED: u8 = 1;
    pub const RENDER: u8 = 2;
    pub const STORAGE: u8 = 4;
    pub const COPY_SRC: u8 = 8;
}

/// COPY_DST always.
pub mod buffer_usage {
    pub const VERTEX: u8 = 1;
    pub const INDEX: u8 = 2;
    pub const UNIFORM: u8 = 4;
    pub const STORAGE: u8 = 8;
    pub const INDIRECT: u8 = 16;
    pub const COPY_SRC: u8 = 32;
}

pub mod stage {
    pub const VERTEX: u8 = 1;
    pub const FRAGMENT: u8 = 2;
    pub const COMPUTE: u8 = 4;
}

wire_enum!(SampleType { Float = 0, UnfilterableFloat = 1, Depth = 2, Sint = 3, Uint = 4 });
wire_enum!(StorageAccess { WriteOnly = 0, ReadOnly = 1, ReadWrite = 2 });
wire_enum!(SamplerKind { Filtering = 0, NonFiltering = 1, Comparison = 2 });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingType {
    Uniform,
    Storage {
        read_only: bool,
    },
    Texture {
        sample: SampleType,
        dim: TextureDim,
        multisampled: bool,
    },
    StorageTexture {
        format: TextureFormat,
        access: StorageAccess,
        dim: TextureDim,
    },
    Sampler(SamplerKind),
}

impl<'a> Wire<'a> for BindingType {
    fn put(&self, out: &mut Vec<u8>) {
        match self {
            BindingType::Uniform => out.push(0),
            BindingType::Storage { read_only } => {
                out.push(1);
                read_only.put(out);
            }
            BindingType::Texture {
                sample,
                dim,
                multisampled,
            } => {
                out.push(2);
                sample.put(out);
                dim.put(out);
                multisampled.put(out);
            }
            BindingType::StorageTexture {
                format,
                access,
                dim,
            } => {
                out.push(3);
                format.put(out);
                access.put(out);
                dim.put(out);
            }
            BindingType::Sampler(k) => {
                out.push(4);
                k.put(out);
            }
        }
    }
    fn get(r: &mut Reader<'a>) -> Result<Self> {
        Ok(match u8::get(r)? {
            0 => BindingType::Uniform,
            1 => BindingType::Storage {
                read_only: Wire::get(r)?,
            },
            2 => BindingType::Texture {
                sample: Wire::get(r)?,
                dim: Wire::get(r)?,
                multisampled: Wire::get(r)?,
            },
            3 => BindingType::StorageTexture {
                format: Wire::get(r)?,
                access: Wire::get(r)?,
                dim: Wire::get(r)?,
            },
            4 => BindingType::Sampler(Wire::get(r)?),
            _ => return Err(Error("bad BindingType")),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutEntry {
    pub binding: u32,
    /// [`stage`] bits
    pub visibility: u8,
    pub ty: BindingType,
}
wire_struct!(LayoutEntry {
    binding,
    visibility,
    ty
});

wire_enum!(AddressMode { ClampToEdge = 0, Repeat = 1, MirrorRepeat = 2 });
wire_enum!(FilterMode { Nearest = 0, Linear = 1 });
wire_enum!(Compare { Never = 0, Less = 1, Equal = 2, LessEqual = 3, Greater = 4, NotEqual = 5, GreaterEqual = 6, Always = 7 });

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SamplerDesc {
    pub address: [AddressMode; 3],
    pub mag: FilterMode,
    pub min: FilterMode,
    pub mip: FilterMode,
    pub lod_min: f32,
    pub lod_max: f32,
    pub compare: Option<Compare>,
    /// 1 = off
    pub anisotropy: u16,
}
wire_struct!(SamplerDesc {
    address,
    mag,
    min,
    mip,
    lod_min,
    lod_max,
    compare,
    anisotropy
});

wire_enum!(VertexFormat {
    Float32 = 0, Float32x2 = 1, Float32x3 = 2, Float32x4 = 3, Uint32 = 4, Uint32x2 = 5, Uint32x3 = 6, Uint32x4 = 7,
    Sint32 = 8, Sint32x2 = 9, Sint32x3 = 10, Sint32x4 = 11, Unorm8x4 = 12, Uint8x4 = 13, Float16x2 = 14, Float16x4 = 15,
    Uint16x2 = 16, Uint16x4 = 17, Unorm16x2 = 18, Unorm16x4 = 19,
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VertexAttribute {
    pub format: VertexFormat,
    pub offset: u64,
    pub location: u32,
}
wire_struct!(VertexAttribute {
    format,
    offset,
    location
});

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VertexBufferLayout {
    pub stride: u64,
    pub instance: bool,
    pub attributes: Vec<VertexAttribute>,
}
wire_struct!(VertexBufferLayout {
    stride,
    instance,
    attributes
});

wire_enum!(Topology { TriangleList = 0, TriangleStrip = 1, LineList = 2, LineStrip = 3, PointList = 4 });
wire_enum!(Cull { None = 0, Front = 1, Back = 2 });
wire_enum!(BlendFactor {
    Zero = 0, One = 1, Src = 2, OneMinusSrc = 3, SrcAlpha = 4, OneMinusSrcAlpha = 5, Dst = 6, OneMinusDst = 7,
    DstAlpha = 8, OneMinusDstAlpha = 9, SrcAlphaSaturated = 10,
});
wire_enum!(BlendOp { Add = 0, Subtract = 1, ReverseSubtract = 2, Min = 3, Max = 4 });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlendComponent {
    pub src: BlendFactor,
    pub dst: BlendFactor,
    pub op: BlendOp,
}
wire_struct!(BlendComponent { src, dst, op });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blend {
    pub color: BlendComponent,
    pub alpha: BlendComponent,
}
wire_struct!(Blend { color, alpha });

pub mod write {
    pub const R: u8 = 1;
    pub const G: u8 = 2;
    pub const B: u8 = 4;
    pub const A: u8 = 8;
    pub const RGB: u8 = 7;
    pub const ALL: u8 = 15;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DepthState {
    pub write: bool,
    /// Reversed-Z: nearer is greater.
    pub compare: Compare,
}
wire_struct!(DepthState { write, compare });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// The viewer's scene passes: their color format, samples and depth.
    Scene,
    /// A module texture, one sample, no depth.
    Offscreen(TextureFormat),
    /// The [`crate::Command::ScreenPass`] composite: scene format, one sample, no depth.
    Screen,
}

impl<'a> Wire<'a> for Target {
    fn put(&self, out: &mut Vec<u8>) {
        match self {
            Target::Scene => out.push(0),
            Target::Offscreen(f) => {
                out.push(1);
                f.put(out);
            }
            Target::Screen => out.push(2),
        }
    }
    fn get(r: &mut Reader<'a>) -> Result<Self> {
        Ok(match u8::get(r)? {
            0 => Target::Scene,
            1 => Target::Offscreen(Wire::get(r)?),
            2 => Target::Screen,
            _ => return Err(Error("bad Target")),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RenderPipelineDesc<'a> {
    pub id: u32,
    pub shader: u32,
    pub vertex_entry: &'a str,
    pub fragment_entry: Option<&'a str>,
    pub target: Target,
    /// From group 1 for scene and screen pipelines, group 0 offscreen.
    pub layouts: Vec<u32>,
    pub buffers: Vec<VertexBufferLayout>,
    pub topology: Topology,
    pub cull: Cull,
    /// Unity's front faces wind clockwise.
    pub front_ccw: bool,
    /// None: no depth test or write.
    pub depth: Option<DepthState>,
    pub blend: Option<Blend>,
    /// [`write`] bits
    pub write_mask: u8,
}
wire_struct!(RenderPipelineDesc<'a> { id, shader, vertex_entry, fragment_entry, target, layouts, buffers, topology, cull, front_ccw, depth, blend, write_mask });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resource {
    /// size 0: to the buffer's end
    Buffer {
        id: u32,
        offset: u64,
        size: u64,
    },
    View(u32),
    Sampler(u32),
}

impl<'a> Wire<'a> for Resource {
    fn put(&self, out: &mut Vec<u8>) {
        match self {
            Resource::Buffer { id, offset, size } => {
                out.push(0);
                id.put(out);
                offset.put(out);
                size.put(out);
            }
            Resource::View(id) => {
                out.push(1);
                id.put(out);
            }
            Resource::Sampler(id) => {
                out.push(2);
                id.put(out);
            }
        }
    }
    fn get(r: &mut Reader<'a>) -> Result<Self> {
        Ok(match u8::get(r)? {
            0 => Resource::Buffer {
                id: Wire::get(r)?,
                offset: Wire::get(r)?,
                size: Wire::get(r)?,
            },
            1 => Resource::View(Wire::get(r)?),
            2 => Resource::Sampler(Wire::get(r)?),
            _ => return Err(Error("bad Resource")),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BindEntry {
    pub binding: u32,
    pub resource: Resource,
}
wire_struct!(BindEntry { binding, resource });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureDesc {
    pub dim: TextureDim,
    pub format: TextureFormat,
    pub width: u32,
    pub height: u32,
    /// 6 per cube; the depth of a 3D texture.
    pub layers: u32,
    pub mips: u32,
    /// [`texture_usage`] bits
    pub usage: u8,
}
wire_struct!(TextureDesc {
    dim,
    format,
    width,
    height,
    layers,
    mips,
    usage
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewDesc {
    pub texture: u32,
    pub dim: TextureDim,
    pub base_mip: u32,
    pub mips: u32,
    pub base_layer: u32,
    pub layers: u32,
}
wire_struct!(ViewDesc {
    texture,
    dim,
    base_mip,
    mips,
    base_layer,
    layers
});

wire_enum!(IndexFormat { Uint16 = 0, Uint32 = 1 });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VertexSlot {
    pub buffer: u32,
    pub offset: u64,
}
wire_struct!(VertexSlot { buffer, offset });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndexSlot {
    pub buffer: u32,
    pub offset: u64,
    pub format: IndexFormat,
}
wire_struct!(IndexSlot {
    buffer,
    offset,
    format
});
