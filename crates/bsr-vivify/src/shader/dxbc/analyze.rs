use std::collections::{BTreeMap, BTreeSet};

use super::decode::{
    chunks, signature, tokenize, Instruction, Operand, RegisterIndex, Selection, SigElement,
    OPERAND_DOMAIN, OPERAND_FORK_IID, OPERAND_ICP, OPERAND_INPUT, OPERAND_JOIN_IID, OPERAND_OCP,
    OPERAND_OUTPUT, OPERAND_OUTPUT_CP_ID, OPERAND_OUTPUT_DEPTH, OPERAND_PC, OPERAND_PRIMITIVE_ID,
    OPERAND_RESOURCE,
};
use super::opcodes::opcode_name;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    Vertex,
    Fragment,
    Geometry,
    Hull,
    Domain,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Phase {
    None,
    ControlPoint,
    Fork,
    Join,
}

/// D3D11.3 functional spec 11.7.15
#[derive(Clone, Copy, Debug)]
pub(super) struct TessDecls {
    pub(super) input_cps: u32,
    pub(super) output_cps: u32,
    /// D3D11_SB_TESSELLATOR_DOMAIN: 1 isoline, 2 tri, 3 quad
    pub(super) domain: u32,
    /// D3D11_SB_TESSELLATOR_PARTITIONING: 1 integer, 2 pow2, 3 fractional_odd, 4 fractional_even
    pub(super) partitioning: u32,
    /// D3D11_SB_TESSELLATOR_OUTPUT_PRIMITIVE: 1 point, 2 line, 3 triangle_cw, 4 triangle_ccw
    pub(super) primitive: u32,
    pub(super) max_factor: f32,
}

