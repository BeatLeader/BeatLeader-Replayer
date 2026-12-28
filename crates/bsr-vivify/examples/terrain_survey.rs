//! Unity Terrains in a map zip's Vivify bundle: `--example terrain_survey -- <map.zip> <out.json>`.
//! Every Terrain (218) with its GameObject / prefab, material template, TerrainData (heightmap, holes,
//! splat layers, trees, details) and the custom events that spawn its prefab. Big arrays as counts /
//! min / max.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use bsr_format::package::MapFiles;
use bsr_format::timing::BpmTimeline;
use bsr_format::zip::read_zip;
use bsr_vivify::assets::{texture_format_name, Prefab, RendererKind};
use bsr_vivify::{class, AssetBundle, ObjRef, Value};
use serde_json::{json, Map, Value as J};

const TERRAIN_LAYER: i32 = 1953259897;
const TREE: i32 = 193;
const LOD_GROUP: i32 = 205;
const BILLBOARD_RENDERER: i32 = 227;
const BILLBOARD_ASSET: i32 = 226;

fn cname(id: i32) -> String {
    match id {
        TREE => "Tree".into(),
        BILLBOARD_ASSET => "BillboardAsset".into(),
        BILLBOARD_RENDERER => "BillboardRenderer".into(),
        _ => match class::name(id) {
            "?" => format!("class {id}"),
            n => n.to_string(),
        },
    }
}

fn obj_name(v: &Value) -> String {
    let n = v.string("m_Name");
    if !n.is_empty() {
        return n.to_string();
    }
    v.get("m_ParsedForm")
        .map(|p| p.string("m_Name").to_string())
        .unwrap_or_default()
}

fn is_pptr(v: &Value) -> bool {
    matches!(v, Value::Obj(f) if f.len() == 2 && f[0].0 == "m_FileID" && f[1].0 == "m_PathID")
}

fn is_num(v: &Value) -> bool {
    matches!(
        v,
        Value::Int(_) | Value::UInt(_) | Value::Float(_) | Value::Bool(_)
    )
}

fn num_stats(it: impl Iterator<Item = f64>) -> J {
    let (mut n, mut lo, mut hi, mut nz) = (0usize, f64::MAX, f64::MIN, 0usize);
    for x in it {
        n += 1;
        lo = lo.min(x);
        hi = hi.max(x);
        if x != 0.0 {
            nz += 1;
        }
    }
    if n == 0 {
        return json!({"count": 0});
    }
    json!({"count": n, "min": lo, "max": hi, "nonzero": nz})
}

fn byte_stats(b: &[u8]) -> J {
    let mut hist: BTreeMap<u8, usize> = BTreeMap::new();
    for x in b {
        *hist.entry(*x).or_default() += 1;
    }
    let mut top: Vec<(u8, usize)> = hist.into_iter().collect();
    top.sort_by(|a, b| b.1.cmp(&a.1));
    let h: Map<String, J> = top
        .iter()
        .take(8)
        .map(|(k, c)| (k.to_string(), json!(c)))
        .collect();
    json!({"bytes": b.len(), "distinct": top.len(), "hist": h})
}

/// A PPtr's target: "Class name" when it is in the bundle, else the externals file and path id.
fn pptr_json(ab: &AssetBundle, file: usize, v: &Value) -> J {
    let (fid, pid) = v.pptr();
    if pid == 0 {
        return J::Null;
    }
    if let Some(r) = ab.resolve(file, v).filter(|r| ab.info(*r).is_some()) {
        let name = ab.read(r).ok().map(|x| obj_name(&x)).unwrap_or_default();
        return json!(format!("{} {name}", cname(ab.class_of(r))));
    }
    let ext = (fid > 0)
        .then(|| ab.files[file].1.externals.get(fid as usize - 1))
        .flatten()
        .map(|e| e.path.clone());
    json!({"external": ext, "file_id": fid, "path_id": pid})
}

