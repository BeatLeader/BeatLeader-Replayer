//! Programs with tessellation (vertex -> hull -> D3D11 tessellator ([`crate::tess`]) -> domain [-> geometry] -> pixel)
//! as a compute pre-pass, like geometry programs. Its entry points run per draw in order:
//! - `count` (per patch): the vertex program on the input control points, the hull's control-point phase (none: the
//!   control points pass through, D3D's rule) and its fork / join phases, the factors, the patch's slot count; the
//!   hull's outputs saved per patch.
//! - `scan` (one workgroup): the counts' exclusive prefix sums, the total and the total drawn (capped by capacity).
//! - `emit` (per patch): per tessellated triangle the domain program at its corners, then the geometry program (point
//!   input: on the first corner), recorded as a geometry program's emits; without one the triangle is the record.
//!
//! The draw buffer (u32): 0 first index, 1 patch count P, 2 base vertex, 3 capacity (triangle slots), 4 slots drawn,
//! 5 slots needed (the engine grows the buffer from it), 6-7 zero, 8-11 the indirect draw arguments; then P counts,
//! P offsets, P x `patch_words` saved hull outputs, capacity x `record_words` records.
//!
//! Only triangles that draw (three or more vertices emitted) take a slot: `count` runs the domain and geometry programs
//! too when the geometry program may emit nothing (a distance fade). The clip volume is not tested: a count following
//! the view direction would overflow a buffer sized at another pose.

use std::collections::{BTreeMap, BTreeSet};

use super::*;
use crate::pack::TessT;

/// Words before the counts in a tessellation draw's buffer.
pub const TESS_HEADER_WORDS: u32 = 12;
/// The `scan` entry's workgroup size.
pub const TESS_SCAN_WORKGROUP: u32 = 256;

/// Whether a geometry program emits a triangle every run: three emits or more outside any `if` / `loop` / `switch` and
/// none after a `ret` / `retc` / `discard`. Then `count` takes the tessellator's count as is.
fn gs_always_emits(g: &StageInfo) -> bool {
    let (mut depth, mut emits, mut ended) = (0i32, 0u32, false);
    for inst in &g.insts {
        match opcode_name(inst.op).as_str() {
            "if" | "loop" | "switch" => depth += 1,
            "endif" | "endloop" | "endswitch" => depth -= 1,
            "emit" | "emitthencut" | "emit_stream" | "emitthencut_stream" => {
                if depth > 0 || ended {
                    return false;
                }
                emits += 1;
            }
            "ret" if depth == 0 => ended = true,
            "ret" | "retc" | "discard" => return false,
            _ => {}
        }
    }
    emits >= 3
}

/// The triangle domain's patch-constant system values (D3D10_SB_NAME): the U == 0, V == 0, W == 0 edge factors and the
/// inside factor.
const TRI_FACTORS: [u32; 4] = [17, 18, 19, 20];

