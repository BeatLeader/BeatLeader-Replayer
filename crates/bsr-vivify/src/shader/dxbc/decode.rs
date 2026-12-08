use std::fmt::Write as _;

use super::emit::{comp, swz_letters};
use super::opcodes::opcode_name;

fn u32_at(b: &[u8], o: usize) -> Result<u32, String> {
    b.get(o..o + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or_else(|| "DXBC truncated".to_string())
}

pub fn chunks(c: &[u8]) -> Result<Vec<([u8; 4], &[u8])>, String> {
    if c.get(..4) != Some(b"DXBC") {
        return Err("not a DXBC container".into());
    }
    let n = u32_at(c, 28)? as usize;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let off = u32_at(c, 32 + 4 * i)? as usize;
        let tag: [u8; 4] = c
            .get(off..off + 4)
            .ok_or("DXBC truncated")?
            .try_into()
            .unwrap();
        let len = u32_at(c, off + 4)? as usize;
        out.push((
            tag,
            c.get(off + 8..off + 8 + len)
                .ok_or("DXBC chunk truncated")?,
        ));
    }
    Ok(out)
}

#[derive(Debug, Clone)]
pub struct SigElement {
    pub name: String,
    pub index: u32,
    /// D3D_NAME: 0 undefined, 1 position, 6 vertex id, 8 instance id, 9 is front face, 64 target,
    /// 65 depth ...
    pub system: u32,
    /// 1 uint, 2 sint, 3 float
    pub component_type: u32,
    pub register: u32,
    pub mask: u8,
}

/// `ISGN` / `OSGN`: 24-byte elements, `OSG5`: a stream first (28), `ISG1` / `OSG1`: 32.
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
        let name: String = body
            .get(name_off..)
            .unwrap_or(&[])
            .iter()
            .take_while(|&&b| b != 0)
            .map(|&b| b as char)
            .collect();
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
pub(super) enum Selection {
    Mask(u8),
    Swizzle([u8; 4]),
    Component(u8),
}

#[derive(Clone, Debug)]
pub(super) enum RegisterIndex {
    Immediate(u32),
    Relative(u32, Box<Operand>),
}

#[derive(Clone, Debug)]
pub(super) struct Operand {
    pub(super) ty: u32,
    pub(super) sel: Selection,
    pub(super) idx: Vec<RegisterIndex>,
    pub(super) imm: Vec<u32>,
    pub(super) neg: bool,
    pub(super) abs: bool,
}

// D3D10_SB_OPERAND_TYPE
pub(super) const OPERAND_TEMP: u32 = 0;

pub(super) const OPERAND_INPUT: u32 = 1;

pub(super) const OPERAND_OUTPUT: u32 = 2;

pub(super) const OPERAND_INDEXABLE_TEMP: u32 = 3;

pub(super) const OPERAND_IMM32: u32 = 4;

pub(super) const OPERAND_SAMPLER: u32 = 6;

pub(super) const OPERAND_RESOURCE: u32 = 7;

pub(super) const OPERAND_CB: u32 = 8;

pub(super) const OPERAND_ICB: u32 = 9;

pub(super) const OPERAND_PRIMITIVE_ID: u32 = 11;

pub(super) const OPERAND_OUTPUT_DEPTH: u32 = 12;

pub(super) const OPERAND_NULL: u32 = 13;

pub(super) const OPERAND_OUTPUT_CP_ID: u32 = 22;

pub(super) const OPERAND_FORK_IID: u32 = 23;

pub(super) const OPERAND_JOIN_IID: u32 = 24;

pub(super) const OPERAND_ICP: u32 = 25;

pub(super) const OPERAND_OCP: u32 = 26;

pub(super) const OPERAND_PC: u32 = 27;

pub(super) const OPERAND_DOMAIN: u32 = 28;

#[derive(Clone, Debug)]
pub(super) struct Instruction {
    pub(super) op: u32,
    pub(super) tok: u32,
    ext: Vec<u32>,
    pub(super) ops: Vec<Operand>,
    pub(super) raw: Vec<u32>,
}

struct TokenReader<'a> {
    t: &'a [u32],
    p: usize,
    end: usize,
}

impl TokenReader<'_> {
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
                0 => Selection::Mask(((t >> 4) & 0xf) as u8),
                1 => Selection::Swizzle([
                    ((t >> 4) & 3) as u8,
                    ((t >> 6) & 3) as u8,
                    ((t >> 8) & 3) as u8,
                    ((t >> 10) & 3) as u8,
                ]),
                2 => Selection::Component(((t >> 4) & 3) as u8),
                _ => return Err("operand selection mode 3".into()),
            }
        } else {
            Selection::Component(0)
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
        if ty == OPERAND_IMM32 {
            for _ in 0..comps.max(1) {
                imm.push(self.next()?);
            }
        } else if ty == 5 {
            return Err("64-bit immediate".into());
        }
        let mut idx = Vec::new();
        for &rep in reps.iter().take(dims) {
            idx.push(match rep {
                0 => RegisterIndex::Immediate(self.next()?),
                2 => RegisterIndex::Relative(0, Box::new(self.operand()?)),
                3 => {
                    let i = self.next()?;
                    RegisterIndex::Relative(i, Box::new(self.operand()?))
                }
                r => return Err(format!("index representation {r}")),
            });
        }
        Ok(Operand {
            ty,
            sel,
            idx,
            imm,
            neg,
            abs,
        })
    }
}

