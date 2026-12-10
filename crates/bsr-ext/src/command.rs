use crate::resources::*;
use crate::wire::{Reader, Wire};
use crate::{Error, Result};

/// VanillaNotePart bits.
pub mod vanilla_note {
    pub const NOTE_BODY: u16 = 1;
    pub const NOTE_ARROW: u16 = 2;
    pub const NOTE_DOT: u16 = 4;
    pub const CHAIN_HEAD_BODY: u16 = 8;
    pub const CHAIN_HEAD_ARROW: u16 = 16;
    pub const CHAIN_HEAD_DOT: u16 = 32;
    pub const CHAIN_LINK: u16 = 64;
    pub const CHAIN_TAIL: u16 = 128;
}

/// Note kinds whose cut halves the viewer leaves out.
pub mod vanilla_debris {
    pub const NOTE: u8 = 1;
    pub const CHAIN_HEAD: u8 = 2;
    pub const CHAIN_LINK: u8 = 4;
}

/// VanillaGameplayScenePart bits.
pub mod vanilla_scene {
    pub const PLATFORM: u8 = 1;
    pub const TRACK: u8 = 2;
    pub const DYNAMIC_SCENERY: u8 = 4;
    pub const STATIC_SCENERY: u8 = 8;
    pub const PARTICLES: u8 = 16;
    pub const SKYBOX: u8 = 32;
}

/// VanillaEffect bits (`1 << ordinal`); the per-effect lists are in its order.
pub mod vanilla_effect {
    pub const CUT_SPARKS: u8 = 1;
    pub const ARC_SPARKS: u8 = 2;
    pub const BOMB_EXPLOSION: u8 = 4;
    pub const SABER_CLASH: u8 = 8;
    pub const WALL_SPARKS: u8 = 16;
    pub const FLOOR_SPARKS: u8 = 32;
    pub const BURN_MARKS: u8 = 64;
    pub const COUNT: usize = 7;

