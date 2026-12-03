//! Unity's Windows programs (D3D11 DXBC, shader model 4 / 5) -> WGSL.
//!
//! Unity strips `RDEF`: constant buffer names and members come from the subprogram's parameters ([`params_2019`]).
//! Registers are typeless: every register is a `vec4<u32>` and each instruction bitcasts its operands, so integer bit
//! patterns survive moves and selects. The programs see what Unity feeds D3D11 rendering into a render texture
//! (projection flipped in y, reversed Z, so depth needs no remap): the vertex wrapper multiplies clip y by
//! `-vivify_frame.y` (1 on the main pass: upright; -1 on the GL-oriented Blit chain: Unity's flip kept). Pixel-stage
//! `SV_Position` is in render-texture pixels (y from the bottom on the main pass) with `.w` = clip w. Varyings link by
//! output register (fxc packs the shared struct identically for both stages).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use crate::glsl::{input_location, ConvertError, FIRST_TEXTURE_BINDING, FIRST_UNITY_BLOCK_BINDING};
use crate::pack::{Block, Converted, GeometryT, Member, Reflection, SamplerSlot, TexDim, TextureSlot, VertexInput};
use crate::value::Value;

mod tess;
pub use tess::{convert_dxbc_tess, TESS_HEADER_WORDS, TESS_SCAN_WORKGROUP};

// ---------------------------------------------------------------------------------------------------------------
// Unity's parameters

/// A constant buffer: Unity's name, the program's `cb#` slot, the size in bytes, the members by byte offset.
#[derive(Debug, Clone)]
pub struct CBufferParam {
    pub name: String,
    pub slot: u32,
    pub size: u32,
    pub members: Vec<Member>,
}

#[derive(Debug, Clone)]
pub struct TextureParam {
    pub name: String,
    /// `t#`
    pub slot: u32,
    /// The paired sampler's `s#`.
    pub sampler: Option<u32>,
    /// Unity's TextureDimension: 2 2D, 3 3D, 4 cube, 5 2D array, 6 cube array.
    pub dim: i64,
    pub multisampled: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Params {
    pub cbuffers: Vec<CBufferParam>,
    pub textures: Vec<TextureParam>,
    /// Inline sampler states: (`s#`, Unity's packed state).
    pub samplers: Vec<(u32, u32)>,
    /// Structured buffers / UAVs (not translated).
    pub buffers: usize,
}

/// ShaderParamType: 0 float, 1 int, 2 bool, 3 half, 4 short, 5 uint.
fn member_kind(t: i64) -> char {
    match t {
        1 | 4 => 'i',
        2 | 5 => 'u',
        _ => 'f',
    }
}

fn name_index(name: &dyn Fn(i64) -> Option<String>, v: &Value) -> Result<String, String> {
    name(v.i("m_NameIndex")).ok_or_else(|| format!("name index {} not in the pass's table", v.i("m_NameIndex")))
}

/// A Unity 2019.4 subprogram's inline parameters; `name` resolves `m_NameIndex` through the pass's name table.
pub fn params_2019(sp: &Value, name: &dyn Fn(i64) -> Option<String>) -> Result<Params, String> {
    let nm = |v: &Value| name_index(name, v);
    let mut out = Params::default();
    let mut slots: BTreeMap<String, u32> = BTreeMap::new();
    for b in sp.arr("m_ConstantBufferBindings") {
        slots.insert(nm(b)?, b.i("m_Index") as u32);
    }
    for cb in sp.arr("m_ConstantBuffers") {
        let cname = nm(cb)?;
        let Some(&slot) = slots.get(&cname) else { continue };
        out.cbuffers.push(CBufferParam { name: cname, slot, size: cb.i("m_Size").max(0) as u32, members: cbuffer_members(cb, name)? });
    }
    // a binding without a parameter group: an empty buffer of the program's declared size
    for (n, &slot) in &slots {
        if !out.cbuffers.iter().any(|c| &c.name == n) {
            out.cbuffers.push(CBufferParam { name: n.clone(), slot, size: 0, members: Vec::new() });
        }
    }
    for t in sp.arr("m_TextureParams") {
        let s = t.i("m_SamplerIndex");
        out.textures.push(TextureParam {
            name: nm(t)?,
            slot: t.i("m_Index") as u32,
            sampler: (0..16).contains(&s).then_some(s as u32),
            dim: t.i("m_Dim"),
            multisampled: t.i("m_MultiSampled") != 0,
        });
    }
    // SamplerParameter serializes as `sampler` (the packed state) and `bindPoint`
    for s in sp.arr("m_Samplers") {
        out.samplers.push((s.i("bindPoint") as u32, s.i("sampler") as u32));
    }
    out.buffers = sp.arr("m_BufferParams").len() + sp.arr("m_UAVParams").len();
    Ok(out)
}

/// One `m_ConstantBuffers` entry's vector and matrix members, by offset.
fn cbuffer_members(cb: &Value, name: &dyn Fn(i64) -> Option<String>) -> Result<Vec<Member>, String> {
    let nm = |v: &Value| name_index(name, v);
    let mut members = Vec::new();
    for v in cb.arr("m_VectorParams") {
        let n = v.i("m_ArraySize");
        members.push(Member { name: nm(v)?, offset: v.i("m_Index") as u32, kind: member_kind(v.i("m_Type")), components: v.i("m_Dim").clamp(1, 4) as u32, count: n.max(1) as u32, stride: if n > 0 { 16 } else { 0 } });
    }
    for m in cb.arr("m_MatrixParams") {
        let n = m.i("m_ArraySize");
        let rows = m.i("m_RowCount");
        if rows != 4 {
            return Err(format!("matrix {} with {rows} rows", nm(m)?));
        }
        members.push(Member { name: nm(m)?, offset: m.i("m_Index") as u32, kind: member_kind(m.i("m_Type")), components: 16, count: n.max(1) as u32, stride: if n > 0 { 64 } else { 0 } });
    }
    if !cb.arr("m_StructParams").is_empty() {
        return Err(format!("constant buffer {}: struct parameters", nm(cb)?));
    }
    members.sort_by_key(|m| m.offset);
    Ok(members)
}

/// The `m_ConstantBuffers` entries without a binding in this parameter set (slot 0), with their members. Unity 2021.2+'s
/// common parameters hold members every variant shares, but a buffer whose slot differs between variants is bound only
/// by each variant's own entry ([`crate::shader::params_2021`] merges them by name).
pub fn unbound_cbuffers_2019(sp: &Value, name: &dyn Fn(i64) -> Option<String>) -> Result<Vec<CBufferParam>, String> {
    let nm = |v: &Value| name_index(name, v);
    let mut bound: Vec<String> = Vec::new();
    for b in sp.arr("m_ConstantBufferBindings") {
        bound.push(nm(b)?);
    }
    let mut out = Vec::new();
    for cb in sp.arr("m_ConstantBuffers") {
        let cname = nm(cb)?;
        if bound.contains(&cname) {
            continue;
        }
        out.push(CBufferParam { name: cname, slot: 0, size: cb.i("m_Size").max(0) as u32, members: cbuffer_members(cb, name)? });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------------------------
// Container, signatures, tokens

fn u32_at(b: &[u8], o: usize) -> Result<u32, String> {
    b.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])).ok_or_else(|| "DXBC truncated".to_string())
}

/// The container's chunks (four-character code, body).
pub fn chunks(c: &[u8]) -> Result<Vec<([u8; 4], &[u8])>, String> {
    if c.get(..4) != Some(b"DXBC") {
        return Err("not a DXBC container".into());
    }
    let n = u32_at(c, 28)? as usize;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let off = u32_at(c, 32 + 4 * i)? as usize;
        let tag: [u8; 4] = c.get(off..off + 4).ok_or("DXBC truncated")?.try_into().unwrap();
        let len = u32_at(c, off + 4)? as usize;
        out.push((tag, c.get(off + 8..off + 8 + len).ok_or("DXBC chunk truncated")?));
    }
    Ok(out)
}

#[derive(Debug, Clone)]
pub struct SigElement {
    pub name: String,
    pub index: u32,
    /// D3D_NAME: 0 undefined, 1 position, 6 vertex id, 8 instance id, 9 is front face, 64 target, 65 depth ...
    pub system: u32,
    /// 1 uint, 2 sint, 3 float
    pub component_type: u32,
    pub register: u32,
    pub mask: u8,
}

/// A signature chunk: `ISGN` / `OSGN` (24-byte elements), `OSG5` (a stream first: 28), `ISG1` / `OSG1` (32).
pub fn signature(tag: &[u8; 4], body: &[u8]) -> Result<Vec<SigElement>, String> {
    let (size, lead) = match tag {
        b"ISGN" | b"OSGN" | b"PCSG" => (24, 0),
        b"OSG5" => (28, 4),
        b"ISG1" | b"OSG1" | b"PSG1" => (32, 4),
        _ => return Err(format!("signature {}", String::from_utf8_lossy(tag))),
    };
    let n = u32_at(body, 0)? as usize;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let e = 8 + i * size + lead;
        let name_off = u32_at(body, e)? as usize;
        let name: String = body.get(name_off..).unwrap_or(&[]).iter().take_while(|&&b| b != 0).map(|&b| b as char).collect();
        out.push(SigElement {
            name,
            index: u32_at(body, e + 4)?,
            system: u32_at(body, e + 8)?,
            component_type: u32_at(body, e + 12)?,
            register: u32_at(body, e + 16)?,
            mask: *body.get(e + 20).ok_or("DXBC signature truncated")?,
        });
    }
    Ok(out)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Sel {
    Mask(u8),
    Swz([u8; 4]),
    One(u8),
}

#[derive(Clone, Debug)]
enum Idx {
    Imm(u32),
    /// An immediate plus a register's component.
    Rel(u32, Box<Operand>),
}

#[derive(Clone, Debug)]
struct Operand {
    ty: u32,
    sel: Sel,
    idx: Vec<Idx>,
    imm: Vec<u32>,
    neg: bool,
    abs: bool,
}

// Operand types.
const O_TEMP: u32 = 0;
const O_INPUT: u32 = 1;
const O_OUTPUT: u32 = 2;
const O_INDEXABLE_TEMP: u32 = 3;
const O_IMM32: u32 = 4;
const O_SAMPLER: u32 = 6;
const O_RESOURCE: u32 = 7;
const O_CB: u32 = 8;
const O_ICB: u32 = 9;
const O_PRIMITIVE_ID: u32 = 11;
const O_OUTPUT_DEPTH: u32 = 12;
const O_NULL: u32 = 13;
// Hull / domain: vOutputControlPointID, vForkInstanceID, vJoinInstanceID, vicp, vocp, vpc (patch constants), vDomain.
const O_OUTPUT_CP_ID: u32 = 22;
const O_FORK_IID: u32 = 23;
const O_JOIN_IID: u32 = 24;
const O_ICP: u32 = 25;
const O_OCP: u32 = 26;
const O_PC: u32 = 27;
const O_DOMAIN: u32 = 28;

#[derive(Clone, Debug)]
struct Inst {
    op: u32,
    tok: u32,
    ext: Vec<u32>,
    ops: Vec<Operand>,
    raw: Vec<u32>,
}

struct Toks<'a> {
    t: &'a [u32],
    p: usize,
    end: usize,
}

impl Toks<'_> {
    fn next(&mut self) -> Result<u32, String> {
        if self.p >= self.end {
            return Err("instruction truncated".into());
        }
        self.p += 1;
        Ok(self.t[self.p - 1])
    }

    fn operand(&mut self) -> Result<Operand, String> {
        let t = self.next()?;
        let comps = match t & 3 {
            0 => 0,
            1 => 1,
            2 => 4,
            _ => return Err("N-component operand".into()),
        };
        let sel = if comps == 4 {
            match (t >> 2) & 3 {
                0 => Sel::Mask(((t >> 4) & 0xf) as u8),
                1 => Sel::Swz([((t >> 4) & 3) as u8, ((t >> 6) & 3) as u8, ((t >> 8) & 3) as u8, ((t >> 10) & 3) as u8]),
                2 => Sel::One(((t >> 4) & 3) as u8),
                _ => return Err("operand selection mode 3".into()),
            }
        } else {
            Sel::One(0)
        };
        let ty = (t >> 12) & 0xff;
        let dims = ((t >> 20) & 3) as usize;
        let reps = [(t >> 22) & 7, (t >> 25) & 7, (t >> 28) & 7];
        let (mut neg, mut abs) = (false, false);
        let mut ext = t >> 31 != 0;
        while ext {
            let e = self.next()?;
            if e & 0x3f == 1 {
                match (e >> 6) & 0xff {
                    1 => neg = true,
                    2 => abs = true,
                    3 => {
                        neg = true;
                        abs = true;
                    }
                    _ => {}
                }
            }
            ext = e >> 31 != 0;
        }
        let mut imm = Vec::new();
        if ty == O_IMM32 {
            for _ in 0..comps.max(1) {
                imm.push(self.next()?);
            }
        } else if ty == 5 {
            return Err("64-bit immediate".into());
        }
        let mut idx = Vec::new();
        for &rep in reps.iter().take(dims) {
            idx.push(match rep {
                0 => Idx::Imm(self.next()?),
                2 => Idx::Rel(0, Box::new(self.operand()?)),
                3 => {
                    let i = self.next()?;
                    Idx::Rel(i, Box::new(self.operand()?))
                }
                r => return Err(format!("index representation {r}")),
            });
        }
        Ok(Operand { ty, sel, idx, imm, neg, abs })
    }
}

const OP_CUSTOMDATA: u32 = 53;

/// The extended opcode's immediate texel offsets (`aoffimmi`), when not all zero.
fn texel_offset(inst: &Inst) -> Option<[i32; 3]> {
    let e = inst.ext.iter().find(|e| *e & 0x3f == 1)?;
    let o = [e >> 9, e >> 13, e >> 17].map(|v| ((v & 0xf) as i32) << 28 >> 28);
    (o != [0, 0, 0]).then_some(o)
}

