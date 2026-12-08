use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use super::analyze::{PsInput, Stage, StageInfo};
use super::bindings::ProgramBindings;
use super::decode::SigElement;
use super::emit::Emitter;
use super::geometry::texture_wgsl;
use super::opcodes::opcode_name;
use super::params::Params;
use crate::pack::VertexInput;
use crate::shader::glsl::input_location;

pub(super) struct StageOut {
    pub(super) wgsl: String,
    pub(super) inputs: Vec<VertexInput>,
    pub(super) outputs: Vec<(u32, u32)>,
    pub(super) pairs: BTreeSet<(u32, u32)>,
}

pub(super) struct Body {
    pub(super) wgsl: String,
    pub(super) cb: BTreeMap<u32, u32>,
    pub(super) tex: BTreeMap<u32, (u32, usize)>,
    pub(super) smp: BTreeMap<u32, u32>,
    pub(super) pairs: BTreeSet<(u32, u32)>,
}

pub(super) fn emit_body(
    s: &StageInfo,
    params: &Params,
    plan: &ProgramBindings,
    keys: &BTreeMap<u32, String>,
    p: &'static str,
) -> Result<Body, String> {
    let mut cb_binding = BTreeMap::new();
    for (&slot, key) in keys {
        let (_, b) = plan
            .blocks
            .iter()
            .find(|b| &b.0 == key)
            .ok_or("block missing")?;
        cb_binding.insert(slot, b.binding);
    }
    let mut tex_binding = BTreeMap::new();
    let mut smp_binding = BTreeMap::new();
    for t in &params.textures {
        if let Some(k) = plan.textures.iter().position(|x| x.name == t.name) {
            tex_binding.insert(t.slot, (plan.textures[k].texture_binding, k));
            if let Some(sm) = t.sampler {
                smp_binding
                    .entry(sm)
                    .or_insert(plan.textures[k].sampler_binding);
            }
        }
    }
    for &(sm, packed) in &params.samplers {
        if let Some(x) = plan.samplers.iter().find(|x| x.packed == packed) {
            smp_binding.entry(sm).or_insert(x.binding);
        }
    }
    let mut em = Emitter {
        s,
        cb_binding,
        tex_binding,
        smp_binding,
        out: String::new(),
        depth: 0,
        tmp: 0,
        switches: Vec::new(),
        terminated: false,
        p,
        pairs: BTreeSet::new(),
    };
    for inst in &s.insts {
        em.flow(inst)
            .map_err(|e| format!("{}: {e}", opcode_name(inst.op)))?;
    }
    if !em.switches.is_empty() {
        return Err("switch without endswitch".into());
    }
    Ok(Body {
        wgsl: em.out,
        cb: em.cb_binding,
        tex: em.tex_binding,
        smp: em.smp_binding,
        pairs: em.pairs,
    })
}

pub(super) fn icb_decl(w: &mut String, s: &StageInfo, p: &str) {
    if !s.icb.is_empty() {
        let n = s.icb.len() / 4;
        let vals: Vec<String> = s
            .icb
            .chunks_exact(4)
            .map(|c| {
                format!(
                    "vec4<u32>({:#x}u, {:#x}u, {:#x}u, {:#x}u)",
                    c[0], c[1], c[2], c[3]
                )
            })
            .collect();
        let _ = writeln!(
            w,
            "var<private> {p}icb: array<vec4<u32>, {n}> = array<vec4<u32>, {n}>({});",
            vals.join(", ")
        );
    }
}

pub(super) fn locals_decl(w: &mut String, s: &StageInfo, p: &str) {
    for r in 0..s.temps {
        let _ = writeln!(w, "    var {p}r{r}: vec4<u32>;");
    }
    for &(x, n) in &s.indexables {
        let _ = writeln!(w, "    var {p}x{x}: array<vec4<u32>, {n}>;");
    }
}