    /// The effect's place in the per-effect lists.
    pub const fn index(bit: u8) -> usize {
        bit.trailing_zeros() as usize
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Draw {
    /// [`View::bit`]s of the frame's views it draws in; ignored in an offscreen pass.
    pub views: u32,
    /// Unity render queue: drawn after the environment's draws of that queue, in the order given.
    pub queue: i32,
    /// Unity sorting order (the renderer's SortingGroup's): a transparent draw (queue above 2500) sorts by it before
    /// its queue, against the viewer's own at 0 (the game's renderers), 1 (the flying scores' texts) and -3 / -2 (the
    /// HUD's canvases).
    pub sorting_order: i32,
    pub pipeline: u32,
    /// From group 1 (scene) or group 0 (offscreen).
    pub groups: Vec<u32>,
    pub vertex: Vec<VertexSlot>,
    pub index: Option<IndexSlot>,
    /// Vertices, or indices with `index`.
    pub count: u32,
    pub instances: u32,
    pub first: u32,
    pub base_vertex: i32,
    pub first_instance: u32,
}
wire_struct!(Draw {
    views,
    queue,
    sorting_order,
    pipeline,
    groups,
    vertex,
    index,
    count,
    instances,
    first,
    base_vertex,
    first_instance
});

impl Draw {
    pub fn new(views: u32, queue: i32, pipeline: u32, groups: Vec<u32>, count: u32) -> Draw {
        Draw {
            views,
            queue,
            sorting_order: 0,
            pipeline,
            groups,
            vertex: Vec::new(),
            index: None,
            count,
            instances: 1,
            first: 0,
            base_vertex: 0,
            first_instance: 0,
        }
    }
}

pub const ALL_VIEWS: u32 = u32::MAX;

wire_enum!(LogLevel { Error = 0, Warn = 1, Info = 2, Debug = 3 });

/// The mod's Auto modes: the viewer's objects the module's groups replace. Also the base game
/// effects the player's preferences hide or move to another layer (VanillaEffectsManager).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HideVanilla {
    pub sabers: [bool; 2],
    pub trails: [bool; 2],
    /// Per note color: [`vanilla_note`] bits; arcs stay.
    pub notes: [u16; 2],
    pub bomb: bool,
    /// [`vanilla_scene`] bits.
    pub scene: u8,
    pub headset: bool,
    /// Per note color: [`vanilla_debris`] bits.
    pub debris: [u8; 2],
    /// [`vanilla_effect`] bits: not drawn (`forceRenderingOff`).
    pub effects: u8,
    /// Per [`vanilla_effect`]: the Unity layer its renderers move to, tested against each view's
    /// [`crate::View::layers`] as a module's draws are; None: the game's own layer.
    pub effect_layers: [Option<u8>; vanilla_effect::COUNT],
}
wire_struct!(HideVanilla {
    sabers,
    trails,
    notes,
    bomb,
    scene,
    headset,
    debris,
    effects,
    effect_layers
});

#[derive(Clone, Debug, PartialEq)]
pub enum Command<'a> {
    Version {
        version: u32,
        name: &'a str,
    },
    Log {
        level: LogLevel,
        text: &'a str,
    },
    /// WGSL source.
    Shader {
        id: u32,
        source: &'a str,
    },
    Layout {
        id: u32,
        entries: Vec<LayoutEntry>,
    },
    RenderPipeline(RenderPipelineDesc<'a>),
    ComputePipeline {
        id: u32,
        shader: u32,
        entry: &'a str,
        layouts: Vec<u32>,
    },
    /// `usage`: [`buffer_usage`] bits.
    Buffer {
        id: u32,
        size: u64,
        usage: u8,
    },
    Texture {
        id: u32,
        desc: TextureDesc,
    },
    View {
        id: u32,
        desc: ViewDesc,
    },
    Sampler {
        id: u32,
        desc: SamplerDesc,
    },
    BindGroup {
        id: u32,
        layout: u32,
        entries: Vec<BindEntry>,
    },
    Free {
        kind: Kind,
        id: u32,
    },
    WriteBuffer {
        id: u32,
        offset: u64,
        data: &'a [u8],
    },
    /// `size` = width, height, layers from `origin`.
    WriteTexture {
        id: u32,
        mip: u32,
        origin: [u32; 3],
        size: [u32; 3],
        bytes_per_row: u32,
        data: &'a [u8],
    },
    CopyBuffer {
        src: u32,
        src_offset: u64,
        dst: u32,
        dst_offset: u64,
        size: u64,
    },
    /// Workgroups x, y, z; `groups` from group 0.
    Dispatch {
        pipeline: u32,
        groups: Vec<u32>,
        count: [u32; 3],
    },
    /// `clear`: rgba, else the contents are kept.
    OffscreenPass {
        color: u32,
        clear: Option<[f32; 4]>,
        draws: Vec<Draw>,
    },
    Draw(Draw),
    /// Replaces the last such command's set.
    HideVanilla(HideVanilla),
    /// BeforeImageEffects: `draws` on a cleared color target, then `composite` over the frame.
    ScreenPass {
        draws: Vec<Draw>,
        composite: Vec<Draw>,
    },
}

impl<'a> Command<'a> {
    fn tag(&self) -> u16 {
        match self {
            Command::Version { .. } => 0,
            Command::Log { .. } => 1,
            Command::Shader { .. } => 2,
            Command::Layout { .. } => 3,
            Command::RenderPipeline(_) => 4,
            Command::ComputePipeline { .. } => 5,
            Command::Buffer { .. } => 6,
            Command::Texture { .. } => 7,
            Command::View { .. } => 8,
            Command::Sampler { .. } => 9,
            Command::BindGroup { .. } => 10,
            Command::Free { .. } => 11,
            Command::WriteBuffer { .. } => 12,
            Command::WriteTexture { .. } => 13,
            Command::CopyBuffer { .. } => 14,
            Command::Dispatch { .. } => 15,
            Command::OffscreenPass { .. } => 16,
            Command::Draw(_) => 17,
            Command::HideVanilla(_) => 18,
            Command::ScreenPass { .. } => 19,
        }
    }

    fn put_payload(&self, out: &mut Vec<u8>) {
        match self {
            Command::Version { version, name } => {
                version.put(out);
                name.put(out);
            }
            Command::Log { level, text } => {
                level.put(out);
                text.put(out);
            }
            Command::Shader { id, source } => {
                id.put(out);
                source.put(out);
            }
            Command::Layout { id, entries } => {
                id.put(out);
                entries.put(out);
            }
            Command::RenderPipeline(d) => d.put(out),
            Command::ComputePipeline {
                id,
                shader,
                entry,
                layouts,
            } => {
                id.put(out);
                shader.put(out);
                entry.put(out);
                layouts.put(out);
            }
            Command::Buffer { id, size, usage } => {
                id.put(out);
                size.put(out);
                usage.put(out);
            }
            Command::Texture { id, desc } => {
                id.put(out);
                desc.put(out);
            }
            Command::View { id, desc } => {
                id.put(out);
                desc.put(out);
            }
            Command::Sampler { id, desc } => {
                id.put(out);
                desc.put(out);
            }
            Command::BindGroup {
                id,
                layout,
                entries,
            } => {
                id.put(out);
                layout.put(out);
                entries.put(out);
            }
            Command::Free { kind, id } => {
                kind.put(out);
                id.put(out);
            }
            Command::WriteBuffer { id, offset, data } => {
                id.put(out);
                offset.put(out);
                data.put(out);
            }
            Command::WriteTexture {
                id,
                mip,
                origin,
                size,
                bytes_per_row,
                data,
            } => {
                id.put(out);
                mip.put(out);
                origin.put(out);
                size.put(out);
                bytes_per_row.put(out);
                data.put(out);
            }
            Command::CopyBuffer {
                src,
                src_offset,
                dst,
                dst_offset,
                size,
            } => {
                src.put(out);
                src_offset.put(out);
                dst.put(out);
                dst_offset.put(out);
                size.put(out);
            }
            Command::Dispatch {
                pipeline,
                groups,
                count,
            } => {
                pipeline.put(out);
                groups.put(out);
                count.put(out);
            }
            Command::OffscreenPass {
                color,
                clear,
                draws,
            } => {
                color.put(out);
                clear.put(out);
                draws.put(out);
            }
            Command::Draw(d) => d.put(out),
            Command::HideVanilla(h) => h.put(out),
            Command::ScreenPass { draws, composite } => {
                draws.put(out);
                composite.put(out);
            }
        }
    }

