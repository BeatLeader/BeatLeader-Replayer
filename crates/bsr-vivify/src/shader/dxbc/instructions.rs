use super::analyze::Stage;
use super::decode::{Instruction, OPERAND_IMM32, OPERAND_NULL};
use super::emit::{comp, f32_lit, i32_lit, swz_letters, Emitter, ScalarType, SwitchState};
use super::opcodes::opcode_name;

impl Emitter<'_> {
    fn sample(&mut self, inst: &Instruction) -> Result<(), String> {
        let d = self.op(inst, 0)?.clone();
        let res = self.op(inst, 2)?.clone();
        if let Some(value) = self.folded_texture(&res) {
            let parts: Vec<String> = value.iter().map(|&c| f32_lit(c.to_bits())).collect();
            let swz = swz_letters(self.swizzle(&res));
            return self.store(
                &d,
                format!("vec4<f32>({}).{swz}", parts.join(", ")),
                ScalarType::Float,
                inst.tok & (1 << 13) != 0,
            );
        }
        let addr = self.source(self.op(inst, 1)?, ScalarType::Float)?;
        let (t, decl) = self.texture(&res)?;
        let s = self.sampler(self.op(inst, 3)?)?;
        if let (Some(&(tb, _)), Some(&sb)) = (self.tex_binding.get(&t), self.smp_binding.get(&s)) {
            self.pairs.insert((tb, sb));
        }
        let a = self.fresh_name();
        self.line(&format!("let {a} = {addr};"));
        let (coords, mut layer) = self.coords(decl.dim, &a)?;
        if let Some(l) = self.tex_layer.get(&t) {
            layer = Some(format!("{l}i"));
        }
        let mut args = vec![self.texture_name(t), self.sampler_name(s), coords];
        if let Some(l) = layer {
            args.push(l);
        }
        let off = if matches!(decl.dim, 6 | 10) {
            None
        } else {
            Self::offset(inst, decl.dim)
        };
        let (func, scalar) = match inst.op {
            69 => {
                if self.s.stage != Stage::Fragment {
                    return Err("sample in a vertex program".into());
                }
                ("textureSample", false)
            }
            72 => {
                args.push(format!(
                    "{}.x",
                    self.source(self.op(inst, 4)?, ScalarType::Float)?
                ));
                ("textureSampleLevel", false)
            }
            74 => {
                args.push(format!(
                    "{}.x",
                    self.source(self.op(inst, 4)?, ScalarType::Float)?
                ));
                ("textureSampleBias", false)
            }
            73 => {
                let (gx, gy) = (
                    self.source(self.op(inst, 4)?, ScalarType::Float)?,
                    self.source(self.op(inst, 5)?, ScalarType::Float)?,
                );
                let n = if matches!(decl.dim, 5 | 6 | 10) {
                    "xyz"
                } else {
                    "xy"
                };
                args.push(format!("{gx}.{n}"));
                args.push(format!("{gy}.{n}"));
                ("textureSampleGrad", false)
            }
            70 | 71 => {
                args.push(format!(
                    "{}.x",
                    self.source(self.op(inst, 4)?, ScalarType::Float)?
                ));
                if inst.op == 70 && self.s.stage != Stage::Fragment {
                    return Err("sample_c in a vertex program".into());
                }
                (
                    if inst.op == 70 {
                        "textureSampleCompare"
                    } else {
                        "textureSampleCompareLevel"
                    },
                    true,
                )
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
        let v = if scalar {
            format!("vec4<f32>({call})")
        } else {
            call
        };
        let swz = swz_letters(self.swizzle(&res));
        self.store(
            &d,
            format!("({v}).{swz}"),
            ScalarType::Float,
            inst.tok & (1 << 13) != 0,
        )
    }

    fn load(&mut self, inst: &Instruction) -> Result<(), String> {
        let d = self.op(inst, 0)?.clone();
        let addr = self.source(self.op(inst, 1)?, ScalarType::Int)?;
        let res = self.op(inst, 2)?.clone();
        let (t, decl) = self.texture(&res)?;
        let a = self.fresh_name();
        self.line(&format!("let {a} = {addr};"));
        let tn = self.texture_name(t);
        // `ld`'s immediate texel offset (aoffimmi) adds to the address
        let off = Self::offset(inst, decl.dim)
            .map(|o| format!(" + {o}"))
            .unwrap_or_default();
        let call = match (decl.dim, self.tex_layer.get(&t)) {
            (3, Some(l)) => format!("textureLoad({tn}, {a}.xy{off}, {l}i, {a}.w)"),
            (3, None) => format!("textureLoad({tn}, {a}.xy{off}, {a}.w)"),
            (8, _) => format!("textureLoad({tn}, {a}.xy{off}, {a}.z, {a}.w)"),
            (5, _) => format!("textureLoad({tn}, {a}.xyz{off}, {a}.w)"),
            (dd, _) => return Err(format!("ld on texture dimension {dd}")),
        };
        let swz = swz_letters(self.swizzle(&res));
        let ty = match decl.kind {
            'i' => ScalarType::Int,
            'u' => ScalarType::Uint,
            _ => ScalarType::Float,
        };
        let v = if self.s.compared.contains(&t) {
            format!("vec4<f32>({call})")
        } else {
            call
        };
        self.store(&d, format!("({v}).{swz}"), ty, false)
    }

    fn resinfo(&mut self, inst: &Instruction) -> Result<(), String> {
        let d = self.op(inst, 0)?.clone();
        let mip = self.scalar(self.op(inst, 1)?, ScalarType::Uint)?;
        let res = self.op(inst, 2)?.clone();
        let (t, decl) = self.texture(&res)?;
        let m = self.fresh_name();
        self.line(&format!("let {m} = {mip};"));
        let tn = self.texture_name(t);
        let base = match decl.dim {
            3 | 6 => format!("vec4<u32>(textureDimensions({tn}, {m}), 0u, textureNumLevels({tn}))"),
            8 | 10 => format!("vec4<u32>(textureDimensions({tn}, {m}), textureNumLayers({tn}), textureNumLevels({tn}))"),
            5 => format!("vec4<u32>(textureDimensions({tn}, {m}), textureNumLevels({tn}))"),
            dd => return Err(format!("resinfo on texture dimension {dd}")),
        };
        let b = self.fresh_name();
        self.line(&format!("let {b} = {base};"));
        let swz = swz_letters(self.swizzle(&res));
        match (inst.tok >> 11) & 3 {
            2 => self.store(&d, format!("{b}.{swz}"), ScalarType::Uint, false),
            1 => self.store(
                &d,
                format!("vec4<f32>(1.0f / vec3<f32>({b}.xyz), f32({b}.w)).{swz}"),
                ScalarType::Float,
                false,
            ),
            _ => self.store(
                &d,
                format!("vec4<f32>({b}).{swz}"),
                ScalarType::Float,
                false,
            ),
        }
    }

    fn binary(
        &mut self,
        inst: &Instruction,
        ty: ScalarType,
        f: &dyn Fn(&str, &str) -> String,
    ) -> Result<(), String> {
        let (a, b) = (
            self.source(self.op(inst, 1)?, ty)?,
            self.source(self.op(inst, 2)?, ty)?,
        );
        let d = self.op(inst, 0)?.clone();
        self.store(&d, f(&a, &b), ty, inst.tok & (1 << 13) != 0)
    }

    fn unary(
        &mut self,
        inst: &Instruction,
        ty: ScalarType,
        out: ScalarType,
        f: &dyn Fn(&str) -> String,
    ) -> Result<(), String> {
        let a = self.source(self.op(inst, 1)?, ty)?;
        let d = self.op(inst, 0)?.clone();
        self.store(&d, f(&a), out, inst.tok & (1 << 13) != 0)
    }

    fn rounding(
        &mut self,
        inst: &Instruction,
        out: ScalarType,
        f: &dyn Fn(&str) -> String,
    ) -> Result<(), String> {
        let a = self.rounding_source(self.op(inst, 1)?)?;
        let d = self.op(inst, 0)?.clone();
        self.store(&d, f(&a), out, inst.tok & (1 << 13) != 0)
    }

    fn compare(&mut self, inst: &Instruction, ty: ScalarType, op: &str) -> Result<(), String> {
        let (a, b) = (
            self.source(self.op(inst, 1)?, ty)?,
            self.source(self.op(inst, 2)?, ty)?,
        );
        let d = self.op(inst, 0)?.clone();
        self.store(
            &d,
            format!("select(vec4<u32>(0u), vec4<u32>(0xffffffffu), {a} {op} {b})"),
            ScalarType::Uint,
            false,
        )
    }

    /// fxc's consecutive case labels share a body (`case 1 case 2 ...`); WGSL has no fallthrough (a
    /// case running into the next is refused) and requires a `default` (added empty: D3D runs
    /// nothing then).
    pub(super) fn flow(&mut self, inst: &Instruction) -> Result<(), String> {
        match inst.op {
            76 => {
                let sel = self.scalar(self.op(inst, 0)?, ScalarType::Int)?;
                self.line(&format!("switch {sel} {{"));
                self.depth += 1;
                self.switches.push(SwitchState::default());
                self.terminated = false;
                Ok(())
            }
            6 | 10 => {
                let label = if inst.op == 6 {
                    let o = self.op(inst, 0)?;
                    if o.ty != OPERAND_IMM32 {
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
                        return Err(
                            "a switch case falls through into the next (WGSL has no fallthrough)"
                                .into(),
                        );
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
                self.instruction(inst)?;
                self.terminated = matches!(inst.op, 2 | 7 | 62);
                Ok(())
            }
        }
    }

    fn instruction(&mut self, inst: &Instruction) -> Result<(), String> {
        let sat = inst.tok & (1 << 13) != 0;
        match inst.op {
            0 => self.binary(inst, ScalarType::Float, &|a, b| format!("({a} + {b})")),
            1 => self.binary(inst, ScalarType::Uint, &|a, b| format!("({a} & {b})")),
            14 => self.binary(inst, ScalarType::Float, &|a, b| format!("({a} / {b})")),
            56 => self.binary(inst, ScalarType::Float, &|a, b| format!("({a} * {b})")),
            51 => self.binary(inst, ScalarType::Float, &|a, b| format!("min({a}, {b})")),
            52 => self.binary(inst, ScalarType::Float, &|a, b| format!("max({a}, {b})")),
            60 => self.binary(inst, ScalarType::Uint, &|a, b| format!("({a} | {b})")),
            87 => self.binary(inst, ScalarType::Uint, &|a, b| format!("({a} ^ {b})")),
            30 => self.binary(inst, ScalarType::Uint, &|a, b| format!("({a} + {b})")),
            36 => self.binary(inst, ScalarType::Int, &|a, b| format!("max({a}, {b})")),
            37 => self.binary(inst, ScalarType::Int, &|a, b| format!("min({a}, {b})")),
            83 => self.binary(inst, ScalarType::Uint, &|a, b| format!("max({a}, {b})")),
            84 => self.binary(inst, ScalarType::Uint, &|a, b| format!("min({a}, {b})")),
            41 => self.binary(inst, ScalarType::Uint, &|a, b| {
                format!("({a} << ({b} & vec4<u32>(31u)))")
            }),
            85 => self.binary(inst, ScalarType::Uint, &|a, b| {
                format!("({a} >> ({b} & vec4<u32>(31u)))")
            }),
            42 => {
                let (a, b) = (
                    self.source(self.op(inst, 1)?, ScalarType::Int)?,
                    self.source(self.op(inst, 2)?, ScalarType::Uint)?,
                );
                let d = self.op(inst, 0)?.clone();
                self.store(
                    &d,
                    format!("({a} >> ({b} & vec4<u32>(31u)))"),
                    ScalarType::Int,
                    false,
                )
            }
            50 | 35 | 82 => {
                let ty = match inst.op {
                    50 => ScalarType::Float,
                    35 => ScalarType::Int,
                    _ => ScalarType::Uint,
                };
                let (a, b, c) = (
                    self.source(self.op(inst, 1)?, ty)?,
                    self.source(self.op(inst, 2)?, ty)?,
                    self.source(self.op(inst, 3)?, ty)?,
                );
                let d = self.op(inst, 0)?.clone();
                self.store(&d, format!("({a} * {b} + {c})"), ty, sat)
            }
            54 => {
                let s = self.op(inst, 1)?;
                if s.neg || s.abs || sat {
                    self.unary(inst, ScalarType::Float, ScalarType::Float, &|a| {
                        a.to_string()
                    })
                } else {
                    self.unary(inst, ScalarType::Uint, ScalarType::Uint, &|a| a.to_string())
                }
            }
            55 => {
                // a source modifier (fxc: `movc r0.xyz, r0.w, -v3.xyz, v3.xyz`) or _sat makes the
                // select a float one
                let modified = [2, 3]
                    .iter()
                    .any(|&i| inst.ops.get(i).is_some_and(|o| o.neg || o.abs));
                let ty = if sat || modified {
                    ScalarType::Float
                } else {
                    ScalarType::Uint
                };
                let c = self.source(self.op(inst, 1)?, ScalarType::Uint)?;
                let (a, b) = (
                    self.source(self.op(inst, 2)?, ty)?,
                    self.source(self.op(inst, 3)?, ty)?,
                );
                let d = self.op(inst, 0)?.clone();
                self.store(
                    &d,
                    format!("select({b}, {a}, {c} != vec4<u32>(0u))"),
                    ty,
                    sat,
                )
            }
            15..=17 => {
                let n = ["xy", "xyz", "xyzw"][(inst.op - 15) as usize];
                let (a, b) = (
                    self.source(self.op(inst, 1)?, ScalarType::Float)?,
                    self.source(self.op(inst, 2)?, ScalarType::Float)?,
                );
                let d = self.op(inst, 0)?.clone();
                let dot = if n == "xyzw" {
                    format!("dot({a}, {b})")
                } else {
                    format!("dot({a}.{n}, {b}.{n})")
                };
                self.store(&d, format!("vec4<f32>({dot})"), ScalarType::Float, sat)
            }
            24 => self.compare(inst, ScalarType::Float, "=="),
            57 => self.compare(inst, ScalarType::Float, "!="),
            49 => self.compare(inst, ScalarType::Float, "<"),
            29 => self.compare(inst, ScalarType::Float, ">="),
            32 => self.compare(inst, ScalarType::Int, "=="),
            39 => self.compare(inst, ScalarType::Int, "!="),
            34 => self.compare(inst, ScalarType::Int, "<"),
            33 => self.compare(inst, ScalarType::Int, ">="),
            79 => self.compare(inst, ScalarType::Uint, "<"),
            80 => self.compare(inst, ScalarType::Uint, ">="),
            25 => self.unary(inst, ScalarType::Float, ScalarType::Float, &|a| {
                format!("exp2({a})")
            }),
            47 => self.unary(inst, ScalarType::Float, ScalarType::Float, &|a| {
                format!("log2({a})")
            }),
            26 => self.rounding(inst, ScalarType::Float, &|a| format!("fract({a})")),
            75 => self.unary(inst, ScalarType::Float, ScalarType::Float, &|a| {
                format!("sqrt({a})")
            }),
            68 => self.unary(inst, ScalarType::Float, ScalarType::Float, &|a| {
                format!("inverseSqrt({a})")
            }),
            129 => self.unary(inst, ScalarType::Float, ScalarType::Float, &|a| {
                format!("(vec4<f32>(1.0f) / {a})")
            }),
            64 => self.rounding(inst, ScalarType::Float, &|a| format!("round({a})")),
            65 => self.rounding(inst, ScalarType::Float, &|a| format!("floor({a})")),
            66 => self.rounding(inst, ScalarType::Float, &|a| format!("ceil({a})")),
            67 => self.rounding(inst, ScalarType::Float, &|a| format!("trunc({a})")),
            11 => self.unary(inst, ScalarType::Float, ScalarType::Float, &|a| {
                format!("dpdx({a})")
            }),
            12 => self.unary(inst, ScalarType::Float, ScalarType::Float, &|a| {
                format!("dpdy({a})")
            }),
            122 => self.unary(inst, ScalarType::Float, ScalarType::Float, &|a| {
                format!("dpdxCoarse({a})")
            }),
            123 => self.unary(inst, ScalarType::Float, ScalarType::Float, &|a| {
                format!("dpdxFine({a})")
            }),
            124 => self.unary(inst, ScalarType::Float, ScalarType::Float, &|a| {
                format!("dpdyCoarse({a})")
            }),
            125 => self.unary(inst, ScalarType::Float, ScalarType::Float, &|a| {
                format!("dpdyFine({a})")
            }),
            40 => self.unary(inst, ScalarType::Int, ScalarType::Int, &|a| {
                format!("(-{a})")
            }),
            59 => self.unary(inst, ScalarType::Uint, ScalarType::Uint, &|a| {
                format!("(~{a})")
            }),
            43 => self.unary(inst, ScalarType::Int, ScalarType::Float, &|a| {
                format!("vec4<f32>({a})")
            }),
            86 => self.unary(inst, ScalarType::Uint, ScalarType::Float, &|a| {
                format!("vec4<f32>({a})")
            }),
            27 => self.rounding(inst, ScalarType::Int, &|a| format!("vec4<i32>({a})")),
            28 => self.rounding(inst, ScalarType::Uint, &|a| format!("vec4<u32>({a})")),
            134 => self.unary(inst, ScalarType::Uint, ScalarType::Uint, &|a| {
                format!("countOneBits({a})")
            }),
            // bfi (SM5): width = src0 & 31, offset = src1 & 31, bitmask = (((1 << width) - 1) <<
            // offset) & 0xffffffff, dest = ((src2 << offset) & bitmask) | (src3 & ~bitmask)
            140 => {
                let (w, o) = (
                    self.source(self.op(inst, 1)?, ScalarType::Uint)?,
                    self.source(self.op(inst, 2)?, ScalarType::Uint)?,
                );
                let (a, b) = (
                    self.source(self.op(inst, 3)?, ScalarType::Uint)?,
                    self.source(self.op(inst, 4)?, ScalarType::Uint)?,
                );
                let (tw, to, tm) = (self.fresh_name(), self.fresh_name(), self.fresh_name());
                self.line(&format!("let {tw} = {w} & vec4<u32>(31u);"));
                self.line(&format!("let {to} = {o} & vec4<u32>(31u);"));
                // u32 shifts drop the bits past 31: the mask's & 0xffffffff
                self.line(&format!(
                    "let {tm} = ((vec4<u32>(1u) << {tw}) - vec4<u32>(1u)) << {to};"
                ));
                let d = self.op(inst, 0)?.clone();
                self.store(
                    &d,
                    format!("((({a} << {to}) & {tm}) | ({b} & ~{tm}))"),
                    ScalarType::Uint,
                    false,
                )
            }
            130 => {
                let a = self.source(self.op(inst, 1)?, ScalarType::Float)?;
                let t = self.fresh_name();
                self.line(&format!("let {t} = {a};"));
                let d = self.op(inst, 0)?.clone();
                let parts: Vec<String> = (0..4)
                    .map(|c| {
                        format!(
                            "(pack2x16float(vec2<f32>({t}.{}, 0.0f)) & 0xffffu)",
                            comp(c)
                        )
                    })
                    .collect();
                self.store(
                    &d,
                    format!("vec4<u32>({})", parts.join(", ")),
                    ScalarType::Uint,
                    false,
                )
            }
            131 => {
                let a = self.source(self.op(inst, 1)?, ScalarType::Uint)?;
                let t = self.fresh_name();
                self.line(&format!("let {t} = {a};"));
                let d = self.op(inst, 0)?.clone();
                let parts: Vec<String> = (0..4)
                    .map(|c| format!("unpack2x16float({t}.{} & 0xffffu).x", comp(c)))
                    .collect();
                self.store(
                    &d,
                    format!("vec4<f32>({})", parts.join(", ")),
                    ScalarType::Float,
                    false,
                )
            }
            77 => {
                let a = self.source(self.op(inst, 2)?, ScalarType::Float)?;
                let t = self.fresh_name();
                self.line(&format!("let {t} = {a};"));
                let (ds, dc) = (self.op(inst, 0)?.clone(), self.op(inst, 1)?.clone());
                self.store(&ds, format!("sin({t})"), ScalarType::Float, sat)?;
                self.store(&dc, format!("cos({t})"), ScalarType::Float, sat)
            }
            38 | 81 => {
                let ty = if inst.op == 38 {
                    ScalarType::Int
                } else {
                    ScalarType::Uint
                };
                if self.op(inst, 0)?.ty != OPERAND_NULL {
                    return Err(format!("{}: the high half", opcode_name(inst.op)));
                }
                let (a, b) = (
                    self.source(self.op(inst, 2)?, ty)?,
                    self.source(self.op(inst, 3)?, ty)?,
                );
                let d = self.op(inst, 1)?.clone();
                self.store(&d, format!("({a} * {b})"), ty, false)
            }
            78 => {
                let (a, b) = (
                    self.source(self.op(inst, 2)?, ScalarType::Uint)?,
                    self.source(self.op(inst, 3)?, ScalarType::Uint)?,
                );
                let (ta, tb) = (self.fresh_name(), self.fresh_name());
                self.line(&format!("let {ta} = {a};"));
                self.line(&format!("let {tb} = {b};"));
                let (dq, dr) = (self.op(inst, 0)?.clone(), self.op(inst, 1)?.clone());
                let z = format!("{tb} == vec4<u32>(0u)");
                let safe = format!("select({tb}, vec4<u32>(1u), {z})");
                self.store(
                    &dq,
                    format!("select({ta} / {safe}, vec4<u32>(0xffffffffu), {z})"),
                    ScalarType::Uint,
                    false,
                )?;
                self.store(
                    &dr,
                    format!("select({ta} % {safe}, vec4<u32>(0xffffffffu), {z})"),
                    ScalarType::Uint,
                    false,
                )
            }
            13 => {
                if self.s.stage != Stage::Fragment {
                    return Err("discard in a vertex program".into());
                }
                let c = self.branch_condition(inst)?;
                self.line(&format!("if {c} {{ discard; }}"));
                Ok(())
            }
            31 => {
                let c = self.branch_condition(inst)?;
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
                let c = self.branch_condition(inst)?;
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