/// A program's instructions as text (diagnostics: operand type numbers, indices, selections, modifiers, raw values).
pub fn listing(code: &[u8]) -> Result<String, String> {
    let cs = chunks(code)?;
    let prog = cs.iter().find(|(t, _)| t == b"SHDR" || t == b"SHEX").map(|c| c.1).ok_or("no SHDR / SHEX chunk")?;
    let (ptype, insts, icb) = tokenize(prog)?;
    fn op(o: &Operand) -> String {
        let name = match o.ty {
            O_TEMP => "r".to_string(),
            O_INPUT => "v".to_string(),
            O_OUTPUT => "o".to_string(),
            O_INDEXABLE_TEMP => "x".to_string(),
            O_IMM32 => return format!("l({})", o.imm.iter().map(|v| format!("{v:#x}")).collect::<Vec<_>>().join(", ")),
            O_SAMPLER => "s".to_string(),
            O_RESOURCE => "t".to_string(),
            O_CB => "cb".to_string(),
            O_ICB => "icb".to_string(),
            O_NULL => return "null".to_string(),
            t => format!("ty{t}:"),
        };
        let idx: Vec<String> = o
            .idx
            .iter()
            .map(|i| match i {
                Idx::Imm(n) => format!("[{n}]"),
                Idx::Rel(n, r) => format!("[{} + {n}]", op(r)),
            })
            .collect();
        let sel = match o.sel {
            Sel::Mask(m) => format!(".m{m:x}"),
            Sel::Swz(s) => format!(".{}", swz_letters(s)),
            Sel::One(c) => format!(".{}", comp(c as usize)),
        };
        let m = if o.neg { "-" } else { "" };
        if o.abs {
            format!("{m}|{name}{}{sel}|", idx.join(""))
        } else {
            format!("{m}{name}{}{sel}", idx.join(""))
        }
    }
    let mut s = format!("program type {ptype}, {} instructions, icb {} words\n", insts.len(), icb.len());
    for i in &insts {
        let ops: Vec<String> = i.ops.iter().map(op).collect();
        let off = texel_offset(i).map(|o| format!(" aoffimmi({}, {}, {})", o[0], o[1], o[2])).unwrap_or_default();
        let _ = writeln!(s, "{}{off} {} {:?} ctrl {:#x}", opcode_name(i.op), ops.join(", "), i.raw, (i.tok >> 11) & 0x1fff);
    }
    Ok(s)
}

/// A `SHDR` / `SHEX` chunk: the program type (0 pixel, 1 vertex, 2 geometry, 3 hull, 4 domain), the instructions and
/// the immediate constant buffer.
fn tokenize(body: &[u8]) -> Result<(u32, Vec<Inst>, Vec<u32>), String> {
    let t: Vec<u32> = body.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let version = *t.first().ok_or("empty program")?;
    let len = (*t.get(1).ok_or("empty program")? as usize).min(t.len());
    let mut out = Vec::new();
    let mut icb = Vec::new();
    let mut i = 2;
    while i < len {
        let tok = t[i];
        let op = tok & 0x7ff;
        if op == OP_CUSTOMDATA {
            let n = *t.get(i + 1).ok_or("customdata truncated")? as usize;
            if tok >> 11 == 3 {
                icb = t.get(i + 2..i + n).ok_or("immediate constant buffer truncated")?.to_vec();
            }
            i += n.max(2);
            continue;
        }
        let n = ((tok >> 24) & 0x7f) as usize;
        if n == 0 {
            return Err(format!("opcode {op}: zero length"));
        }
        let mut s = Toks { t: &t, p: i + 1, end: (i + n).min(len) };
        let mut ext = Vec::new();
        let mut more = tok >> 31 != 0;
        while more {
            let e = s.next()?;
            ext.push(e);
            more = e >> 31 != 0;
        }
        let mut ops = Vec::new();
        match op {
            // declarations without operands (their values in the control bits or the raw words): dcl_temps,
            // dcl_indexable_temp, dcl_global_flags, the geometry ones, the hull phase markers, the tessellator state
            92 | 93 | 94 | 104 | 105 | 106 | 113..=116 | 147..=154 => {}
            // declarations with one operand and raw values after it
            88..=91 | 95..=103 | 143 | 156..=162 => ops.push(s.operand()?),
            _ => {
                while s.p < s.end {
                    ops.push(s.operand()?);
                }
            }
        }
        let raw = t[s.p..s.end].to_vec();
        out.push(Inst { op, tok, ext, ops, raw });
        i += n;
    }
    Ok((version >> 16, out, icb))
}

/// The opcode names by opcode number.
pub const OPCODE_NAMES: &[&str] = &[
    "add", "and", "break", "breakc", "call", "callc", "case", "continue", "continuec", "cut", "default", "deriv_rtx",
    "deriv_rty", "discard", "div", "dp2", "dp3", "dp4", "else", "emit", "emitthencut", "endif", "endloop", "endswitch",
    "eq", "exp", "frc", "ftoi", "ftou", "ge", "iadd", "if", "ieq", "ige", "ilt", "imad", "imax", "imin", "imul", "ine",
    "ineg", "ishl", "ishr", "itof", "label", "ld", "ld_ms", "log", "loop", "lt", "mad", "min", "max", "customdata",
    "mov", "movc", "mul", "ne", "nop", "not", "or", "resinfo", "ret", "retc", "round_ne", "round_ni", "round_pi",
    "round_z", "rsq", "sample", "sample_c", "sample_c_lz", "sample_l", "sample_d", "sample_b", "sqrt", "switch",
    "sincos", "udiv", "ult", "uge", "umul", "umad", "umax", "umin", "ushr", "utof", "xor", "dcl_resource",
    "dcl_constantbuffer", "dcl_sampler", "dcl_index_range", "dcl_gs_output_topology", "dcl_gs_input_primitive",
    "dcl_max_output_vertex_count", "dcl_input", "dcl_input_sgv", "dcl_input_siv", "dcl_input_ps", "dcl_input_ps_sgv",
    "dcl_input_ps_siv", "dcl_output", "dcl_output_sgv", "dcl_output_siv", "dcl_temps", "dcl_indexable_temp",
    "dcl_global_flags", "reserved0", "lod", "gather4", "sample_pos", "sample_info", "reserved1", "hs_decls",
    "hs_control_point_phase", "hs_fork_phase", "hs_join_phase", "emit_stream", "cut_stream", "emitthencut_stream",
    "interface_call", "bufinfo", "deriv_rtx_coarse", "deriv_rtx_fine", "deriv_rty_coarse", "deriv_rty_fine",
    "gather4_c", "gather4_po", "gather4_po_c", "rcp", "f32tof16", "f16tof32", "uaddc", "usubb", "countbits",
    "firstbit_hi", "firstbit_lo", "firstbit_shi", "ubfe", "ibfe", "bfi", "bfrev", "swapc", "dcl_stream",
    "dcl_function_body", "dcl_function_table", "dcl_interface", "dcl_input_control_point_count",
    "dcl_output_control_point_count", "dcl_tess_domain", "dcl_tess_partitioning", "dcl_tess_output_primitive",
    "dcl_hs_max_tessfactor", "dcl_hs_fork_phase_instance_count", "dcl_hs_join_phase_instance_count",
    "dcl_thread_group", "dcl_uav_typed", "dcl_uav_raw", "dcl_uav_structured", "dcl_tgsm_raw", "dcl_tgsm_structured",
    "dcl_resource_raw", "dcl_resource_structured", "ld_uav_typed", "store_uav_typed", "ld_raw", "store_raw",
    "ld_structured", "store_structured",
];

pub fn opcode_name(op: u32) -> String {
    OPCODE_NAMES.get(op as usize).map(|s| s.to_string()).unwrap_or_else(|| format!("opcode {op}"))
}

// ---------------------------------------------------------------------------------------------------------------
// WGSL

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Ty {
    F,
    I,
    U,
}

impl Ty {
    fn vec(self) -> &'static str {
        match self {
            Ty::F => "vec4<f32>",
            Ty::I => "vec4<i32>",
            Ty::U => "vec4<u32>",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    Vertex,
    Fragment,
    /// Emulated in a combined module ([`convert_dxbc_geometry`]).
    Geometry,
    /// Run in a tessellation program's compute pre-pass ([`tess::convert_dxbc_tess`]).
    Hull,
    Domain,
}

/// A hull program's phase (None: not a hull).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    None,
    ControlPoint,
    Fork,
    Join,
}

/// The tessellator state a hull / domain program declares (D3D11.3 functional spec 11.7.15).
#[derive(Clone, Copy, Debug)]
struct TessDecls {
    input_cps: u32,
    output_cps: u32,
    /// D3D11_SB_TESSELLATOR_DOMAIN: 1 isoline, 2 tri, 3 quad
    domain: u32,
    /// D3D11_SB_TESSELLATOR_PARTITIONING: 1 integer, 2 pow2, 3 fractional_odd, 4 fractional_even
    partitioning: u32,
    /// D3D11_SB_TESSELLATOR_OUTPUT_PRIMITIVE: 1 point, 2 line, 3 triangle_cw, 4 triangle_ccw
    primitive: u32,
    max_factor: f32,
}

impl Default for TessDecls {
    fn default() -> Self {
        TessDecls { input_cps: 0, output_cps: 0, domain: 0, partitioning: 0, primitive: 0, max_factor: 64.0 }
    }
}

#[derive(Clone, Debug)]
struct TexDecl {
    /// D3D10_SB_RESOURCE_DIMENSION: 3 2D, 4 2D MS, 5 3D, 6 cube, 8 2D array, 10 cube array
    dim: u32,
    /// 'f', 'i', 'u'
    kind: char,
}

/// An input register's mask, system value and (pixel stage) D3D10_SB_INTERPOLATION_MODE.
#[derive(Clone, Copy, Debug, Default)]
struct PsInput {
    mode: u32,
    system: u32,
    mask: u8,
}

/// What one stage's program declares and uses.
struct StageInfo {
    stage: Stage,
    insts: Vec<Inst>,
    icb: Vec<u32>,
    temps: u32,
    /// x#: (register, elements)
    indexables: Vec<(u32, u32)>,
    /// cb# -> declared registers
    cbs: BTreeMap<u32, u32>,
    textures: BTreeMap<u32, TexDecl>,
    /// s# -> comparison mode
    samplers: BTreeMap<u32, bool>,
    /// Textures read through a comparison sample.
    compared: BTreeSet<u32>,
    inputs: BTreeMap<u32, PsInput>,
    /// o# -> (mask, system value)
    outputs: BTreeMap<u32, (u8, u32)>,
    depth_out: bool,
    isgn: Vec<SigElement>,
    osgn: Vec<SigElement>,
    /// Geometry: (input primitive, output topology, max output vertices).
    gs: (u32, u32, u32),
    phase: Phase,
    tess: TessDecls,
    /// Hull / domain operands read (vicp / vocp / vpc): (operand type, register) -> mask.
    tin: BTreeMap<(u32, u32), u8>,
    /// Outputs declared with a system value (a hull phase's factors): (D3D10_SB_NAME, register, mask).
    sysouts: Vec<(u32, u32, u8)>,
}

/// A container's (program type, instructions, icb, ISGN, OSGN).
fn parse_program(code: &[u8]) -> Result<(u32, Vec<Inst>, Vec<u32>, Vec<SigElement>, Vec<SigElement>), String> {
    let cs = chunks(code)?;
    let mut prog = None;
    let (mut isgn, mut osgn) = (Vec::new(), Vec::new());
    for (tag, body) in &cs {
        match tag {
            b"SHDR" | b"SHEX" => prog = Some(*body),
            b"ISGN" | b"ISG1" => isgn = signature(tag, body)?,
            b"OSGN" | b"OSG5" | b"OSG1" => osgn = signature(tag, body)?,
            _ => {}
        }
    }
    let (ptype, insts, icb) = tokenize(prog.ok_or("no SHDR / SHEX chunk")?)?;
    Ok((ptype, insts, icb, isgn, osgn))
}

fn analyze(code: &[u8], expect: Stage) -> Result<StageInfo, String> {
    let (ptype, insts, icb, isgn, osgn) = parse_program(code)?;
    let stage = match ptype {
        0 => Stage::Fragment,
        1 => Stage::Vertex,
        2 if expect == Stage::Geometry => Stage::Geometry,
        2 => return Err("geometry stage (WebGPU has none)".into()),
        4 if expect == Stage::Domain => Stage::Domain,
        t => return Err(format!("program type {t} (hull / domain / compute)")),
    };
    if stage != expect {
        return Err(format!("{stage:?} program where a {expect:?} one was expected"));
    }
    analyze_insts(stage, Phase::None, insts, icb, isgn, osgn)
}

/// A hull program's phases (D3D11.3 functional spec 10.6) with their instance counts: the declarations before the first
/// phase (tessellator state, constant buffers, resources) go with every phase.
fn analyze_hull(code: &[u8]) -> Result<Vec<(StageInfo, u32)>, String> {
    let (ptype, insts, icb, isgn, osgn) = parse_program(code)?;
    if ptype != 3 {
        return Err(format!("program type {ptype} where a hull program was expected"));
    }
    let mut globals: Vec<Inst> = Vec::new();
    let mut phases: Vec<(Phase, Vec<Inst>, u32)> = Vec::new();
    for inst in insts {
        match inst.op {
            113 => {}
            114 => phases.push((Phase::ControlPoint, Vec::new(), 1)),
            115 => phases.push((Phase::Fork, Vec::new(), 1)),
            116 => phases.push((Phase::Join, Vec::new(), 1)),
            153 | 154 => {
                let n = inst.raw.first().copied().unwrap_or(1);
                phases.last_mut().ok_or("an instance count outside a phase")?.2 = n;
            }
            _ => match phases.last_mut() {
                Some(p) => p.1.push(inst),
                None => globals.push(inst),
            },
        }
    }
    let mut out = Vec::new();
    for (phase, body, n) in phases {
        let mut all = globals.clone();
        all.extend(body);
        out.push((analyze_insts(Stage::Hull, phase, all, icb.clone(), isgn.clone(), osgn.clone())?, n));
    }
    Ok(out)
}

