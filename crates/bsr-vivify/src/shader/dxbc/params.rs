use std::collections::BTreeMap;

use crate::pack::Member;
use crate::unity::value::Value;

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
    pub slot: u32,
    pub sampler: Option<u32>,
    /// Unity's TextureDimension: 2 2D, 3 3D, 4 cube, 5 2D array, 6 cube array.
    pub dim: i64,
    pub multisampled: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Params {
    pub cbuffers: Vec<CBufferParam>,
    pub textures: Vec<TextureParam>,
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
    name(v.int("m_NameIndex")).ok_or_else(|| {
        format!(
            "name index {} not in the pass's table",
            v.int("m_NameIndex")
        )
    })
}

pub fn params_2019(sp: &Value, name: &dyn Fn(i64) -> Option<String>) -> Result<Params, String> {
    let nm = |v: &Value| name_index(name, v);
    let mut out = Params::default();
    let mut slots: BTreeMap<String, u32> = BTreeMap::new();
    for b in sp.array("m_ConstantBufferBindings") {
        slots.insert(nm(b)?, b.int("m_Index") as u32);
    }
    for cb in sp.array("m_ConstantBuffers") {
        let cname = nm(cb)?;
        let Some(&slot) = slots.get(&cname) else {
            continue;
        };
        out.cbuffers.push(CBufferParam {
            name: cname,
            slot,
            size: cb.int("m_Size").max(0) as u32,
            members: cbuffer_members(cb, name)?,
        });
    }
    // a binding without a parameter group: an empty buffer of the program's declared size
    for (n, &slot) in &slots {
        if !out.cbuffers.iter().any(|c| &c.name == n) {
            out.cbuffers.push(CBufferParam {
                name: n.clone(),
                slot,
                size: 0,
                members: Vec::new(),
            });
        }
    }
    for t in sp.array("m_TextureParams") {
        let s = t.int("m_SamplerIndex");
        out.textures.push(TextureParam {
            name: nm(t)?,
            slot: t.int("m_Index") as u32,
            sampler: (0..16).contains(&s).then_some(s as u32),
            dim: t.int("m_Dim"),
            multisampled: t.int("m_MultiSampled") != 0,
        });
    }
    // SamplerParameter serializes as `sampler` (the packed state) and `bindPoint`
    for s in sp.array("m_Samplers") {
        out.samplers
            .push((s.int("bindPoint") as u32, s.int("sampler") as u32));
    }
    out.buffers = sp.array("m_BufferParams").len() + sp.array("m_UAVParams").len();
    Ok(out)
}

fn cbuffer_members(
    cb: &Value,
    name: &dyn Fn(i64) -> Option<String>,
) -> Result<Vec<Member>, String> {
    let nm = |v: &Value| name_index(name, v);
    let mut members = Vec::new();
    for v in cb.array("m_VectorParams") {
        let n = v.int("m_ArraySize");
        members.push(Member {
            name: nm(v)?,
            offset: v.int("m_Index") as u32,
            kind: member_kind(v.int("m_Type")),
            components: v.int("m_Dim").clamp(1, 4) as u32,
            count: n.max(1) as u32,
            stride: if n > 0 { 16 } else { 0 },
        });
    }
    for m in cb.array("m_MatrixParams") {
        let n = m.int("m_ArraySize");
        let rows = m.int("m_RowCount");
        if rows != 4 {
            return Err(format!("matrix {} with {rows} rows", nm(m)?));
        }
        members.push(Member {
            name: nm(m)?,
            offset: m.int("m_Index") as u32,
            kind: member_kind(m.int("m_Type")),
            components: 16,
            count: n.max(1) as u32,
            stride: if n > 0 { 64 } else { 0 },
        });
    }
    if !cb.array("m_StructParams").is_empty() {
        return Err(format!("constant buffer {}: struct parameters", nm(cb)?));
    }
    members.sort_by_key(|m| m.offset);
    Ok(members)
}

/// Unity 2021.2+'s common parameters hold the members every variant shares, but a buffer whose slot
/// differs between variants is bound only by each variant's own entry.
pub fn unbound_cbuffers_2019(
    sp: &Value,
    name: &dyn Fn(i64) -> Option<String>,
) -> Result<Vec<CBufferParam>, String> {
    let nm = |v: &Value| name_index(name, v);
    let mut bound: Vec<String> = Vec::new();
    for b in sp.array("m_ConstantBufferBindings") {
        bound.push(nm(b)?);
    }
    let mut out = Vec::new();
    for cb in sp.array("m_ConstantBuffers") {
        let cname = nm(cb)?;
        if bound.contains(&cname) {
            continue;
        }
        out.push(CBufferParam {
            name: cname,
            slot: 0,
            size: cb.int("m_Size").max(0) as u32,
            members: cbuffer_members(cb, name)?,
        });
    }
    Ok(out)
}

