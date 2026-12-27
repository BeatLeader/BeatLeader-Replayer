use std::collections::{BTreeMap, BTreeSet};

use super::analyze::{Phase, Stage, StageInfo, TexDecl};
use super::decode::{
    texel_offset, Instruction, Operand, RegisterIndex, Selection, OPERAND_CB, OPERAND_DOMAIN,
    OPERAND_FORK_IID, OPERAND_ICB, OPERAND_ICP, OPERAND_IMM32, OPERAND_INDEXABLE_TEMP,
    OPERAND_INPUT, OPERAND_JOIN_IID, OPERAND_NULL, OPERAND_OCP, OPERAND_OUTPUT,
    OPERAND_OUTPUT_CP_ID, OPERAND_OUTPUT_DEPTH, OPERAND_PC, OPERAND_PRIMITIVE_ID, OPERAND_RESOURCE,
    OPERAND_SAMPLER, OPERAND_TEMP,
};
use super::opcodes::opcode_name;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum ScalarType {
    Float,
    Int,
    Uint,
}

impl ScalarType {
    fn vec(self) -> &'static str {
        match self {
            ScalarType::Float => "vec4<f32>",
            ScalarType::Int => "vec4<i32>",
            ScalarType::Uint => "vec4<u32>",
        }
    }
}

pub(super) fn swz_letters(s: [u8; 4]) -> String {
    s.iter().map(|&c| b"xyzw"[c as usize & 3] as char).collect()
}

pub(super) fn comp(c: usize) -> char {
    b"xyzw"[c & 3] as char
}

/// Subnormals, infinities and NaNs as their bits.
pub(super) fn f32_lit(bits: u32) -> String {
    let f = f32::from_bits(bits);
    if f.is_normal() || f == 0.0 {
        crate::shader::literals::f32_literal(f)
    } else {
        format!("bitcast<f32>({bits:#x}u)")
    }
}

pub(super) fn i32_lit(bits: u32) -> String {
    let i = bits as i32;
    if i == i32::MIN {
        "bitcast<i32>(0x80000000u)".into()
    } else {
        format!("{i}i")
    }
}

pub(super) struct Emitter<'a> {
    pub(super) s: &'a StageInfo,
    pub(super) cb_binding: BTreeMap<u32, u32>,
    pub(super) tex_binding: BTreeMap<u32, (u32, usize)>,
    pub(super) tex_layer: BTreeMap<u32, u32>,
    pub(super) smp_binding: BTreeMap<u32, u32>,
    pub(super) folded: BTreeMap<u32, [f32; 4]>,
    pub(super) out: String,
    pub(super) depth: usize,
    pub(super) tmp: usize,
    pub(super) switches: Vec<SwitchState>,
    pub(super) terminated: bool,
    /// "" alone in its module, else ("vs_", "gs_" ...) in a combined module
    pub(super) p: &'static str,
    /// constant buffers, textures and samplers named by binding: shared by a module's stages
    pub(super) by_binding: bool,
    pub(super) pairs: BTreeSet<(u32, u32)>,
    pub(super) guard_rounding: bool,
    pub(super) uses_frame: bool,
}

/// WGSL: `case 1i, 2i, default: { .. }`
#[derive(Default)]
pub(super) struct SwitchState {
    pub(super) labels: Vec<String>,
    pub(super) open: bool,
    pub(super) default: bool,
}

