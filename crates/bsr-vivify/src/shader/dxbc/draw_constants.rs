use std::collections::{BTreeMap, BTreeSet};

use super::analyze::{PsInput, Stage, StageInfo};
use super::bindings::ProgramBindings;
use super::decode::{
    Instruction, Operand, RegisterIndex, Selection, OPERAND_CB, OPERAND_ICB, OPERAND_IMM32,
    OPERAND_NULL, OPERAND_OUTPUT, OPERAND_TEMP,
};
use super::params::Params;
use super::stage::{emit_named_body, Body};
use super::varyings::PackedVaryings;

/// Vertex outputs computed from constants alone (constant buffers, the immediate constant buffer,
/// literals) hold one value per draw. When the pixel inputs need more inter-stage locations than
/// WebGPU has, the pixel stage computes those components itself from the vertex program's
/// instructions that produce them.
pub(super) struct DrawConstants {
    /// pixel input register -> the components computed in the pixel stage
    pub(super) computed: BTreeMap<u32, u8>,
    /// the pixel inputs still passed from the vertex stage
    pub(super) passed: BTreeMap<u32, PsInput>,
    pub(super) slice: StageInfo,
}

#[derive(Clone, Copy)]
enum Shape {
    PerComponent,
    Dot(usize),
}

const IF: u32 = 31;
const ELSE: u32 = 18;
const ENDIF: u32 = 21;
const RET: u32 = 62;
const NOP: u32 = 58;

fn shape(op: u32) -> Option<Shape> {
    match op {
        15 => Some(Shape::Dot(2)),
        16 => Some(Shape::Dot(3)),
        17 => Some(Shape::Dot(4)),
        0
        | 1
        | 14
        | 24..=30
        | 32..=43
        | 47
        | 49..=52
        | 54..=57
        | 59
        | 60
        | 64..=68
        | 75
        | 77..=87
        | 129..=131
        | 134
        | 140 => Some(Shape::PerComponent),
        _ => None,
    }
}

fn destinations(op: u32) -> usize {
    match op {
        38 | 77 | 78 | 81 => 2,
        _ => 1,
    }
}

fn swizzle(o: &Operand) -> [u8; 4] {
    match o.sel {
        Selection::Swizzle(s) => s,
        Selection::Component(c) => [c; 4],
        Selection::Mask(_) => [0, 1, 2, 3],
    }
}

fn register(o: &Operand) -> Option<u32> {
    match o.idx.first() {
        Some(RegisterIndex::Immediate(r)) => Some(*r),
        _ => None,
    }
}

fn written_mask(o: &Operand) -> u8 {
    match o.sel {
        Selection::Mask(m) => m,
        _ => 0xf,
    }
}

fn relative_indices(o: &Operand) -> impl Iterator<Item = &Operand> {
    o.idx.iter().filter_map(|i| match i {
        RegisterIndex::Relative(_, inner) => Some(inner.as_ref()),
        RegisterIndex::Immediate(_) => None,
    })
}

/// Bit c: component c varies across the draw's vertices.
#[derive(Clone)]
struct Variance {
    temps: Vec<u8>,
    /// register -> (written, varying)
    outputs: BTreeMap<u32, (u8, u8)>,
}

impl Variance {
    fn merge(&mut self, other: &Variance) {
        for (t, o) in self.temps.iter_mut().zip(&other.temps) {
            *t |= o;
        }
        for (&r, &(w, v)) in &other.outputs {
            let e = self.outputs.entry(r).or_insert((0, 0));
            e.0 |= w;
            e.1 |= v;
        }
    }

    /// per swizzle position: whether the component read there varies
    fn source(&self, o: &Operand) -> [bool; 4] {
        if relative_indices(o).any(|i| self.source(i)[0]) {
            return [true; 4];
        }
        let sw = swizzle(o);
        match o.ty {
            OPERAND_TEMP => {
                let bits = register(o)
                    .and_then(|r| self.temps.get(r as usize))
                    .copied()
                    .unwrap_or(0xf);
                sw.map(|c| bits >> c & 1 != 0)
            }
            OPERAND_CB | OPERAND_ICB | OPERAND_IMM32 => [false; 4],
            _ => [true; 4],
        }
    }
}

struct Branch {
    condition_varies: bool,
    entry: Variance,
    then_end: Option<Variance>,
}

/// Straight code and if / else only; `None` for anything else.
struct ConstantOutputs {
    outputs: BTreeMap<u32, u8>,
    /// per instruction: an `if` whose condition varies
    varying_branches: Vec<bool>,
    /// the instructions before the program's `ret`
    end: usize,
}