fn summ(ab: &AssetBundle, file: usize, v: &Value, depth: usize) -> J {
    match v {
        Value::Obj(f) => {
            if is_pptr(v) {
                return pptr_json(ab, file, v);
            }
            // Hash128
            if !f.is_empty() && f.iter().all(|(k, _)| k.starts_with("bytes[")) {
                return json!(f
                    .iter()
                    .map(|(_, x)| format!("{:02x}", x.as_i64()))
                    .collect::<String>());
            }
            if depth == 0 {
                return json!(format!("{{{} fields}}", f.len()));
            }
            let mut m = Map::new();
            for (k, x) in f {
                m.insert(k.clone(), summ(ab, file, x, depth - 1));
            }
            J::Object(m)
        }
        Value::Array(a) => {
            if a.len() > 8 && a.iter().all(is_num) {
                return num_stats(a.iter().map(|x| x.as_f64()));
            }
            if depth == 0 {
                return json!(format!("[{} items]", a.len()));
            }
            let mut out: Vec<J> = a
                .iter()
                .take(6)
                .map(|x| summ(ab, file, x, depth - 1))
                .collect();
            if a.len() > 6 {
                out.push(json!(format!("... {} items", a.len())));
            }
            J::Array(out)
        }
        Value::Map(m) => {
            if depth == 0 {
                return json!(format!("<map {}>", m.len()));
            }
            let mut out: Vec<J> = m
                .iter()
                .take(8)
                .map(|(k, x)| json!([summ(ab, file, k, depth - 1), summ(ab, file, x, depth - 1)]))
                .collect();
            if m.len() > 8 {
                out.push(json!(format!("... {} pairs", m.len())));
            }
            J::Array(out)
        }
        Value::Bytes(b) if b.len() <= 16 => json!(b),
        Value::Bytes(b) => byte_stats(b),
        Value::Floats(f) => num_stats(f.iter().map(|x| *x as f64)),
        Value::Words(w) => num_stats(w.iter().map(|x| *x as f64)),
        Value::Str(s) => json!(s.chars().take(200).collect::<String>()),
        Value::Float(x) => json!(x),
        Value::Int(x) => json!(x),
        Value::UInt(x) => json!(x),
        Value::Bool(x) => json!(x),
    }
}

fn tex_json(ab: &AssetBundle, file: usize, p: Option<&Value>) -> J {
    let Some(p) = p else { return J::Null };
    if p.pptr().1 == 0 {
        return J::Null;
    }
    let Some(r) = ab.resolve(file, p).filter(|r| ab.info(*r).is_some()) else {
        return pptr_json(ab, file, p);
    };
    let Ok(t) = ab.read(r) else {
        return json!("unreadable");
    };
    json!({"class": cname(ab.class_of(r)), "name": obj_name(&t), "w": t.int("m_Width"), "h": t.int("m_Height"),
        "format": texture_format_name(t.int("m_TextureFormat")), "mips": t.int("m_MipCount")})
}

fn shader_json(ab: &AssetBundle, file: usize, p: Option<&Value>) -> J {
    let Some(p) = p else { return J::Null };
    if p.pptr().1 == 0 {
        return J::Null;
    }
    match ab.resolve(file, p).filter(|r| ab.info(*r).is_some()) {
        Some(r) => ab
            .read(r)
            .map(|s| json!(obj_name(&s)))
            .unwrap_or(json!("unreadable shader")),
        None => pptr_json(ab, file, p),
    }
}

fn map_keys(v: Option<&Value>) -> Vec<(String, &Value)> {
    match v {
        Some(Value::Map(m)) => m
            .iter()
            .map(|(k, v)| (k.as_str().unwrap_or("").to_string(), v))
            .collect(),
        Some(Value::Array(a)) => a
            .iter()
            .map(|p| (p.string("first").to_string(), p.get("second").unwrap_or(p)))
            .collect(),
        _ => Vec::new(),
    }
}

fn material_json(ab: &AssetBundle, file: usize, p: Option<&Value>) -> J {
    let Some(p) = p else { return J::Null };
    if p.pptr().1 == 0 {
        return J::Null;
    }
    let Some(r) = ab.resolve(file, p).filter(|r| ab.info(*r).is_some()) else {
        return json!({"local": false, "ref": pptr_json(ab, file, p)});
    };
    let Ok(m) = ab.read(r) else {
        return json!("unreadable material");
    };
    let sp = m.get("m_SavedProperties");
    let textures: Vec<J> = map_keys(sp.and_then(|s| s.get("m_TexEnvs")))
        .into_iter()
        .map(|(k, t)| {
            let tex = tex_json(ab, r.0, t.get("m_Texture"));
            json!({"prop": k, "tex": tex, "scale": t.get("m_Scale").map(|v| [v.float("x"), v.float("y")]),
                "offset": t.get("m_Offset").map(|v| [v.float("x"), v.float("y")])})
        })
        .filter(|t| !t["tex"].is_null())
        .collect();
    let floats_all = map_keys(sp.and_then(|s| s.get("m_Floats")));
    let colors_all = map_keys(sp.and_then(|s| s.get("m_Colors")));
    let floats: Map<String, J> = floats_all
        .iter()
        .take(40)
        .map(|(k, v)| (k.clone(), json!(v.as_f64())))
        .collect();
    let colors: Map<String, J> = colors_all
        .iter()
        .take(24)
        .map(|(k, v)| (k.clone(), json!(v.color())))
        .collect();
    let mut keywords: Vec<String> = m
        .string("m_ShaderKeywords")
        .split_whitespace()
        .map(str::to_string)
        .collect();
    keywords.extend(
        m.array("m_ValidKeywords")
            .iter()
            .filter_map(|k| k.as_str().map(str::to_string)),
    );
    json!({"local": true, "name": m.string("m_Name"), "shader": shader_json(ab, r.0, m.get("m_Shader")),
        "keywords": keywords, "render_queue": m.int("m_CustomRenderQueue"), "textures": textures,
        "enable_instancing_variants": m.get("m_EnableInstancingVariants").map(|v| v.as_i64() != 0),
        "double_sided_gi": m.get("m_DoubleSidedGI").map(|v| v.as_i64() != 0),
        "float_count": floats_all.len(), "color_count": colors_all.len(), "floats": floats, "colors": colors})
}

