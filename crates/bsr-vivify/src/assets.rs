//! Typed views of the bundle classes the viewer draws: prefab hierarchies (GameObject / Transform and their
//! renderers), meshes, materials and textures. Unity space throughout (left-handed, +Z forward, as the engine).

use crate::shader::ShaderDesc;
use crate::value::Value;
use crate::{class, AssetBundle, Error, ObjRef};

// ---------------------------------------------------------------------------------------------------------------
// Prefabs

#[derive(Debug, Clone)]
pub enum RendererKind {
    Mesh,
    Skinned,
    Particles,
    Other(i32),
}

#[derive(Debug, Clone)]
pub struct RendererRef {
    pub kind: RendererKind,
    pub enabled: bool,
    pub mesh: Option<ObjRef>,
    /// a Unity built-in mesh's path id (10202 Cube, 10206 Cylinder, 10207 Sphere, 10208 Capsule, 10209 Plane, 10210 Quad)
    pub builtin_mesh: Option<i64>,
    pub materials: Vec<Option<ObjRef>>,
    pub sorting_order: i64,
    /// a SkinnedMeshRenderer's Transforms
    pub bones: Vec<Option<ObjRef>>,
    pub root_bone: Option<ObjRef>,
    /// (center, extent)
    pub aabb: ([f32; 3], [f32; 3]),
    pub quality: i64,
    pub update_when_offscreen: bool,
    /// ShadowCastingMode
    pub cast_shadows: i64,
    pub receive_shadows: bool,
}

#[derive(Debug, Clone)]
pub struct PrefabNode {
    pub name: String,
    pub parent: Option<usize>,
    pub active: bool,
    pub layer: i64,
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub renderers: Vec<RendererRef>,
    /// every component: (class id, object)
    pub components: Vec<(i32, ObjRef)>,
    pub game_object: ObjRef,
}

#[derive(Debug, Clone)]
pub struct Prefab {
    pub nodes: Vec<PrefabNode>,
}