fn constant_outputs(v: &StageInfo) -> Option<ConstantOutputs> {
    let mut state = Variance {
        temps: vec![0; v.temps as usize],
        outputs: BTreeMap::new(),
    };
    let mut branches: Vec<Branch> = Vec::new();
    let mut varying_branches = vec![false; v.insts.len()];
    let mut end = v.insts.len();
    for (i, inst) in v.insts.iter().enumerate() {
        match inst.op {
            NOP => {}
            RET if branches.is_empty() => {
                end = i;
                break;
            }
            IF => {
                let condition_varies = state.source(inst.ops.first()?)[0]
                    || branches.iter().any(|b| b.condition_varies);
                varying_branches[i] = condition_varies;
                branches.push(Branch {
                    condition_varies,
                    entry: state.clone(),
                    then_end: None,
                });
            }
            ELSE => {
                let b = branches.last_mut()?;
                b.then_end = Some(state.clone());
                state = b.entry.clone();
            }
            ENDIF => {
                let b = branches.pop()?;
                state.merge(b.then_end.as_ref().unwrap_or(&b.entry));
            }
            op => {
                let shape = shape(op)?;
                let n = destinations(op);
                let sources: Vec<[bool; 4]> =
                    inst.ops.get(n..)?.iter().map(|o| state.source(o)).collect();
                let control = branches.last().is_some_and(|b| b.condition_varies);
                for d in inst.ops.get(..n)? {
                    if d.ty == OPERAND_NULL {
                        continue;
                    }
                    let mask = written_mask(d);
                    let mut varying = 0u8;
                    for c in 0..4 {
                        let from = match shape {
                            Shape::PerComponent => sources.iter().any(|s| s[c]),
                            Shape::Dot(k) => sources.iter().any(|s| s[..k].iter().any(|&x| x)),
                        };
                        if mask >> c & 1 != 0 && (control || from) {
                            varying |= 1 << c;
                        }
                    }
                    match d.ty {
                        OPERAND_TEMP => {
                            let t = state.temps.get_mut(register(d)? as usize)?;
                            *t = (*t & !mask) | varying;
                        }
                        OPERAND_OUTPUT => {
                            let e = state.outputs.entry(register(d)?).or_insert((0, 0));
                            e.0 |= mask;
                            e.1 = (e.1 & !mask) | varying;
                        }
                        // indexable temps: their reads count as varying
                        _ => {}
                    }
                }
            }
        }
    }
    if !branches.is_empty() {
        return None;
    }
    Some(ConstantOutputs {
        outputs: state
            .outputs
            .iter()
            .map(|(&r, &(w, v))| (r, w & !v))
            .filter(|(_, m)| *m != 0)
            .collect(),
        varying_branches,
        end,
    })
}

fn null_operand() -> Operand {
    Operand {
        ty: OPERAND_NULL,
        sel: Selection::Mask(0),
        idx: Vec::new(),
        imm: Vec::new(),
        neg: false,
        abs: false,
    }
}

struct Liveness {
    temps: Vec<u8>,
    outputs: BTreeMap<u32, u8>,
}

impl Liveness {
    fn read(&mut self, o: &Operand, components: impl Iterator<Item = u8>) {
        for i in relative_indices(o) {
            self.read(i, std::iter::once(0));
        }
        if o.ty != OPERAND_TEMP {
            return;
        }
        let sw = swizzle(o);
        if let Some(t) = register(o).and_then(|r| self.temps.get_mut(r as usize)) {
            for c in components {
                *t |= 1 << sw[c as usize];
            }
        }
    }

    fn live(&mut self, d: &Operand) -> Option<&mut u8> {
        match d.ty {
            OPERAND_TEMP => self.temps.get_mut(register(d)? as usize),
            OPERAND_OUTPUT => self.outputs.get_mut(&register(d)?),
            _ => None,
        }
    }
}

