use crate::{AssetBundle, Error, ObjRef, Value};

#[derive(Debug, Clone)]
pub struct SubMesh {
    pub first_index: u32,
    pub index_count: u32,
    pub topology: i64,
    pub base_vertex: i32,
}

#[derive(Debug, Clone, Default)]
pub struct MeshData {
    pub name: String,
    pub vertex_count: usize,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub tangents: Vec<[f32; 4]>,
    pub colors: Vec<[f32; 4]>,
    /// missing components padded with (0, 0, 0, 1) as D3D / GL do
    pub uvs: Vec<Vec<[f32; 4]>>,
    pub indices: Vec<u32>,
    pub submeshes: Vec<SubMesh>,
    pub bounds: ([f32; 3], [f32; 3]),
    pub skin_indices: Vec<[u32; 4]>,
    pub skin_weights: Vec<[f32; 4]>,
    pub skin_influences: u32,
    /// column-major
    pub bind_poses: Vec<[f32; 16]>,
    pub compressed: bool,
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

/// Unity's PackedBitVector: `m_NumItems` values of `m_BitSize` bits, low bit first.
fn packed_bits(v: Option<&Value>) -> Vec<u32> {
    let Some(v) = v else { return Vec::new() };
    let n = v.int("m_NumItems").max(0) as usize;
    let bits = v.int("m_BitSize").clamp(0, 32) as usize;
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

fn packed_floats(v: Option<&Value>) -> Vec<f32> {
    let Some(pv) = v else { return Vec::new() };
    let bits = pv.int("m_BitSize").clamp(0, 32) as u32;
    let (start, range) = (pv.float("m_Start"), pv.float("m_Range"));
    let max = ((1u64 << bits) - 1).max(1) as f64;
    packed_bits(v)
        .into_iter()
        .map(|x| start + (range as f64 * (x as f64 / max)) as f32)
        .collect()
}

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

/// Mesh Compression; m_UVInfo: 4 bits per UV channel (bit 2 present, bits 0-1 dimension - 1), 0 =
/// the older layout (uv0 / uv1 2D by the count). The skin is not decoded.
fn load_compressed(m: &Value, out: &mut MeshData) -> bool {
    let Some(cm) = m.get("m_CompressedMesh") else {
        return false;
    };
    let pos = packed_floats(cm.get("m_Vertices"));
    let n = pos.len() / 3;
    if n == 0 {
        return false;
    }
    out.vertex_count = n;
    out.positions = pos.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
    let uv = packed_floats(cm.get("m_UV"));
    let info = cm.int("m_UVInfo") as u32;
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
        out.normals = (0..n)
            .map(|i| {
                unit_from_xy(
                    normals[2 * i],
                    normals[2 * i + 1],
                    normal_signs.get(i).copied().unwrap_or(1) != 0,
                )
            })
            .collect();
    }
    let tangents = packed_floats(cm.get("m_Tangents"));
    let tangent_signs = packed_bits(cm.get("m_TangentSigns"));
    if tangents.len() == n * 2 {
        out.tangents = (0..n)
            .map(|i| {
                let [x, y, z] = unit_from_xy(
                    tangents[2 * i],
                    tangents[2 * i + 1],
                    tangent_signs.get(2 * i).copied().unwrap_or(1) != 0,
                );
                [
                    x,
                    y,
                    z,
                    if tangent_signs.get(2 * i + 1).copied().unwrap_or(1) != 0 {
                        1.0
                    } else {
                        -1.0
                    },
                ]
            })
            .collect();
    }
    let colors = packed_floats(cm.get("m_FloatColors"));
    if colors.len() == n * 4 {
        out.colors = colors
            .chunks_exact(4)
            .map(|c| [c[0], c[1], c[2], c[3]])
            .collect();
    }
    out.indices = packed_bits(cm.get("m_Triangles"));
    out.skin_note = cm.get("m_Weights").is_some_and(|w| w.int("m_NumItems") > 0);
    true
}

impl MeshData {
    pub fn load(ab: &AssetBundle, r: ObjRef) -> Result<MeshData, Error> {
        Self::from_value(ab, &ab.read(r)?)
    }