impl Prefab {
    /// The hierarchy under a prefab's root GameObject, depth first (parents before children).
    pub fn load(ab: &AssetBundle, root: ObjRef) -> Result<Prefab, Error> {
        let mut nodes = Vec::new();
        let mut stack: Vec<(ObjRef, Option<usize>)> = vec![(root, None)];
        while let Some((go_ref, parent)) = stack.pop() {
            let go = ab.read(go_ref)?;
            let mut node = PrefabNode {
                name: go.s("m_Name").to_string(),
                parent,
                active: go.get("m_IsActive").map(|v| v.as_i64() != 0).unwrap_or(true),
                layer: go.i("m_Layer"),
                position: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0; 3],
                renderers: Vec::new(),
                components: Vec::new(),
                game_object: go_ref,
            };
            let mut children = Vec::new();
            for c in go.arr("m_Component") {
                let Some(cref) = c.get("component").and_then(|p| ab.resolve(go_ref.0, p)) else { continue };
                let cid = ab.class_of(cref);
                node.components.push((cid, cref));
                match cid {
                    class::TRANSFORM | class::RECT_TRANSFORM => {
                        let t = ab.read(cref)?;
                        node.position = t.get("m_LocalPosition").map(|v| v.vec3()).unwrap_or([0.0; 3]);
                        node.rotation = t.get("m_LocalRotation").map(|v| v.vec4()).unwrap_or([0.0, 0.0, 0.0, 1.0]);
                        node.scale = t.get("m_LocalScale").map(|v| v.vec3()).unwrap_or([1.0; 3]);
                        children.extend(t.arr("m_Children").iter().filter_map(|ch| {
                            let tr = ab.resolve(cref.0, ch)?;
                            ab.read(tr).ok()?.get("m_GameObject").and_then(|p| ab.resolve(tr.0, p))
                        }));
                    }
                    class::MESH_RENDERER | class::SKINNED_MESH_RENDERER | class::PARTICLE_SYSTEM_RENDERER => {
                        let r = ab.read(cref)?;
                        let materials = r.arr("m_Materials").iter().map(|m| ab.resolve(cref.0, m)).collect();
                        let kind = match cid {
                            class::MESH_RENDERER => RendererKind::Mesh,
                            class::SKINNED_MESH_RENDERER => RendererKind::Skinned,
                            _ => RendererKind::Particles,
                        };
                        // (a MeshRenderer's mesh is its MeshFilter's, below)
                        let mesh = if cid == class::MESH_RENDERER { None } else { r.get("m_Mesh").and_then(|p| ab.resolve(cref.0, p)) };
                        node.renderers.push(RendererRef {
                            kind,
                            enabled: r.get("m_Enabled").map(|v| v.as_i64() != 0).unwrap_or(true),
                            mesh,
                            builtin_mesh: None,
                            materials,
                            sorting_order: r.i("m_SortingOrder"),
                            bones: r.arr("m_Bones").iter().map(|b| ab.resolve(cref.0, b)).collect(),
                            root_bone: r.get("m_RootBone").and_then(|p| ab.resolve(cref.0, p)),
                            aabb: r.get("m_AABB").map_or(([0.0; 3], [0.0; 3]), |a| (a.get("m_Center").map_or([0.0; 3], |v| v.vec3()), a.get("m_Extent").map_or([0.0; 3], |v| v.vec3()))),
                            quality: r.i("m_Quality"),
                            update_when_offscreen: r.get("m_UpdateWhenOffscreen").is_some_and(|v| v.as_i64() != 0),
                            cast_shadows: r.get("m_CastShadows").map_or(1, |v| v.as_i64()),
                            receive_shadows: r.get("m_ReceiveShadows").is_none_or(|v| v.as_i64() != 0),
                        });
                    }
                    _ => {}
                }
            }
            for &(cid, cref) in &node.components {
                if cid != class::MESH_FILTER {
                    continue;
                }
                let mf = ab.read(cref)?;
                let mesh = mf.get("m_Mesh").and_then(|p| ab.resolve(cref.0, p));
                let builtin = mf.get("m_Mesh").and_then(|p| ab.builtin(cref.0, p));
                for r in node.renderers.iter_mut().filter(|r| matches!(r.kind, RendererKind::Mesh)) {
                    r.mesh = mesh;
                    r.builtin_mesh = builtin;
                }
            }
            let index = nodes.len();
            nodes.push(node);
            // reversed: the first child pops first
            for g in children.into_iter().rev() {
                stack.push((g, Some(index)));
            }
        }
        Ok(Prefab { nodes })
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Meshes

#[derive(Debug, Clone)]
pub struct SubMesh {
    pub first_index: u32,
    pub index_count: u32,
    pub topology: i64,
    pub base_vertex: i32,
}

/// A mesh expanded to the viewer's channels (missing channels empty).
#[derive(Debug, Clone, Default)]
pub struct MeshData {
    pub name: String,
    pub vertex_count: usize,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub tangents: Vec<[f32; 4]>,
    pub colors: Vec<[f32; 4]>,
    /// uv0..uv7, missing components padded with (0, 0, 0, 1) as D3D / GL do
    pub uvs: Vec<Vec<[f32; 4]>>,
    pub indices: Vec<u32>,
    pub submeshes: Vec<SubMesh>,
    pub bounds: ([f32; 3], [f32; 3]),
    /// per vertex 4 bone indices and weights (unused influences 0; one index and no weight channel: weight 1); empty
    /// unskinned
    pub skin_indices: Vec<[u32; 4]>,
    pub skin_weights: Vec<[f32; 4]>,
    pub skin_influences: u32,
    /// column-major
    pub bind_poses: Vec<[f32; 16]>,
    /// read from m_CompressedMesh (Mesh Compression)
    pub compressed: bool,
    /// a compressed mesh with skin weights: not decoded, it draws unskinned
    pub skin_note: bool,
}

fn read_component(data: &[u8], at: usize, format: i64) -> f32 {
    let b = |k: usize| data.get(at + k).copied().unwrap_or(0);
    match format {
        0 => f32::from_le_bytes([b(0), b(1), b(2), b(3)]),
        1 => half_to_f32(u16::from_le_bytes([b(0), b(1)])),
        2 => b(0) as f32 / 255.0,
        3 => ((b(0) as i8) as f32 / 127.0).max(-1.0),
        4 => u16::from_le_bytes([b(0), b(1)]) as f32 / 65535.0,
        5 => (i16::from_le_bytes([b(0), b(1)]) as f32 / 32767.0).max(-1.0),
        6 => b(0) as f32,
        7 => (b(0) as i8) as f32,
        8 => u16::from_le_bytes([b(0), b(1)]) as f32,
        9 => i16::from_le_bytes([b(0), b(1)]) as f32,
        10 => u32::from_le_bytes([b(0), b(1), b(2), b(3)]) as f32,
        11 => i32::from_le_bytes([b(0), b(1), b(2), b(3)]) as f32,
        _ => 0.0,
    }
}

fn format_size(format: i64) -> usize {
    match format {
        0 | 10 | 11 => 4,
        1 | 4 | 5 | 8 | 9 => 2,
        _ => 1,
    }
}

pub fn half_to_f32(h: u16) -> f32 {
    let s = ((h >> 15) & 1) as u32;
    let e = ((h >> 10) & 0x1f) as u32;
    let m = (h & 0x3ff) as u32;
    let bits = if e == 0 {
        if m == 0 {
            s << 31
        } else {
            // subnormal
            let mut e2 = 127 - 15 + 1;
            let mut m2 = m;
            while m2 & 0x400 == 0 {
                m2 <<= 1;
                e2 -= 1;
            }
            (s << 31) | ((e2 as u32) << 23) | ((m2 & 0x3ff) << 13)
        }
    } else if e == 31 {
        (s << 31) | 0x7f80_0000 | (m << 13)
    } else {
        (s << 31) | ((e + 127 - 15) << 23) | (m << 13)
    };
    f32::from_bits(bits)
}

/// Unity's PackedBitVector: `m_NumItems` values of `m_BitSize` bits, low bit first across the bytes of `m_Data`.
fn packed_bits(v: Option<&Value>) -> Vec<u32> {
    let Some(v) = v else { return Vec::new() };
    let n = v.i("m_NumItems").max(0) as usize;
    let bits = v.i("m_BitSize").clamp(0, 32) as usize;
    let data = v.bytes("m_Data");
    let mut out = Vec::with_capacity(n);
    let mut at = 0usize;
    for _ in 0..n {
        let mut x = 0u64;
        let mut k = 0usize;
        while k < bits {
            let (byte, shift) = ((at + k) / 8, (at + k) % 8);
            let take = (8 - shift).min(bits - k);
            let b = data.get(byte).copied().unwrap_or(0) as u64;
            x |= ((b >> shift) & ((1u64 << take) - 1)) << k;
            k += take;
        }
        at += bits;
        out.push(x as u32);
    }
    out
}

/// A float PackedBitVector: 0 ..= 2^bits - 1 maps onto m_Start ..= m_Start + m_Range.
fn packed_floats(v: Option<&Value>) -> Vec<f32> {
    let Some(pv) = v else { return Vec::new() };
    let bits = pv.i("m_BitSize").clamp(0, 32) as u32;
    let (start, range) = (pv.f("m_Start"), pv.f("m_Range"));
    let max = ((1u64 << bits) - 1).max(1) as f64;
    packed_bits(v).into_iter().map(|x| start + (range as f64 * (x as f64 / max)) as f32).collect()
}

/// A unit vector from its packed x / y and z's sign bit (1: positive); x / y renormalized when quantization put them
/// past the unit circle.
fn unit_from_xy(x: f32, y: f32, positive: bool) -> [f32; 3] {
    let zz = 1.0 - x * x - y * y;
    if zz > 0.0 {
        let z = zz.sqrt();
        [x, y, if positive { z } else { -z }]
    } else {
        let l = (x * x + y * y).sqrt().max(1e-12);
        [x / l, y / l, 0.0]
    }
}

/// A mesh stored with Mesh Compression (its channels and triangles as PackedBitVectors in m_CompressedMesh). m_UVInfo:
/// 4 bits per UV channel (bit 2 present, bits 0-1 dimension - 1), 0 = the older layout (uv0 / uv1 2D by the count);
/// normals / tangents are x / y plus sign bits (tangents: z then w). The skin is not decoded. False without vertices.
fn load_compressed(m: &Value, out: &mut MeshData) -> bool {
    let Some(cm) = m.get("m_CompressedMesh") else { return false };
    let pos = packed_floats(cm.get("m_Vertices"));
    let n = pos.len() / 3;
    if n == 0 {
        return false;
    }
    out.vertex_count = n;
    out.positions = pos.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
    let uv = packed_floats(cm.get("m_UV"));
    let info = cm.i("m_UVInfo") as u32;
    let channel = |at: usize, dim: usize| -> Vec<[f32; 4]> {
        (0..n)
            .map(|i| {
                let mut v = [0.0, 0.0, 0.0, 1.0];
                for (k, c) in v.iter_mut().enumerate().take(dim) {
                    *c = uv.get(at + i * dim + k).copied().unwrap_or(0.0);
                }
                v
            })
            .collect()
    };
    out.uvs = vec![Vec::new(); 8];
    if info != 0 {
        let mut at = 0usize;
        for ch in 0..8 {
            let b = (info >> (ch * 4)) & 0xf;
            if b & 4 == 0 {
                continue;
            }
            let dim = (b & 3) as usize + 1;
            if uv.len() < at + n * dim {
                break;
            }
            out.uvs[ch] = channel(at, dim);
            at += n * dim;
        }
    } else {
        if uv.len() >= n * 2 {
            out.uvs[0] = channel(0, 2);
        }
        if uv.len() >= n * 4 {
            out.uvs[1] = channel(n * 2, 2);
        }
    }
    let normals = packed_floats(cm.get("m_Normals"));
    let normal_signs = packed_bits(cm.get("m_NormalSigns"));
    if normals.len() == n * 2 {
        out.normals = (0..n).map(|i| unit_from_xy(normals[2 * i], normals[2 * i + 1], normal_signs.get(i).copied().unwrap_or(1) != 0)).collect();
    }
    let tangents = packed_floats(cm.get("m_Tangents"));
    let tangent_signs = packed_bits(cm.get("m_TangentSigns"));
    if tangents.len() == n * 2 {
        out.tangents = (0..n)
            .map(|i| {
                let [x, y, z] = unit_from_xy(tangents[2 * i], tangents[2 * i + 1], tangent_signs.get(2 * i).copied().unwrap_or(1) != 0);
                [x, y, z, if tangent_signs.get(2 * i + 1).copied().unwrap_or(1) != 0 { 1.0 } else { -1.0 }]
            })
            .collect();
    }
    let colors = packed_floats(cm.get("m_FloatColors"));
    if colors.len() == n * 4 {
        out.colors = colors.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect();
    }
    out.indices = packed_bits(cm.get("m_Triangles"));
    out.skin_note = cm.get("m_Weights").is_some_and(|w| w.i("m_NumItems") > 0);
    true
}

impl MeshData {
    pub fn load(ab: &AssetBundle, r: ObjRef) -> Result<MeshData, Error> {
        let m = ab.read(r)?;
        let mut out = MeshData { name: m.s("m_Name").to_string(), ..Default::default() };
        let vd = m.get("m_VertexData").ok_or_else(|| Error::Format("mesh without m_VertexData".into()))?;
        let n = vd.i("m_VertexCount").max(0) as usize;
        out.vertex_count = n;
        if n == 0 && m.i("m_MeshCompression") != 0 && load_compressed(&m, &mut out) {
            out.compressed = true;
            out.finish_submeshes(&m);
            return Ok(out);
        }
        let mut data: &[u8] = vd.bytes("m_DataSize");
        if data.is_empty() {
            if let Some(s) = m.get("m_StreamData").and_then(|si| ab.stream(si)) {
                data = s;
            }
        }
        let channels: Vec<(i64, i64, i64, i64)> = vd
            .arr("m_Channels")
            .iter()
            .map(|c| (c.i("stream"), c.i("offset"), c.i("format"), c.i("dimension") & 0xf))
            .collect();
        // streams back to back, each 16-aligned
        let streams = channels.iter().map(|c| c.0).max().unwrap_or(-1) + 1;
        let mut stream_off = vec![0usize; streams.max(0) as usize];
        let mut stream_stride = vec![0usize; streams.max(0) as usize];
        let mut off = 0usize;
        for s in 0..streams.max(0) as usize {
            let stride: usize = channels
                .iter()
                .filter(|c| c.0 as usize == s && c.3 > 0)
                .map(|c| c.3 as usize * format_size(c.2))
                .sum();
            stream_off[s] = off;
            stream_stride[s] = stride;
            off += n * stride;
            off = (off + 15) & !15;
        }
        let read = |ch: usize| -> Vec<[f32; 4]> {
            let Some(&(s, o, f, d)) = channels.get(ch) else { return Vec::new() };
            if d == 0 {
                return Vec::new();
            }
            let (s, o) = (s as usize, o as usize);
            let size = format_size(f);
            (0..n)
                .map(|i| {
                    let base = stream_off[s] + i * stream_stride[s] + o;
                    let mut v = [0.0, 0.0, 0.0, 1.0];
                    for k in 0..(d as usize).min(4) {
                        v[k] = read_component(data, base + k * size, f);
                    }
                    v
                })
                .collect()
        };
        out.positions = read(0).into_iter().map(|v| [v[0], v[1], v[2]]).collect();
        out.normals = read(1).into_iter().map(|v| [v[0], v[1], v[2]]).collect();
        out.tangents = read(2);
        out.colors = read(3);
        for uv in 0..8 {
            out.uvs.push(read(4 + uv));
        }
        // blend weights / indices: channels 12 / 13 (`read` pads with (0, 0, 0, 1): cleared past the dimension)
        let dim = |ch: usize| channels.get(ch).map_or(0, |c| c.3.clamp(0, 4) as usize);
        let (wd, id) = (dim(12), dim(13));
        if id > 0 {
            let (w, ix) = (read(12), read(13));
            out.skin_influences = id as u32;
            for i in 0..n {
                let mut idx = [0u32; 4];
                let mut wt = [0f32; 4];
                for k in 0..id {
                    idx[k] = ix[i][k] as u32;
                    wt[k] = if wd == 0 { if k == 0 { 1.0 } else { 0.0 } } else if k < wd { w[i][k] } else { 0.0 };
                }
                out.skin_indices.push(idx);
                out.skin_weights.push(wt);
            }
            // Matrix4x4f fields e<row><col>
            for b in m.arr("m_BindPose") {
                let mut c = [0f32; 16];
                for col in 0..4 {
                    for row in 0..4 {
                        c[col * 4 + row] = b.f(&format!("e{row}{col}"));
                    }
                }
                out.bind_poses.push(c);
            }
        }
        let ib = m.bytes("m_IndexBuffer");
        let wide = m.i("m_IndexFormat") == 1;
        out.indices = if wide {
            ib.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
        } else {
            ib.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]]) as u32).collect()
        };
        out.finish_submeshes(&m);
        Ok(out)
    }

    /// The submeshes (firstByte in bytes of the index format) and the bounds.
    fn finish_submeshes(&mut self, m: &Value) {
        let isz = if m.i("m_IndexFormat") == 1 { 4 } else { 2 };
        for sm in m.arr("m_SubMeshes") {
            self.submeshes.push(SubMesh {
                first_index: (sm.i("firstByte") as usize / isz) as u32,
                index_count: sm.i("indexCount") as u32,
                topology: sm.i("topology"),
                base_vertex: sm.i("baseVertex") as i32,
            });
        }
        if let Some(b) = m.get("m_LocalAABB") {
            self.bounds = (b.get("m_Center").map(|v| v.vec3()).unwrap_or_default(), b.get("m_Extent").map(|v| v.vec3()).unwrap_or_default());
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Materials

#[derive(Debug, Clone)]
pub struct TexEnv {
    pub texture: Option<ObjRef>,
    pub scale: [f32; 2],
    pub offset: [f32; 2],
}

#[derive(Debug, Clone)]
pub struct MaterialData {
    pub name: String,
    pub shader: Option<ObjRef>,
    pub keywords: Vec<String>,
    pub render_queue: i64,
    pub textures: Vec<(String, TexEnv)>,
    pub floats: Vec<(String, f32)>,
    pub colors: Vec<(String, [f32; 4])>,
    pub disabled_passes: Vec<String>,
}

fn map_pairs(v: Option<&Value>) -> Vec<(String, &Value)> {
    match v {
        Some(Value::Map(m)) => m.iter().map(|(k, v)| (k.as_str().unwrap_or("").to_string(), v)).collect(),
        // older serializations: vector<pair>
        Some(Value::Array(a)) => a.iter().map(|p| (p.s("first").to_string(), p.get("second").unwrap_or(p))).collect(),
        _ => Vec::new(),
    }
}

impl MaterialData {
    pub fn load(ab: &AssetBundle, r: ObjRef) -> Result<MaterialData, Error> {
        let m = ab.read(r)?;
        let mut keywords: Vec<String> = m.s("m_ShaderKeywords").split_whitespace().map(str::to_string).collect();
        keywords.extend(m.arr("m_ValidKeywords").iter().filter_map(|k| k.as_str().map(str::to_string)));
        let sp = m.get("m_SavedProperties");
        let textures = map_pairs(sp.and_then(|s| s.get("m_TexEnvs")))
            .into_iter()
            .map(|(k, t)| {
                (
                    k,
                    TexEnv {
                        texture: t.get("m_Texture").and_then(|p| ab.resolve(r.0, p)),
                        scale: t.get("m_Scale").map(|v| [v.f("x"), v.f("y")]).unwrap_or([1.0, 1.0]),
                        offset: t.get("m_Offset").map(|v| [v.f("x"), v.f("y")]).unwrap_or([0.0, 0.0]),
                    },
                )
            })
            .collect();
        let mut floats: Vec<(String, f32)> =
            map_pairs(sp.and_then(|s| s.get("m_Floats"))).into_iter().map(|(k, v)| (k, v.as_f64() as f32)).collect();
        floats.extend(map_pairs(sp.and_then(|s| s.get("m_Ints"))).into_iter().map(|(k, v)| (k, v.as_f64() as f32)));
        let colors = map_pairs(sp.and_then(|s| s.get("m_Colors"))).into_iter().map(|(k, v)| (k, v.color())).collect();
        Ok(MaterialData {
            name: m.s("m_Name").to_string(),
            shader: m.get("m_Shader").and_then(|p| ab.resolve(r.0, p)),
            keywords,
            render_queue: m.i("m_CustomRenderQueue"),
            textures,
            floats,
            colors,
            disabled_passes: m.arr("disabledShaderPasses").iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
        })
    }

    pub fn float(&self, name: &str) -> Option<f32> {
        self.floats.iter().find(|(n, _)| n == name).map(|(_, v)| *v)
    }

    pub fn color(&self, name: &str) -> Option<[f32; 4]> {
        self.colors.iter().find(|(n, _)| n == name).map(|(_, v)| *v)
    }

    /// The render queue the material draws in: its custom queue, else the shader's "Queue" tag.
    pub fn queue(&self, shader: &ShaderDesc) -> i64 {
        if self.render_queue >= 0 {
            return self.render_queue;
        }
        // (tag keys are serialized upper-case)
        let tag = shader.subshaders.first().and_then(|(tags, _)| tags.iter().find(|(k, _)| k.eq_ignore_ascii_case("Queue")).map(|(_, v)| v.clone()));
        parse_queue(tag.as_deref().unwrap_or("Geometry"))
    }
}

/// "Transparent+1" -> 3001 (ShaderLab queue names).
pub fn parse_queue(s: &str) -> i64 {
    let (name, delta) = match s.find(['+', '-']) {
        Some(i) => (&s[..i], s[i..].trim_start_matches('+').parse::<i64>().unwrap_or(0)),
        None => (s, 0),
    };
    let base = match name.trim().to_ascii_lowercase().as_str() {
        "background" => 1000,
        "geometry" => 2000,
        "alphatest" => 2450,
        "geometrylast" => 2500,
        "transparent" => 3000,
        "overlay" => 4000,
        n => n.parse().unwrap_or(2000),
    };
    base + delta
}

// ---------------------------------------------------------------------------------------------------------------
// Textures

#[derive(Debug, Clone)]
pub struct TextureData {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub format: i64,
    pub mip_count: u32,
    /// m_ColorSpace 1: sampled as sRGB
    pub srgb: bool,
    pub filter: i64,
    pub wrap_u: i64,
    pub wrap_v: i64,
    pub aniso: i64,
    /// 1; a Cubemap's 6 (+X -X +Y -Y +Z -Z, each with its mips); a Texture2DArray's slices, laid out the same way
    pub faces: u32,
    /// a Texture2DArray: `faces` are its slices
    pub array: bool,
    /// every mip as Unity stores it (row 0 = the image's bottom row)
    pub data: Vec<u8>,
}

/// A Texture2DArray's m_Format (a GraphicsFormat) as the Texture2D format of the same bytes, and whether it samples as
/// sRGB; None for the formats not read.
pub fn array_format(graphics_format: i64) -> Option<(i64, bool)> {
    Some(match graphics_format {
        3 => (3, true),
        7 => (3, false),
        4 => (4, true),
        8 => (4, false),
        96 => (10, true),
        97 => (10, false),
        100 => (12, true),
        101 => (12, false),
        108 => (25, true),
        109 => (25, false),
        _ => return None,
    })
}

pub fn texture_format_name(f: i64) -> &'static str {
    match f {
        1 => "Alpha8",
        2 => "ARGB4444",
        3 => "RGB24",
        4 => "RGBA32",
        5 => "ARGB32",
        7 => "RGB565",
        9 => "R16",
        10 => "DXT1",
        12 => "DXT5",
        13 => "RGBA4444",
        14 => "BGRA32",
        15 => "RHalf",
        16 => "RGHalf",
        17 => "RGBAHalf",
        18 => "RFloat",
        19 => "RGFloat",
        20 => "RGBAFloat",
        22 => "RGB9e5Float",
        24 => "BC6H",
        25 => "BC7",
        26 => "BC4",
        27 => "BC5",
        28 => "DXT1Crunched",
        29 => "DXT5Crunched",
        34 => "ETC_RGB4",
        41 => "EAC_R",
        43 => "EAC_RG",
        45 => "ETC2_RGB",
        46 => "ETC2_RGBA1",
        47 => "ETC2_RGBA8",
        48 => "ASTC_4x4",
        49 => "ASTC_5x5",
        50 => "ASTC_6x6",
        51 => "ASTC_8x8",
        52 => "ASTC_10x10",
        53 => "ASTC_12x12",
        54 => "ASTC_RGBA_4x4",
        55 => "ASTC_RGBA_5x5",
        56 => "ASTC_RGBA_6x6",
        57 => "ASTC_RGBA_8x8",
        58 => "ASTC_RGBA_10x10",
        59 => "ASTC_RGBA_12x12",
        62 => "RG16",
        63 => "R8",
        64 => "ETC_RGB4Crunched",
        65 => "ETC2_RGBA8Crunched",
        66 => "ASTC_HDR_4x4",
        72 => "RG32",
        _ => "?",
    }
}

impl TextureData {
    pub fn load(ab: &AssetBundle, r: ObjRef) -> Result<TextureData, Error> {
        let t = ab.read(r)?;
        let mut data = t.bytes("image data").to_vec();
        if data.is_empty() {
            if let Some(s) = t.get("m_StreamData").and_then(|si| ab.stream(si)) {
                data = s.to_vec();
            }
        }
        let ts = t.get("m_TextureSettings");
        let array = ab.class_of(r) == class::TEXTURE_2D_ARRAY;
        let (format, srgb) = if array {
            let gf = t.i("m_Format");
            array_format(gf).ok_or_else(|| Error::Format(format!("Texture2DArray {:?}: GraphicsFormat {gf} not uploaded", t.s("m_Name"))))?
        } else {
            (t.i("m_TextureFormat"), t.i("m_ColorSpace") == 1)
        };
        Ok(TextureData {
            name: t.s("m_Name").to_string(),
            width: t.i("m_Width") as u32,
            height: t.i("m_Height") as u32,
            format,
            mip_count: t.i("m_MipCount").max(1) as u32,
            srgb,
            filter: ts.map(|s| s.i("m_FilterMode")).unwrap_or(1),
            wrap_u: ts.map(|s| s.i("m_WrapU")).unwrap_or(0),
            wrap_v: ts.map(|s| s.i("m_WrapV")).unwrap_or(0),
            aniso: ts.map(|s| s.i("m_Aniso")).unwrap_or(1),
            faces: if ab.class_of(r) == class::CUBEMAP {
                t.i("m_ImageCount").max(1) as u32
            } else if array {
                t.i("m_Depth").max(1) as u32
            } else {
                1
            },
            array,
            data,
        })
    }

    /// (block or pixel bytes, block size)
    pub fn layout(&self) -> Option<(usize, u32)> {
        Some(match self.format {
            1 | 63 => (1, 1),
            2 | 7 | 13 | 9 | 15 | 62 => (2, 1),
            3 => (3, 1),
            4 | 5 | 14 | 16 | 18 => (4, 1),
            17 | 19 => (8, 1),
            20 => (16, 1),
            10 | 26 | 34 | 45 | 46 | 41 => (8, 4),
            12 | 24 | 25 | 27 | 47 | 43 | 48 | 54 => (16, 4),
            49 | 55 => (16, 5),
            50 | 56 => (16, 6),
            51 | 57 => (16, 8),
            52 | 58 => (16, 10),
            53 | 59 => (16, 12),
            _ => return None,
        })
    }

    pub fn level_size(&self, level: u32) -> Option<usize> {
        let (bs, bd) = self.layout()?;
        let w = (self.width >> level).max(1);
        let h = (self.height >> level).max(1);
        let bw = w.div_ceil(bd) as usize;
        let bh = h.div_ceil(bd) as usize;
        Some(bw * bh * bs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pbv(items: usize, bits: i64, data: Vec<u8>, start: f64, range: f64) -> Value {
        Value::Obj(vec![
            ("m_NumItems".into(), Value::UInt(items as u64)),
            ("m_Range".into(), Value::Float(range)),
            ("m_Start".into(), Value::Float(start)),
            ("m_Data".into(), Value::Bytes(data)),
            ("m_BitSize".into(), Value::UInt(bits as u64)),
        ])
    }

    #[test]
    fn packed_bit_vectors() {
        // 3-bit values 5, 2, 7, 0, 6: bits 101 | 010 | 111 | 000 | 110 from bit 0 -> 0b11_010_101 = 0xd5, 0b0110_000_1 = 0x61
        let v = pbv(5, 3, vec![0xd5, 0x61], 0.0, 0.0);
        assert_eq!(packed_bits(Some(&v)), vec![5, 2, 7, 0, 6]);
        // 10-bit values (a compressed mesh's positions): 1023, 0, 512 -> floats start + range * x / 1023
        let mut data = vec![0u8; 4];
        for (k, x) in [1023u32, 0, 512].iter().enumerate() {
            for b in 0..10 {
                if x >> b & 1 != 0 {
                    let at = k * 10 + b;
                    data[at / 8] |= 1 << (at % 8);
                }
            }
        }
        let f = packed_floats(Some(&pbv(3, 10, data, -1.0, 2.0)));
        assert!((f[0] - 1.0).abs() < 1e-6 && (f[1] + 1.0).abs() < 1e-6 && (f[2] - (-1.0 + 2.0 * 512.0 / 1023.0)).abs() < 1e-6, "{f:?}");
        // 0 bits: every value is the start
        assert_eq!(packed_floats(Some(&pbv(2, 0, vec![], 0.5, 1.0))), vec![0.5, 0.5]);
    }

    #[test]
    fn normals_from_xy() {
        let n = unit_from_xy(0.6, 0.0, true);
        assert!((n[2] - 0.8).abs() < 1e-6);
        let n = unit_from_xy(0.6, 0.0, false);
        assert!((n[2] + 0.8).abs() < 1e-6);
        let n = unit_from_xy(0.8, 0.8, true);
        assert!((n[0] * n[0] + n[1] * n[1] - 1.0).abs() < 1e-5 && n[2] == 0.0);
    }

    #[test]
    fn array_formats() {
        assert_eq!(array_format(3), Some((3, true)));
        assert_eq!(array_format(96), Some((10, true)));
        assert_eq!(array_format(109), Some((25, false)));
        assert_eq!(array_format(52), None);
    }
}