impl Default for TessDecls {
    fn default() -> Self {
        TessDecls {
            input_cps: 0,
            output_cps: 0,
            domain: 0,
            partitioning: 0,
            primitive: 0,
            max_factor: 64.0,
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct TexDecl {
    /// D3D10_SB_RESOURCE_DIMENSION: 3 2D, 4 2D MS, 5 3D, 6 cube, 8 2D array, 10 cube array
    pub(super) dim: u32,
    pub(super) kind: char,
}

/// `mode`: the pixel stage's D3D10_SB_INTERPOLATION_MODE
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct PsInput {
    pub(super) mode: u32,
    pub(super) system: u32,
    pub(super) mask: u8,
}

pub(super) struct StageInfo {
    pub(super) stage: Stage,
    pub(super) insts: Vec<Instruction>,
    pub(super) icb: Vec<u32>,
    pub(super) temps: u32,
    pub(super) indexables: Vec<(u32, u32)>,
    pub(super) cbs: BTreeMap<u32, u32>,
    pub(super) textures: BTreeMap<u32, TexDecl>,
    pub(super) samplers: BTreeMap<u32, bool>,
    pub(super) compared: BTreeSet<u32>,
    pub(super) inputs: BTreeMap<u32, PsInput>,
    pub(super) outputs: BTreeMap<u32, (u8, u32)>,
    pub(super) depth_out: bool,
    pub(super) isgn: Vec<SigElement>,
    pub(super) osgn: Vec<SigElement>,
    pub(super) gs: (u32, u32, u32),
    pub(super) phase: Phase,
    pub(super) tess: TessDecls,
    pub(super) tin: BTreeMap<(u32, u32), u8>,
    pub(super) sysouts: Vec<(u32, u32, u8)>,
}

fn parse_program(
    code: &[u8],
) -> Result<
    (
        u32,
        Vec<Instruction>,
        Vec<u32>,
        Vec<SigElement>,
        Vec<SigElement>,
    ),
    String,
> {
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

pub(super) fn analyze(code: &[u8], expect: Stage) -> Result<StageInfo, String> {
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
        return Err(format!(
            "{stage:?} program where a {expect:?} one was expected"
        ));
    }
    analyze_insts(stage, Phase::None, insts, icb, isgn, osgn)
}

/// D3D11.3 functional spec 10.6: the declarations before the first phase go with every phase.
pub(super) fn analyze_hull(code: &[u8]) -> Result<Vec<(StageInfo, u32)>, String> {
    let (ptype, insts, icb, isgn, osgn) = parse_program(code)?;
    if ptype != 3 {
        return Err(format!(
            "program type {ptype} where a hull program was expected"
        ));
    }
    let mut globals: Vec<Instruction> = Vec::new();
    let mut phases: Vec<(Phase, Vec<Instruction>, u32)> = Vec::new();
    for inst in insts {
        match inst.op {
            113 => {}
            114 => phases.push((Phase::ControlPoint, Vec::new(), 1)),
            115 => phases.push((Phase::Fork, Vec::new(), 1)),
            116 => phases.push((Phase::Join, Vec::new(), 1)),
            153 | 154 => {
                let n = inst.raw.first().copied().unwrap_or(1);
                phases
                    .last_mut()
                    .ok_or("an instance count outside a phase")?
                    .2 = n;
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
        out.push((
            analyze_insts(
                Stage::Hull,
                phase,
                all,
                icb.clone(),
                isgn.clone(),
                osgn.clone(),
            )?,
            n,
        ));
    }
    Ok(out)
}

fn analyze_insts(
    stage: Stage,
    phase: Phase,
    insts: Vec<Instruction>,
    icb: Vec<u32>,
    isgn: Vec<SigElement>,
    osgn: Vec<SigElement>,
) -> Result<StageInfo, String> {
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
            Some(RegisterIndex::Immediate(i)) => *i,
            _ => 0,
        }
    };
    let mask = |o: &Operand| match o.sel {
        Selection::Mask(m) => m,
        _ => 0xf,
    };
    let tessellating = matches!(stage, Stage::Hull | Stage::Domain);
    for inst in insts {
        let ctrl = (inst.tok >> 11) & 0x1fff;
        match inst.op {
            147 if tessellating => s.tess.input_cps = ctrl & 0x3f,
            148 if tessellating => s.tess.output_cps = ctrl & 0x3f,
            149 if tessellating => s.tess.domain = ctrl & 3,
            150 if tessellating => s.tess.partitioning = ctrl & 7,
            151 if tessellating => s.tess.primitive = ctrl & 7,
            152 if tessellating => {
                s.tess.max_factor = f32::from_bits(inst.raw.first().copied().unwrap_or(0x4280_0000))
            }
            // dcl_index_range: a hull phase's relative output indexing (`o[r0.x + 0]`); its outputs
            // are an array anyway
            91 if tessellating => {}
            95..=97 if tessellating => {
                let o = &inst.ops[0];
                match o.ty {
                    OPERAND_ICP | OPERAND_OCP => {
                        let r = match o.idx.get(1) {
                            Some(RegisterIndex::Immediate(r)) => *r,
                            _ => {
                                return Err(
                                    "a control point input without a literal register".into()
                                )
                            }
                        };
                        *s.tin.entry((o.ty, r)).or_default() |= mask(o);
                    }
                    OPERAND_PC => *s.tin.entry((OPERAND_PC, reg(o))).or_default() |= mask(o),
                    OPERAND_DOMAIN | OPERAND_OUTPUT_CP_ID | OPERAND_FORK_IID | OPERAND_JOIN_IID
                    | OPERAND_PRIMITIVE_ID => {}
                    t => return Err(format!("tessellation input operand type {t}")),
                }
            }
            104 => s.temps = inst.raw.first().copied().unwrap_or(0),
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
            95..=97 if stage == Stage::Geometry => {
                let o = &inst.ops[0];
                match (o.ty, o.idx.get(1)) {
                    (OPERAND_INPUT, Some(RegisterIndex::Immediate(r))) => {
                        let e = s.inputs.entry(*r).or_default();
                        e.mask |= mask(o);
                        if inst.op != 95 {
                            e.system = inst.raw.first().copied().unwrap_or(0);
                        }
                    }
                    (OPERAND_PRIMITIVE_ID, _) => {}
                    (t, _) => return Err(format!("geometry input operand type {t}")),
                }
            }
            89 => {
                let o = &inst.ops[0];
                let size = match o.idx.get(1) {
                    Some(RegisterIndex::Immediate(n)) => *n,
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
                if o.ty == OPERAND_INPUT {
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
                if o.ty != OPERAND_INPUT {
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
                    OPERAND_OUTPUT => {
                        let sys = if inst.op == 101 {
                            0
                        } else {
                            inst.raw.first().copied().unwrap_or(0)
                        };
                        let e = s.outputs.entry(reg(o)).or_insert((0, 0));
                        e.0 |= mask(o);
                        if sys != 0 {
                            e.1 = sys;
                        }
                        if sys != 0 && tessellating {
                            s.sysouts.push((sys, reg(o), mask(o)));
                        }
                    }
                    OPERAND_OUTPUT_DEPTH => s.depth_out = true,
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
        let plain = s.insts.iter().any(|i| {
            matches!(i.op, 45 | 61 | 69 | 72 | 73 | 74)
                && i.ops
                    .iter()
                    .any(|o| o.ty == OPERAND_RESOURCE && reg(o) == *t)
        });
        if plain {
            return Err(format!("t{t} read both with and without comparison"));
        }
    }
    Ok(s)
}