    fn get_payload(tag: u16, r: &mut Reader<'a>) -> Result<Command<'a>> {
        let g = r;
        Ok(match tag {
            0 => Command::Version {
                version: Wire::get(g)?,
                name: Wire::get(g)?,
            },
            1 => Command::Log {
                level: Wire::get(g)?,
                text: Wire::get(g)?,
            },
            2 => Command::Shader {
                id: Wire::get(g)?,
                source: Wire::get(g)?,
            },
            3 => Command::Layout {
                id: Wire::get(g)?,
                entries: Wire::get(g)?,
            },
            4 => Command::RenderPipeline(Wire::get(g)?),
            5 => Command::ComputePipeline {
                id: Wire::get(g)?,
                shader: Wire::get(g)?,
                entry: Wire::get(g)?,
                layouts: Wire::get(g)?,
            },
            6 => Command::Buffer {
                id: Wire::get(g)?,
                size: Wire::get(g)?,
                usage: Wire::get(g)?,
            },
            7 => Command::Texture {
                id: Wire::get(g)?,
                desc: Wire::get(g)?,
            },
            8 => Command::View {
                id: Wire::get(g)?,
                desc: Wire::get(g)?,
            },
            9 => Command::Sampler {
                id: Wire::get(g)?,
                desc: Wire::get(g)?,
            },
            10 => Command::BindGroup {
                id: Wire::get(g)?,
                layout: Wire::get(g)?,
                entries: Wire::get(g)?,
            },
            11 => Command::Free {
                kind: Wire::get(g)?,
                id: Wire::get(g)?,
            },
            12 => Command::WriteBuffer {
                id: Wire::get(g)?,
                offset: Wire::get(g)?,
                data: Wire::get(g)?,
            },
            13 => Command::WriteTexture {
                id: Wire::get(g)?,
                mip: Wire::get(g)?,
                origin: Wire::get(g)?,
                size: Wire::get(g)?,
                bytes_per_row: Wire::get(g)?,
                data: Wire::get(g)?,
            },
            14 => Command::CopyBuffer {
                src: Wire::get(g)?,
                src_offset: Wire::get(g)?,
                dst: Wire::get(g)?,
                dst_offset: Wire::get(g)?,
                size: Wire::get(g)?,
            },
            15 => Command::Dispatch {
                pipeline: Wire::get(g)?,
                groups: Wire::get(g)?,
                count: Wire::get(g)?,
            },
            16 => Command::OffscreenPass {
                color: Wire::get(g)?,
                clear: Wire::get(g)?,
                draws: Wire::get(g)?,
            },
            17 => Command::Draw(Wire::get(g)?),
            18 => Command::HideVanilla(Wire::get(g)?),
            19 => Command::ScreenPass {
                draws: Wire::get(g)?,
                composite: Wire::get(g)?,
            },
            _ => return Err(Error("unknown command")),
        })
    }

    /// u16 tag, u32 payload length, payload.
    pub fn put(&self, out: &mut Vec<u8>) {
        self.tag().put(out);
        let at = out.len();
        0u32.put(out);
        self.put_payload(out);
        let len = (out.len() - at - 4) as u32;
        out[at..at + 4].copy_from_slice(&len.to_le_bytes());
    }
}

#[derive(Default)]
pub struct Commands {
    pub bytes: Vec<u8>,
}

impl Commands {
    pub fn push(&mut self, c: &Command<'_>) {
        c.put(&mut self.bytes);
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }
}

pub fn decode_commands(bytes: &[u8]) -> Result<Vec<Command<'_>>> {
    let mut r = Reader::new(bytes);
    let mut out = Vec::new();
    while r.remaining() > 0 {
        let tag = u16::get(&mut r)?;
        let len = u32::get(&mut r)? as usize;
        let mut payload = Reader::new(r.take(len)?);
        out.push(Command::get_payload(tag, &mut payload)?);
        if payload.remaining() != 0 {
            return Err(Error("trailing command bytes"));
        }
    }
    Ok(out)
}
