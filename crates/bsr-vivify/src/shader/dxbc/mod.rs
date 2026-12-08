mod analyze;
mod bindings;
mod decode;
mod emit;
mod geometry;
mod instructions;
mod opcodes;
mod params;
mod stage;
mod tess;

use std::collections::BTreeMap;

use crate::pack::{Block, Converted, SamplerSlot};
use crate::shader::glsl::{ConvertError, FIRST_TEXTURE_BINDING, FIRST_UNITY_BLOCK_BINDING};
use analyze::analyze;
use bindings::{
    err, no_buffers, plan_bindings, reflection, texture_slots, validated, ProgramBindings,
};
use stage::emit_stage;

pub use analyze::Stage;
pub use decode::{chunks, listing, signature, SigElement};
pub use geometry::{
    convert_dxbc_geometry, GEOMETRY_DRAW_BINDING, GEOMETRY_INDEX_BINDING, GEOMETRY_OUT_BINDING,
    GEOMETRY_VERTEX_BINDING, INLINE_MAX_VERTICES,
};
pub use opcodes::{opcode_name, OPCODE_NAMES};
pub use params::{
    params_2019, params_2021, unbound_cbuffers_2019, CBufferParam, Params, TextureParam,
};
pub use tess::{convert_dxbc_tess, TESS_HEADER_WORDS, TESS_SCAN_WORKGROUP};

pub fn convert_dxbc(
    vs: &[u8],
    ps: &[u8],
    vs_params: &Params,
    ps_params: &Params,
) -> Result<Converted, ConvertError> {
    let v = analyze(vs, Stage::Vertex).map_err(err("vertex"))?;
    let f = analyze(ps, Stage::Fragment).map_err(err("fragment"))?;
    no_buffers(&[(vs_params, "vertex"), (ps_params, "fragment")])?;
    let (plan, keys) = plan_bindings(
        &[(0, &v, vs_params, "vertex"), (1, &f, ps_params, "fragment")],
        false,
    )?;
    let vo = emit_stage(&v, vs_params, &plan, &keys[0], &f.inputs).map_err(err("vertex"))?;
    let fo =
        emit_stage(&f, ps_params, &plan, &keys[1], &BTreeMap::new()).map_err(err("fragment"))?;
    validated("vertex", &vo.wgsl)?;
    validated("fragment", &fo.wgsl)?;
    let sampled = vo.pairs.union(&fo.pairs).copied().collect();
    Ok(Converted {
        vertex_wgsl: vo.wgsl,
        fragment_wgsl: fo.wgsl,
        compute_wgsl: String::new(),
        reflection: reflection(plan, vo.inputs, fo.outputs, None, sampled),
    })
}

/// what the browser's compiler sees
pub fn validate(wgsl: &str) -> Result<(), String> {
    let m = naga::front::wgsl::parse_str(wgsl)
        .map_err(|e| format!("wgsl parse: {}", e.emit_to_string(wgsl)))?;
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::default(),
    )
    .validate(&m)
    .map_err(|e| format!("wgsl validate: {}", e.emit_to_string(wgsl)))?;
    Ok(())
}

pub fn translate_alone(code: &[u8], params: &Params, stage: Stage) -> Result<String, String> {
    let s = analyze(code, stage)?;
    let mut plan = ProgramBindings::default();
    let mut keys = BTreeMap::new();
    for (&slot, &declared) in &s.cbs {
        let cb = params
            .cbuffers
            .iter()
            .find(|c| c.slot == slot)
            .ok_or_else(|| format!("cb{slot} has no Unity constant buffer"))?;
        let binding = FIRST_UNITY_BLOCK_BINDING + plan.blocks.len() as u32;
        let key = format!("{slot}");
        let size = (declared * 16).max(cb.size.div_ceil(16) * 16).max(16);
        plan.blocks.push((
            key.clone(),
            Block {
                name: cb.name.clone(),
                binding,
                size,
                members: cb.members.clone(),
                vertex: true,
                fragment: true,
            },
        ));
        keys.insert(slot, key);
    }
    texture_slots(&s, params, &mut plan)?;
    let after = FIRST_TEXTURE_BINDING + 2 * plan.textures.len() as u32;
    for &(sm, packed) in &params.samplers {
        if s.samplers.contains_key(&sm) && !plan.samplers.iter().any(|x| x.packed == packed) {
            let binding = after + plan.samplers.len() as u32;
            plan.samplers.push(SamplerSlot {
                binding,
                packed,
                comparison: s.samplers[&sm],
            });
        }
    }
    let out = emit_stage(&s, params, &plan, &keys, &BTreeMap::new())?;
    validate(&out.wgsl)?;
    Ok(out.wgsl)
}