    /// A Sprite's m_RD has a Mesh's vertex data and 16-bit indices.
    pub fn from_value(ab: &AssetBundle, m: &Value) -> Result<MeshData, Error> {
        let mut out = MeshData {
            name: m.string("m_Name").to_string(),
            ..Default::default()
        };
        let vd = m
            .get("m_VertexData")
            .ok_or_else(|| Error::Format("mesh without m_VertexData".into()))?;
        let n = vd.int("m_VertexCount").max(0) as usize;
        out.vertex_count = n;
        if n == 0 && m.int("m_MeshCompression") != 0 && load_compressed(m, &mut out) {
            out.compressed = true;
            out.finish_submeshes(m);
            return Ok(out);
        }
        let mut data: &[u8] = vd.bytes("m_DataSize");
        if data.is_empty() {
            if let Some(s) = m.get("m_StreamData").and_then(|si| ab.stream(si)) {
                data = s;
            }
        }
        let channels: Vec<(i64, i64, i64, i64)> = vd
            .array("m_Channels")
            .iter()
            .map(|c| {
                (
                    c.int("stream"),
                    c.int("offset"),
                    c.int("format"),
                    c.int("dimension") & 0xf,
                )
            })
            .collect();
        // Unity's streams: back to back, each 16-aligned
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
            let Some(&(s, o, f, d)) = channels.get(ch) else {
                return Vec::new();
            };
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
        // channels 12 / 13: blend weights / indices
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
                    wt[k] = if wd == 0 {
                        if k == 0 {
                            1.0
                        } else {
                            0.0
                        }
                    } else if k < wd {
                        w[i][k]
                    } else {
                        0.0
                    };
                }
                out.skin_indices.push(idx);
                out.skin_weights.push(wt);
            }
            // Matrix4x4f fields e<row><col>
            for b in m.array("m_BindPose") {
                let mut c = [0f32; 16];
                for col in 0..4 {
                    for row in 0..4 {
                        c[col * 4 + row] = b.float(&format!("e{row}{col}"));
                    }
                }
                out.bind_poses.push(c);
            }
        }
        let ib = m.bytes("m_IndexBuffer");
        let wide = m.int("m_IndexFormat") == 1;
        out.indices = if wide {
            ib.chunks_exact(4)
                .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                .collect()
        } else {
            ib.chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]) as u32)
                .collect()
        };
        out.finish_submeshes(m);
        Ok(out)
    }

    fn finish_submeshes(&mut self, m: &Value) {
        let isz = if m.int("m_IndexFormat") == 1 { 4 } else { 2 };
        for sm in m.array("m_SubMeshes") {
            self.submeshes.push(SubMesh {
                first_index: (sm.int("firstByte") as usize / isz) as u32,
                index_count: sm.int("indexCount") as u32,
                topology: sm.int("topology"),
                base_vertex: sm.int("baseVertex") as i32,
            });
        }
        if let Some(b) = m.get("m_LocalAABB") {
            self.bounds = (
                b.get("m_Center").map(|v| v.vec3()).unwrap_or_default(),
                b.get("m_Extent").map(|v| v.vec3()).unwrap_or_default(),
            );
        }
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
        let v = pbv(5, 3, vec![0xd5, 0x61], 0.0, 0.0);
        assert_eq!(packed_bits(Some(&v)), vec![5, 2, 7, 0, 6]);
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
        assert!(
            (f[0] - 1.0).abs() < 1e-6
                && (f[1] + 1.0).abs() < 1e-6
                && (f[2] - (-1.0 + 2.0 * 512.0 / 1023.0)).abs() < 1e-6,
            "{f:?}"
        );
        assert_eq!(
            packed_floats(Some(&pbv(2, 0, vec![], 0.5, 1.0))),
            vec![0.5, 0.5]
        );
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
}