fn analyze_insts(stage: Stage, phase: Phase, insts: Vec<Inst>, icb: Vec<u32>, isgn: Vec<SigElement>, osgn: Vec<SigElement>) -> Result<StageInfo, String> {
    let mut s = StageInfo {
        stage,
        insts: Vec::new(),
        icb,
        temps: 0,
        indexables: Vec::new(),
        cbs: BTreeMap::new(),
        textures: BTreeMap::new(),
        samplers: BTreeMap::new(),
        compared: BTreeSet::new(),
        inputs: BTreeMap::new(),
        outputs: BTreeMap::new(),
        depth_out: false,
        isgn,
        osgn,
        gs: (0, 0, 0),
        phase,
        tess: TessDecls::default(),
        tin: BTreeMap::new(),
        sysouts: Vec::new(),
    };
    let reg = |o: &Operand| -> u32 {
        match o.idx.first() {
            Some(Idx::Imm(i)) => *i,
            _ => 0,
        }
    };
    let mask = |o: &Operand| match o.sel {
        Sel::Mask(m) => m,
        _ => 0xf,
    };
    let tessellating = matches!(stage, Stage::Hull | Stage::Domain);
    for inst in insts {
        let ctrl = (inst.tok >> 11) & 0x1fff;
        match inst.op {
            // the tessellator state (control bits; MaxTessFactor a float)
            147 if tessellating => s.tess.input_cps = ctrl & 0x3f,
            148 if tessellating => s.tess.output_cps = ctrl & 0x3f,
            149 if tessellating => s.tess.domain = ctrl & 3,
            150 if tessellating => s.tess.partitioning = ctrl & 7,
            151 if tessellating => s.tess.primitive = ctrl & 7,
            152 if tessellating => s.tess.max_factor = f32::from_bits(inst.raw.first().copied().unwrap_or(0x4280_0000)),
            // dcl_index_range: a hull phase's relative output indexing (`o[r0.x + 0]`); its outputs are an array anyway
            91 if tessellating => {}
            // vicp[cp][reg], vocp[cp][reg], vpc[reg] and the system values
            95..=97 if tessellating => {
                let o = &inst.ops[0];
                match o.ty {
                    O_ICP | O_OCP => {
                        let r = match o.idx.get(1) {
                            Some(Idx::Imm(r)) => *r,
                            _ => return Err("a control point input without a literal register".into()),
                        };
                        *s.tin.entry((o.ty, r)).or_default() |= mask(o);
                    }
                    O_PC => *s.tin.entry((O_PC, reg(o))).or_default() |= mask(o),
                    O_DOMAIN | O_OUTPUT_CP_ID | O_FORK_IID | O_JOIN_IID | O_PRIMITIVE_ID => {}
                    t => return Err(format!("tessellation input operand type {t}")),
                }
            }
            104 => s.temps = inst.raw.first().copied().unwrap_or(0),
            // dcl_indexable_temp x#[size], components
            105 => match inst.raw[..] {
                [reg, size, ..] if size > 0 => s.indexables.push((reg, size)),
                _ => return Err("dcl_indexable_temp without a register / size".into()),
            },
            106 => {}
            92 => s.gs.1 = ctrl & 0x7f,
            93 => s.gs.0 = ctrl & 0x3f,
            94 => s.gs.2 = inst.raw.first().copied().unwrap_or(0),
            // dcl_stream m0: the only stream without stream output
            143 if stage == Stage::Geometry => {}
            // v[vertex][register] and vPrim
            95..=97 if stage == Stage::Geometry => {
                let o = &inst.ops[0];
                match (o.ty, o.idx.get(1)) {
                    (O_INPUT, Some(Idx::Imm(r))) => {
                        let e = s.inputs.entry(*r).or_default();
                        e.mask |= mask(o);
                        if inst.op != 95 {
                            e.system = inst.raw.first().copied().unwrap_or(0);
                        }
                    }
                    (O_PRIMITIVE_ID, _) => {}
                    (t, _) => return Err(format!("geometry input operand type {t}")),
                }
            }
            89 => {
                let o = &inst.ops[0];
                let size = match o.idx.get(1) {
                    Some(Idx::Imm(n)) => *n,
                    _ => 0,
                };
                s.cbs.insert(reg(o), size);
            }
            90 => {
                s.samplers.insert(reg(&inst.ops[0]), ctrl & 0xf == 1);
            }
            88 => {
                let dim = ctrl & 0x1f;
                let ret = inst.raw.first().copied().unwrap_or(0x5555) & 0xf;
                let kind = match ret {
                    3 => 'i',
                    4 => 'u',
                    1 | 2 | 5 => 'f',
                    r => return Err(format!("resource return type {r}")),
                };
                s.textures.insert(reg(&inst.ops[0]), TexDecl { dim, kind });
            }
            91 => return Err("dcl_index_range".into()),
            95..=97 => {
                let sys = inst.raw.first().copied().unwrap_or(0);
                let o = &inst.ops[0];
                if o.ty == O_INPUT {
                    let e = s.inputs.entry(reg(o)).or_default();
                    e.mask |= mask(o);
                    if inst.op != 95 {
                        e.system = sys;
                    }
                } else {
                    return Err(format!("vertex input operand type {}", o.ty));
                }
            }
            98..=100 => {
                let o = &inst.ops[0];
                if o.ty != O_INPUT {
                    return Err(format!("pixel input operand type {}", o.ty));
                }
                let e = s.inputs.entry(reg(o)).or_default();
                e.mask |= mask(o);
                e.mode = ctrl & 0xf;
                if inst.op != 98 {
                    e.system = inst.raw.first().copied().unwrap_or(0);
                }
            }
            101..=103 => {
                let o = &inst.ops[0];
                match o.ty {
                    O_OUTPUT => {
                        let sys = if inst.op == 101 { 0 } else { inst.raw.first().copied().unwrap_or(0) };
                        let e = s.outputs.entry(reg(o)).or_insert((0, 0));
                        e.0 |= mask(o);
                        if sys != 0 {
                            e.1 = sys;
                        }
                        if sys != 0 && tessellating {
                            s.sysouts.push((sys, reg(o), mask(o)));
                        }
                    }
                    O_OUTPUT_DEPTH => s.depth_out = true,
                    t => return Err(format!("output operand type {t}")),
                }
            }
            n @ (143..=162) => return Err(format!("{} declaration", opcode_name(n))),
            70 | 71 => {
                if let Some(t) = inst.ops.get(2) {
                    s.compared.insert(reg(t));
                }
                s.insts.push(inst);
            }
            _ => s.insts.push(inst),
        }
    }
    // a texture read by comparison and by plain sampling cannot have one WGSL type
    for t in &s.compared {
        let plain = s.insts.iter().any(|i| matches!(i.op, 45 | 61 | 69 | 72 | 73 | 74) && i.ops.iter().any(|o| o.ty == O_RESOURCE && reg(o) == *t));
        if plain {
            return Err(format!("t{t} read both with and without comparison"));
        }
    }
    Ok(s)
}

fn swz_letters(s: [u8; 4]) -> String {
    s.iter().map(|&c| b"xyzw"[c as usize & 3] as char).collect()
}

fn comp(c: usize) -> char {
    b"xyzw"[c & 3] as char
}

/// A float literal; subnormals, infinities and NaNs as their bits.
fn f32_lit(bits: u32) -> String {
    let f = f32::from_bits(bits);
    if f.is_normal() || f == 0.0 {
        format!("{f:?}f")
    } else {
        format!("bitcast<f32>({bits:#x}u)")
    }
}

fn i32_lit(bits: u32) -> String {
    let i = bits as i32;
    if i == i32::MIN {
        "bitcast<i32>(0x80000000u)".into()
    } else {
        format!("{i}i")
    }
}

/// The bindings of one program (all its stages).
#[derive(Default)]
struct Plan {
    /// (key, block): a named constant buffer is one block across the stages, each stage's $Globals its own.
    blocks: Vec<(String, Block)>,
    textures: Vec<TextureSlot>,
    samplers: Vec<SamplerSlot>,
}

/// One stage's emitter.
struct Em<'a> {
    s: &'a StageInfo,
    /// cb# -> binding
    cb_binding: BTreeMap<u32, u32>,
    /// t# -> (binding, texture slot index)
    tex_binding: BTreeMap<u32, (u32, usize)>,
    /// s# -> binding
    smp_binding: BTreeMap<u32, u32>,
    out: String,
    depth: usize,
    tmp: usize,
    /// Open `switch` statements, innermost last.
    switches: Vec<SwitchCtx>,
    /// The last instruction was an unconditional break / continue / ret (a case may end there).
    terminated: bool,
    /// The registers' prefix: "" alone in its module, else ("vs_", "gs_" ...) in a combined module, where constant
    /// buffers, textures and samplers are named by binding (shared by the stages).
    p: &'static str,
    /// (texture binding, sampler binding) pairs sampled with.
    pairs: BTreeSet<(u32, u32)>,
}

/// A `switch` being emitted: the case labels waiting for their body (WGSL: `case 1i, 2i, default: { .. }`), whether a
/// case body is open, whether a `default` label was seen.
#[derive(Default)]
struct SwitchCtx {
    labels: Vec<String>,
    open: bool,
    default: bool,
}