/// A prefab's renderers (mesh, materials, shaders) and component classes: tree / detail prototypes.
fn prefab_json(ab: &AssetBundle, file: usize, p: Option<&Value>) -> J {
    let Some(p) = p else { return J::Null };
    if p.pptr().1 == 0 {
        return J::Null;
    }
    let Some(r) = ab.resolve(file, p).filter(|r| ab.info(*r).is_some()) else {
        return pptr_json(ab, file, p);
    };
    let pf = match Prefab::load(ab, r) {
        Ok(pf) => pf,
        Err(e) => return json!({"error": e.to_string()}),
    };
    let mut comps: BTreeMap<String, usize> = BTreeMap::new();
    let mut renderers = Vec::new();
    for n in &pf.nodes {
        for (cid, _) in &n.components {
            *comps.entry(cname(*cid)).or_default() += 1;
        }
        for rr in &n.renderers {
            if renderers.len() >= 12 {
                break;
            }
            let mesh = rr
                .mesh
                .and_then(|m| ab.read(m).ok())
                .map(|m| {
                    json!({"name": m.string("m_Name"), "submeshes": m.array("m_SubMeshes").len(),
                    "vertices": m.get("m_VertexData").map(|v| v.int("m_VertexCount"))})
                })
                .or(rr.builtin_mesh.map(|b| json!(format!("builtin {b}"))));
            let mats: Vec<J> = rr
                .materials
                .iter()
                .map(|m| {
                    m.and_then(|m| ab.read(m).ok().map(|v| (m, v)))
                        .map(|(m, v)| {
                            json!({"name": v.string("m_Name"), "shader": shader_json(ab, m.0, v.get("m_Shader"))})
                        })
                        .unwrap_or(J::Null)
                })
                .collect();
            let kind = match rr.kind {
                RendererKind::Mesh => "Mesh".to_string(),
                RendererKind::Skinned => "Skinned".to_string(),
                RendererKind::Particles => "Particles".to_string(),
                RendererKind::Trail => "Trail".to_string(),
                RendererKind::Other(c) => cname(c),
            };
            renderers.push(json!({"node": n.name, "kind": kind, "enabled": rr.enabled, "mesh": mesh, "materials": mats}));
        }
    }
    // the renderers Prefab::load doesn't model (BillboardRenderer, Tree)
    let mut other = Vec::new();
    for n in &pf.nodes {
        for &(cid, cref) in &n.components {
            if cid == BILLBOARD_RENDERER || cid == TREE || cid == LOD_GROUP {
                if let Ok(v) = ab.read(cref) {
                    other.push(json!({"node": n.name, "class": cname(cid), "fields": summ(ab, cref.0, &v, 3)}));
                }
            }
        }
    }
    let root = &pf.nodes[0];
    json!({"name": root.name, "nodes": pf.nodes.len(), "active": root.active, "components": comps,
        "renderers": renderers, "special": other})
}