const OPCODE_CUSTOMDATA: u32 = 53;

pub(super) fn texel_offset(inst: &Instruction) -> Option<[i32; 3]> {
    let e = inst.ext.iter().find(|e| *e & 0x3f == 1)?;
    let o = [e >> 9, e >> 13, e >> 17].map(|v| ((v & 0xf) as i32) << 28 >> 28);
    (o != [0, 0, 0]).then_some(o)
}

pub fn listing(code: &[u8]) -> Result<String, String> {
    let cs = chunks(code)?;
    let prog = cs
        .iter()
        .find(|(t, _)| t == b"SHDR" || t == b"SHEX")
        .map(|c| c.1)
        .ok_or("no SHDR / SHEX chunk")?;
    let (ptype, insts, icb) = tokenize(prog)?;
    fn op(o: &Operand) -> String {
        let name = match o.ty {
            OPERAND_TEMP => "r".to_string(),
            OPERAND_INPUT => "v".to_string(),
            OPERAND_OUTPUT => "o".to_string(),
            OPERAND_INDEXABLE_TEMP => "x".to_string(),
            OPERAND_IMM32 => {
                return format!(
                    "l({})",
                    o.imm
                        .iter()
                        .map(|v| format!("{v:#x}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
            OPERAND_SAMPLER => "s".to_string(),
            OPERAND_RESOURCE => "t".to_string(),
            OPERAND_CB => "cb".to_string(),
            OPERAND_ICB => "icb".to_string(),
            OPERAND_NULL => return "null".to_string(),
            t => format!("ty{t}:"),
        };
        let idx: Vec<String> = o
            .idx
            .iter()
            .map(|i| match i {
                RegisterIndex::Immediate(n) => format!("[{n}]"),
                RegisterIndex::Relative(n, r) => format!("[{} + {n}]", op(r)),
            })
            .collect();
        let sel = match o.sel {
            Selection::Mask(m) => format!(".m{m:x}"),
            Selection::Swizzle(s) => format!(".{}", swz_letters(s)),
            Selection::Component(c) => format!(".{}", comp(c as usize)),
        };
        let m = if o.neg { "-" } else { "" };
        if o.abs {
            format!("{m}|{name}{}{sel}|", idx.join(""))
        } else {
            format!("{m}{name}{}{sel}", idx.join(""))
        }
    }
    let mut s = format!(
        "program type {ptype}, {} instructions, icb {} words\n",
        insts.len(),
        icb.len()
    );
    for i in &insts {
        let ops: Vec<String> = i.ops.iter().map(op).collect();
        let off = texel_offset(i)
            .map(|o| format!(" aoffimmi({}, {}, {})", o[0], o[1], o[2]))
            .unwrap_or_default();
        let _ = writeln!(
            s,
            "{}{off} {} {:?} ctrl {:#x}",
            opcode_name(i.op),
            ops.join(", "),
            i.raw,
            (i.tok >> 11) & 0x1fff
        );
    }
    Ok(s)
}

/// Program type 0 pixel, 1 vertex, 2 geometry, 3 hull, 4 domain.
pub(super) fn tokenize(body: &[u8]) -> Result<(u32, Vec<Instruction>, Vec<u32>), String> {
    let t: Vec<u32> = body
        .chunks_exact(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect();
    let version = *t.first().ok_or("empty program")?;
    let len = (*t.get(1).ok_or("empty program")? as usize).min(t.len());
    let mut out = Vec::new();
    let mut icb = Vec::new();
    let mut i = 2;
    while i < len {
        let tok = t[i];
        let op = tok & 0x7ff;
        if op == OPCODE_CUSTOMDATA {
            let n = *t.get(i + 1).ok_or("customdata truncated")? as usize;
            if tok >> 11 == 3 {
                icb = t
                    .get(i + 2..i + n)
                    .ok_or("immediate constant buffer truncated")?
                    .to_vec();
            }
            i += n.max(2);
            continue;
        }
        let n = ((tok >> 24) & 0x7f) as usize;
        if n == 0 {
            return Err(format!("opcode {op}: zero length"));
        }
        let mut s = TokenReader {
            t: &t,
            p: i + 1,
            end: (i + n).min(len),
        };
        let mut ext = Vec::new();
        let mut more = tok >> 31 != 0;
        while more {
            let e = s.next()?;
            ext.push(e);
            more = e >> 31 != 0;
        }
        let mut ops = Vec::new();
        match op {
            // declarations without operands: dcl_temps, dcl_indexable_temp, dcl_global_flags, the
            // geometry ones, the hull phase markers, the tessellator state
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
        out.push(Instruction {
            op,
            tok,
            ext,
            ops,
            raw,
        });
        i += n;
    }
    Ok((version >> 16, out, icb))
}