impl Em<'_> {
    /// The WGSL names of `cb#`, `t#`, `s#`.
    fn cbn(&self, slot: u32) -> String {
        match (self.p, self.cb_binding.get(&slot)) {
            ("", _) | (_, None) => format!("cb{slot}"),
            (_, Some(b)) => format!("ub{b}"),
        }
    }

    fn tn(&self, t: u32) -> String {
        match (self.p, self.tex_binding.get(&t)) {
            ("", _) | (_, None) => format!("t{t}"),
            (_, Some((b, _))) => format!("tb{b}"),
        }
    }

    fn sn(&self, s: u32) -> String {
        match (self.p, self.smp_binding.get(&s)) {
            ("", _) | (_, None) => format!("s{s}"),
            (_, Some(b)) => format!("sb{b}"),
        }
    }

    fn line(&mut self, s: &str) {
        for _ in 0..self.depth + 1 {
            self.out.push_str("    ");
        }
        self.out.push_str(s);
        self.out.push('\n');
    }

    fn fresh(&mut self) -> String {
        self.tmp += 1;
        format!("{}t{}_", self.p, self.tmp)
    }

    fn index(&self, i: &Idx) -> Result<String, String> {
        Ok(match i {
            Idx::Imm(n) => format!("{n}u"),
            Idx::Rel(n, o) => {
                let r = self.scalar(o, Ty::U)?;
                if *n == 0 {
                    r
                } else {
                    format!("({n}u + {r})")
                }
            }
        })
    }

    /// The storage expression of a register operand (`vec4<u32>`; `o_depth` is a scalar).
    fn reg(&self, o: &Operand) -> Result<String, String> {
        let first = || -> Result<u32, String> {
            match o.idx.first() {
                Some(Idx::Imm(n)) => Ok(*n),
                Some(Idx::Rel(..)) => Err("relative register index".into()),
                None => Err("register without an index".into()),
            }
        };
        let p = self.p;
        // hull / domain operands in the tessellation module's arrays: a hull's vicp = the vertex outputs per input
        // control point; a domain's vicp and vocp = the output control points; vpc and fork / join outputs = the patch
        // constants
        let cp_reg = |name: &str| -> Result<String, String> {
            let k = o.idx.first().ok_or("a control point operand without a control point index")?;
            let r = match o.idx.get(1) {
                Some(Idx::Imm(n)) => *n,
                _ => return Err("a control point operand without a literal register".into()),
            };
            Ok(format!("{name}[{}][{r}]", self.index(k)?))
        };
        let tess = matches!(self.s.stage, Stage::Hull | Stage::Domain);
        match o.ty {
            O_ICP if self.s.stage == Stage::Hull => return cp_reg("hs_icp"),
            O_ICP | O_OCP if tess => return cp_reg("hs_ocp"),
            O_PC if tess => return Ok(format!("hs_pc[{}]", self.index(o.idx.first().ok_or("vpc without an index")?)?)),
            O_DOMAIN if tess => return Ok("ds_dom".into()),
            O_OUTPUT_CP_ID if tess => return Ok("vec4<u32>(hs_cpid)".into()),
            O_FORK_IID | O_JOIN_IID if tess => return Ok("vec4<u32>(hs_iid)".into()),
            O_PRIMITIVE_ID if tess => return Ok("vec4<u32>(hs_prim_id)".into()),
            O_OUTPUT if self.s.stage == Stage::Hull => {
                let i = self.index(o.idx.first().ok_or("an output without an index")?)?;
                return Ok(match self.s.phase {
                    Phase::ControlPoint => format!("hs_ocp[hs_cpid][{i}]"),
                    _ => format!("hs_pc[{i}]"),
                });
            }
            _ => {}
        }
        Ok(match o.ty {
            O_TEMP => format!("{p}r{}", first()?),
            // v[vertex][register]
            O_INPUT if self.s.stage == Stage::Geometry => {
                let k = o.idx.first().ok_or("geometry input without a vertex index")?;
                let r = match o.idx.get(1) {
                    Some(Idx::Imm(n)) => *n,
                    _ => return Err("geometry input without a literal register".into()),
                };
                format!("{p}vin[{}][{r}]", self.index(k)?)
            }
            O_INPUT => format!("{p}v{}", first()?),
            O_OUTPUT => format!("{p}o{}", first()?),
            O_CB => {
                let slot = first()?;
                if !self.cb_binding.contains_key(&slot) {
                    return Err(format!("cb{slot} not declared"));
                }
                let i = o.idx.get(1).ok_or("constant buffer without a register index")?;
                format!("{}.r[{}]", self.cbn(slot), self.index(i)?)
            }
            O_ICB => format!("{p}icb[{}]", self.index(o.idx.first().ok_or("icb without an index")?)?),
            O_OUTPUT_DEPTH => format!("{p}o_depth"),
            // x#[index]: a function-scope array (the index a literal or register-relative)
            O_INDEXABLE_TEMP => {
                let n = first()?;
                if !self.s.indexables.iter().any(|x| x.0 == n) {
                    return Err(format!("x{n} not declared"));
                }
                let i = o.idx.get(1).ok_or("indexable temp without an element index")?;
                format!("{p}x{n}[{}]", self.index(i)?)
            }
            // vPrim
            O_PRIMITIVE_ID if self.s.stage == Stage::Geometry => format!("vec4<u32>({p}prim_id)"),
            t => return Err(format!("operand type {t}")),
        })
    }

    fn swizzle(&self, o: &Operand) -> [u8; 4] {
        match o.sel {
            Sel::Swz(s) => s,
            Sel::One(c) => [c; 4],
            Sel::Mask(_) => [0, 1, 2, 3],
        }
    }

    /// A source operand as a `vec4` of `ty` (swizzled; modifiers applied in `ty`).
    fn src(&self, o: &Operand, ty: Ty) -> Result<String, String> {
        let base = if o.ty == O_IMM32 {
            let v: Vec<u32> = if o.imm.len() == 1 { vec![o.imm[0]; 4] } else { o.imm.clone() };
            let sw = if o.imm.len() == 1 { [0, 1, 2, 3] } else { self.swizzle(o) };
            let parts: Vec<String> = sw
                .iter()
                .map(|&c| {
                    let b = v[c as usize & 3];
                    match ty {
                        Ty::F => f32_lit(b),
                        Ty::I => i32_lit(b),
                        Ty::U => format!("{b:#x}u"),
                    }
                })
                .collect();
            format!("{}({})", ty.vec(), parts.join(", "))
        } else {
            let r = self.reg(o)?;
            let e = if o.ty == O_OUTPUT_DEPTH { format!("vec4<u32>({r})") } else { format!("{r}.{}", swz_letters(self.swizzle(o))) };
            match ty {
                Ty::U => e,
                _ => format!("bitcast<{}>({e})", ty.vec()),
            }
        };
        let mut e = base;
        // modifiers in the instruction's type (integer instructions: two's complement)
        if o.abs {
            e = if ty == Ty::U { format!("bitcast<vec4<u32>>(abs(bitcast<vec4<i32>>({e})))") } else { format!("abs({e})") };
        }
        if o.neg {
            e = if ty == Ty::U { format!("(vec4<u32>(0u) - {e})") } else { format!("(-{e})") };
        }
        Ok(e)
    }

    /// A source's first selected component as a scalar of `ty`.
    fn scalar(&self, o: &Operand, ty: Ty) -> Result<String, String> {
        Ok(format!("({}).x", self.src(o, ty)?))
    }

    /// Writes `value` (a `vec4` of `ty`) into the destination's masked components (saturated for float results).
    fn store(&mut self, d: &Operand, value: String, ty: Ty, sat: bool) -> Result<(), String> {
        if d.ty == O_NULL {
            return Ok(());
        }
        let v = if sat && ty == Ty::F { format!("saturate({value})") } else { value };
        let bits = match ty {
            Ty::U => v,
            _ => format!("bitcast<vec4<u32>>({v})"),
        };
        let target = self.reg(d)?;
        if d.ty == O_OUTPUT_DEPTH {
            self.line(&format!("{target} = ({bits}).x;"));
            return Ok(());
        }
        let mask = match d.sel {
            Sel::Mask(m) => m,
            _ => 0xf,
        };
        if mask == 0xf {
            self.line(&format!("{target} = {bits};"));
        } else if mask.count_ones() == 1 {
            let c = comp(mask.trailing_zeros() as usize);
            self.line(&format!("{target}.{c} = ({bits}).{c};"));
        } else {
            let t = self.fresh();
            self.line(&format!("let {t} = {bits};"));
            for c in 0..4 {
                if mask & (1 << c) != 0 {
                    let ch = comp(c);
                    self.line(&format!("{target}.{ch} = {t}.{ch};"));
                }
            }
        }
        Ok(())
    }

    fn test(&self, inst: &Inst) -> Result<String, String> {
        let nz = inst.tok & (1 << 18) != 0;
        Ok(format!("({} {} 0u)", self.scalar(&inst.ops[0], Ty::U)?, if nz { "!=" } else { "==" }))
    }

    fn op<'i>(&self, inst: &'i Inst, i: usize) -> Result<&'i Operand, String> {
        inst.ops.get(i).ok_or_else(|| format!("{}: operand {i} missing", opcode_name(inst.op)))
    }

    /// A resource operand's (t#, declaration).
    fn texture(&self, o: &Operand) -> Result<(u32, TexDecl), String> {
        if o.ty != O_RESOURCE {
            return Err(format!("resource operand of type {}", o.ty));
        }
        let t = match o.idx.first() {
            Some(Idx::Imm(n)) => *n,
            _ => return Err("resource index".into()),
        };
        let d = self.s.textures.get(&t).cloned().ok_or_else(|| format!("t{t} not declared"))?;
        if !self.tex_binding.contains_key(&t) {
            return Err(format!("t{t} has no Unity texture parameter"));
        }
        Ok((t, d))
    }

    fn sampler(&self, o: &Operand) -> Result<u32, String> {
        if o.ty != O_SAMPLER {
            return Err(format!("sampler operand of type {}", o.ty));
        }
        let s = match o.idx.first() {
            Some(Idx::Imm(n)) => *n,
            _ => return Err("sampler index".into()),
        };
        if !self.smp_binding.contains_key(&s) {
            return Err(format!("s{s} has no binding"));
        }
        Ok(s)
    }

    /// A float vec4 expression's (coordinates, array index) for a texture dimension.
    fn coords(dim: u32, c: &str) -> Result<(String, Option<String>), String> {
        Ok(match dim {
            3 => (format!("{c}.xy"), None),
            8 => (format!("{c}.xy"), Some(format!("i32(round({c}.z))"))),
            5 | 6 => (format!("{c}.xyz"), None),
            10 => (format!("{c}.xyz"), Some(format!("i32(round({c}.w))"))),
            d => return Err(format!("texture dimension {d}")),
        })
    }

    fn offset(inst: &Inst, dim: u32) -> Option<String> {
        let [u, v, w] = texel_offset(inst)?;
        Some(match dim {
            5 => format!("vec3<i32>({u}, {v}, {w})"),
            _ => format!("vec2<i32>({u}, {v})"),
        })
    }

    fn sample(&mut self, inst: &Inst) -> Result<(), String> {
        let d = self.op(inst, 0)?.clone();
        let addr = self.src(self.op(inst, 1)?, Ty::F)?;
        let res = self.op(inst, 2)?.clone();
        let (t, decl) = self.texture(&res)?;
        let s = self.sampler(self.op(inst, 3)?)?;
        if let (Some(&(tb, _)), Some(&sb)) = (self.tex_binding.get(&t), self.smp_binding.get(&s)) {
            self.pairs.insert((tb, sb));
        }
        let a = self.fresh();
        self.line(&format!("let {a} = {addr};"));
        let (coords, layer) = Self::coords(decl.dim, &a)?;
        let mut args = vec![self.tn(t), self.sn(s), coords];
        if let Some(l) = layer {
            args.push(l);
        }
        let off = if matches!(decl.dim, 6 | 10) { None } else { Self::offset(inst, decl.dim) };
        let (func, scalar) = match inst.op {
            69 => {
                if self.s.stage != Stage::Fragment {
                    return Err("sample in a vertex program".into());
                }
                ("textureSample", false)
            }
            72 => {
                args.push(format!("{}.x", self.src(self.op(inst, 4)?, Ty::F)?));
                ("textureSampleLevel", false)
            }
            74 => {
                args.push(format!("{}.x", self.src(self.op(inst, 4)?, Ty::F)?));
                ("textureSampleBias", false)
            }
            73 => {
                let (gx, gy) = (self.src(self.op(inst, 4)?, Ty::F)?, self.src(self.op(inst, 5)?, Ty::F)?);
                let n = if matches!(decl.dim, 5 | 6 | 10) { "xyz" } else { "xy" };
                args.push(format!("{gx}.{n}"));
                args.push(format!("{gy}.{n}"));
                ("textureSampleGrad", false)
            }
            70 | 71 => {
                args.push(format!("{}.x", self.src(self.op(inst, 4)?, Ty::F)?));
                if inst.op == 70 && self.s.stage != Stage::Fragment {
                    return Err("sample_c in a vertex program".into());
                }
                (if inst.op == 70 { "textureSampleCompare" } else { "textureSampleCompareLevel" }, true)
            }
            _ => unreachable!(),
        };
        if decl.kind != 'f' {
            return Err(format!("sampling the integer texture t{t}"));
        }
        if let Some(o) = off {
            args.push(o);
        }
        let call = format!("{func}({})", args.join(", "));
        let v = if scalar { format!("vec4<f32>({call})") } else { call };
        let swz = swz_letters(self.swizzle(&res));
        self.store(&d, format!("({v}).{swz}"), Ty::F, inst.tok & (1 << 13) != 0)
    }

    fn load(&mut self, inst: &Inst) -> Result<(), String> {
        let d = self.op(inst, 0)?.clone();
        let addr = self.src(self.op(inst, 1)?, Ty::I)?;
        let res = self.op(inst, 2)?.clone();
        let (t, decl) = self.texture(&res)?;
        let a = self.fresh();
        self.line(&format!("let {a} = {addr};"));
        let tn = self.tn(t);
        // `ld`'s immediate texel offset (aoffimmi) adds to the address
        let off = Self::offset(inst, decl.dim).map(|o| format!(" + {o}")).unwrap_or_default();
        let call = match decl.dim {
            3 => format!("textureLoad({tn}, {a}.xy{off}, {a}.w)"),
            8 => format!("textureLoad({tn}, {a}.xy{off}, {a}.z, {a}.w)"),
            5 => format!("textureLoad({tn}, {a}.xyz{off}, {a}.w)"),
            dd => return Err(format!("ld on texture dimension {dd}")),
        };
        let swz = swz_letters(self.swizzle(&res));
        let ty = match decl.kind {
            'i' => Ty::I,
            'u' => Ty::U,
            _ => Ty::F,
        };
        let v = if self.s.compared.contains(&t) { format!("vec4<f32>({call})") } else { call };
        self.store(&d, format!("({v}).{swz}"), ty, false)
    }

    fn resinfo(&mut self, inst: &Inst) -> Result<(), String> {
        let d = self.op(inst, 0)?.clone();
        let mip = self.scalar(self.op(inst, 1)?, Ty::U)?;
        let res = self.op(inst, 2)?.clone();
        let (t, decl) = self.texture(&res)?;
        let m = self.fresh();
        self.line(&format!("let {m} = {mip};"));
        let tn = self.tn(t);
        let base = match decl.dim {
            3 | 6 => format!("vec4<u32>(textureDimensions({tn}, {m}), 0u, textureNumLevels({tn}))"),
            8 | 10 => format!("vec4<u32>(textureDimensions({tn}, {m}), textureNumLayers({tn}), textureNumLevels({tn}))"),
            5 => format!("vec4<u32>(textureDimensions({tn}, {m}), textureNumLevels({tn}))"),
            dd => return Err(format!("resinfo on texture dimension {dd}")),
        };
        let b = self.fresh();
        self.line(&format!("let {b} = {base};"));
        let swz = swz_letters(self.swizzle(&res));
        match (inst.tok >> 11) & 3 {
            2 => self.store(&d, format!("{b}.{swz}"), Ty::U, false),
            1 => self.store(&d, format!("vec4<f32>(1.0f / vec3<f32>({b}.xyz), f32({b}.w)).{swz}"), Ty::F, false),
            _ => self.store(&d, format!("vec4<f32>({b}).{swz}"), Ty::F, false),
        }
    }

    fn bin(&mut self, inst: &Inst, ty: Ty, f: &dyn Fn(&str, &str) -> String) -> Result<(), String> {
        let (a, b) = (self.src(self.op(inst, 1)?, ty)?, self.src(self.op(inst, 2)?, ty)?);
        let d = self.op(inst, 0)?.clone();
        self.store(&d, f(&a, &b), ty, inst.tok & (1 << 13) != 0)
    }

    fn un(&mut self, inst: &Inst, ty: Ty, out: Ty, f: &dyn Fn(&str) -> String) -> Result<(), String> {
        let a = self.src(self.op(inst, 1)?, ty)?;
        let d = self.op(inst, 0)?.clone();
        self.store(&d, f(&a), out, inst.tok & (1 << 13) != 0)
    }

    fn cmp(&mut self, inst: &Inst, ty: Ty, op: &str) -> Result<(), String> {
        let (a, b) = (self.src(self.op(inst, 1)?, ty)?, self.src(self.op(inst, 2)?, ty)?);
        let d = self.op(inst, 0)?.clone();
        self.store(&d, format!("select(vec4<u32>(0u), vec4<u32>(0xffffffffu), {a} {op} {b})"), Ty::U, false)
    }

    /// One instruction with `switch` / `case` / `default` / `endswitch` as WGSL's switch: consecutive labels share a
    /// body (fxc's `case 1 case 2 ...`), a body must end in a break / continue / ret (WGSL has no fallthrough: a case
    /// running into the next is refused), a missing `default` is added empty (WGSL requires one; D3D runs nothing then).
    fn flow(&mut self, inst: &Inst) -> Result<(), String> {
        match inst.op {
            // switch
            76 => {
                let sel = self.scalar(self.op(inst, 0)?, Ty::I)?;
                self.line(&format!("switch {sel} {{"));
                self.depth += 1;
                self.switches.push(SwitchCtx::default());
                self.terminated = false;
                Ok(())
            }
            // case / default
            6 | 10 => {
                let label = if inst.op == 6 {
                    let o = self.op(inst, 0)?;
                    if o.ty != O_IMM32 {
                        return Err("case with a register label".into());
                    }
                    i32_lit(*o.imm.first().ok_or("case without a value")?)
                } else {
                    "default".to_string()
                };
                let terminated = self.terminated;
                let ctx = self.switches.last_mut().ok_or("case outside a switch")?;
                if ctx.open {
                    if !terminated {
                        return Err("a switch case falls through into the next (WGSL has no fallthrough)".into());
                    }
                    ctx.open = false;
                    self.depth -= 1;
                    self.line("}");
                }
                let ctx = self.switches.last_mut().unwrap();
                ctx.default |= label == "default";
                ctx.labels.push(label);
                Ok(())
            }
            // endswitch
            23 => {
                let ctx = self.switches.pop().ok_or("endswitch outside a switch")?;
                if ctx.open {
                    self.depth -= 1;
                    self.line("}");
                } else if !ctx.labels.is_empty() {
                    self.line(&format!("case {}: {{}}", ctx.labels.join(", ")));
                }
                if !ctx.default {
                    self.line("default: {}");
                }
                self.depth -= 1;
                self.line("}");
                self.terminated = false;
                Ok(())
            }
            _ => {
                // the first instruction of a case body opens it
                if let Some(ctx) = self.switches.last_mut() {
                    if !ctx.open {
                        if ctx.labels.is_empty() {
                            return Err("an instruction in a switch before its first case".into());
                        }
                        let labels = std::mem::take(&mut ctx.labels).join(", ");
                        ctx.open = true;
                        self.line(&format!("case {labels}: {{"));
                        self.depth += 1;
                    }
                }
                self.inst(inst)?;
                self.terminated = matches!(inst.op, 2 | 7 | 62);
                Ok(())
            }
        }
    }

    fn inst(&mut self, inst: &Inst) -> Result<(), String> {
        let sat = inst.tok & (1 << 13) != 0;
        match inst.op {
            0 => self.bin(inst, Ty::F, &|a, b| format!("({a} + {b})")),
            1 => self.bin(inst, Ty::U, &|a, b| format!("({a} & {b})")),
            14 => self.bin(inst, Ty::F, &|a, b| format!("({a} / {b})")),
            56 => self.bin(inst, Ty::F, &|a, b| format!("({a} * {b})")),
            51 => self.bin(inst, Ty::F, &|a, b| format!("min({a}, {b})")),
            52 => self.bin(inst, Ty::F, &|a, b| format!("max({a}, {b})")),
            60 => self.bin(inst, Ty::U, &|a, b| format!("({a} | {b})")),
            87 => self.bin(inst, Ty::U, &|a, b| format!("({a} ^ {b})")),
            30 => self.bin(inst, Ty::U, &|a, b| format!("({a} + {b})")),
            36 => self.bin(inst, Ty::I, &|a, b| format!("max({a}, {b})")),
            37 => self.bin(inst, Ty::I, &|a, b| format!("min({a}, {b})")),
            83 => self.bin(inst, Ty::U, &|a, b| format!("max({a}, {b})")),
            84 => self.bin(inst, Ty::U, &|a, b| format!("min({a}, {b})")),
            41 => self.bin(inst, Ty::U, &|a, b| format!("({a} << ({b} & vec4<u32>(31u)))")),
            85 => self.bin(inst, Ty::U, &|a, b| format!("({a} >> ({b} & vec4<u32>(31u)))")),
            42 => {
                let (a, b) = (self.src(self.op(inst, 1)?, Ty::I)?, self.src(self.op(inst, 2)?, Ty::U)?);
                let d = self.op(inst, 0)?.clone();
                self.store(&d, format!("({a} >> ({b} & vec4<u32>(31u)))"), Ty::I, false)
            }
            50 | 35 | 82 => {
                let ty = match inst.op {
                    50 => Ty::F,
                    35 => Ty::I,
                    _ => Ty::U,
                };
                let (a, b, c) = (self.src(self.op(inst, 1)?, ty)?, self.src(self.op(inst, 2)?, ty)?, self.src(self.op(inst, 3)?, ty)?);
                let d = self.op(inst, 0)?.clone();
                self.store(&d, format!("({a} * {b} + {c})"), ty, sat)
            }
            54 => {
                let s = self.op(inst, 1)?;
                if s.neg || s.abs || sat {
                    self.un(inst, Ty::F, Ty::F, &|a| a.to_string())
                } else {
                    self.un(inst, Ty::U, Ty::U, &|a| a.to_string())
                }
            }
            55 => {
                // a source modifier (fxc: `movc r0.xyz, r0.w, -v3.xyz, v3.xyz`) or _sat makes the select a float one
                let modified = [2, 3].iter().any(|&i| inst.ops.get(i).is_some_and(|o| o.neg || o.abs));
                let ty = if sat || modified { Ty::F } else { Ty::U };
                let c = self.src(self.op(inst, 1)?, Ty::U)?;
                let (a, b) = (self.src(self.op(inst, 2)?, ty)?, self.src(self.op(inst, 3)?, ty)?);
                let d = self.op(inst, 0)?.clone();
                self.store(&d, format!("select({b}, {a}, {c} != vec4<u32>(0u))"), ty, sat)
            }
            15..=17 => {
                let n = ["xy", "xyz", "xyzw"][(inst.op - 15) as usize];
                let (a, b) = (self.src(self.op(inst, 1)?, Ty::F)?, self.src(self.op(inst, 2)?, Ty::F)?);
                let d = self.op(inst, 0)?.clone();
                let dot = if n == "xyzw" { format!("dot({a}, {b})") } else { format!("dot({a}.{n}, {b}.{n})") };
                self.store(&d, format!("vec4<f32>({dot})"), Ty::F, sat)
            }
            24 => self.cmp(inst, Ty::F, "=="),
            57 => self.cmp(inst, Ty::F, "!="),
            49 => self.cmp(inst, Ty::F, "<"),
            29 => self.cmp(inst, Ty::F, ">="),
            32 => self.cmp(inst, Ty::I, "=="),
            39 => self.cmp(inst, Ty::I, "!="),
            34 => self.cmp(inst, Ty::I, "<"),
            33 => self.cmp(inst, Ty::I, ">="),
            79 => self.cmp(inst, Ty::U, "<"),
            80 => self.cmp(inst, Ty::U, ">="),
            25 => self.un(inst, Ty::F, Ty::F, &|a| format!("exp2({a})")),
            47 => self.un(inst, Ty::F, Ty::F, &|a| format!("log2({a})")),
            26 => self.un(inst, Ty::F, Ty::F, &|a| format!("fract({a})")),
            75 => self.un(inst, Ty::F, Ty::F, &|a| format!("sqrt({a})")),
            68 => self.un(inst, Ty::F, Ty::F, &|a| format!("inverseSqrt({a})")),
            129 => self.un(inst, Ty::F, Ty::F, &|a| format!("(vec4<f32>(1.0f) / {a})")),
            64 => self.un(inst, Ty::F, Ty::F, &|a| format!("round({a})")),
            65 => self.un(inst, Ty::F, Ty::F, &|a| format!("floor({a})")),
            66 => self.un(inst, Ty::F, Ty::F, &|a| format!("ceil({a})")),
            67 => self.un(inst, Ty::F, Ty::F, &|a| format!("trunc({a})")),
            11 => self.un(inst, Ty::F, Ty::F, &|a| format!("dpdx({a})")),
            12 => self.un(inst, Ty::F, Ty::F, &|a| format!("dpdy({a})")),
            122 => self.un(inst, Ty::F, Ty::F, &|a| format!("dpdxCoarse({a})")),
            123 => self.un(inst, Ty::F, Ty::F, &|a| format!("dpdxFine({a})")),
            124 => self.un(inst, Ty::F, Ty::F, &|a| format!("dpdyCoarse({a})")),
            125 => self.un(inst, Ty::F, Ty::F, &|a| format!("dpdyFine({a})")),
            40 => self.un(inst, Ty::I, Ty::I, &|a| format!("(-{a})")),
            59 => self.un(inst, Ty::U, Ty::U, &|a| format!("(~{a})")),
            43 => self.un(inst, Ty::I, Ty::F, &|a| format!("vec4<f32>({a})")),
            86 => self.un(inst, Ty::U, Ty::F, &|a| format!("vec4<f32>({a})")),
            27 => self.un(inst, Ty::F, Ty::I, &|a| format!("vec4<i32>({a})")),
            28 => self.un(inst, Ty::F, Ty::U, &|a| format!("vec4<u32>({a})")),
            134 => self.un(inst, Ty::U, Ty::U, &|a| format!("countOneBits({a})")),
            // bfi (SM5): width = src0 & 31, offset = src1 & 31, bitmask = (((1 << width) - 1) << offset) & 0xffffffff,
            // dest = ((src2 << offset) & bitmask) | (src3 & ~bitmask)
            140 => {
                let (w, o) = (self.src(self.op(inst, 1)?, Ty::U)?, self.src(self.op(inst, 2)?, Ty::U)?);
                let (a, b) = (self.src(self.op(inst, 3)?, Ty::U)?, self.src(self.op(inst, 4)?, Ty::U)?);
                let (tw, to, tm) = (self.fresh(), self.fresh(), self.fresh());
                self.line(&format!("let {tw} = {w} & vec4<u32>(31u);"));
                self.line(&format!("let {to} = {o} & vec4<u32>(31u);"));
                // (u32 shifts drop the bits past 31: the mask's & 0xffffffff)
                self.line(&format!("let {tm} = ((vec4<u32>(1u) << {tw}) - vec4<u32>(1u)) << {to};"));
                let d = self.op(inst, 0)?.clone();
                self.store(&d, format!("((({a} << {to}) & {tm}) | ({b} & ~{tm}))"), Ty::U, false)
            }
            130 => {
                let a = self.src(self.op(inst, 1)?, Ty::F)?;
                let t = self.fresh();
                self.line(&format!("let {t} = {a};"));
                let d = self.op(inst, 0)?.clone();
                let parts: Vec<String> = (0..4).map(|c| format!("(pack2x16float(vec2<f32>({t}.{}, 0.0f)) & 0xffffu)", comp(c))).collect();
                self.store(&d, format!("vec4<u32>({})", parts.join(", ")), Ty::U, false)
            }
            131 => {
                let a = self.src(self.op(inst, 1)?, Ty::U)?;
                let t = self.fresh();
                self.line(&format!("let {t} = {a};"));
                let d = self.op(inst, 0)?.clone();
                let parts: Vec<String> = (0..4).map(|c| format!("unpack2x16float({t}.{} & 0xffffu).x", comp(c))).collect();
                self.store(&d, format!("vec4<f32>({})", parts.join(", ")), Ty::F, false)
            }
            77 => {
                let a = self.src(self.op(inst, 2)?, Ty::F)?;
                let t = self.fresh();
                self.line(&format!("let {t} = {a};"));
                let (ds, dc) = (self.op(inst, 0)?.clone(), self.op(inst, 1)?.clone());
                self.store(&ds, format!("sin({t})"), Ty::F, sat)?;
                self.store(&dc, format!("cos({t})"), Ty::F, sat)
            }
            38 | 81 => {
                let ty = if inst.op == 38 { Ty::I } else { Ty::U };
                if self.op(inst, 0)?.ty != O_NULL {
                    return Err(format!("{}: the high half", opcode_name(inst.op)));
                }
                let (a, b) = (self.src(self.op(inst, 2)?, ty)?, self.src(self.op(inst, 3)?, ty)?);
                let d = self.op(inst, 1)?.clone();
                self.store(&d, format!("({a} * {b})"), ty, false)
            }
            78 => {
                let (a, b) = (self.src(self.op(inst, 2)?, Ty::U)?, self.src(self.op(inst, 3)?, Ty::U)?);
                let (ta, tb) = (self.fresh(), self.fresh());
                self.line(&format!("let {ta} = {a};"));
                self.line(&format!("let {tb} = {b};"));
                let (dq, dr) = (self.op(inst, 0)?.clone(), self.op(inst, 1)?.clone());
                let z = format!("{tb} == vec4<u32>(0u)");
                let safe = format!("select({tb}, vec4<u32>(1u), {z})");
                self.store(&dq, format!("select({ta} / {safe}, vec4<u32>(0xffffffffu), {z})"), Ty::U, false)?;
                self.store(&dr, format!("select({ta} % {safe}, vec4<u32>(0xffffffffu), {z})"), Ty::U, false)
            }
            13 => {
                if self.s.stage != Stage::Fragment {
                    return Err("discard in a vertex program".into());
                }
                let c = self.test(inst)?;
                self.line(&format!("if {c} {{ discard; }}"));
                Ok(())
            }
            31 => {
                let c = self.test(inst)?;
                self.line(&format!("if {c} {{"));
                self.depth += 1;
                Ok(())
            }
            18 => {
                self.depth = self.depth.saturating_sub(1);
                self.line("} else {");
                self.depth += 1;
                Ok(())
            }
            21 | 22 => {
                self.depth = self.depth.saturating_sub(1);
                self.line("}");
                Ok(())
            }
            48 => {
                self.line("loop {");
                self.depth += 1;
                Ok(())
            }
            2 => {
                self.line("break;");
                Ok(())
            }
            7 => {
                self.line("continue;");
                Ok(())
            }
            3 | 8 | 63 => {
                let c = self.test(inst)?;
                let w = match inst.op {
                    3 => "break",
                    8 => "continue",
                    _ => "return",
                };
                self.line(&format!("if {c} {{ {w}; }}"));
                Ok(())
            }
            62 => {
                self.line("return;");
                Ok(())
            }
            58 => Ok(()),
            // emit / cut (stream 0)
            19 | 20 | 9 | 117..=119 if self.s.stage == Stage::Geometry => {
                if matches!(inst.op, 19 | 20 | 117 | 119) {
                    self.line("gs_emit();");
                }
                if matches!(inst.op, 9 | 20 | 118 | 119) {
                    self.line("gs_cut();");
                }
                Ok(())
            }
            69..=74 => self.sample(inst),
            45 => self.load(inst),
            61 => self.resinfo(inst),
            op => Err(format!("instruction {}", opcode_name(op))),
        }
    }
}