/// The terrain's GameObject chain up to its root: (root GameObject, active in hierarchy, path names).
fn root_of(ab: &AssetBundle, go: ObjRef) -> (ObjRef, bool, Vec<String>, Vec<J>) {
    let mut cur = go;
    let mut active = true;
    let mut names = Vec::new();
    let mut transforms = Vec::new();
    for _ in 0..64 {
        let Ok(g) = ab.read(cur) else { break };
        active &= g.get("m_IsActive").is_none_or(|v| v.as_i64() != 0);
        names.push(g.string("m_Name").to_string());
        let tr = g.array("m_Component").iter().find_map(|c| {
            let r = c.get("component").and_then(|p| ab.resolve(cur.0, p))?;
            matches!(ab.class_of(r), class::TRANSFORM | class::RECT_TRANSFORM).then_some(r)
        });
        let Some(tr) = tr else { break };
        let Ok(t) = ab.read(tr) else { break };
        transforms.push(json!({"node": g.string("m_Name"), "active": g.get("m_IsActive").map(|v| v.as_i64() != 0),
            "pos": t.get("m_LocalPosition").map(|v| v.vec3()), "rot": t.get("m_LocalRotation").map(|v| v.vec4()),
            "scale": t.get("m_LocalScale").map(|v| v.vec3())}));
        let Some(father) = t.get("m_Father").and_then(|p| ab.resolve(tr.0, p)) else {
            break;
        };
        let Some(fgo) = ab
            .read(father)
            .ok()
            .and_then(|f| f.get("m_GameObject").and_then(|p| ab.resolve(father.0, p)))
        else {
            break;
        };
        cur = fgo;
    }
    names.reverse();
    transforms.reverse();
    (cur, active, names, transforms)
}

fn heightmap_json(hm: &Value) -> J {
    let heights = hm.array("m_Heights");
    let res = hm.int("m_Resolution");
    let holes = hm.bytes("m_Holes");
    let mut fields = Map::new();
    for (k, v) in hm.fields() {
        if is_num(v) {
            fields.insert(k.clone(), json!(v.as_f64()));
        }
    }
    json!({"resolution": res, "scale": hm.get("m_Scale").map(|v| v.vec3()),
        "heights": num_stats(heights.iter().map(|x| x.as_f64())),
        "holes": if holes.is_empty() { json!({"bytes": 0}) } else { byte_stats(holes) },
        "holes_expected_cells": (res - 1).max(0) * (res - 1).max(0),
        "holes_lod": byte_stats(hm.bytes("m_HolesLOD")),
        "precomputed_error": hm.get("m_PrecomputedError").map(|v| match v { Value::Floats(f) => f.len(), Value::Array(a) => a.len(), _ => 0 }),
        "min_max_patch_heights": hm.get("m_MinMaxPatchHeights").map(|v| match v { Value::Floats(f) => f.len(), Value::Array(a) => a.len(), _ => 0 }),
        "scalars": fields})
}

fn layer_json(ab: &AssetBundle, file: usize, p: &Value) -> J {
    let Some(r) = ab.resolve(file, p).filter(|r| ab.info(*r).is_some()) else {
        return pptr_json(ab, file, p);
    };
    let Ok(l) = ab.read(r) else {
        return json!("unreadable layer");
    };
    let f = r.0;
    let mut out = Map::new();
    out.insert("class".into(), json!(cname(ab.class_of(r))));
    for (k, v) in l.fields() {
        let j = match k.as_str() {
            "m_DiffuseTexture" | "m_NormalMapTexture" | "m_MaskMapTexture" => {
                tex_json(ab, f, Some(v))
            }
            _ => summ(ab, f, v, 2),
        };
        out.insert(k.clone(), j);
    }
    J::Object(out)
}

fn splat_json(ab: &AssetBundle, file: usize, sd: &Value) -> J {
    let layers: Vec<J> = sd
        .array("m_TerrainLayers")
        .iter()
        .map(|p| layer_json(ab, file, p))
        .collect();
    // pre-2018.3: SplatPrototype
    let splats: Vec<J> = sd
        .array("m_Splats")
        .iter()
        .map(|s| {
            json!({"texture": tex_json(ab, file, s.get("texture")), "normalMap": tex_json(ab, file, s.get("normalMap")),
            "tileSize": s.get("tileSize").map(|v| [v.float("x"), v.float("y")]),
            "tileOffset": s.get("tileOffset").map(|v| [v.float("x"), v.float("y")])})
        })
        .collect();
    let alpha: Vec<J> = sd
        .array("m_AlphaTextures")
        .iter()
        .map(|p| tex_json(ab, file, Some(p)))
        .collect();
    let mut scalars = Map::new();
    for (k, v) in sd.fields() {
        if is_num(v) {
            scalars.insert(k.clone(), json!(v.as_f64()));
        }
    }
    json!({"layers": layers, "splats": splats, "alpha_textures": alpha, "scalars": scalars})
}

