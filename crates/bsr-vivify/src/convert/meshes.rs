use super::builder::Builder;
use crate::assets::MeshData;
use crate::pack::Mesh;
use crate::{pack, ObjRef, Value};

pub fn mesh_vertices(m: &MeshData) -> Vec<u8> {
    let mut out = Vec::with_capacity(m.vertex_count * pack::VERTEX_STRIDE as usize);
    for i in 0..m.vertex_count {
        let mut f = [0f32; 46];
        f[0..3].copy_from_slice(&m.positions.get(i).copied().unwrap_or_default());
        f[3..6].copy_from_slice(&m.normals.get(i).copied().unwrap_or([0.0, 0.0, 1.0]));
        f[6..10].copy_from_slice(&m.tangents.get(i).copied().unwrap_or([1.0, 0.0, 0.0, 1.0]));
        // a mesh without colors reads white
        f[10..14].copy_from_slice(&m.colors.get(i).copied().unwrap_or([1.0; 4]));
        for k in 0..8 {
            // a mesh without uv1 feeds TEXCOORD1 its uv0 (built-in Quad 5577f, Nhelv 45051's dissolve terrain)
            let set = if k == 1 && m.uvs.get(1).is_none_or(|u| u.is_empty()) {
                0
            } else {
                k
            };
            let uv = m
                .uvs
                .get(set)
                .and_then(|u| u.get(i))
                .copied()
                .unwrap_or([0.0, 0.0, 0.0, 1.0]);
            f[14 + 4 * k..18 + 4 * k].copy_from_slice(&uv);
        }
        for x in f {
            out.extend_from_slice(&x.to_le_bytes());
        }
    }
    out
}

impl<'a> Builder<'a> {
    pub(super) fn mesh(&mut self, r: ObjRef) -> Option<usize> {
        if let Some(i) = self.mesh_index.get(&r) {
            return Some(*i);
        }
        match MeshData::load(self.win, r) {
            Ok(m) => {
                if m.skin_note {
                    self.out.log.push(format!(
                        "mesh {:?}: compressed skin weights not decoded (drawn unskinned)",
                        m.name
                    ));
                }
                let i = self.push_mesh(&m);
                self.mesh_index.insert(r, i);
                Some(i)
            }
            Err(e) => {
                self.out.log.push(format!("mesh {r:?}: {e}"));
                None
            }
        }
    }

    /// What the cooked PhysX mesh holds: the positions and the triangle-list submeshes' triangles.
    pub(super) fn collider_mesh(&mut self, file: usize, p: &Value) -> Option<pack::ColliderMesh> {
        let Some(r) = self.win.resolve(file, p) else {
            return self.win.builtin(file, p).map(pack::ColliderMesh::Builtin);
        };
        if let Some(m) = self.collider_meshes.get(&r) {
            return m.clone();
        }
        let m = match MeshData::load(self.win, r) {
            Ok(m) => {
                let mut tris: Vec<u8> = Vec::new();
                for s in m.submeshes.iter().filter(|s| s.topology == 0) {
                    let (a, n) = (
                        s.first_index as usize,
                        s.index_count as usize - s.index_count as usize % 3,
                    );
                    for &i in m.indices.get(a..a + n).unwrap_or(&[]) {
                        tris.extend_from_slice(
                            &((i as i64 + s.base_vertex as i64).max(0) as u32).to_le_bytes(),
                        );
                    }
                }
                let pos: Vec<f32> = m.positions.iter().flatten().copied().collect();
                Some(pack::ColliderMesh::Data {
                    positions: self.writer.floats(&pos),
                    triangles: self.writer.blob(&tris),
                })
            }
            Err(e) => {
                self.out.log.push(format!("collider mesh {r:?}: {e}"));
                None
            }
        };
        self.collider_meshes.insert(r, m.clone());
        m
    }

    pub(super) fn push_mesh(&mut self, m: &MeshData) -> usize {
        let vertices = self.writer.blob(&mesh_vertices(m));
        let mut idx = Vec::with_capacity(m.indices.len() * 4);
        for i in &m.indices {
            idx.extend_from_slice(&i.to_le_bytes());
        }
        let indices = self.writer.blob(&idx);
        let skin = (!m.skin_indices.is_empty()).then(|| {
            let mut sv = Vec::with_capacity(m.vertex_count * 32);
            for (ix, wt) in m.skin_indices.iter().zip(&m.skin_weights) {
                for i in ix {
                    sv.extend_from_slice(&i.to_le_bytes());
                }
                for w in wt {
                    sv.extend_from_slice(&w.to_le_bytes());
                }
            }
            let bind: Vec<f32> = m.bind_poses.iter().flatten().copied().collect();
            crate::pack::Skin {
                vertices: self.writer.blob(&sv),
                bind_poses: self.writer.floats(&bind),
                bones: m.bind_poses.len() as u32,
                influences: m.skin_influences,
            }
        });
        // MeshTopology 5 (points) draws only through point-input geometry programs
        let drawn: Vec<&crate::assets::SubMesh> = m
            .submeshes
            .iter()
            .filter(|s| s.topology == 0 || s.topology == 5)
            .collect();
        self.out.meshes.push(Mesh {
            name: m.name.clone(),
            vertex_count: m.vertex_count as u32,
            vertices,
            indices,
            submeshes: drawn
                .iter()
                .map(|s| (s.first_index, s.index_count, s.base_vertex))
                .collect(),
            points: drawn.iter().map(|s| s.topology == 5).collect(),
            skin,
        });
        self.out.meshes.len() - 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vertex(m: &MeshData) -> Vec<f32> {
        mesh_vertices(m)
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect()
    }

    #[test]
    fn a_missing_uv1_reads_uv0() {
        let mut m = MeshData {
            vertex_count: 1,
            positions: vec![[0.0; 3]],
            uvs: vec![vec![[0.25, 0.75, 0.0, 0.0]], Vec::new()],
            ..Default::default()
        };
        assert_eq!(vertex(&m)[18..22], [0.25, 0.75, 0.0, 0.0]);
        m.uvs[1] = vec![[0.5, 0.5, 0.0, 0.0]];
        assert_eq!(vertex(&m)[18..22], [0.5, 0.5, 0.0, 0.0]);
        assert_eq!(vertex(&m)[22..26], [0.0, 0.0, 0.0, 1.0]);
    }
}