/// The translated stage: its WGSL and what the reflection needs from it.
struct StageOut {
    wgsl: String,
    inputs: Vec<VertexInput>,
    outputs: Vec<(u32, u32)>,
    pairs: BTreeSet<(u32, u32)>,
}

/// One stage's translated instructions and its resolved bindings ([`Em`]'s maps).
struct Body {
    wgsl: String,
    cb: BTreeMap<u32, u32>,
    tex: BTreeMap<u32, (u32, usize)>,
    smp: BTreeMap<u32, u32>,
    pairs: BTreeSet<(u32, u32)>,
}

fn emit_body(s: &StageInfo, params: &Params, plan: &Plan, keys: &BTreeMap<u32, String>, p: &'static str) -> Result<Body, String> {
    let mut cb_binding = BTreeMap::new();
    for (&slot, key) in keys {
        let (_, b) = plan.blocks.iter().find(|b| &b.0 == key).ok_or("block missing")?;
        cb_binding.insert(slot, b.binding);
    }
    let mut tex_binding = BTreeMap::new();
    let mut smp_binding = BTreeMap::new();
    for t in &params.textures {
        if let Some(k) = plan.textures.iter().position(|x| x.name == t.name) {
            tex_binding.insert(t.slot, (plan.textures[k].texture_binding, k));
            if let Some(sm) = t.sampler {
                smp_binding.entry(sm).or_insert(plan.textures[k].sampler_binding);
            }
        }
    }
    for &(sm, packed) in &params.samplers {
        if let Some(x) = plan.samplers.iter().find(|x| x.packed == packed) {
            smp_binding.entry(sm).or_insert(x.binding);
        }
    }
    let mut em = Em { s, cb_binding, tex_binding, smp_binding, out: String::new(), depth: 0, tmp: 0, switches: Vec::new(), terminated: false, p, pairs: BTreeSet::new() };
    for inst in &s.insts {
        em.flow(inst).map_err(|e| format!("{}: {e}", opcode_name(inst.op)))?;
    }
    if !em.switches.is_empty() {
        return Err("switch without endswitch".into());
    }
    Ok(Body { wgsl: em.out, cb: em.cb_binding, tex: em.tex_binding, smp: em.smp_binding, pairs: em.pairs })
}

fn icb_decl(w: &mut String, s: &StageInfo, p: &str) {
    if !s.icb.is_empty() {
        let n = s.icb.len() / 4;
        let vals: Vec<String> = s.icb.chunks_exact(4).map(|c| format!("vec4<u32>({:#x}u, {:#x}u, {:#x}u, {:#x}u)", c[0], c[1], c[2], c[3])).collect();
        let _ = writeln!(w, "var<private> {p}icb: array<vec4<u32>, {n}> = array<vec4<u32>, {n}>({});", vals.join(", "));
    }
}

fn locals_decl(w: &mut String, s: &StageInfo, p: &str) {
    for r in 0..s.temps {
        let _ = writeln!(w, "    var {p}r{r}: vec4<u32>;");
    }
    for &(x, n) in &s.indexables {
        let _ = writeln!(w, "    var {p}x{x}: array<vec4<u32>, {n}>;");
    }
}

/// A vertex input register's signature element, semantic ("TEXCOORD0") and mesh channel location.
fn input_semantic(v: &StageInfo, r: u32) -> Result<(&SigElement, String, u32), String> {
    let e = v.isgn.iter().find(|e| e.register == r && e.system == 0).ok_or_else(|| format!("v{r} not in the input signature"))?;
    let name = format!("{}{}", e.name.to_ascii_uppercase(), e.index);
    let loc = input_location(&name).ok_or_else(|| format!("vertex input {name}"))?;
    Ok((e, name, loc))
}

