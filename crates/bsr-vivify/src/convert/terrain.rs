use super::builder::Builder;
use crate::assets::{Heightmap, Prefab};
use crate::pack::{self, MeshRef, Node, Renderer};
use crate::{class, ObjRef};

/// A standing player's head, where the surface's detail is chosen for.
const HEAD: [f32; 3] = [0.0, 1.7, 0.0];
/// Screen pixels per unit of view tangent: about a headset eye (1920 px over 90 degrees).
const PIXELS_PER_TANGENT: f32 = 1000.0;

/// The node's position with the prefab at the origin.
fn prefab_position(pf: &Prefab, ni: usize) -> [f32; 3] {
    let mut m = glam::Mat4::IDENTITY;
    let mut at = Some(ni);
    while let Some(i) = at {
        let n = &pf.nodes[i];
        m = glam::Mat4::from_scale_rotation_translation(
            n.scale.into(),
            glam::Quat::from_array(n.rotation).normalize(),
            n.position.into(),
        ) * m;
        at = n.parent;
    }
    m.w_axis.truncate().into()
}

impl<'a> Builder<'a> {
    fn heightmap(&mut self, r: ObjRef) -> Option<std::rc::Rc<Heightmap>> {
        if let Some(h) = self.heightmaps.get(&r) {
            return h.clone();
        }
        let h = match Heightmap::load(self.win, r) {
            Ok(h) => {
                if h.holes {
                    self.out
                        .log
                        .push(format!("terrain data {:?}: holes are not cut", h.name));
                }
                Some(std::rc::Rc::new(h))
            }
            Err(e) => {
                self.out.log.push(format!("terrain data {r:?}: {e}"));
                None
            }
        };
        self.heightmaps.insert(r, h.clone());
        h
    }

    /// A Terrain's surface as a mesh whose detail follows Unity's pixel error as seen from the
    /// head, with the prefab at the origin.
    fn terrain_mesh(&mut self, data: ObjRef, pixel_error: f32, origin: [f32; 3]) -> Option<usize> {
        let key = (data, pixel_error.to_bits(), origin.map(f32::to_bits));
        if let Some(m) = self.terrain_meshes.get(&key) {
            return *m;
        }
        let mesh = self.heightmap(data).and_then(|h| {
            let eye: [f32; 3] = std::array::from_fn(|k| HEAD[k] - origin[k]);
            let tolerance = |px: usize, pz: usize| {
                pixel_error * h.patch_distance(px, pz, eye) / PIXELS_PER_TANGENT
            };
            match h.mesh(&tolerance) {
                Ok(m) => Some(self.push_mesh(&m)),
                Err(e) => {
                    self.out.log.push(format!("terrain data {:?}: {e}", h.name));
                    None
                }
            }
        });
        self.terrain_meshes.insert(key, mesh);
        mesh
    }

    fn heightfield(&mut self, data: ObjRef) -> Option<pack::Heightfield> {
        let h = self.heightmap(data)?;
        let heights: Vec<f32> = h.heights.iter().map(|v| v * h.scale[1]).collect();
        Some(pack::Heightfield {
            resolution: h.resolution as u32,
            spacing: [h.scale[0], h.scale[2]],
            heights: self.writer.floats(&heights),
        })
    }

    /// Terrain and TerrainCollider: a child drawn and colliding at the GameObject's position
    /// (Unity ignores a terrain's rotation and scale), appended after the prefab's own nodes.
    pub(super) fn terrains(&mut self, pf: &Prefab, nodes: &mut Vec<Node>) {
        for (ni, n) in pf.nodes.iter().enumerate() {
            let component = |id: i32| n.components.iter().find(|(c, _)| *c == id).map(|c| c.1);
            let (terrain, collider) = (
                component(class::TERRAIN),
                component(class::TERRAIN_COLLIDER),
            );
            if terrain.is_none() && collider.is_none() {
                continue;
            }
            let origin = prefab_position(pf, ni);
            let mut renderers = Vec::new();
            if let Some(t) = terrain.and_then(|r| Some((r, self.win.read(r).ok()?))) {
                let (tref, t) = t;
                let data = t
                    .get("m_TerrainData")
                    .and_then(|p| self.win.resolve(tref.0, p));
                let material = t
                    .get("m_MaterialTemplate")
                    .and_then(|p| self.win.resolve(tref.0, p));
                match (data, material) {
                    (None, _) => self
                        .out
                        .log
                        .push(format!("terrain {:?}: no terrain data", n.name)),
                    (_, None) => self.out.log.push(format!(
                        "terrain {:?}: Unity's built-in terrain material is not modelled: not drawn",
                        n.name
                    )),
                    (Some(data), Some(material)) => {
                        let pixel_error = t.float("m_HeightmapPixelError").max(1.0);
                        if let Some(mesh) = self.terrain_mesh(data, pixel_error, origin) {
                            renderers.push(Renderer {
                                mesh: Some(MeshRef::Bundle(mesh)),
                                materials: vec![self.material(material)],
                                kind: "terrain".into(),
                                enabled: t.int("m_Enabled") != 0 && t.int("m_DrawHeightmap") != 0,
                                skinned: None,
                                cast_shadows: t.get("m_ShadowCastingMode").map_or(1, |v| v.as_i64()),
                                receive_shadows: true,
                            });
                        }
                    }
                }
            }
            let mut colliders = Vec::new();
            if let Some(cref) = collider {
                let c = self.win.read(cref).ok();
                let field = c
                    .as_ref()
                    .and_then(|c| c.get("m_TerrainData"))
                    .and_then(|p| self.win.resolve(cref.0, p))
                    .and_then(|d| self.heightfield(d));
                if let (Some(c), Some(field)) = (c, field) {
                    colliders.push(pack::Collider {
                        class: class::TERRAIN_COLLIDER,
                        enabled: c.int("m_Enabled") != 0,
                        trigger: false,
                        convex: false,
                        center: [0.0; 3],
                        size: [0.0; 3],
                        radius: 0.0,
                        height: 0.0,
                        direction: 0,
                        mesh: None,
                        heightfield: Some(field),
                    });
                }
            }
            if renderers.is_empty() && colliders.is_empty() {
                continue;
            }
            nodes.push(Node {
                name: format!("{} (terrain)", n.name),
                parent: Some(ni),
                active: true,
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0; 3],
                renderers,
                layer: n.layer.clamp(0, 31) as u32,
                colliders,
                position_only: true,
                ..Default::default()
            });
        }
    }
}