fn detail_json(ab: &AssetBundle, file: usize, dd: &Value) -> J {
    let mut scalars = Map::new();
    let mut other = Map::new();
    for (k, v) in dd.fields() {
        match k.as_str() {
            "m_Patches" | "m_DetailPrototypes" | "m_TreePrototypes" | "m_TreeInstances" => {}
            _ if is_num(v) => {
                scalars.insert(k.clone(), json!(v.as_f64()));
            }
            _ => {
                other.insert(k.clone(), summ(ab, file, v, 3));
            }
        }
    }
    let patch_samples = dd.int("m_PatchSamples").max(0) as usize;
    let protos = dd.array("m_DetailPrototypes");
    let patches = dd.array("m_Patches");
    let mut non_empty = 0usize;
    let mut per_layer: BTreeMap<i64, (usize, u64, u64)> = BTreeMap::new();
    let mut patch_fields: BTreeSet<String> = BTreeSet::new();
    for p in patches {
        let layers = p.bytes("layerIndices");
        let mut any = false;
        for (k, v) in p.fields() {
            patch_fields.insert(k.clone());
            if k == "layerIndices" || k == "bounds" {
                continue;
            }
            let counts: Vec<u64> = match v {
                Value::Bytes(b) => b.iter().map(|x| *x as u64).collect(),
                Value::Array(a) => a.iter().map(|x| x.as_i64().max(0) as u64).collect(),
                _ => continue,
            };
            let per = if layers.is_empty() {
                counts.len().max(1)
            } else {
                counts.len() / layers.len()
            };
            for (li, chunk) in counts.chunks(per.max(1)).enumerate() {
                let s: u64 = chunk.iter().sum();
                let mx = chunk.iter().copied().max().unwrap_or(0);
                let layer = layers.get(li).map_or(-1, |l| *l as i64);
                let e = per_layer.entry(layer).or_default();
                if s > 0 {
                    e.0 += 1;
                    any = true;
                }
                e.1 += s;
                e.2 = e.2.max(mx);
            }
        }
        if any {
            non_empty += 1;
        }
    }
    let layer_stats: Map<String, J> = per_layer
        .iter()
        .map(|(l, (patches, sum, mx))| {
            (
                l.to_string(),
                json!({"patches": patches, "sum": sum, "max_cell": mx}),
            )
        })
        .collect();
    let detail_protos: Vec<J> = protos
        .iter()
        .map(|p| {
            let mut m = Map::new();
            for (k, v) in p.fields() {
                let j = match k.as_str() {
                    "prototype" => prefab_json(ab, file, Some(v)),
                    "prototypeTexture" => tex_json(ab, file, Some(v)),
                    _ => summ(ab, file, v, 2),
                };
                m.insert(k.clone(), j);
            }
            J::Object(m)
        })
        .collect();
    let tree_protos: Vec<J> = dd
        .array("m_TreePrototypes")
        .iter()
        .map(|p| {
            let mut m = Map::new();
            for (k, v) in p.fields() {
                let j = match k.as_str() {
                    "prefab" => prefab_json(ab, file, Some(v)),
                    _ => summ(ab, file, v, 2),
                };
                m.insert(k.clone(), j);
            }
            J::Object(m)
        })
        .collect();
    let trees = dd.array("m_TreeInstances");
    let mut by_proto: BTreeMap<i64, usize> = BTreeMap::new();
    for t in trees {
        *by_proto.entry(t.int("index")).or_default() += 1;
    }
    let comp = |f: &dyn Fn(&Value) -> f64| num_stats(trees.iter().map(f));
    let tree_stats = json!({"count": trees.len(),
        "by_prototype": by_proto.iter().map(|(k, v)| (k.to_string(), json!(v))).collect::<Map<String, J>>(),
        "pos_x": comp(&|t| t.get("position").map_or(0.0, |p| p.float("x") as f64)),
        "pos_y": comp(&|t| t.get("position").map_or(0.0, |p| p.float("y") as f64)),
        "pos_z": comp(&|t| t.get("position").map_or(0.0, |p| p.float("z") as f64)),
        "widthScale": comp(&|t| t.float("widthScale") as f64),
        "heightScale": comp(&|t| t.float("heightScale") as f64),
        "rotation": comp(&|t| t.float("rotation") as f64),
        "first": trees.first().map(|t| summ(ab, file, t, 2))});
    json!({"scalars": scalars, "other": other, "patch_count": patches.len(), "patch_samples": patch_samples,
        "patch_fields": patch_fields.into_iter().collect::<Vec<_>>(),
        "non_empty_patches": non_empty, "per_layer": layer_stats,
        "detail_prototypes": detail_protos, "tree_prototypes": tree_protos, "tree_instances": tree_stats})
}