/// Fields for what the pixel stage reads and the vertex module never writes (zero).
fn unwritten_varyings(ofields: &mut Vec<String>, ps_modes: &BTreeMap<u32, PsInput>, written: &BTreeSet<u32>) -> Result<(), String> {
    for (&l, m) in ps_modes {
        if m.system == 0 && !written.contains(&l) {
            if l >= 16 {
                return Err(format!("pixel input v{l} past location 15"));
            }
            let (attr, flat) = interpolation(m.mode)?;
            ofields.push(format!("@location({l}) {attr}l{l}: {}", if flat { "vec4<u32>" } else { "vec4<f32>" }));
        }
    }
    Ok(())
}

/// D3D10_SB_INTERPOLATION_MODE: (WGSL attribute, flat).
fn interpolation(mode: u32) -> Result<(&'static str, bool), String> {
    Ok(match mode {
        0 | 2 => ("", false),
        1 => ("@interpolate(flat) ", true),
        3 => ("@interpolate(perspective, centroid) ", false),
        4 => ("@interpolate(linear) ", false),
        5 => ("@interpolate(linear, centroid) ", false),
        6 => ("@interpolate(perspective, sample) ", false),
        7 => ("@interpolate(linear, sample) ", false),
        m => return Err(format!("interpolation mode {m}")),
    })
}

/// The WGSL module of a vertex or pixel stage.
fn emit_stage(s: &StageInfo, params: &Params, plan: &Plan, keys: &BTreeMap<u32, String>, ps_modes: &BTreeMap<u32, PsInput>) -> Result<StageOut, String> {
    if matches!(s.stage, Stage::Geometry | Stage::Hull | Stage::Domain) {
        return Err("a geometry / hull / domain program is emitted with its vertex program (convert_dxbc_geometry / convert_dxbc_tess)".into());
    }
    let body = emit_body(s, params, plan, keys, "")?;
    let mut w = String::with_capacity(body.wgsl.len() + 4096);
    if s.stage == Stage::Fragment {
        // compiled HLSL samples under divergent branches freely; WGSL's uniformity analysis would reject it
        w.push_str("diagnostic(off, derivative_uniformity);\n");
    }
    w.push_str("@group(0) @binding(0) var<uniform> vivify_frame: vec4<f32>;\n");
    for (&slot, key) in keys {
        let (_, b) = plan.blocks.iter().find(|b| &b.0 == key).unwrap();
        let n = (b.size / 16).max(1);
        let _ = writeln!(w, "struct Cb{slot} {{ r: array<vec4<u32>, {n}> }}\n@group(0) @binding({}) var<uniform> cb{slot}: Cb{slot};", b.binding);
    }
    for (&t, decl) in &s.textures {
        let Some(&(binding, k)) = body.tex.get(&t) else { continue };
        let ty = texture_wgsl(decl, s.compared.contains(&t), t, &plan.textures[k])?;
        let _ = writeln!(w, "@group(0) @binding({binding}) var t{t}: {ty};");
    }
    for (&sm, &cmp) in &s.samplers {
        let Some(&binding) = body.smp.get(&sm) else { continue };
        let _ = writeln!(w, "@group(0) @binding({binding}) var s{sm}: {};", if cmp { "sampler_comparison" } else { "sampler" });
    }
    icb_decl(&mut w, s, "");
    for &v in s.inputs.keys() {
        let _ = writeln!(w, "var<private> v{v}: vec4<u32>;");
    }
    for &o in s.outputs.keys() {
        let _ = writeln!(w, "var<private> o{o}: vec4<u32>;");
    }
    if s.depth_out {
        w.push_str("var<private> o_depth: u32;\n");
    }
    w.push_str("fn vmain() {\n");
    locals_decl(&mut w, s, "");
    w.push_str(&body.wgsl);
    w.push_str("}\n");
    let mut out = StageOut { wgsl: String::new(), inputs: Vec::new(), outputs: Vec::new(), pairs: body.pairs };
    // vertex stage: the output registers written (location = register)
    let mut varyings: BTreeSet<u32> = BTreeSet::new();
    match s.stage {
        Stage::Vertex => {
            // inputs by semantic, at the mesh channels' locations
            let mut fields = Vec::new();
            let mut setup = Vec::new();
            for (&v, inp) in &s.inputs {
                match inp.system {
                    6 => setup.push(format!("    v{v} = vec4<u32>(vid, 0u, 0u, 0u);")),
                    8 => setup.push(format!("    v{v} = vec4<u32>(iid, 0u, 0u, 0u);")),
                    0 => {
                        let (e, name, loc) = input_semantic(s, v)?;
                        let (ty, kind) = match e.component_type {
                            1 => ("vec4<u32>", 'u'),
                            2 => ("vec4<i32>", 'i'),
                            _ => ("vec4<f32>", 'f'),
                        };
                        fields.push(format!("@location({loc}) a{v}: {ty}"));
                        setup.push(if kind == 'u' { format!("    v{v} = i.a{v};") } else { format!("    v{v} = bitcast<vec4<u32>>(i.a{v});") });
                        out.inputs.push(VertexInput { name: format!("in_{name}"), location: loc, components: 4, kind });
                    }
                    sys => return Err(format!("vertex input system value {sys}")),
                }
            }
            fields.push("@builtin(vertex_index) vid: u32".into());
            fields.push("@builtin(instance_index) iid: u32".into());
            let mut ofields = vec!["@builtin(position) pos: vec4<f32>".to_string()];
            let mut write = Vec::new();
            let mut pos = None;
            for (&o, &(_, sys)) in &s.outputs {
                match sys {
                    1 => pos = Some(o),
                    // clip / cull distances: no WebGPU core equivalent (dropped)
                    2 | 3 => {}
                    0 => {
                        if o >= 16 {
                            return Err(format!("vertex output o{o} past location 15"));
                        }
                        let flat = ps_modes.get(&o).is_some_and(|m| m.mode == 1);
                        let (attr, _) = interpolation(ps_modes.get(&o).map_or(0, |m| m.mode))?;
                        if flat {
                            ofields.push(format!("@location({o}) {attr}l{o}: vec4<u32>"));
                            write.push(format!("    out.l{o} = o{o};"));
                        } else {
                            ofields.push(format!("@location({o}) {attr}l{o}: vec4<f32>"));
                            write.push(format!("    out.l{o} = bitcast<vec4<f32>>(o{o});"));
                        }
                        varyings.insert(o);
                    }
                    sys => return Err(format!("vertex output system value {sys}")),
                }
            }
            unwritten_varyings(&mut ofields, ps_modes, &varyings)?;
            let pos = pos.ok_or("no SV_Position output")?;
            let _ = writeln!(w, "struct VIn {{\n    {},\n}}", fields.join(",\n    "));
            let _ = writeln!(w, "struct VOut {{\n    {},\n}}", ofields.join(",\n    "));
            w.push_str("@vertex\nfn main(i: VIn) -> VOut {\n    let vid = i.vid;\n    let iid = i.iid;\n");
            for l in setup {
                w.push_str(&l);
                w.push('\n');
            }
            w.push_str("    vmain();\n    var out: VOut;\n");
            let _ = writeln!(w, "    var p = bitcast<vec4<f32>>(o{pos});\n    // Unity's render-texture flip undone on the main pass, kept for the GL-oriented Blit chain\n    p.y = -p.y * vivify_frame.y;\n    out.pos = p;");
            for l in write {
                w.push_str(&l);
                w.push('\n');
            }
            w.push_str("    return out;\n}\n");
        }
        Stage::Fragment => {
            let mut fields = Vec::new();
            let mut setup = Vec::new();
            for (&v, inp) in &s.inputs {
                match inp.system {
                    1 => setup.push(format!("    v{v} = bitcast<vec4<u32>>(vec4<f32>(i.fc.x, select(vivify_frame.x - i.fc.y, i.fc.y, vivify_frame.y < 0.0f), i.fc.z, 1.0f / i.fc.w));")),
                    9 => setup.push(format!("    v{v} = vec4<u32>(select(0u, 0xffffffffu, i.ff), 0u, 0u, 0u);")),
                    0 => {
                        if v >= 16 {
                            return Err(format!("pixel input v{v} past location 15"));
                        }
                        let (attr, flat) = interpolation(inp.mode)?;
                        if flat {
                            fields.push(format!("@location({v}) {attr}l{v}: vec4<u32>"));
                            setup.push(format!("    v{v} = i.l{v};"));
                        } else {
                            fields.push(format!("@location({v}) {attr}l{v}: vec4<f32>"));
                            setup.push(format!("    v{v} = bitcast<vec4<u32>>(i.l{v});"));
                        }
                    }
                    sys => return Err(format!("pixel input system value {sys}")),
                }
            }
            fields.push("@builtin(position) fc: vec4<f32>".into());
            fields.push("@builtin(front_facing) ff: bool".into());
            let mut ofields = Vec::new();
            let mut write = Vec::new();
            for &o in s.outputs.keys() {
                let e = s.osgn.iter().find(|e| e.register == o).ok_or_else(|| format!("o{o} not in the output signature"))?;
                if !e.name.eq_ignore_ascii_case("SV_Target") {
                    return Err(format!("pixel output {}", e.name));
                }
                let loc = e.index;
                ofields.push(format!("@location({loc}) c{o}: vec4<f32>"));
                write.push(format!("    out.c{o} = bitcast<vec4<f32>>(o{o});"));
                out.outputs.push((loc, 4));
            }
            if s.depth_out {
                ofields.push("@builtin(frag_depth) depth: f32".into());
                write.push("    out.depth = bitcast<f32>(o_depth);".into());
            }
            if ofields.is_empty() {
                // a depth-only pass: WGSL needs some output; location 0 is written with nothing in it
                ofields.push("@location(0) c_: vec4<f32>".into());
            }
            let _ = writeln!(w, "struct FIn {{\n    {},\n}}", fields.join(",\n    "));
            let _ = writeln!(w, "struct FOut {{\n    {},\n}}", ofields.join(",\n    "));
            w.push_str("@fragment\nfn main(i: FIn) -> FOut {\n");
            for l in setup {
                w.push_str(&l);
                w.push('\n');
            }
            w.push_str("    vmain();\n    var out: FOut;\n");
            for l in write {
                w.push_str(&l);
                w.push('\n');
            }
            w.push_str("    return out;\n}\n");
        }
        Stage::Geometry | Stage::Hull | Stage::Domain => unreachable!(),
    }
    out.wgsl = w;
    Ok(out)
}

fn kind_ty(k: char) -> &'static str {
    match k {
        'i' => "i32",
        'u' => "u32",
        _ => "f32",
    }
}

fn dim_of(d: u32) -> Result<TexDim, String> {
    Ok(match d {
        3 | 4 => TexDim::D2,
        5 => TexDim::D3,
        6 => TexDim::Cube,
        8 => TexDim::D2Array,
        10 => TexDim::CubeArray,
        d => return Err(format!("texture dimension {d}")),
    })
}

fn unity_dim(d: i64) -> Result<TexDim, String> {
    Ok(match d {
        2 => TexDim::D2,
        3 => TexDim::D3,
        4 => TexDim::Cube,
        5 => TexDim::D2Array,
        6 => TexDim::CubeArray,
        d => return Err(format!("Unity texture dimension {d}")),
    })
}

/// The texture slots one stage needs: every texture it declares, and every texture whose paired sampler it uses (HLSL
/// `SAMPLE_TEXTURE2D(_Other, sampler_MainTex, uv)`: `s#` is `_MainTex`'s sampler state even where `_MainTex` itself is
/// not read, so its slot is bound for the sampler).
fn texture_slots(s: &StageInfo, p: &Params, plan: &mut Plan) -> Result<(), String> {
    for t in &p.textures {
        let declared = s.textures.get(&t.slot);
        let sampler_used = t.sampler.is_some_and(|sm| s.samplers.contains_key(&sm));
        if (declared.is_none() && !sampler_used) || plan.textures.iter().any(|x| x.name == t.name) {
            continue;
        }
        let n = plan.textures.len() as u32;
        plan.textures.push(TextureSlot {
            name: t.name.clone(),
            dim: unity_dim(t.dim)?,
            // a comparison sampler is bound with a depth texture (the engine's shadow slots)
            shadow: match declared {
                Some(_) => s.compared.contains(&t.slot),
                None => t.sampler.and_then(|sm| s.samplers.get(&sm)).copied().unwrap_or(false),
            },
            texture_binding: FIRST_TEXTURE_BINDING + 2 * n,
            sampler_binding: FIRST_TEXTURE_BINDING + 2 * n + 1,
            kind: declared.map_or('f', |d| d.kind),
        });
    }
    Ok(())
}

/// WebGPU's default per-stage limits (every binding is visible to every stage).
const MAX_UNIFORM_BUFFERS: usize = 12;
const MAX_TEXTURES: usize = 16;
const MAX_SAMPLERS: usize = 16;

fn err(stage: &'static str) -> impl Fn(String) -> ConvertError {
    move |message| ConvertError { stage, message, source: String::new() }
}

fn validated(stage: &'static str, wgsl: &str) -> Result<(), ConvertError> {
    validate(wgsl).map_err(|message| ConvertError { stage, message, source: wgsl.to_string() })
}

