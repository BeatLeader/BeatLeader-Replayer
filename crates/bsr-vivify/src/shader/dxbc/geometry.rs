use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use super::analyze::{analyze, PsInput, Stage, StageInfo, TexDecl};
use super::arrays::TextureShapes;
use super::bindings::{
    dim_of, err, kind_ty, no_buffers, plan_bindings, reflection, validated, ProgramBindings,
};
use super::folds::FoldedTextures;
use super::params::Params;
use super::stage::{
    emit_body, emit_stage, icb_decl, input_semantic, interpolation, locals_decl,
    unwritten_varyings, Body, FRAME_UNIFORM,
};
use crate::pack::{Converted, GeometryProgram, TextureSlot, GEOMETRY_WORKGROUP};
use crate::shader::glsl::ConvertError;

pub const GEOMETRY_VERTEX_BINDING: u32 = 90;

pub const GEOMETRY_INDEX_BINDING: u32 = 91;

pub const GEOMETRY_OUT_BINDING: u32 = 92;

pub const GEOMETRY_DRAW_BINDING: u32 = 93;

/// More output vertices keep the pre-pass: the inline runs grow as 3 x (n - 2) per point.
pub const INLINE_MAX_VERTICES: u32 = 4;

pub(super) fn texture_wgsl(
    decl: &TexDecl,
    compared: bool,
    t: u32,
    slot: &TextureSlot,
) -> Result<String, String> {
    if !slot.layers.is_empty() {
        return match (decl.dim, compared, decl.kind) {
            (3, false, 'f') => Ok("texture_2d_array<f32>".into()),
            (d, c, k) => Err(format!(
                "t{t} ({}): dimension {d}{} kind {k} in a texture array",
                slot.name,
                if c { " compared" } else { "" }
            )),
        };
    }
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
        (d, c) => {
            return Err(format!(
                "t{t}: dimension {d}{}",
                if c { " compared" } else { "" }
            ))
        }
    };
    if slot.dim != dim_of(decl.dim)? {
        return Err(format!(
            "t{t} ({}): declared {:?}, Unity's parameter {:?}",
            slot.name,
            dim_of(decl.dim)?,
            slot.dim
        ));
    }
    Ok(ty)
}

/// The engine's vertex layout: position / normal 3 floats with w 1, the others 4; blend channels at
/// the color's offset.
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
        format!(
            "vec4<f32>(gvb[o + {at}u], gvb[o + {}u], gvb[o + {}u], 1.0f)",
            at + 1,
            at + 2
        )
    } else {
        format!(
            "vec4<f32>(gvb[o + {at}u], gvb[o + {}u], gvb[o + {}u], gvb[o + {}u])",
            at + 1,
            at + 2,
            at + 3
        )
    }
}

pub(super) fn recorded(outputs: &BTreeMap<u32, (u8, u32)>) -> Vec<u32> {
    outputs
        .iter()
        .filter(|(o, (_, sys))| *sys == 1 || (*sys == 0 && **o < 16))
        .map(|(&o, _)| o)
        .collect()
}

pub(super) fn store_registers(w: &mut String, stored: &[u32], src: &str) {
    for (k, &o) in stored.iter().enumerate() {
        for (c, comp) in ["x", "y", "z", "w"].iter().enumerate() {
            let _ = writeln!(
                w,
                "        gout[o + {}u] = {src}{o}.{comp};",
                k as u32 * 4 + c as u32
            );
        }
    }
}