pub(super) fn input_semantic(v: &StageInfo, r: u32) -> Result<(&SigElement, String, u32), String> {
    let e = v
        .isgn
        .iter()
        .find(|e| e.register == r && e.system == 0)
        .ok_or_else(|| format!("v{r} not in the input signature"))?;
    let name = format!("{}{}", e.name.to_ascii_uppercase(), e.index);
    let loc = input_location(&name).ok_or_else(|| format!("vertex input {name}"))?;
    Ok((e, name, loc))
}

pub(super) fn unwritten_varyings(
    ofields: &mut Vec<String>,
    ps_modes: &BTreeMap<u32, PsInput>,
    written: &BTreeSet<u32>,
) -> Result<(), String> {
    for (&l, m) in ps_modes {
        if m.system == 0 && !written.contains(&l) {
            if l >= 16 {
                return Err(format!("pixel input v{l} past location 15"));
            }
            let (attr, flat) = interpolation(m.mode)?;
            ofields.push(format!(
                "@location({l}) {attr}l{l}: {}",
                if flat { "vec4<u32>" } else { "vec4<f32>" }
            ));
        }
    }
    Ok(())
}

pub(super) fn interpolation(mode: u32) -> Result<(&'static str, bool), String> {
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

pub(super) fn emit_stage(
    s: &StageInfo,
    params: &Params,
    plan: &ProgramBindings,
    keys: &BTreeMap<u32, String>,
    ps_modes: &BTreeMap<u32, PsInput>,
) -> Result<StageOut, String> {
    if matches!(s.stage, Stage::Geometry | Stage::Hull | Stage::Domain) {
        return Err("a geometry / hull / domain program is emitted with its vertex program (convert_dxbc_geometry / convert_dxbc_tess)".into());
    }
    let body = emit_body(s, params, plan, keys, "")?;
    let mut w = String::with_capacity(body.wgsl.len() + 4096);
    if s.stage == Stage::Fragment {
        // compiled HLSL samples under divergent branches freely; WGSL's uniformity analysis would
        // reject it
        w.push_str("diagnostic(off, derivative_uniformity);\n");
    }
    w.push_str("@group(0) @binding(0) var<uniform> vivify_frame: vec4<f32>;\n");
    for (&slot, key) in keys {
        let (_, b) = plan.blocks.iter().find(|b| &b.0 == key).unwrap();
        let n = (b.size / 16).max(1);
        let _ = writeln!(w, "struct Cb{slot} {{ r: array<vec4<u32>, {n}> }}\n@group(0) @binding({}) var<uniform> cb{slot}: Cb{slot};", b.binding);
    }
    for (&t, decl) in &s.textures {
        let Some(&(binding, k)) = body.tex.get(&t) else {
            continue;
        };
        let ty = texture_wgsl(decl, s.compared.contains(&t), t, &plan.textures[k])?;
        let _ = writeln!(w, "@group(0) @binding({binding}) var t{t}: {ty};");
    }
    for (&sm, &cmp) in &s.samplers {
        let Some(&binding) = body.smp.get(&sm) else {
            continue;
        };
        let _ = writeln!(
            w,
            "@group(0) @binding({binding}) var s{sm}: {};",
            if cmp { "sampler_comparison" } else { "sampler" }
        );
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
    let mut out = StageOut {
        wgsl: String::new(),
        inputs: Vec::new(),
        outputs: Vec::new(),
        pairs: body.pairs,
    };
    let mut varyings: BTreeSet<u32> = BTreeSet::new();
    match s.stage {
        Stage::Vertex => {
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
                        setup.push(if kind == 'u' {
                            format!("    v{v} = i.a{v};")
                        } else {
                            format!("    v{v} = bitcast<vec4<u32>>(i.a{v});")
                        });
                        out.inputs.push(VertexInput {
                            name: format!("in_{name}"),
                            location: loc,
                            components: 4,
                            kind,
                        });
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
            w.push_str(
                "@vertex\nfn main(i: VIn) -> VOut {\n    let vid = i.vid;\n    let iid = i.iid;\n",
            );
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
                let e = s
                    .osgn
                    .iter()
                    .find(|e| e.register == o)
                    .ok_or_else(|| format!("o{o} not in the output signature"))?;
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
                // a depth-only pass: WGSL needs some output; location 0 is written with nothing in
                // it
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