/// The entry: int version; int group count; per group an aligned string name ("" = $Globals), int
/// used size, int member count, per member (aligned string name, int type, rows, columns,
/// is-matrix, array size, byte offset), int struct count; int binding count; per binding an aligned
/// string name, int type (0 texture + a uint: bit 0 multisampled, the rest the dimension; 1
/// constant buffer slot; 2 structured buffer; 3 UAV; 4 inline sampler state), int index, int extra
/// (a texture's sampler, a sampler's packed state).
pub fn params_2021(
    entry: &[u8],
    common: Option<&Value>,
    name: &dyn Fn(i64) -> Option<String>,
) -> Result<crate::shader::dxbc::Params, String> {
    use crate::shader::dxbc::{CBufferParam, Params, TextureParam};
    let mut pos = 0usize;
    let i32_ = |pos: &mut usize| -> Result<i32, String> {
        let b = entry
            .get(*pos..*pos + 4)
            .ok_or("parameter blob truncated")?;
        *pos += 4;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let string = |pos: &mut usize| -> Result<String, String> {
        let n = i32_(pos)?.max(0) as usize;
        let s = String::from_utf8_lossy(
            entry
                .get(*pos..*pos + n)
                .ok_or("parameter blob truncated")?,
        )
        .into_owned();
        *pos = (*pos + n).div_ceil(4) * 4;
        Ok(s)
    };
    let kind = |t: i32| match t {
        1 | 4 => 'i',
        2 | 5 => 'u',
        _ => 'f',
    };
    let member = |pos: &mut usize| -> Result<crate::pack::Member, String> {
        let name = string(pos)?;
        let (ty, rows, cols, matrix, array, offset) = (
            i32_(pos)?,
            i32_(pos)?,
            i32_(pos)?,
            i32_(pos)? > 0,
            i32_(pos)?,
            i32_(pos)?,
        );
        if matrix && rows != 4 {
            return Err(format!("matrix {name} with {rows} rows"));
        }
        Ok(crate::pack::Member {
            name,
            offset: offset as u32,
            kind: kind(ty),
            components: if matrix { 16 } else { cols.clamp(1, 4) as u32 },
            count: array.max(1) as u32,
            stride: if array > 0 {
                if matrix {
                    64
                } else {
                    16
                }
            } else {
                0
            },
        })
    };
    let _version = i32_(&mut pos)?;
    let mut groups: Vec<(String, u32, Vec<crate::pack::Member>)> = Vec::new();
    for g in 0..i32_(&mut pos)? {
        let gname = string(&mut pos)?;
        let used = i32_(&mut pos)?.max(0) as u32;
        let mut members = Vec::new();
        for _ in 0..i32_(&mut pos)? {
            members.push(member(&mut pos)?);
        }
        let structs = i32_(&mut pos)?;
        if structs > 0 {
            return Err(format!("constant buffer {gname}: struct parameters"));
        }
        if g == 0 && members.is_empty() {
            continue;
        }
        groups.push((
            if gname.is_empty() {
                "$Globals".into()
            } else {
                gname
            },
            used,
            members,
        ));
    }
    let mut out = Params::default();
    let mut slots: Vec<(String, u32)> = Vec::new();
    for _ in 0..i32_(&mut pos)? {
        let bname = string(&mut pos)?;
        let (ty, index, extra) = (i32_(&mut pos)?, i32_(&mut pos)?, i32_(&mut pos)?);
        match ty {
            0 => {
                let more = i32_(&mut pos)? as u32;
                out.textures.push(TextureParam {
                    name: bname,
                    slot: index as u32,
                    sampler: (0..16).contains(&extra).then_some(extra as u32),
                    dim: (more >> 1) as i64,
                    multisampled: more & 1 != 0,
                });
            }
            1 => slots.push((bname, index as u32)),
            2 | 3 => out.buffers += 1,
            4 => out.samplers.push((index as u32, extra as u32)),
            t => return Err(format!("parameter binding {bname}: type {t}")),
        }
    }
    // the stage's common parameters: a buffer's slot may be there only
    let cp = common
        .map(|c| crate::shader::dxbc::params_2019(c, name))
        .transpose()?;
    for cb in cp.iter().flat_map(|cp| &cp.cbuffers) {
        if !slots.iter().any(|(n, _)| *n == cb.name) {
            slots.push((cb.name.clone(), cb.slot));
        }
    }
    for (gname, used, mut members) in groups {
        let Some(&(_, slot)) = slots.iter().find(|(n, _)| *n == gname) else {
            continue;
        };
        members.sort_by_key(|m| m.offset);
        out.cbuffers.push(CBufferParam {
            name: gname,
            slot,
            size: used,
            members,
        });
    }
    for (n, slot) in &slots {
        if !out.cbuffers.iter().any(|c| &c.name == n) {
            out.cbuffers.push(CBufferParam {
                name: n.clone(),
                slot: *slot,
                size: 0,
                members: Vec::new(),
            });
        }
    }
    let merge = |mine: &mut CBufferParam, cb: CBufferParam| {
        mine.size = mine.size.max(cb.size);
        for m in cb.members {
            if !mine.members.iter().any(|x| x.name == m.name) {
                mine.members.push(m);
            }
        }
        mine.members.sort_by_key(|m| m.offset);
    };
    if let Some(cp) = cp {
        for cb in cp.cbuffers {
            match out.cbuffers.iter_mut().find(|x| x.name == cb.name) {
                Some(mine) => merge(mine, cb),
                None => out.cbuffers.push(cb),
            }
        }
        for t in cp.textures {
            if !out.textures.iter().any(|x| x.name == t.name) {
                out.textures.push(t);
            }
        }
        for s in cp.samplers {
            if !out.samplers.iter().any(|x| x.0 == s.0) {
                out.samplers.push(s);
            }
        }
        out.buffers += cp.buffers;
    }
    // the members of common buffers bound only by the variant's entry (their slot differs between
    // variants)
    if let Some(c) = common {
        for cb in crate::shader::dxbc::unbound_cbuffers_2019(c, name)? {
            if let Some(mine) = out.cbuffers.iter_mut().find(|x| x.name == cb.name) {
                merge(mine, cb);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn params_2021_common_members() {
        let mut e: Vec<u8> = Vec::new();
        let int = |e: &mut Vec<u8>, v: i32| e.extend_from_slice(&v.to_le_bytes());
        let string = |e: &mut Vec<u8>, s: &str| {
            e.extend_from_slice(&(s.len() as i32).to_le_bytes());
            e.extend_from_slice(s.as_bytes());
            while !e.len().is_multiple_of(4) {
                e.push(0);
            }
        };
        int(&mut e, 0x0c0a_75ba);
        int(&mut e, 3);
        string(&mut e, "");
        for v in [0, 0, 0] {
            int(&mut e, v);
        }
        string(&mut e, "$Globals");
        int(&mut e, 160);
        int(&mut e, 1);
        string(&mut e, "_Color");
        for v in [0, 1, 4, 0, 0, 144] {
            int(&mut e, v);
        }
        int(&mut e, 0);
        string(&mut e, "UnityLighting");
        for v in [768, 0, 0] {
            int(&mut e, v);
        }
        int(&mut e, 2);
        string(&mut e, "$Globals");
        for v in [1, 0, 0] {
            int(&mut e, v);
        }
        string(&mut e, "UnityLighting");
        for v in [1, 2, 0] {
            int(&mut e, v);
        }
        let obj = |kv: Vec<(&str, Value)>| {
            Value::Obj(kv.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
        };
        let vector = |name: i64, at: i64| {
            obj(vec![
                ("m_NameIndex", Value::Int(name)),
                ("m_Index", Value::Int(at)),
                ("m_ArraySize", Value::Int(0)),
                ("m_Type", Value::Int(0)),
                ("m_Dim", Value::Int(4)),
            ])
        };
        let cbuffer = |name: i64, size: i64, vectors: Vec<Value>| {
            obj(vec![
                ("m_NameIndex", Value::Int(name)),
                ("m_MatrixParams", Value::Array(vec![])),
                ("m_VectorParams", Value::Array(vectors)),
                ("m_StructParams", Value::Array(vec![])),
                ("m_Size", Value::Int(size)),
            ])
        };
        let common = obj(vec![
            (
                "m_ConstantBuffers",
                Value::Array(vec![
                    cbuffer(5, 160, vec![vector(8, 32)]),
                    cbuffer(6, 768, vec![vector(9, 0), vector(10, 736)]),
                ]),
            ),
            (
                "m_ConstantBufferBindings",
                Value::Array(vec![obj(vec![
                    ("m_NameIndex", Value::Int(5)),
                    ("m_Index", Value::Int(0)),
                ])]),
            ),
        ]);
        let names = |i: i64| -> Option<String> {
            Some(
                [
                    "$Globals",
                    "UnityLighting",
                    "",
                    "_LightColor0",
                    "_WorldSpaceLightPos0",
                    "unity_OcclusionMaskSelector",
                ]
                .get((i - 5) as usize)?
                .to_string(),
            )
        };
        let p = params_2021(&e, Some(&common), &names).unwrap();
        let members = |cb: &str| -> Vec<(String, u32)> {
            p.cbuffers
                .iter()
                .find(|c| c.name == cb)
                .unwrap()
                .members
                .iter()
                .map(|m| (m.name.clone(), m.offset))
                .collect()
        };
        assert_eq!(
            members("$Globals"),
            vec![
                ("_LightColor0".to_string(), 32),
                ("_Color".to_string(), 144)
            ]
        );
        assert_eq!(
            members("UnityLighting"),
            vec![
                ("_WorldSpaceLightPos0".to_string(), 0),
                ("unity_OcclusionMaskSelector".to_string(), 736)
            ]
        );
        assert_eq!(
            p.cbuffers
                .iter()
                .find(|c| c.name == "UnityLighting")
                .map(|c| (c.slot, c.size)),
            Some((2, 768))
        );
    }
}