pub(super) fn declare_bindings(
    w: &mut String,
    plan: &ProgramBindings,
    stages: &[(&StageInfo, &Body)],
) -> Result<(), String> {
    let ubs: BTreeSet<u32> = stages
        .iter()
        .flat_map(|(_, b)| b.cb.values().copied())
        .collect();
    for b in ubs {
        let (_, blk) = plan
            .blocks
            .iter()
            .find(|x| x.1.binding == b)
            .ok_or("block missing")?;
        let _ = writeln!(w, "struct Ub{b} {{ r: array<vec4<u32>, {}> }}\n@group(0) @binding({b}) var<uniform> ub{b}: Ub{b};", (blk.size / 16).max(1));
    }
    let mut tex_done: BTreeMap<u32, String> = BTreeMap::new();
    let mut smp_done: BTreeSet<u32> = BTreeSet::new();
    for (s, body) in stages {
        for (&t, decl) in &s.textures {
            let Some(&(b, k)) = body.tex.get(&t) else {
                continue;
            };
            let ty = texture_wgsl(decl, s.compared.contains(&t), t, &plan.textures[k])?;
            match tex_done.get(&b) {
                Some(x) if *x != ty => {
                    return Err(format!("texture binding {b} declared {x} and {ty}"))
                }
                Some(_) => {}
                None => {
                    let _ = writeln!(w, "@group(0) @binding({b}) var tb{b}: {ty};");
                    tex_done.insert(b, ty);
                }
            }
        }
        for (&sm, &cmp) in &s.samplers {
            let Some(&b) = body.smp.get(&sm) else {
                continue;
            };
            if smp_done.insert(b) {
                let _ = writeln!(
                    w,
                    "@group(0) @binding({b}) var sb{b}: {};",
                    if cmp { "sampler_comparison" } else { "sampler" }
                );
            }
        }
    }
    Ok(())
}

pub(super) fn stage_fn(w: &mut String, name: &str, s: &StageInfo, p: &str, body: &str) {
    let _ = writeln!(w, "fn {name}() {{");
    locals_decl(w, s, p);
    w.push_str(body);
    w.push_str("}\n");
}

pub(super) fn vertex_program(w: &mut String, v: &StageInfo, body: &str) {
    icb_decl(w, v, "vs_");
    for &r in v.inputs.keys() {
        let _ = writeln!(w, "var<private> vs_v{r}: vec4<u32>;");
    }
    for &o in v.outputs.keys() {
        let _ = writeln!(w, "var<private> vs_o{o}: vec4<u32>;");
    }
    stage_fn(w, "vs_vmain", v, "vs_", body);
}

pub(super) fn pull_inputs(w: &mut String, v: &StageInfo) -> Result<(), String> {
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
                let _ = writeln!(
                    w,
                    "        vs_v{r} = bitcast<vec4<u32>>({});",
                    pulled_input(loc)
                );
            }
            sys => return Err(format!("vertex input system value {sys}")),
        }
    }
    Ok(())
}

pub(super) fn recorded_outputs(
    outputs: &BTreeMap<u32, (u8, u32)>,
    stored: &[u32],
    ps_modes: &BTreeMap<u32, PsInput>,
    what: &str,
) -> Result<(Vec<String>, Vec<(u32, u32, bool)>, u32), String> {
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
                ofields.push(format!(
                    "@location({o}) {attr}l{o}: {}",
                    if flat { "vec4<u32>" } else { "vec4<f32>" }
                ));
                write.push((o, s, flat));
                varyings.insert(o);
            }
            sys => return Err(format!("{what} system value {sys}")),
        }
    }
    unwritten_varyings(&mut ofields, ps_modes, &varyings)?;
    let pos = slot(pos.ok_or_else(|| format!("no SV_Position {what}"))?)
        .ok_or("SV_Position not recorded")?;
    Ok((ofields, write, pos))
}

pub(super) fn record_module_head(w: &mut String, ofields: &[String], per: u32) {
    w.push_str(FRAME_UNIFORM);
    let _ = writeln!(
        w,
        "@group(0) @binding({GEOMETRY_DRAW_BINDING}) var<storage, read> gout: array<u32>;"
    );
    w.push_str("fn gs_rv(i: u32) -> vec4<u32> {\n    return vec4<u32>(gout[i], gout[i + 1u], gout[i + 2u], gout[i + 3u]);\n}\n");
    let _ = writeln!(w, "struct VOut {{\n    {},\n}}", ofields.join(",\n    "));
    w.push_str("@vertex\nfn main(@builtin(vertex_index) vid: u32) -> VOut {\n");
    let _ = write!(w, "    let tri = vid / {per}u;\n    let local = vid % {per}u;\n    let k = local / 3u;\n    let c = local % 3u;\n");
}