impl Emitter<'_> {
    fn cbuffer_name(&self, slot: u32) -> String {
        match (self.by_binding, self.cb_binding.get(&slot)) {
            (true, Some(b)) => format!("ub{b}"),
            _ => format!("cb{slot}"),
        }
    }

    pub(super) fn texture_name(&self, t: u32) -> String {
        let array = self.tex_layer.contains_key(&t);
        match (self.by_binding || array, self.tex_binding.get(&t)) {
            (true, Some((b, _))) => format!("tb{b}"),
            _ => format!("t{t}"),
        }
    }

    pub(super) fn sampler_name(&self, s: u32) -> String {
        match (self.by_binding, self.smp_binding.get(&s)) {
            (true, Some(b)) => format!("sb{b}"),
            _ => format!("s{s}"),
        }
    }

    pub(super) fn line(&mut self, s: &str) {
        for _ in 0..self.depth + 1 {
            self.out.push_str("    ");
        }
        self.out.push_str(s);
        self.out.push('\n');
    }

    pub(super) fn fresh_name(&mut self) -> String {
        self.tmp += 1;
        format!("{}t{}_", self.p, self.tmp)
    }

    fn index(&self, i: &RegisterIndex) -> Result<String, String> {
        Ok(match i {
            RegisterIndex::Immediate(n) => format!("{n}u"),
            RegisterIndex::Relative(n, o) => {
                let r = self.scalar(o, ScalarType::Uint)?;
                if *n == 0 {
                    r
                } else {
                    format!("({n}u + {r})")
                }
            }
        })
    }

    fn register(&self, o: &Operand) -> Result<String, String> {
        let first = || -> Result<u32, String> {
            match o.idx.first() {
                Some(RegisterIndex::Immediate(n)) => Ok(*n),
                Some(RegisterIndex::Relative(..)) => Err("relative register index".into()),
                None => Err("register without an index".into()),
            }
        };
        let p = self.p;
        // hull / domain operands: a hull's vicp = the vertex outputs per input control point; a
        // domain's vicp and vocp = the output control points; vpc and fork / join outputs = the
        // patch constants
        let cp_reg = |name: &str| -> Result<String, String> {
            let k = o
                .idx
                .first()
                .ok_or("a control point operand without a control point index")?;
            let r = match o.idx.get(1) {
                Some(RegisterIndex::Immediate(n)) => *n,
                _ => return Err("a control point operand without a literal register".into()),
            };
            Ok(format!("{name}[{}][{r}]", self.index(k)?))
        };
        let tess = matches!(self.s.stage, Stage::Hull | Stage::Domain);
        match o.ty {
            OPERAND_ICP if self.s.stage == Stage::Hull => return cp_reg("hs_icp"),
            OPERAND_ICP | OPERAND_OCP if tess => return cp_reg("hs_ocp"),
            OPERAND_PC if tess => {
                return Ok(format!(
                    "hs_pc[{}]",
                    self.index(o.idx.first().ok_or("vpc without an index")?)?
                ))
            }
            OPERAND_DOMAIN if tess => return Ok("ds_dom".into()),
            OPERAND_OUTPUT_CP_ID if tess => return Ok("vec4<u32>(hs_cpid)".into()),
            OPERAND_FORK_IID | OPERAND_JOIN_IID if tess => return Ok("vec4<u32>(hs_iid)".into()),
            OPERAND_PRIMITIVE_ID if tess => return Ok("vec4<u32>(hs_prim_id)".into()),
            OPERAND_OUTPUT if self.s.stage == Stage::Hull => {
                let i = self.index(o.idx.first().ok_or("an output without an index")?)?;
                return Ok(match self.s.phase {
                    Phase::ControlPoint => format!("hs_ocp[hs_cpid][{i}]"),
                    _ => format!("hs_pc[{i}]"),
                });
            }
            _ => {}
        }
        Ok(match o.ty {
            OPERAND_TEMP => format!("{p}r{}", first()?),
            OPERAND_INPUT if self.s.stage == Stage::Geometry => {
                let k = o
                    .idx
                    .first()
                    .ok_or("geometry input without a vertex index")?;
                let r = match o.idx.get(1) {
                    Some(RegisterIndex::Immediate(n)) => *n,
                    _ => return Err("geometry input without a literal register".into()),
                };
                format!("{p}vin[{}][{r}]", self.index(k)?)
            }
            OPERAND_INPUT => format!("{p}v{}", first()?),
            OPERAND_OUTPUT => format!("{p}o{}", first()?),
            OPERAND_CB => {
                let slot = first()?;
                if !self.cb_binding.contains_key(&slot) {
                    return Err(format!("cb{slot} not declared"));
                }
                let i = o
                    .idx
                    .get(1)
                    .ok_or("constant buffer without a register index")?;
                format!("{}.r[{}]", self.cbuffer_name(slot), self.index(i)?)
            }
            OPERAND_ICB => format!(
                "{p}icb[{}]",
                self.index(o.idx.first().ok_or("icb without an index")?)?
            ),
            OPERAND_OUTPUT_DEPTH => format!("{p}o_depth"),
            OPERAND_INDEXABLE_TEMP => {
                let n = first()?;
                if !self.s.indexables.iter().any(|x| x.0 == n) {
                    return Err(format!("x{n} not declared"));
                }
                let i = o
                    .idx
                    .get(1)
                    .ok_or("indexable temp without an element index")?;
                format!("{p}x{n}[{}]", self.index(i)?)
            }
            OPERAND_PRIMITIVE_ID if self.s.stage == Stage::Geometry => {
                format!("vec4<u32>({p}prim_id)")
            }
            t => return Err(format!("operand type {t}")),
        })
    }

    pub(super) fn swizzle(&self, o: &Operand) -> [u8; 4] {
        match o.sel {
            Selection::Swizzle(s) => s,
            Selection::Component(c) => [c; 4],
            Selection::Mask(_) => [0, 1, 2, 3],
        }
    }

    pub(super) fn source(&self, o: &Operand, ty: ScalarType) -> Result<String, String> {
        let base = if o.ty == OPERAND_IMM32 {
            let v: Vec<u32> = if o.imm.len() == 1 {
                vec![o.imm[0]; 4]
            } else {
                o.imm.clone()
            };
            let sw = if o.imm.len() == 1 {
                [0, 1, 2, 3]
            } else {
                self.swizzle(o)
            };
            let parts: Vec<String> = sw
                .iter()
                .map(|&c| {
                    let b = v[c as usize & 3];
                    match ty {
                        ScalarType::Float => f32_lit(b),
                        ScalarType::Int => i32_lit(b),
                        ScalarType::Uint => format!("{b:#x}u"),
                    }
                })
                .collect();
            format!("{}({})", ty.vec(), parts.join(", "))
        } else {
            let r = self.register(o)?;
            let e = if o.ty == OPERAND_OUTPUT_DEPTH {
                format!("vec4<u32>({r})")
            } else {
                format!("{r}.{}", swz_letters(self.swizzle(o)))
            };
            match ty {
                ScalarType::Uint => e,
                _ => format!("bitcast<{}>({e})", ty.vec()),
            }
        };
        let mut e = base;
        // integer instructions: two's complement
        if o.abs {
            e = if ty == ScalarType::Uint {
                format!("bitcast<vec4<u32>>(abs(bitcast<vec4<i32>>({e})))")
            } else {
                format!("abs({e})")
            };
        }
        if o.neg {
            e = if ty == ScalarType::Uint {
                format!("(vec4<u32>(0u) - {e})")
            } else {
                format!("(-{e})")
            };
        }
        Ok(e)
    }

    /// FXC wrongly takes some loop values as integral and folds their rounding; +0 bits stop it.
    pub(super) fn rounding_source(&mut self, o: &Operand) -> Result<String, String> {
        let a = self.source(o, ScalarType::Float)?;
        Ok(self.rounding_guarded(a))
    }

    fn rounding_guarded(&mut self, a: String) -> String {
        if !self.guard_rounding {
            return a;
        }
        self.uses_frame = true;
        format!(
            "bitcast<vec4<f32>>(bitcast<vec4<u32>>({a}) + vec4<u32>(bitcast<u32>(vivify_frame.z)))"
        )
    }

    pub(super) fn scalar(&self, o: &Operand, ty: ScalarType) -> Result<String, String> {
        Ok(format!("({}).x", self.source(o, ty)?))
    }

    pub(super) fn store(
        &mut self,
        d: &Operand,
        value: String,
        ty: ScalarType,
        sat: bool,
    ) -> Result<(), String> {
        if d.ty == OPERAND_NULL {
            return Ok(());
        }
        let v = if sat && ty == ScalarType::Float {
            format!("saturate({value})")
        } else {
            value
        };
        let bits = match ty {
            ScalarType::Uint => v,
            _ => format!("bitcast<vec4<u32>>({v})"),
        };
        let target = self.register(d)?;
        if d.ty == OPERAND_OUTPUT_DEPTH {
            self.line(&format!("{target} = ({bits}).x;"));
            return Ok(());
        }
        let mask = match d.sel {
            Selection::Mask(m) => m,
            _ => 0xf,
        };
        if mask == 0xf {
            self.line(&format!("{target} = {bits};"));
        } else if mask.count_ones() == 1 {
            let c = comp(mask.trailing_zeros() as usize);
            self.line(&format!("{target}.{c} = ({bits}).{c};"));
        } else {
            let t = self.fresh_name();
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

    pub(super) fn branch_condition(&self, inst: &Instruction) -> Result<String, String> {
        let nz = inst.tok & (1 << 18) != 0;
        Ok(format!(
            "({} {} 0u)",
            self.scalar(&inst.ops[0], ScalarType::Uint)?,
            if nz { "!=" } else { "==" }
        ))
    }

    pub(super) fn op<'i>(&self, inst: &'i Instruction, i: usize) -> Result<&'i Operand, String> {
        inst.ops
            .get(i)
            .ok_or_else(|| format!("{}: operand {i} missing", opcode_name(inst.op)))
    }

    pub(super) fn texture(&self, o: &Operand) -> Result<(u32, TexDecl), String> {
        if o.ty != OPERAND_RESOURCE {
            return Err(format!("resource operand of type {}", o.ty));
        }
        let t = match o.idx.first() {
            Some(RegisterIndex::Immediate(n)) => *n,
            _ => return Err("resource index".into()),
        };
        let d = self
            .s
            .textures
            .get(&t)
            .cloned()
            .ok_or_else(|| format!("t{t} not declared"))?;
        if !self.tex_binding.contains_key(&t) {
            return Err(format!("t{t} has no Unity texture parameter"));
        }
        Ok((t, d))
    }

    pub(super) fn folded_texture(&self, o: &Operand) -> Option<[f32; 4]> {
        match o.idx.first() {
            Some(RegisterIndex::Immediate(t)) if o.ty == OPERAND_RESOURCE => {
                self.folded.get(t).copied()
            }
            _ => None,
        }
    }

    pub(super) fn sampler(&self, o: &Operand) -> Result<u32, String> {
        if o.ty != OPERAND_SAMPLER {
            return Err(format!("sampler operand of type {}", o.ty));
        }
        let s = match o.idx.first() {
            Some(RegisterIndex::Immediate(n)) => *n,
            _ => return Err("sampler index".into()),
        };
        if !self.smp_binding.contains_key(&s) {
            return Err(format!("s{s} has no binding"));
        }
        Ok(s)
    }

    pub(super) fn coords(&mut self, dim: u32, c: &str) -> Result<(String, Option<String>), String> {
        let mut layer = |ch: char| {
            let g = self.rounding_guarded(c.to_string());
            format!("i32(round({g}.{ch}))")
        };
        Ok(match dim {
            3 => (format!("{c}.xy"), None),
            8 => (format!("{c}.xy"), Some(layer('z'))),
            5 | 6 => (format!("{c}.xyz"), None),
            10 => (format!("{c}.xyz"), Some(layer('w'))),
            d => return Err(format!("texture dimension {d}")),
        })
    }

    pub(super) fn offset(inst: &Instruction, dim: u32) -> Option<String> {
        let [u, v, w] = texel_offset(inst)?;
        Some(match dim {
            5 => format!("vec3<i32>({u}, {v}, {w})"),
            _ => format!("vec2<i32>({u}, {v})"),
        })
    }
}