fn terrain_data_json(ab: &AssetBundle, r: ObjRef) -> J {
    let Ok(td) = ab.read(r) else {
        return json!("unreadable terrain data");
    };
    let f = r.0;
    let mut rest = Map::new();
    for (k, v) in td.fields() {
        match k.as_str() {
            "m_Heightmap" | "m_SplatDatabase" | "m_DetailDatabase" => {}
            _ => {
                rest.insert(k.clone(), summ(ab, f, v, 3));
            }
        }
    }
    json!({"name": td.string("m_Name"), "path_id": r.1,
        "heightmap": td.get("m_Heightmap").map(heightmap_json),
        "splat": td.get("m_SplatDatabase").map(|s| splat_json(ab, f, s)),
        "detail": td.get("m_DetailDatabase").map(|d| detail_json(ab, f, d)),
        "other_fields": rest})
}

fn instantiate_asset(d: &J) -> Option<String> {
    d.get("asset")
        .or(d.get("_asset"))
        .and_then(|a| a.as_str())
        .map(|s| s.to_ascii_lowercase())
}

fn ids(d: &J) -> Vec<String> {
    match d.get("id").or(d.get("_id")) {
        Some(J::String(s)) => vec![s.clone()],
        Some(J::Array(a)) => a
            .iter()
            .filter_map(|x| x.as_str().map(str::to_string))
            .collect(),
        _ => Vec::new(),
    }
}

