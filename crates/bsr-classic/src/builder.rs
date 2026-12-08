use crate::geometry::{unity, unity_rot, Tri, Vert};
use bsr_pack::{Mesh, Node, Primitive};
use glam::{Quat, Vec3};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct Builder {
    pub(crate) vertices: Vec<u8>,
    pub(crate) indices: Vec<u8>,
    pub(crate) vtotal: u32,
    pub(crate) itotal: u32,
    pub(crate) meshes: Vec<Mesh>,
    pub(crate) nodes: Vec<Node>,
}

impl Builder {
    pub(crate) fn mesh(&mut self, name: &str, prims: Vec<(Vec<Tri>, u32)>) -> u32 {
        let mut out = Vec::new();
        for (tris, material) in prims {
            if tris.is_empty() {
                continue;
            }
            let mut index: HashMap<([u32; 10], [u8; 4]), u32> = HashMap::new();
            let mut verts: Vec<Vert> = Vec::new();
            let mut idx: Vec<u32> = Vec::new();
            for t in &tris {
                // reversed winding: three.js to Unity
                for c in [t[0], t[2], t[1]] {
                    let c = Vert {
                        position: unity(c.position),
                        normal: unity(c.normal),
                        ..c
                    };
                    let key = (
                        [
                            c.position.x,
                            c.position.y,
                            c.position.z,
                            c.normal.x,
                            c.normal.y,
                            c.normal.z,
                            c.uv.x,
                            c.uv.y,
                            c.uv1.x,
                            c.uv1.y,
                        ]
                        .map(f32::to_bits),
                        c.color,
                    );
                    let i = *index.entry(key).or_insert_with(|| {
                        verts.push(c);
                        verts.len() as u32 - 1
                    });
                    idx.push(i);
                }
            }
            assert!(verts.len() <= 65536, "{name}: {} vertices", verts.len());
            let (mut bmin, mut bmax) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
            for v in &verts {
                bmin = bmin.min(v.position);
                bmax = bmax.max(v.position);
                for f in v
                    .position
                    .to_array()
                    .iter()
                    .chain(&v.normal.to_array())
                    .chain(&[1.0f32, 0.0, 0.0, 1.0])
                {
                    self.vertices.extend_from_slice(&f.to_le_bytes());
                }
                self.vertices.extend_from_slice(&v.color);
                for f in
                    v.uv.to_array()
                        .iter()
                        .chain(&v.uv1.to_array())
                        .chain(&[0.0f32, 0.0])
                {
                    self.vertices.extend_from_slice(&f.to_le_bytes());
                }
            }
            for i in &idx {
                self.indices.extend_from_slice(&(*i as u16).to_le_bytes());
            }
            out.push(Primitive {
                base_vertex: self.vtotal,
                vertex_count: verts.len() as u32,
                first_index: self.itotal,
                index_count: idx.len() as u32,
                material: Some(material),
                bounds_min: bmin.to_array(),
                bounds_max: bmax.to_array(),
            });
            self.vtotal += verts.len() as u32;
            self.itotal += idx.len() as u32;
        }
        self.meshes.push(Mesh {
            name: name.to_string(),
            primitives: out,
        });
        self.meshes.len() as u32 - 1
    }

    pub(crate) fn node(
        &mut self,
        name: &str,
        parent: Option<u32>,
        t: Vec3,
        r: Quat,
        s: Vec3,
        mesh: Option<u32>,
        extras: Value,
    ) -> u32 {
        let i = self.nodes.len() as u32;
        self.nodes.push(Node {
            name: name.to_string(),
            parent,
            children: Vec::new(),
            translation: unity(t).to_array(),
            rotation: unity_rot(r),
            scale: s.to_array(),
            mesh,
            extras,
        });
        if let Some(p) = parent {
            self.nodes[p as usize].children.push(i);
        }
        i
    }
}