/// The instructions the computed outputs need, write masks narrowed to them. A branch whose
/// condition varies writes nothing they need (what it writes varies).
fn slice(
    v: &StageInfo,
    found: &ConstantOutputs,
    outputs: &BTreeMap<u32, u8>,
) -> Option<Vec<Instruction>> {
    let mut live = Liveness {
        temps: vec![0; v.temps as usize],
        outputs: outputs.clone(),
    };
    let mut kept: Vec<Instruction> = Vec::new();
    let mut blocks: Vec<usize> = Vec::new();
    for (i, inst) in v.insts[..found.end].iter().enumerate().rev() {
        match inst.op {
            NOP => {}
            ENDIF => {
                kept.push(inst.clone());
                blocks.push(kept.len());
            }
            ELSE => kept.push(inst.clone()),
            IF => {
                let start = blocks.pop()?;
                let body = kept[start..]
                    .iter()
                    .any(|k| !matches!(k.op, IF | ELSE | ENDIF));
                if found.varying_branches[i] && body {
                    return None;
                }
                if body {
                    live.read(inst.ops.first()?, std::iter::once(0));
                    kept.push(inst.clone());
                } else {
                    kept.truncate(start - 1);
                }
            }
            op => {
                let shape = shape(op)?;
                let n = destinations(op);
                let inside = !blocks.is_empty();
                let mut copy = inst.clone();
                let mut needed_any = 0u8;
                for d in copy.ops.iter_mut().take(n) {
                    let mask = written_mask(d);
                    let need = match live.live(d) {
                        Some(l) => {
                            let need = *l & mask;
                            if !inside {
                                *l &= !need;
                            }
                            need
                        }
                        None => 0,
                    };
                    if need == 0 {
                        *d = null_operand();
                    } else {
                        d.sel = Selection::Mask(need);
                    }
                    needed_any |= need;
                }
                if needed_any == 0 {
                    continue;
                }
                for s in &inst.ops[n..] {
                    match shape {
                        Shape::PerComponent => {
                            live.read(s, (0..4u8).filter(|c| needed_any >> c & 1 != 0))
                        }
                        Shape::Dot(k) => live.read(s, 0..k as u8),
                    }
                }
                kept.push(copy);
            }
        }
    }
    kept.reverse();
    Some(kept)
}

fn constant_buffer_slots(insts: &[Instruction]) -> BTreeSet<u32> {
    fn visit(o: &Operand, out: &mut BTreeSet<u32>) {
        if o.ty == OPERAND_CB {
            if let Some(r) = register(o) {
                out.insert(r);
            }
        }
        for i in relative_indices(o) {
            visit(i, out);
        }
    }
    let mut out = BTreeSet::new();
    for inst in insts {
        for o in &inst.ops {
            visit(o, &mut out);
        }
    }
    out
}

impl DrawConstants {
    /// `None` when the pixel inputs fit as they are.
    pub(super) fn when_needed(
        v: &StageInfo,
        f: &StageInfo,
    ) -> Result<Option<DrawConstants>, String> {
        let why = match PackedVaryings::new(&f.inputs) {
            Ok(_) => return Ok(None),
            Err(why) => why,
        };
        let Some(found) = constant_outputs(v) else {
            return Err(why);
        };
        let mut computed = BTreeMap::new();
        let mut passed = BTreeMap::new();
        for (&r, input) in &f.inputs {
            let mask = if input.system == 0 {
                input.mask & found.outputs.get(&r).copied().unwrap_or(0)
            } else {
                0
            };
            if mask != 0 {
                computed.insert(r, mask);
            }
            if input.mask & !mask != 0 || input.system != 0 {
                passed.insert(
                    r,
                    PsInput {
                        mask: input.mask & !mask,
                        ..*input
                    },
                );
            }
        }
        if computed.is_empty() {
            return Err(why);
        }
        let components: u32 = computed.values().map(|m| m.count_ones()).sum();
        PackedVaryings::always(&passed)
            .map_err(|e| format!("{e} ({components} constant components computed per pixel)"))?;
        let insts = slice(v, &found, &computed).ok_or(why)?;
        let slice = StageInfo {
            stage: Stage::Vertex,
            insts,
            icb: v.icb.clone(),
            temps: v.temps,
            indexables: v.indexables.clone(),
            cbs: v.cbs.clone(),
            textures: BTreeMap::new(),
            samplers: BTreeMap::new(),
            compared: BTreeSet::new(),
            inputs: v.inputs.clone(),
            outputs: v.outputs.clone(),
            depth_out: false,
            isgn: v.isgn.clone(),
            osgn: v.osgn.clone(),
            gs: v.gs,
            phase: v.phase,
            tess: v.tess,
            tin: BTreeMap::new(),
            sysouts: Vec::new(),
        };
        Ok(Some(DrawConstants {
            computed,
            passed,
            slice,
        }))
    }

    /// The slice's code for the pixel module; the vertex stage's constant buffers it reads become
    /// visible to the pixel stage.
    pub(super) fn emitted(
        self,
        params: &Params,
        plan: &mut ProgramBindings,
        keys: &BTreeMap<u32, String>,
    ) -> Result<EmittedConstants, String> {
        let slots = constant_buffer_slots(&self.slice.insts);
        let read: BTreeMap<u32, String> = keys
            .iter()
            .filter(|(slot, _)| slots.contains(slot))
            .map(|(&slot, key)| (slot, key.clone()))
            .collect();
        for key in read.values() {
            if let Some((_, b)) = plan.blocks.iter_mut().find(|b| &b.0 == key) {
                b.fragment = true;
            }
        }
        let body = emit_named_body(&self.slice, params, plan, &read, "vs_", true)?;
        Ok(EmittedConstants {
            constants: self,
            body,
        })
    }
}

pub(super) struct EmittedConstants {
    pub(super) constants: DrawConstants,
    pub(super) body: Body,
}