fn no_buffers(stages: &[(&Params, &'static str)]) -> Result<(), ConvertError> {
    match stages.iter().find(|(p, _)| p.buffers > 0) {
        Some(&(_, st)) => Err(err(st)("structured buffers / UAVs".into())),
        None => Ok(()),
    }
}

/// A program's stage in [`plan_bindings`]: (key index, info, parameters, stage name). Index 1 is the pixel stage, the
/// others go in the vertex or compute module.
type PlanStage<'a> = (usize, &'a StageInfo, &'a Params, &'static str);

/// The bindings of a program's stages and, per key index, the constant buffers' block keys. `storage`: the geometry
/// storage bindings follow.
fn plan_bindings(stages: &[PlanStage], storage: bool) -> Result<(Plan, [BTreeMap<u32, String>; 5]), ConvertError> {
    let mut plan = Plan::default();
    let mut keys: [BTreeMap<u32, String>; 5] = Default::default();
    for &(k, s, p, st) in stages {
        let vertex = k != 1;
        for (&slot, &declared) in &s.cbs {
            let cb = p.cbuffers.iter().find(|c| c.slot == slot).ok_or_else(|| err(st)(format!("cb{slot} has no Unity constant buffer")))?;
            let mut key = if cb.name == "$Globals" { format!("{k}:$Globals") } else { cb.name.clone() };
            let size = (declared * 16).max(cb.size.div_ceil(16) * 16).max(16);
            if let Some((_, b)) = plan.blocks.iter_mut().find(|b| b.0 == key) {
                let clash = cb.members.iter().any(|m| b.members.iter().any(|x| x.name == m.name && (x.offset != m.offset || x.components != m.components)));
                if clash {
                    key = format!("{k}:{}", cb.name);
                } else {
                    b.size = b.size.max(size);
                    for m in &cb.members {
                        if !b.members.iter().any(|x| x.name == m.name) {
                            b.members.push(m.clone());
                        }
                    }
                    b.members.sort_by_key(|m| m.offset);
                    if vertex {
                        b.vertex = true;
                    } else {
                        b.fragment = true;
                    }
                    keys[k].insert(slot, key);
                    continue;
                }
            }
            // (a renamed key may exist already: another hull phase's declaration)
            if !plan.blocks.iter().any(|b| b.0 == key) {
                let binding = FIRST_UNITY_BLOCK_BINDING + plan.blocks.len() as u32;
                plan.blocks.push((key.clone(), Block { name: cb.name.clone(), binding, size, members: cb.members.clone(), vertex, fragment: !vertex }));
            }
            keys[k].insert(slot, key);
        }
    }
    if plan.blocks.len() + 1 > MAX_UNIFORM_BUFFERS {
        return Err(err("link")(format!("{} uniform buffers", plan.blocks.len() + 1)));
    }
    // textures by Unity name (one slot for every stage), then the inline sampler states
    for &(_, s, p, _) in stages {
        texture_slots(s, p, &mut plan).map_err(err("link"))?;
    }
    let after = FIRST_TEXTURE_BINDING + 2 * plan.textures.len() as u32;
    for &(_, s, p, _) in stages {
        for &(sm, packed) in &p.samplers {
            if !s.samplers.contains_key(&sm) || p.textures.iter().any(|t| t.sampler == Some(sm) && plan.textures.iter().any(|x| x.name == t.name)) || plan.samplers.iter().any(|x| x.packed == packed) {
                continue;
            }
            let binding = after + plan.samplers.len() as u32;
            plan.samplers.push(SamplerSlot { binding, packed, comparison: s.samplers[&sm] });
        }
    }
    if plan.textures.len() > MAX_TEXTURES || plan.textures.len() + plan.samplers.len() > MAX_SAMPLERS {
        return Err(err("link")(format!("{} textures, {} samplers", plan.textures.len(), plan.textures.len() + plan.samplers.len())));
    }
    if storage && after + plan.samplers.len() as u32 > GEOMETRY_VERTEX_BINDING {
        return Err(err("link")("bindings past the geometry storage".into()));
    }
    Ok((plan, keys))
}

fn reflection(plan: Plan, inputs: Vec<VertexInput>, outputs: Vec<(u32, u32)>, geometry: Option<GeometryT>, sampled: Vec<(u32, u32)>) -> Reflection {
    Reflection { blocks: plan.blocks.into_iter().map(|(_, b)| b).collect(), textures: plan.textures, inputs, outputs, samplers: plan.samplers, d3d: true, geometry, sampled }
}

/// Translates a vertex / pixel program pair to two WGSL modules and the reflection the engine binds them by.
pub fn convert_dxbc(vs: &[u8], ps: &[u8], vs_params: &Params, ps_params: &Params) -> Result<Converted, ConvertError> {
    let v = analyze(vs, Stage::Vertex).map_err(err("vertex"))?;
    let f = analyze(ps, Stage::Fragment).map_err(err("fragment"))?;
    no_buffers(&[(vs_params, "vertex"), (ps_params, "fragment")])?;
    let (plan, keys) = plan_bindings(&[(0, &v, vs_params, "vertex"), (1, &f, ps_params, "fragment")], false)?;
    let vo = emit_stage(&v, vs_params, &plan, &keys[0], &f.inputs).map_err(err("vertex"))?;
    let fo = emit_stage(&f, ps_params, &plan, &keys[1], &BTreeMap::new()).map_err(err("fragment"))?;
    validated("vertex", &vo.wgsl)?;
    validated("fragment", &fo.wgsl)?;
    let sampled = vo.pairs.union(&fo.pairs).copied().collect();
    Ok(Converted { vertex_wgsl: vo.wgsl, fragment_wgsl: fo.wgsl, compute_wgsl: String::new(), reflection: reflection(plan, vo.inputs, fo.outputs, None, sampled) })
}

/// The storage bindings of a geometry pre-pass ([`GeometryT`]): the mesh's vertices (f32, the pack's layout) and u32
/// indices, the draw's buffer (read-write); and the draw's vertex module's read-only view of that buffer.
pub const GEOMETRY_VERTEX_BINDING: u32 = 90;
pub const GEOMETRY_INDEX_BINDING: u32 = 91;
pub const GEOMETRY_OUT_BINDING: u32 = 92;
pub const GEOMETRY_DRAW_BINDING: u32 = 93;
pub use crate::pack::GEOMETRY_WORKGROUP;
/// A point-input geometry program of at most this many output vertices runs in the draw's vertex stage, once per output
/// vertex, without a pre-pass ([`GeometryT::inline`]); more keep the pre-pass (the runs grow as 3 x (n - 2) per point).
pub const INLINE_MAX_VERTICES: u32 = 4;

/// Texture `t`'s WGSL type; its declared dimension must be its Unity parameter's (`slot`).
fn texture_wgsl(decl: &TexDecl, compared: bool, t: u32, slot: &TextureSlot) -> Result<String, String> {
    let ty = match (decl.dim, compared) {
        (3, false) => format!("texture_2d<{}>", kind_ty(decl.kind)),
        (3, true) => "texture_depth_2d".into(),
        (4, false) => format!("texture_multisampled_2d<{}>", kind_ty(decl.kind)),
        (5, false) => format!("texture_3d<{}>", kind_ty(decl.kind)),
        (6, false) => format!("texture_cube<{}>", kind_ty(decl.kind)),
        (6, true) => "texture_depth_cube".into(),
        (8, false) => format!("texture_2d_array<{}>", kind_ty(decl.kind)),
        (8, true) => "texture_depth_2d_array".into(),
        (10, false) => format!("texture_cube_array<{}>", kind_ty(decl.kind)),
        (d, c) => return Err(format!("t{t}: dimension {d}{}", if c { " compared" } else { "" })),
    };
    if slot.dim != dim_of(decl.dim)? {
        return Err(format!("t{t} ({}): declared {:?}, Unity's parameter {:?}", slot.name, dim_of(decl.dim)?, slot.dim));
    }
    Ok(ty)
}

/// A vertex input location pulled from the mesh's vertex at `gvb[o]`, in the engine's vertex layout (position / normal
/// 3 floats with w 1, the others 4; blend channels at the color's offset).
fn pulled_input(loc: u32) -> String {
    let at = match loc {
        0 => 0,
        1 => 3,
        2 => 6,
        3 => 10,
        4..=11 => 14 + 4 * (loc - 4),
        _ => 10,
    };
    if loc <= 1 {
        format!("vec4<f32>(gvb[o + {at}u], gvb[o + {}u], gvb[o + {}u], 1.0f)", at + 1, at + 2)
    } else {
        format!("vec4<f32>(gvb[o + {at}u], gvb[o + {}u], gvb[o + {}u], gvb[o + {}u])", at + 1, at + 2, at + 3)
    }
}

/// The outputs a pre-pass records per emitted vertex: SV_Position and the varyings.
fn recorded(outputs: &BTreeMap<u32, (u8, u32)>) -> Vec<u32> {
    outputs.iter().filter(|(o, (_, sys))| *sys == 1 || (*sys == 0 && **o < 16)).map(|(&o, _)| o).collect()
}

/// `gout[o + word] = {src}{register}.c` for each recorded register (4 words each, in order).
fn store_registers(w: &mut String, stored: &[u32], src: &str) {
    for (k, &o) in stored.iter().enumerate() {
        for (c, comp) in ["x", "y", "z", "w"].iter().enumerate() {
            let _ = writeln!(w, "        gout[o + {}u] = {src}{o}.{comp};", k as u32 * 4 + c as u32);
        }
    }
}

/// A combined module's constant buffers, textures and samplers, named by binding.
fn declare_bindings(w: &mut String, plan: &Plan, stages: &[(&StageInfo, &Body)]) -> Result<(), String> {
    let ubs: BTreeSet<u32> = stages.iter().flat_map(|(_, b)| b.cb.values().copied()).collect();
    for b in ubs {
        let (_, blk) = plan.blocks.iter().find(|x| x.1.binding == b).ok_or("block missing")?;
        let _ = writeln!(w, "struct Ub{b} {{ r: array<vec4<u32>, {}> }}\n@group(0) @binding({b}) var<uniform> ub{b}: Ub{b};", (blk.size / 16).max(1));
    }
    let mut tex_done: BTreeMap<u32, String> = BTreeMap::new();
    let mut smp_done: BTreeSet<u32> = BTreeSet::new();
    for (s, body) in stages {
        for (&t, decl) in &s.textures {
            let Some(&(b, k)) = body.tex.get(&t) else { continue };
            let ty = texture_wgsl(decl, s.compared.contains(&t), t, &plan.textures[k])?;
            match tex_done.get(&b) {
                Some(x) if *x != ty => return Err(format!("texture binding {b} declared {x} and {ty}")),
                Some(_) => {}
                None => {
                    let _ = writeln!(w, "@group(0) @binding({b}) var tb{b}: {ty};");
                    tex_done.insert(b, ty);
                }
            }
        }
        for (&sm, &cmp) in &s.samplers {
            let Some(&b) = body.smp.get(&sm) else { continue };
            if smp_done.insert(b) {
                let _ = writeln!(w, "@group(0) @binding({b}) var sb{b}: {};", if cmp { "sampler_comparison" } else { "sampler" });
            }
        }
    }
    Ok(())
}

/// `fn {name}()` running a stage's body.
fn stage_fn(w: &mut String, name: &str, s: &StageInfo, p: &str, body: &str) {
    let _ = writeln!(w, "fn {name}() {{");
    locals_decl(w, s, p);
    w.push_str(body);
    w.push_str("}\n");
}

/// The vertex program in a combined module: `vs_vmain()` from `vs_v#` to `vs_o#`.
fn vertex_program(w: &mut String, v: &StageInfo, body: &str) {
    icb_decl(w, v, "vs_");
    for &r in v.inputs.keys() {
        let _ = writeln!(w, "var<private> vs_v{r}: vec4<u32>;");
    }
    for &o in v.outputs.keys() {
        let _ = writeln!(w, "var<private> vs_o{o}: vec4<u32>;");
    }
    stage_fn(w, "vs_vmain", v, "vs_", body);
}

/// The vertex program's inputs from mesh vertex `vi` (`o`: its first float in `gvb`).
fn pull_inputs(w: &mut String, v: &StageInfo) -> Result<(), String> {
    for (&r, inp) in &v.inputs {
        match inp.system {
            6 => {
                let _ = writeln!(w, "        vs_v{r} = vec4<u32>(vi, 0u, 0u, 0u);");
            }
            8 => {
                let _ = writeln!(w, "        vs_v{r} = vec4<u32>(0u);");
            }
            0 => {
                let (_, _, loc) = input_semantic(v, r)?;
                let _ = writeln!(w, "        vs_v{r} = bitcast<vec4<u32>>({});", pulled_input(loc));
            }
            sys => return Err(format!("vertex input system value {sys}")),
        }
    }
    Ok(())
}

/// The draw module's output fields, its recorded varyings ((register, record word, flat)) and the position's record
/// word, from a pre-pass program's outputs (`what` names them in errors).
fn recorded_outputs(outputs: &BTreeMap<u32, (u8, u32)>, stored: &[u32], ps_modes: &BTreeMap<u32, PsInput>, what: &str) -> Result<(Vec<String>, Vec<(u32, u32, bool)>, u32), String> {
    let slot = |o: u32| stored.iter().position(|&x| x == o).map(|s| s as u32 * 4);
    let mut ofields = vec!["@builtin(position) pos: vec4<f32>".to_string()];
    let mut write = Vec::new();
    let mut pos = None;
    let mut varyings = BTreeSet::new();
    for (&o, &(_, sys)) in outputs {
        match sys {
            1 => pos = Some(o),
            2 | 3 => {}
            0 => {
                if o >= 16 {
                    return Err(format!("{what} o{o} past location 15"));
                }
                let (attr, _) = interpolation(ps_modes.get(&o).map_or(0, |m| m.mode))?;
                let flat = ps_modes.get(&o).is_some_and(|m| m.mode == 1);
                let s = slot(o).ok_or("varying not recorded")?;
                ofields.push(format!("@location({o}) {attr}l{o}: {}", if flat { "vec4<u32>" } else { "vec4<f32>" }));
                write.push((o, s, flat));
                varyings.insert(o);
            }
            sys => return Err(format!("{what} system value {sys}")),
        }
    }
    unwritten_varyings(&mut ofields, ps_modes, &varyings)?;
    let pos = slot(pos.ok_or_else(|| format!("no SV_Position {what}"))?).ok_or("SV_Position not recorded")?;
    Ok((ofields, write, pos))
}

/// The head of a draw module that reads the pre-pass records, up to its entry point's first line.
fn record_module_head(w: &mut String, ofields: &[String], per: u32) {
    w.push_str("@group(0) @binding(0) var<uniform> vivify_frame: vec4<f32>;\n");
    let _ = writeln!(w, "@group(0) @binding({GEOMETRY_DRAW_BINDING}) var<storage, read> gout: array<u32>;");
    w.push_str("fn gs_rv(i: u32) -> vec4<u32> {\n    return vec4<u32>(gout[i], gout[i + 1u], gout[i + 2u], gout[i + 3u]);\n}\n");
    let _ = writeln!(w, "struct VOut {{\n    {},\n}}", ofields.join(",\n    "));
    w.push_str("@vertex\nfn main(@builtin(vertex_index) vid: u32) -> VOut {\n");
    let _ = write!(w, "    let tri = vid / {per}u;\n    let local = vid % {per}u;\n    let k = local / 3u;\n    let c = local % 3u;\n");
}

/// The emitted vertex this invocation draws: corner `c` of the record's `k`-th strip triangle (D3D's strip order: an
/// odd triangle's first two swapped).
const SELECT_STRIP_CORNER: &str = "    var sel = 0xffffffffu;\n    var n = 0u;\n    for (var j = 2u; j < en; j = j + 1u) {\n        let s = gout[rec + 1u + j];\n        if (s >= 2u) {\n            if (n == k) {\n                let m = s - 2u;\n                if (c == 2u) {\n                    sel = j;\n                } else if ((m & 1u) == 0u) {\n                    sel = j - 2u + c;\n                } else {\n                    sel = j - 1u - c;\n                }\n                break;\n            }\n            n = n + 1u;\n        }\n    }\n";

/// The recorded varyings at `vo`, and the entry point's end.
fn record_module_tail(w: &mut String, write: &[(u32, u32, bool)]) {
    for &(o, s, flat) in write {
        if flat {
            let _ = writeln!(w, "    out.l{o} = gs_rv(vo + {s}u);");
        } else {
            let _ = writeln!(w, "    out.l{o} = bitcast<vec4<f32>>(gs_rv(vo + {s}u));");
        }
    }
    w.push_str("    return out;\n}\n");
}

/// A program with a geometry stage (points, lines or triangles in; triangle strips out) as a compute pre-pass
/// ([`GeometryT`]): per input primitive, the vertex program on its vertices (pulled from the mesh in storage), then the
/// geometry program, its emits recorded in the draw's buffer (`cut` restarts the strip; SV_PrimitiveID counts from the
/// draw's first primitive, as D3D's). The draw's vertex module returns the emitted strips' triangles,
/// `3 x (max output vertices - 2)` vertices per primitive, those not emitted degenerate.
pub fn convert_dxbc_geometry(vs: &[u8], gs: &[u8], ps: &[u8], vs_params: &Params, gs_params: &Params, ps_params: &Params) -> Result<Converted, ConvertError> {
    let v = analyze(vs, Stage::Vertex).map_err(err("vertex"))?;
    let g = analyze(gs, Stage::Geometry).map_err(err("geometry"))?;
    let f = analyze(ps, Stage::Fragment).map_err(err("fragment"))?;
    no_buffers(&[(vs_params, "vertex"), (gs_params, "geometry"), (ps_params, "fragment")])?;
    let (prim, topo, max_v) = g.gs;
    // D3D10_SB_PRIMITIVE: 1 point, 2 line, 3 triangle (no adjacency)
    let pv: u32 = match prim {
        1..=3 => prim,
        _ => return Err(err("geometry")(format!("input primitive {prim} (points, lines and triangles only)"))),
    };
    if topo != 5 {
        return Err(err("geometry")(format!("output topology {topo} (triangle strips only)")));
    }
    if !(3..=64).contains(&max_v) {
        return Err(err("geometry")(format!("{max_v} output vertices")));
    }
    let per = 3 * (max_v - 2);
    let (plan, keys) = plan_bindings(&[(0, &v, vs_params, "vertex"), (1, &f, ps_params, "fragment"), (2, &g, gs_params, "geometry")], true)?;
    let ps_modes = &f.inputs;
    let vb = emit_body(&v, vs_params, &plan, &keys[0], "vs_").map_err(err("vertex"))?;
    let gb = emit_body(&g, gs_params, &plan, &keys[2], "gs_").map_err(err("geometry"))?;
    // a primitive's record: the emitted count, each emitted vertex's strip position, the emitted vertices
    let stored = recorded(&g.outputs);
    let words = stored.len() as u32 * 4;
    let record = 1 + max_v + max_v * words;
    let inline = pv == 1 && max_v <= INLINE_MAX_VERTICES;
    // the vertex and geometry programs: an emitted vertex written into the primitive's record (`gs_rec`: its first
    // word), or (`inline`) kept when it is the invocation's triangle corner
    let programs = |inline: bool| -> Result<String, String> {
        let mut w = String::new();
        if inline {
            w.push_str("@group(0) @binding(0) var<uniform> vivify_frame: vec4<f32>;\n");
        }
        declare_bindings(&mut w, &plan, &[(&v, &vb), (&g, &gb)])?;
        let _ = writeln!(w, "@group(0) @binding({GEOMETRY_VERTEX_BINDING}) var<storage, read> gvb: array<f32>;");
        let _ = writeln!(w, "@group(0) @binding({GEOMETRY_INDEX_BINDING}) var<storage, read> gib: array<u32>;");
        if inline {
            let _ = writeln!(w, "@group(0) @binding({GEOMETRY_DRAW_BINDING}) var<storage, read> gout: array<u32>;");
        } else {
            let _ = writeln!(w, "@group(0) @binding({GEOMETRY_OUT_BINDING}) var<storage, read_write> gout: array<u32>;");
        }
        vertex_program(&mut w, &v, &vb.wgsl);
        let n_in = g.inputs.keys().max().map_or(1, |m| m + 1);
        icb_decl(&mut w, &g, "gs_");
        let _ = writeln!(w, "var<private> gs_vin: array<array<vec4<u32>, {n_in}>, {pv}>;");
        for &o in g.outputs.keys() {
            let _ = writeln!(w, "var<private> gs_o{o}: vec4<u32>;");
        }
        w.push_str("var<private> gs_prim_id: u32;\nvar<private> gs_rec: u32;\nvar<private> gs_en: u32;\nvar<private> gs_sc: u32;\n");
        if inline {
            // the last three emitted vertices (a triangle's corners) and the one this invocation draws
            let n = stored.len();
            let _ = writeln!(w, "var<private> gs_ring: array<array<vec4<u32>, {n}>, 3>;\nvar<private> gs_pick: array<vec4<u32>, {n}>;");
            w.push_str("var<private> gs_k: u32;\nvar<private> gs_c: u32;\nvar<private> gs_n: u32;\nvar<private> gs_found: bool;\n");
        }
        w.push_str("fn gs_emit() {\n");
        let _ = writeln!(w, "    if (gs_en < {max_v}u) {{");
        if inline {
            // kept when the strip's triangle `gs_k` completes: corner `gs_c` as SELECT_STRIP_CORNER picks it
            w.push_str("        let r = gs_en % 3u;\n");
            for (k, &o) in stored.iter().enumerate() {
                let _ = writeln!(w, "        gs_ring[r][{k}] = gs_o{o};");
            }
            w.push_str("        if (gs_sc >= 2u && !gs_found) {\n            if (gs_n == gs_k) {\n                let m = gs_sc - 2u;\n                var sel = gs_en;\n                if (gs_c != 2u) {\n                    if ((m & 1u) == 0u) {\n                        sel = gs_en - 2u + gs_c;\n                    } else {\n                        sel = gs_en - 1u - gs_c;\n                    }\n                }\n                gs_pick = gs_ring[sel % 3u];\n                gs_found = true;\n            }\n            gs_n = gs_n + 1u;\n        }\n");
        } else {
            let _ = writeln!(w, "        let o = gs_rec + {}u + gs_en * {words}u;", 1 + max_v);
            store_registers(&mut w, &stored, "gs_o");
            w.push_str("        gout[gs_rec + 1u + gs_en] = gs_sc;\n");
        }
        w.push_str("        gs_en = gs_en + 1u;\n        gs_sc = gs_sc + 1u;\n    }\n}\nfn gs_cut() {\n    gs_sc = 0u;\n}\n");
        stage_fn(&mut w, "gs_vmain", &g, "gs_", &gb.wgsl);
        Ok(w)
    };
    // primitive `t`'s vertices (`first`, `base`: the header's) through the vertex program into the geometry inputs
    let mut fetch = String::new();
    let _ = writeln!(fetch, "    for (var i = 0u; i < {pv}u; i = i + 1u) {{\n        let vi = u32(i32(gib[first + t * {pv}u + i]) + base);\n        let o = vi * 46u;");
    pull_inputs(&mut fetch, &v).map_err(err("geometry"))?;
    fetch.push_str("        vs_vmain();\n");
    for &r in g.inputs.keys() {
        if v.outputs.contains_key(&r) {
            let _ = writeln!(fetch, "        gs_vin[i][{r}] = vs_o{r};");
        }
    }
    fetch.push_str("    }\n");
    // the compute pre-pass: one invocation per input primitive, the header (first index, primitive count, base vertex)
    // from the buffer
    let compute = if inline {
        String::new()
    } else {
        let mut w = programs(false).map_err(err("geometry"))?;
        let _ = writeln!(w, "@compute @workgroup_size({GEOMETRY_WORKGROUP})\nfn main(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(num_workgroups) nw: vec3<u32>) {{");
        let _ = writeln!(w, "    let t = gid.x + gid.y * nw.x * {GEOMETRY_WORKGROUP}u;\n    if (t >= gout[1]) {{\n        return;\n    }}\n    let first = gout[0];\n    let base = bitcast<i32>(gout[2]);");
        w.push_str(&fetch);
        let _ = writeln!(w, "    gs_prim_id = t;\n    gs_rec = 4u + t * {record}u;\n    gs_en = 0u;\n    gs_sc = 0u;\n    gs_vmain();\n    gout[gs_rec] = gs_en;\n}}");
        w
    };
    // the draw's vertex module: one vertex of the recorded strips' triangles (`inline`: of the strips this invocation's
    // programs emit)
    let module = (|| -> Result<String, String> {
        let (ofields, write, pos) = recorded_outputs(&g.outputs, &stored, ps_modes, "geometry output")?;
        if inline {
            // per output vertex: the point (primitive `vid / per`) through both programs, its triangle `local / 3`'s
            // corner `local % 3` kept by gs_emit
            let mut w = programs(true)?;
            let _ = writeln!(w, "struct VOut {{\n    {},\n}}", ofields.join(",\n    "));
            w.push_str("@vertex\nfn main(@builtin(vertex_index) vid: u32) -> VOut {\n");
            let _ = writeln!(w, "    let t = vid / {per}u;\n    let local = vid % {per}u;\n    gs_k = local / 3u;\n    gs_c = local % 3u;\n    var out: VOut;\n    let first = gout[0];\n    let base = bitcast<i32>(gout[2]);");
            w.push_str(&fetch);
            w.push_str("    gs_prim_id = t;\n    gs_en = 0u;\n    gs_sc = 0u;\n    gs_n = 0u;\n    gs_found = false;\n    gs_vmain();\n");
            w.push_str("    if (!gs_found) {\n        // a triangle the program did not emit: degenerate, outside the clip volume\n        out.pos = vec4<f32>(0.0f, 0.0f, -2.0f, 1.0f);\n        return out;\n    }\n");
            let _ = writeln!(w, "    var p = bitcast<vec4<f32>>(gs_pick[{}u]);\n    p.y = -p.y * vivify_frame.y;\n    out.pos = p;", pos / 4);
            for (o, s, flat) in write {
                if flat {
                    let _ = writeln!(w, "    out.l{o} = gs_pick[{}u];", s / 4);
                } else {
                    let _ = writeln!(w, "    out.l{o} = bitcast<vec4<f32>>(gs_pick[{}u]);", s / 4);
                }
            }
            w.push_str("    return out;\n}\n");
            return Ok(w);
        }
        let mut w = String::new();
        record_module_head(&mut w, &ofields, per);
        let _ = writeln!(w, "    let rec = 4u + tri * {record}u;\n    let en = min(gout[rec], {max_v}u);\n    var out: VOut;");
        w.push_str(SELECT_STRIP_CORNER);
        w.push_str("    if (sel == 0xffffffffu) {\n        // a triangle the program did not emit: degenerate, outside the clip volume\n        out.pos = vec4<f32>(0.0f, 0.0f, -2.0f, 1.0f);\n        return out;\n    }\n");
        let _ = writeln!(w, "    let vo = rec + {}u + sel * {words}u;", 1 + max_v);
        let _ = writeln!(w, "    var p = bitcast<vec4<f32>>(gs_rv(vo + {pos}u));\n    p.y = -p.y * vivify_frame.y;\n    out.pos = p;");
        record_module_tail(&mut w, &write);
        Ok(w)
    })()
    .map_err(err("geometry"))?;
    let fo = emit_stage(&f, ps_params, &plan, &keys[1], &BTreeMap::new()).map_err(err("fragment"))?;
    validated("geometry", &compute)?;
    validated("geometry", &module)?;
    validated("fragment", &fo.wgsl)?;
    let sampled = [&vb.pairs, &gb.pairs, &fo.pairs].into_iter().flatten().copied().collect::<BTreeSet<_>>().into_iter().collect();
    let geometry = GeometryT {
        vertices_per_triangle: per,
        vertex_binding: GEOMETRY_VERTEX_BINDING,
        index_binding: GEOMETRY_INDEX_BINDING,
        out_binding: GEOMETRY_OUT_BINDING,
        draw_binding: GEOMETRY_DRAW_BINDING,
        primitive_vertices: pv,
        record_words: record,
        tess: None,
        inline,
    };
    Ok(Converted { vertex_wgsl: module, fragment_wgsl: fo.wgsl, compute_wgsl: compute, reflection: reflection(plan, Vec::new(), fo.outputs, Some(geometry), sampled) })
}

/// The WGSL must parse and validate (what the browser's compiler sees).
pub fn validate(wgsl: &str) -> Result<(), String> {
    let m = naga::front::wgsl::parse_str(wgsl).map_err(|e| format!("wgsl parse: {}", e.emit_to_string(wgsl)))?;
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::default())
        .validate(&m)
        .map_err(|e| format!("wgsl validate: {}", e.emit_to_string(wgsl)))?;
    Ok(())
}