/// Per difficulty: the events that name a terrain prefab, and the DestroyObjects of their ids.
fn events_json(files: &MapFiles, prefabs: &HashSet<String>) -> J {
    let Some(Ok(info)) = files.info() else {
        return json!({"error": "no info"});
    };
    let mut groups: Vec<(J, Vec<String>)> = Vec::new();
    let mut errors = Map::new();
    for set in &info.difficulty_sets {
        for d in &set.difficulties {
            let label = format!("{}/{}", set.characteristic, d.difficulty);
            let map = match files.load(&set.characteristic, &d.difficulty) {
                Ok(Some(m)) => m,
                Ok(None) => {
                    errors.insert(label, json!("not ready"));
                    continue;
                }
                Err(e) => {
                    errors.insert(label, json!(e.to_string()));
                    continue;
                }
            };
            let tl = BpmTimeline::new(&map.beatmap, map.info.beats_per_minute);
            let mut list = Vec::new();
            let mut live: HashSet<String> = HashSet::new();
            for ev in &map.beatmap.custom_events {
                let Some(raw) = ev.data.as_deref() else {
                    continue;
                };
                let text = raw.get();
                let Ok(data) = serde_json::from_str::<J>(text) else {
                    continue;
                };
                let secs = (tl.beat_to_time(ev.beat) * 1000.0).round() / 1000.0;
                if ev.kind == "InstantiatePrefab" {
                    if let Some(a) = instantiate_asset(&data).filter(|a| prefabs.contains(a)) {
                        let id = ids(&data);
                        live.extend(id.iter().cloned());
                        list.push(json!({"kind": ev.kind, "beat": ev.beat, "seconds": secs, "asset": a, "id": id,
                            "track": data.get("track").or(data.get("_track")),
                            "position": data.get("position").or(data.get("_position")),
                            "rotation": data.get("rotation").or(data.get("_rotation")),
                            "scale": data.get("scale").or(data.get("_scale"))}));
                    }
                    continue;
                }
                if ev.kind == "DestroyObject" {
                    let gone: Vec<String> = ids(&data)
                        .into_iter()
                        .filter(|i| live.contains(i))
                        .collect();
                    if !gone.is_empty() {
                        list.push(
                            json!({"kind": ev.kind, "beat": ev.beat, "seconds": secs, "id": gone}),
                        );
                    }
                    continue;
                }
                let lower = text.to_ascii_lowercase();
                if prefabs.iter().any(|p| lower.contains(p.as_str())) {
                    list.push(json!({"kind": ev.kind, "beat": ev.beat, "seconds": secs}));
                }
            }
            let j = J::Array(list);
            match groups.iter_mut().find(|(g, _)| *g == j) {
                Some((_, labels)) => labels.push(label),
                None => groups.push((j, vec![label])),
            }
        }
    }
    json!({"bpm": info.beats_per_minute,
        "groups": groups.into_iter().map(|(j, l)| json!({"difficulties": l, "events": j})).collect::<Vec<_>>(),
        "errors": errors})
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let zip_path = &args[1];
    let out_path = &args[2];
    let mut out = Map::new();
    out.insert("zip".into(), json!(zip_path));
    let write = |out: &Map<String, J>| {
        std::fs::write(
            out_path,
            serde_json::to_vec_pretty(&J::Object(out.clone())).unwrap(),
        )
        .unwrap();
    };
    let entries = match std::fs::read(zip_path)
        .map_err(|e| e.to_string())
        .and_then(|b| read_zip(&b).map_err(|e| format!("{e:?}")))
    {
        Ok(e) => e,
        Err(e) => {
            out.insert("error".into(), json!(format!("zip: {e}")));
            write(&out);
            return;
        }
    };
    let files = MapFiles::from_entries(entries);
    let bundles: Vec<String> = files
        .entries()
        .iter()
        .filter(|e| e.name.to_ascii_lowercase().ends_with(".vivify"))
        .map(|e| format!("{} ({} bytes)", e.name, e.data.len()))
        .collect();
    out.insert("bundles_present".into(), json!(bundles));
    if let Some(Ok(info)) = files.info() {
        out.insert(
            "info".into(),
            json!({"song": info.song_name, "author": info.song_author_name, "mapper": info.level_author_name,
            "bpm": info.beats_per_minute, "environment": info.environment_name}),
        );
    }
    // a repository bundle (not in the zip) as the optional third argument
    let external = args.get(3).map(|p| (p.clone(), std::fs::read(p)));
    let (bundle_name, bundle_data): (String, &[u8]) = match &external {
        Some((p, Ok(b))) => (p.clone(), b),
        Some((p, Err(e))) => {
            out.insert("error".into(), json!(format!("bundle file {p}: {e}")));
            write(&out);
            return;
        }
        None => {
            let entry = files
                .resolve("bundleWindows2021.vivify")
                .or_else(|| files.resolve("bundleWindows2019.vivify"));
            let Some(entry) = entry else {
                out.insert("error".into(), json!("no Windows bundle"));
                write(&out);
                return;
            };
            (entry.name.clone(), &entry.data)
        }
    };
    out.insert("bundle".into(), json!(bundle_name));
    let t0 = std::time::Instant::now();
    let ab = match AssetBundle::parse_nodes(bundle_data, &bsr_vivify::keep_serialized) {
        Ok(a) => a,
        Err(e) => {
            out.insert("error".into(), json!(format!("bundle: {e}")));
            write(&out);
            return;
        }
    };
    out.insert(
        "unity".into(),
        json!({"bundle_revision": ab.bundle.header.unity_revision, "bundle_version": ab.bundle.header.unity_version,
            "files": ab.files.iter().map(|(p, f)| json!([p, f.unity_version, f.version])).collect::<Vec<_>>()}),
    );
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut terrains = Vec::new();
    let mut datas = Vec::new();
    let mut gos = Vec::new();
    for (fi, o) in ab.objects() {
        match o.class_id {
            class::TERRAIN
            | class::TERRAIN_COLLIDER
            | class::TERRAIN_DATA
            | TERRAIN_LAYER
            | TREE
            | LOD_GROUP
            | BILLBOARD_RENDERER
            | BILLBOARD_ASSET => *counts.entry(cname(o.class_id)).or_default() += 1,
            _ => {}
        }
        match o.class_id {
            class::TERRAIN => terrains.push((fi, o.path_id)),
            class::TERRAIN_DATA => datas.push((fi, o.path_id)),
            class::GAME_OBJECT => gos.push((fi, o.path_id)),
            _ => {}
        }
    }
    out.insert("class_counts".into(), json!(counts));
    out.insert("terrain_count".into(), json!(terrains.len()));
    out.insert("terrain_data_count".into(), json!(datas.len()));
    // trees / grass drawn as plain GameObjects, and LODGroup owners
    let mut tree_like: BTreeMap<String, usize> = BTreeMap::new();
    let mut lod_owners: BTreeMap<String, usize> = BTreeMap::new();
    let mut billboards: Vec<J> = Vec::new();
    for g in &gos {
        let Ok(v) = ab.read(*g) else { continue };
        let n = v.string("m_Name");
        let l = n.to_ascii_lowercase();
        if [
            "tree", "grass", "bush", "foliage", "plant", "fern", "flower",
        ]
        .iter()
        .any(|k| l.contains(k))
        {
            *tree_like.entry(n.to_string()).or_default() += 1;
        }
        let has_lod = v.array("m_Component").iter().any(|c| {
            c.get("component")
                .and_then(|p| ab.resolve(g.0, p))
                .is_some_and(|r| ab.class_of(r) == LOD_GROUP)
        });
        if has_lod {
            *lod_owners.entry(n.to_string()).or_default() += 1;
        }
        for c in v.array("m_Component") {
            let Some(r) = c.get("component").and_then(|p| ab.resolve(g.0, p)) else {
                continue;
            };
            if ab.class_of(r) == BILLBOARD_RENDERER && billboards.len() < 20 {
                if let Ok(b) = ab.read(r) {
                    billboards.push(json!({"node": n, "fields": summ(&ab, r.0, &b, 2)}));
                }
            }
        }
    }
    out.insert("billboard_renderers".into(), J::Array(billboards));
    out.insert(
        "foliage_named_gameobjects".into(),
        json!({"count": tree_like.values().sum::<usize>(), "names": tree_like.iter().take(30).map(|(k, v)| (k.clone(), json!(v))).collect::<Map<String, J>>()}),
    );
    out.insert("lod_group_owners".into(), json!(lod_owners));
    if terrains.is_empty() && datas.is_empty() {
        out.insert("ms".into(), json!(t0.elapsed().as_millis() as u64));
        write(&out);
        return;
    }
    let mut container: HashMap<ObjRef, Vec<String>> = HashMap::new();
    for (n, f, p) in &ab.container {
        container.entry((*f, *p)).or_default().push(n.clone());
    }
    let mut prefab_names: HashSet<String> = HashSet::new();
    let mut used_data: HashSet<ObjRef> = HashSet::new();
    let mut tlist = Vec::new();
    for &tr in &terrains {
        let Ok(t) = ab.read(tr) else {
            tlist.push(json!({"error": "unreadable terrain"}));
            continue;
        };
        let f = tr.0;
        let go = t.get("m_GameObject").and_then(|p| ab.resolve(f, p));
        let (go_json, prefab) = match go {
            Some(g) => {
                let gv = ab.read(g).ok();
                let (root, active_h, path, transforms) = root_of(&ab, g);
                let names = container.get(&root).cloned().unwrap_or_default();
                prefab_names.extend(names.iter().cloned());
                let comps: Vec<String> = gv
                    .as_ref()
                    .map(|v| {
                        v.array("m_Component")
                            .iter()
                            .filter_map(|c| c.get("component").and_then(|p| ab.resolve(g.0, p)))
                            .map(|r| cname(ab.class_of(r)))
                            .collect()
                    })
                    .unwrap_or_default();
                (
                    json!({"name": gv.as_ref().map(|v| v.string("m_Name").to_string()), "active_self": gv.as_ref().map(|v| v.get("m_IsActive").is_none_or(|a| a.as_i64() != 0)),
                    "active_in_hierarchy": active_h, "layer": gv.as_ref().map(|v| v.int("m_Layer")), "path": path.join("/"), "components": comps, "transforms": transforms}),
                    json!(names),
                )
            }
            None => (J::Null, J::Null),
        };
        let mut fields = Map::new();
        for (k, v) in t.fields() {
            fields.insert(k.clone(), summ(&ab, f, v, 3));
        }
        let data = t.get("m_TerrainData").and_then(|p| ab.resolve(f, p));
        if let Some(d) = data {
            used_data.insert(d);
        }
        // the TerrainCollider on the same GameObject
        let collider = go.and_then(|g| ab.read(g).ok()).and_then(|gv| {
            gv.array("m_Component").iter().find_map(|c| {
                let r = c
                    .get("component")
                    .and_then(|p| ab.resolve(go.unwrap().0, p))?;
                (ab.class_of(r) == class::TERRAIN_COLLIDER)
                    .then(|| ab.read(r).ok().map(|v| summ(&ab, r.0, &v, 2)))
                    .flatten()
            })
        });
        tlist.push(
            json!({"path_id": tr.1, "game_object": go_json, "prefab": prefab,
            "material_template": material_json(&ab, f, t.get("m_MaterialTemplate")),
            "material_template_ref": t.get("m_MaterialTemplate").map(|p| pptr_json(&ab, f, p)),
            "fields": fields, "collider": collider,
            "terrain_data": data.map(|d| terrain_data_json(&ab, d))}),
        );
    }
    out.insert("terrains".into(), J::Array(tlist));
    let orphans: Vec<J> = datas
        .iter()
        .filter(|d| !used_data.contains(d))
        .map(|d| {
            let names = container.get(d).cloned().unwrap_or_default();
            json!({"container": names, "data": terrain_data_json(&ab, *d)})
        })
        .collect();
    out.insert("orphan_terrain_data".into(), J::Array(orphans));
    out.insert(
        "terrain_prefabs".into(),
        json!(prefab_names.iter().collect::<Vec<_>>()),
    );
    out.insert("events".into(), events_json(&files, &prefab_names));
    out.insert("ms".into(), json!(t0.elapsed().as_millis() as u64));
    write(&out);
}