#[allow(clippy::too_many_arguments)]
pub fn convert_dxbc_tess(vs: &[u8], hs: &[u8], ds: &[u8], gs: Option<&[u8]>, ps: &[u8], vs_params: &Params, hs_params: &Params, ds_params: &Params, gs_params: Option<&Params>, ps_params: &Params) -> Result<Converted, ConvertError> {
    let v = analyze(vs, Stage::Vertex).map_err(err("vertex"))?;
    let phases = analyze_hull(hs).map_err(err("hull"))?;
    let d = analyze(ds, Stage::Domain).map_err(err("domain"))?;
    let g = match gs {
        Some(code) => Some(analyze(code, Stage::Geometry).map_err(err("geometry"))?),
        None => None,
    };
    let f = analyze(ps, Stage::Fragment).map_err(err("fragment"))?;
    let empty = Params::default();
    let gp = gs_params.unwrap_or(&empty);
    no_buffers(&[(vs_params, "vertex"), (hs_params, "hull"), (ds_params, "domain"), (gp, "geometry"), (ps_params, "fragment")])?;
    // the tessellator state (declared before the hull's first phase: every phase carries it)
    let td = phases.first().map(|p| p.0.tess).ok_or_else(|| err("hull")("no phases".into()))?;
    if td.domain != 2 {
        return Err(err("hull")(format!("tessellator domain {} (only the triangle domain is emulated)", td.domain)));
    }
    if !(1..=4).contains(&td.partitioning) {
        return Err(err("hull")(format!("partitioning {}", td.partitioning)));
    }
    if !matches!(td.primitive, 3 | 4) {
        return Err(err("hull")(format!("tessellator output primitive {} (triangles only)", td.primitive)));
    }
    let (ic, oc) = (td.input_cps.max(1), td.output_cps);
    if ic > 32 || oc > 32 {
        return Err(err("hull")(format!("{ic} / {oc} control points")));
    }
    let cp_phase = phases.iter().any(|p| p.0.phase == Phase::ControlPoint);
    // without a control-point phase the output control points are the input ones
    let oc = if cp_phase { oc } else { ic };
    // the factors' registers (a fork / join phase's outputs declared with the triangle's factor system values)
    let mut factor_at = [None; 4];
    for (s, _) in &phases {
        for &(sys, r, m) in &s.sysouts {
            if let Some(k) = TRI_FACTORS.iter().position(|&x| x == sys) {
                factor_at[k] = Some((r, m.trailing_zeros()));
            }
        }
    }
    let factor_at: Vec<(u32, u32)> = factor_at.iter().map(|x| x.ok_or_else(|| err("hull")("a triangle factor is not written".into()))).collect::<Result<_, _>>()?;
    // the geometry program's input: triangles, or points (the triangle's first vertex)
    let (gs_pv, max_v) = match &g {
        Some(g) => {
            let (prim, topo, mv) = g.gs;
            if topo != 5 {
                return Err(err("geometry")(format!("output topology {topo} (triangle strips only)")));
            }
            if !(3..=64).contains(&mv) {
                return Err(err("geometry")(format!("{mv} output vertices")));
            }
            match prim {
                1 => (1u32, mv),
                3 => (3u32, mv),
                _ => return Err(err("geometry")(format!("input primitive {prim} after tessellation (points and triangles only)"))),
            }
        }
        None => (3, 3),
    };
    let per = 3 * (max_v - 2);

    // the key indices: 0 vertex, 1 pixel, 2 hull (all phases: one subprogram), 3 domain, 4 geometry
    let mut stages: Vec<PlanStage> = vec![(0, &v, vs_params, "vertex"), (1, &f, ps_params, "fragment")];
    for (s, _) in &phases {
        stages.push((2, s, hs_params, "hull"));
    }
    stages.push((3, &d, ds_params, "domain"));
    if let Some(g) = &g {
        stages.push((4, g, gp, "geometry"));
    }
    let (plan, keys) = plan_bindings(&stages, true)?;
    let ps_modes = &f.inputs;
    let vb = emit_body(&v, vs_params, &plan, &keys[0], "vs_").map_err(err("vertex"))?;
    let mut hbodies = Vec::new();
    for (s, n) in &phases {
        let b = emit_body(s, hs_params, &plan, &keys[2], "hs_").map_err(err("hull"))?;
        hbodies.push((s, *n, b));
    }
    let db = emit_body(&d, ds_params, &plan, &keys[3], "ds_").map_err(err("domain"))?;
    let gb = match &g {
        Some(g) => Some(emit_body(g, gp, &plan, &keys[4], "gs_").map_err(err("geometry"))?),
        None => None,
    };
    // the registers: the vertex program's outputs (the input control points), the output control points (the
    // control-point phase's outputs, or the inputs passed through; what the phases and the domain program read), the
    // patch constants (the fork / join outputs and what is read of them)
    let max_reg = |it: &mut dyn Iterator<Item = u32>| it.max().map_or(1, |m| m + 1);
    let n_vo = max_reg(&mut v.outputs.keys().copied());
    let mut ocp_regs: Vec<u32> = Vec::new();
    let mut pc_regs: Vec<u32> = Vec::new();
    for (s, _) in &phases {
        for (&(ty, r), _) in &s.tin {
            match ty {
                O_OCP => ocp_regs.push(r),
                O_PC => pc_regs.push(r),
                _ => {}
            }
        }
        match s.phase {
            Phase::ControlPoint => ocp_regs.extend(s.outputs.keys().copied()),
            _ => pc_regs.extend(s.outputs.keys().copied()),
        }
    }
    for (&(ty, r), _) in &d.tin {
        match ty {
            O_ICP => ocp_regs.push(r),
            O_PC => pc_regs.push(r),
            _ => {}
        }
    }
    if !cp_phase {
        ocp_regs.extend(v.outputs.keys().copied());
    }
    let n_oc = max_reg(&mut ocp_regs.iter().copied()).max(if cp_phase { 1 } else { n_vo });
    let n_pc = max_reg(&mut pc_regs.iter().copied()).max(4);
    let patch_words = oc * n_oc * 4 + n_pc * 4;
    // a record per triangle slot: the geometry program's (the emitted count, the strip positions, the emitted
    // vertices), or the domain outputs at the triangle's three corners
    let outputs = match &g {
        Some(g) => &g.outputs,
        None => &d.outputs,
    };
    let stored = recorded(outputs);
    let words = stored.len() as u32 * 4;
    let record = 1 + max_v + max_v * words;
    let compute = (|| -> Result<String, String> {
        let mut w = String::new();
        let mut with: Vec<(&StageInfo, &Body)> = vec![(&v, &vb)];
        for (s, _, b) in &hbodies {
            with.push((s, b));
        }
        with.push((&d, &db));
        if let (Some(g), Some(b)) = (&g, &gb) {
            with.push((g, b));
        }
        declare_bindings(&mut w, &plan, &with)?;
        let _ = writeln!(w, "@group(0) @binding({GEOMETRY_VERTEX_BINDING}) var<storage, read> gvb: array<f32>;");
        let _ = writeln!(w, "@group(0) @binding({GEOMETRY_INDEX_BINDING}) var<storage, read> gib: array<u32>;");
        let _ = writeln!(w, "@group(0) @binding({GEOMETRY_OUT_BINDING}) var<storage, read_write> gout: array<u32>;");
        vertex_program(&mut w, &v, &vb.wgsl);
        // the hull program: one function per phase (an instanced phase called per instance)
        if let Some((s, _)) = phases.first() {
            icb_decl(&mut w, s, "hs_");
        }
        let _ = writeln!(w, "var<private> hs_icp: array<array<vec4<u32>, {n_vo}>, {ic}>;");
        let _ = writeln!(w, "var<private> hs_ocp: array<array<vec4<u32>, {n_oc}>, {}>;", oc.max(1));
        let _ = writeln!(w, "var<private> hs_pc: array<vec4<u32>, {n_pc}>;");
        w.push_str("var<private> hs_cpid: u32;\nvar<private> hs_iid: u32;\nvar<private> hs_prim_id: u32;\n");
        for (k, (s, _, b)) in hbodies.iter().enumerate() {
            stage_fn(&mut w, &format!("hs_phase{k}"), s, "hs_", &b.wgsl);
        }
        icb_decl(&mut w, &d, "ds_");
        w.push_str("var<private> ds_dom: vec4<u32>;\n");
        for &o in d.outputs.keys() {
            let _ = writeln!(w, "var<private> ds_o{o}: vec4<u32>;");
        }
        stage_fn(&mut w, "ds_vmain", &d, "ds_", &db.wgsl);
        // the geometry program: its emits into the slot's record at `gs_rec`, nothing stored while `count` counts
        w.push_str("var<private> gs_rec: u32;\nvar<private> gs_en: u32;\nvar<private> gs_sc: u32;\nvar<private> gs_prim_id: u32;\nvar<private> ts_counting: bool;\n");
        // a triangle that draws nothing: fewer than three vertices emitted (the grass's distance fade)
        let _ = writeln!(w, "fn ts_visible() -> bool {{\n    return gs_en >= 3u;\n}}");
        if let (Some(g), Some(b)) = (&g, &gb) {
            let n_in = g.inputs.keys().max().map_or(1, |m| m + 1);
            icb_decl(&mut w, g, "gs_");
            let _ = writeln!(w, "var<private> gs_vin: array<array<vec4<u32>, {n_in}>, {gs_pv}>;");
            for &o in g.outputs.keys() {
                let _ = writeln!(w, "var<private> gs_o{o}: vec4<u32>;");
            }
            w.push_str("fn gs_emit() {\n");
            let _ = writeln!(w, "    if (gs_en < {max_v}u) {{");
            w.push_str("        if (!ts_counting) {\n");
            let _ = writeln!(w, "        let o = gs_rec + {}u + gs_en * {words}u;", 1 + max_v);
            store_registers(&mut w, &stored, "gs_o");
            w.push_str("        gout[gs_rec + 1u + gs_en] = gs_sc;\n        }\n        gs_en = gs_en + 1u;\n        gs_sc = gs_sc + 1u;\n    }\n}\nfn gs_cut() {\n    gs_sc = 0u;\n}\n");
            stage_fn(&mut w, "gs_vmain", g, "gs_", &b.wgsl);
        }
        // a patch: the vertex program on its control points, the hull's phases
        let _ = writeln!(w, "fn patch_load(t: u32) {{\n    let first = gout[0];\n    let base = bitcast<i32>(gout[2]);\n    for (var i = 0u; i < {ic}u; i = i + 1u) {{\n        let vi = u32(i32(gib[first + t * {ic}u + i]) + base);\n        let o = vi * 46u;");
        pull_inputs(&mut w, &v)?;
        w.push_str("        vs_vmain();\n");
        for &o in v.outputs.keys() {
            let _ = writeln!(w, "        hs_icp[i][{o}] = vs_o{o};");
        }
        w.push_str("    }\n    hs_prim_id = t;\n");
        if !cp_phase {
            let _ = writeln!(w, "    for (var c = 0u; c < {ic}u; c = c + 1u) {{");
            for &o in v.outputs.keys() {
                let _ = writeln!(w, "        hs_ocp[c][{o}] = hs_icp[c][{o}];");
            }
            w.push_str("    }\n");
        }
        for (k, (s, n, _)) in hbodies.iter().enumerate() {
            match s.phase {
                Phase::ControlPoint => {
                    let _ = writeln!(w, "    for (var c = 0u; c < {oc}u; c = c + 1u) {{\n        hs_cpid = c;\n        hs_phase{k}();\n    }}");
                }
                _ => {
                    let _ = writeln!(w, "    for (var c = 0u; c < {}u; c = c + 1u) {{\n        hs_iid = c;\n        hs_phase{k}();\n    }}", n.max(&1));
                }
            }
        }
        w.push_str("}\n");
        // the factors from the patch constants
        let fx = |k: usize| format!("bitcast<f32>(hs_pc[{}].{})", factor_at[k].0, comp(factor_at[k].1 as usize));
        let _ = writeln!(w, "fn patch_factors() -> bool {{\n    return ts_setup(vec3<f32>({}, {}, {}), {}, {}u, {});\n}}", fx(0), fx(1), fx(2), fx(3), td.partitioning, f32_lit(td.max_factor.to_bits()));
        // the saved hull outputs of patch t
        let pd = format!("{TESS_HEADER_WORDS}u + 2u * gout[1] + t * {patch_words}u");
        let _ = writeln!(w, "fn patch_save(t: u32) {{\n    let o = {pd};\n    for (var c = 0u; c < {}u; c = c + 1u) {{\n        for (var r = 0u; r < {n_oc}u; r = r + 1u) {{\n            let k = o + (c * {n_oc}u + r) * 4u;\n            let x = hs_ocp[c][r];\n            gout[k] = x.x;\n            gout[k + 1u] = x.y;\n            gout[k + 2u] = x.z;\n            gout[k + 3u] = x.w;\n        }}\n    }}", oc.max(1));
        let _ = writeln!(w, "    for (var r = 0u; r < {n_pc}u; r = r + 1u) {{\n        let k = o + {}u + r * 4u;\n        let x = hs_pc[r];\n        gout[k] = x.x;\n        gout[k + 1u] = x.y;\n        gout[k + 2u] = x.z;\n        gout[k + 3u] = x.w;\n    }}\n}}", oc.max(1) * n_oc * 4);
        let _ = writeln!(w, "fn patch_restore(t: u32) {{\n    let o = {pd};\n    for (var c = 0u; c < {}u; c = c + 1u) {{\n        for (var r = 0u; r < {n_oc}u; r = r + 1u) {{\n            let k = o + (c * {n_oc}u + r) * 4u;\n            hs_ocp[c][r] = vec4<u32>(gout[k], gout[k + 1u], gout[k + 2u], gout[k + 3u]);\n        }}\n    }}", oc.max(1));
        let _ = writeln!(w, "    for (var r = 0u; r < {n_pc}u; r = r + 1u) {{\n        let k = o + {}u + r * 4u;\n        hs_pc[r] = vec4<u32>(gout[k], gout[k + 1u], gout[k + 2u], gout[k + 3u]);\n    }}\n}}", oc.max(1) * n_oc * 4);
        // the tessellator's callback: the domain program at the triangle's corners, the geometry program on them
        w.push_str("var<private> ts_slot: u32;\nvar<private> ts_end: u32;\nvar<private> ts_base: u32;\n");
        let (b, c) = if td.primitive == 4 { ("c", "b") } else { ("b", "c") };
        let _ = writeln!(w, "fn ts_triangle(a: vec3<f32>, {b}: vec3<f32>, {c}: vec3<f32>) {{\n    if (ts_slot >= ts_end) {{\n        return;\n    }}\n    gs_rec = ts_base + ts_slot * {record}u;\n    gs_en = 0u;\n    gs_sc = 0u;\n    gs_prim_id = hs_prim_id;");
        let corners = ["a", "b", "c"];
        match &g {
            Some(g) => {
                for (i, corner) in corners.iter().enumerate().take(gs_pv as usize) {
                    let _ = writeln!(w, "    ds_dom = bitcast<vec4<u32>>(vec4<f32>({corner}, 0.0f));\n    ds_vmain();");
                    for &r in g.inputs.keys() {
                        if d.outputs.contains_key(&r) {
                            let _ = writeln!(w, "    gs_vin[{i}][{r}] = ds_o{r};");
                        }
                    }
                }
                w.push_str("    gs_vmain();\n");
            }
            None => {
                // the triangle itself: a strip of its three vertices
                for (i, corner) in corners.iter().enumerate() {
                    let _ = writeln!(w, "    ds_dom = bitcast<vec4<u32>>(vec4<f32>({corner}, 0.0f));\n    ds_vmain();");
                    let _ = writeln!(w, "    if (!ts_counting) {{\n        let o = gs_rec + {}u + {i}u * {words}u;", 1 + max_v);
                    store_registers(&mut w, &stored, "ds_o");
                    let _ = writeln!(w, "        gout[gs_rec + 1u + {i}u] = {i}u;\n    }}");
                }
                w.push_str("    gs_en = 3u;\n");
            }
        }
        // a triangle that cannot show takes no slot (the next one reuses it)
        w.push_str("    if (!ts_visible()) {\n        return;\n    }\n    if (!ts_counting) {\n        gout[gs_rec] = gs_en;\n    }\n    ts_slot = ts_slot + 1u;\n}\n");
        w.push_str(crate::tess::WGSL);
        let wg = GEOMETRY_WORKGROUP;
        // the patch's slots: its triangles that emit when the geometry program may emit nothing, else the
        // tessellator's count
        let counting = if g.as_ref().is_some_and(|g| !gs_always_emits(g)) {
            "        ts_counting = true;\n        ts_slot = 0u;\n        ts_end = 0xffffffffu;\n        ts_base = 0u;\n        ts_run();\n        n = ts_slot;\n        ts_counting = false;\n"
        } else {
            "        n = ts_count();\n"
        };
        let _ = writeln!(w, "@compute @workgroup_size({wg})\nfn count(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(num_workgroups) nw: vec3<u32>) {{\n    let t = gid.x + gid.y * nw.x * {wg}u;\n    if (t >= gout[1]) {{\n        return;\n    }}\n    patch_load(t);\n    var n = 0u;\n    if (patch_factors()) {{\n{counting}    }}\n    gout[{TESS_HEADER_WORDS}u + t] = n;\n    patch_save(t);\n}}");
        let sw = TESS_SCAN_WORKGROUP;
        let _ = writeln!(w, "var<workgroup> sc_sum: array<u32, {sw}>;\n@compute @workgroup_size({sw})\nfn scan(@builtin(local_invocation_index) li: u32) {{\n    let p = gout[1];\n    let per = (p + {}u) / {sw}u;\n    let lo = min(li * per, p);\n    let hi = min(lo + per, p);\n    var s = 0u;\n    for (var i = lo; i < hi; i = i + 1u) {{\n        s = s + gout[{TESS_HEADER_WORDS}u + i];\n    }}\n    sc_sum[li] = s;\n    workgroupBarrier();\n    if (li == 0u) {{\n        var acc = 0u;\n        for (var k = 0u; k < {sw}u; k = k + 1u) {{\n            let x = sc_sum[k];\n            sc_sum[k] = acc;\n            acc = acc + x;\n        }}\n        gout[5] = acc;\n        gout[4] = min(acc, gout[3]);\n        gout[8] = min(acc, gout[3]) * {per}u;\n        gout[9] = 1u;\n        gout[10] = 0u;\n        gout[11] = 0u;\n    }}\n    workgroupBarrier();\n    var o = sc_sum[li];\n    for (var i = lo; i < hi; i = i + 1u) {{\n        gout[{TESS_HEADER_WORDS}u + p + i] = o;\n        o = o + gout[{TESS_HEADER_WORDS}u + i];\n    }}\n}}", sw - 1);
        let _ = writeln!(w, "@compute @workgroup_size({wg})\nfn emit(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(num_workgroups) nw: vec3<u32>) {{\n    let t = gid.x + gid.y * nw.x * {wg}u;\n    let p = gout[1];\n    if (t >= p) {{\n        return;\n    }}\n    let n = gout[{TESS_HEADER_WORDS}u + t];\n    if (n == 0u) {{\n        return;\n    }}\n    patch_restore(t);\n    hs_prim_id = t;\n    if (!patch_factors()) {{\n        return;\n    }}\n    ts_slot = gout[{TESS_HEADER_WORDS}u + p + t];\n    ts_end = min(ts_slot + n, gout[3]);\n    ts_base = {TESS_HEADER_WORDS}u + 2u * p + p * {patch_words}u;\n    ts_run();\n    for (var s = ts_slot; s < ts_end; s = s + 1u) {{\n        gout[ts_base + s * {record}u] = 0u;\n    }}\n}}");
        Ok(w)
    })()
    .map_err(err("hull"))?;
    // the draw's vertex module: one vertex of a slot's recorded strips, a slot past the drawn total degenerate
    let module = (|| -> Result<String, String> {
        let (ofields, write, pos) = recorded_outputs(outputs, &stored, ps_modes, "output")?;
        let mut w = String::new();
        record_module_head(&mut w, &ofields, per);
        w.push_str("    var out: VOut;\n    if (tri >= gout[4]) {\n        out.pos = vec4<f32>(0.0f, 0.0f, -2.0f, 1.0f);\n        return out;\n    }\n");
        let _ = writeln!(w, "    let p = gout[1];\n    let rec = {TESS_HEADER_WORDS}u + 2u * p + p * {patch_words}u + tri * {record}u;\n    let en = min(gout[rec], {max_v}u);");
        w.push_str(SELECT_STRIP_CORNER);
        w.push_str("    if (sel == 0xffffffffu) {\n        out.pos = vec4<f32>(0.0f, 0.0f, -2.0f, 1.0f);\n        return out;\n    }\n");
        let _ = writeln!(w, "    let vo = rec + {}u + sel * {words}u;", 1 + max_v);
        let _ = writeln!(w, "    var q = bitcast<vec4<f32>>(gs_rv(vo + {pos}u));\n    q.y = -q.y * vivify_frame.y;\n    out.pos = q;");
        record_module_tail(&mut w, &write);
        Ok(w)
    })()
    .map_err(err("domain"))?;
    let fo = emit_stage(&f, ps_params, &plan, &keys[1], &BTreeMap::new()).map_err(err("fragment"))?;
    validated("hull", &compute)?;
    validated("domain", &module)?;
    validated("fragment", &fo.wgsl)?;
    let mut pairs: BTreeSet<(u32, u32)> = vb.pairs;
    for (_, _, b) in &hbodies {
        pairs.extend(&b.pairs);
    }
    pairs.extend(&db.pairs);
    if let Some(b) = &gb {
        pairs.extend(&b.pairs);
    }
    pairs.extend(&fo.pairs);
    let geometry = GeometryT {
        vertices_per_triangle: per,
        vertex_binding: GEOMETRY_VERTEX_BINDING,
        index_binding: GEOMETRY_INDEX_BINDING,
        out_binding: GEOMETRY_OUT_BINDING,
        draw_binding: GEOMETRY_DRAW_BINDING,
        inline: false,
        primitive_vertices: ic,
        record_words: record,
        tess: Some(TessT { patch_words, header_words: TESS_HEADER_WORDS, scan_workgroup: TESS_SCAN_WORKGROUP }),
    };
    Ok(Converted { vertex_wgsl: module, fragment_wgsl: fo.wgsl, compute_wgsl: compute, reflection: reflection(plan, Vec::new(), fo.outputs, Some(geometry), pairs.into_iter().collect()) })
}