/// One program stage translated alone, against an empty other stage (the census tools).
pub fn translate_alone(code: &[u8], params: &Params, stage: Stage) -> Result<String, String> {
    let s = analyze(code, stage)?;
    let mut plan = Plan::default();
    let mut keys = BTreeMap::new();
    for (&slot, &declared) in &s.cbs {
        let cb = params.cbuffers.iter().find(|c| c.slot == slot).ok_or_else(|| format!("cb{slot} has no Unity constant buffer"))?;
        let binding = FIRST_UNITY_BLOCK_BINDING + plan.blocks.len() as u32;
        let key = format!("{slot}");
        let size = (declared * 16).max(cb.size.div_ceil(16) * 16).max(16);
        plan.blocks.push((key.clone(), Block { name: cb.name.clone(), binding, size, members: cb.members.clone(), vertex: true, fragment: true }));
        keys.insert(slot, key);
    }
    texture_slots(&s, params, &mut plan)?;
    let after = FIRST_TEXTURE_BINDING + 2 * plan.textures.len() as u32;
    for &(sm, packed) in &params.samplers {
        if s.samplers.contains_key(&sm) && !plan.samplers.iter().any(|x| x.packed == packed) {
            let binding = after + plan.samplers.len() as u32;
            plan.samplers.push(SamplerSlot { binding, packed, comparison: s.samplers[&sm] });
        }
    }
    let out = emit_stage(&s, params, &plan, &keys, &BTreeMap::new())?;
    validate(&out.wgsl)?;
    Ok(out.wgsl)
}