/// D3D's strip order: an odd triangle's first two swapped.
pub(super) const SELECT_STRIP_CORNER: &str = "    var sel = 0xffffffffu;\n    var n = 0u;\n    for (var j = 2u; j < en; j = j + 1u) {\n        let s = gout[rec + 1u + j];\n        if (s >= 2u) {\n            if (n == k) {\n                let m = s - 2u;\n                if (c == 2u) {\n                    sel = j;\n                } else if ((m & 1u) == 0u) {\n                    sel = j - 2u + c;\n                } else {\n                    sel = j - 1u - c;\n                }\n                break;\n            }\n            n = n + 1u;\n        }\n    }\n";

pub(super) fn record_module_tail(w: &mut String, write: &[(u32, u32, bool)]) {
    for &(o, s, flat) in write {
        if flat {
            let _ = writeln!(w, "    out.l{o} = gs_rv(vo + {s}u);");
        } else {
            let _ = writeln!(w, "    out.l{o} = bitcast<vec4<f32>>(gs_rv(vo + {s}u));");
        }
    }
    w.push_str("    return out;\n}\n");
}

/// Points, lines or triangles in, triangle strips out: `cut` restarts the strip; SV_PrimitiveID
/// counts from the draw's first primitive, as D3D's.
pub fn convert_dxbc_geometry(
    vs: &[u8],
    gs: &[u8],
    ps: &[u8],
    vs_params: &Params,
    gs_params: &Params,
    ps_params: &Params,
) -> Result<Converted, ConvertError> {
    let v = analyze(vs, Stage::Vertex).map_err(err("vertex"))?;
    let g = analyze(gs, Stage::Geometry).map_err(err("geometry"))?;
    let f = analyze(ps, Stage::Fragment).map_err(err("fragment"))?;
    no_buffers(&[
        (vs_params, "vertex"),
        (gs_params, "geometry"),
        (ps_params, "fragment"),
    ])?;
    let (prim, topo, max_v) = g.gs;
    // D3D10_SB_PRIMITIVE: 1 point, 2 line, 3 triangle (no adjacency)
    let pv: u32 = match prim {
        1..=3 => prim,
        _ => {
            return Err(err("geometry")(format!(
                "input primitive {prim} (points, lines and triangles only)"
            )))
        }
    };
    if topo != 5 {
        return Err(err("geometry")(format!(
            "output topology {topo} (triangle strips only)"
        )));
    }
    if !(3..=64).contains(&max_v) {
        return Err(err("geometry")(format!("{max_v} output vertices")));
    }
    let per = 3 * (max_v - 2);
    let (plan, keys) = plan_bindings(
        &[
            (0, &v, vs_params, "vertex"),
            (1, &f, ps_params, "fragment"),
            (2, &g, gs_params, "geometry"),
        ],
        true,
        &FoldedTextures::new(),
        &TextureShapes::new(),
    )?;
    let ps_modes = &f.inputs;
    let vb = emit_body(&v, vs_params, &plan, &keys[0], "vs_").map_err(err("vertex"))?;
    let gb = emit_body(&g, gs_params, &plan, &keys[2], "gs_").map_err(err("geometry"))?;
    let stored = recorded(&g.outputs);
    let words = stored.len() as u32 * 4;
    let record = 1 + max_v + max_v * words;
    let inline = pv == 1 && max_v <= INLINE_MAX_VERTICES;
    let programs = |inline: bool| -> Result<String, String> {
        let mut w = String::new();
        if inline || vb.uses_frame || gb.uses_frame {
            w.push_str(FRAME_UNIFORM);
        }
        declare_bindings(&mut w, &plan, &[(&v, &vb), (&g, &gb)])?;
        let _ = writeln!(
            w,
            "@group(0) @binding({GEOMETRY_VERTEX_BINDING}) var<storage, read> gvb: array<f32>;"
        );
        let _ = writeln!(
            w,
            "@group(0) @binding({GEOMETRY_INDEX_BINDING}) var<storage, read> gib: array<u32>;"
        );
        if inline {
            let _ = writeln!(
                w,
                "@group(0) @binding({GEOMETRY_DRAW_BINDING}) var<storage, read> gout: array<u32>;"
            );
        } else {
            let _ = writeln!(w, "@group(0) @binding({GEOMETRY_OUT_BINDING}) var<storage, read_write> gout: array<u32>;");
        }
        vertex_program(&mut w, &v, &vb.wgsl);
        let n_in = g.inputs.keys().max().map_or(1, |m| m + 1);
        icb_decl(&mut w, &g, "gs_");
        let _ = writeln!(
            w,
            "var<private> gs_vin: array<array<vec4<u32>, {n_in}>, {pv}>;"
        );
        for &o in g.outputs.keys() {
            let _ = writeln!(w, "var<private> gs_o{o}: vec4<u32>;");
        }
        w.push_str("var<private> gs_prim_id: u32;\nvar<private> gs_rec: u32;\nvar<private> gs_en: u32;\nvar<private> gs_sc: u32;\n");
        if inline {
            let n = stored.len();
            let _ = writeln!(w, "var<private> gs_ring: array<array<vec4<u32>, {n}>, 3>;\nvar<private> gs_pick: array<vec4<u32>, {n}>;");
            w.push_str("var<private> gs_k: u32;\nvar<private> gs_c: u32;\nvar<private> gs_n: u32;\nvar<private> gs_found: bool;\n");
        }
        w.push_str("fn gs_emit() {\n");
        let _ = writeln!(w, "    if (gs_en < {max_v}u) {{");
        if inline {
            w.push_str("        let r = gs_en % 3u;\n");
            for (k, &o) in stored.iter().enumerate() {
                let _ = writeln!(w, "        gs_ring[r][{k}] = gs_o{o};");
            }
            w.push_str("        if (gs_sc >= 2u && !gs_found) {\n            if (gs_n == gs_k) {\n                let m = gs_sc - 2u;\n                var sel = gs_en;\n                if (gs_c != 2u) {\n                    if ((m & 1u) == 0u) {\n                        sel = gs_en - 2u + gs_c;\n                    } else {\n                        sel = gs_en - 1u - gs_c;\n                    }\n                }\n                gs_pick = gs_ring[sel % 3u];\n                gs_found = true;\n            }\n            gs_n = gs_n + 1u;\n        }\n");
        } else {
            let _ = writeln!(
                w,
                "        let o = gs_rec + {}u + gs_en * {words}u;",
                1 + max_v
            );
            store_registers(&mut w, &stored, "gs_o");
            w.push_str("        gout[gs_rec + 1u + gs_en] = gs_sc;\n");
        }
        w.push_str("        gs_en = gs_en + 1u;\n        gs_sc = gs_sc + 1u;\n    }\n}\nfn gs_cut() {\n    gs_sc = 0u;\n}\n");
        stage_fn(&mut w, "gs_vmain", &g, "gs_", &gb.wgsl);
        Ok(w)
    };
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
    let module = (|| -> Result<String, String> {
        let (ofields, write, pos) = recorded_outputs(&g.outputs, &stored, ps_modes, "geometry output")?;
        if inline {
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
    let fo = emit_stage(&f, ps_params, &plan, &keys[1], &BTreeMap::new(), None)
        .map_err(err("fragment"))?;
    validated("geometry", &compute)?;
    validated("geometry", &module)?;
    validated("fragment", &fo.wgsl)?;
    let sampled = [&vb.pairs, &gb.pairs, &fo.pairs]
        .into_iter()
        .flatten()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let geometry = GeometryProgram {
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
    Ok(Converted {
        vertex_wgsl: module,
        fragment_wgsl: fo.wgsl,
        compute_wgsl: compute,
        reflection: reflection(plan, Vec::new(), fo.outputs, Some(geometry), sampled),
    })
}
