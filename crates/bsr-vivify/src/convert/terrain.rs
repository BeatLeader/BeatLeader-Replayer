use super::builder::Builder;
use crate::assets::{Heightmap, Prefab};
use crate::pack::{self, MeshRef, Node, PrefabRoot, Renderer};
use crate::{class, ObjRef};

/// A standing player's head, where the surface's detail is chosen for.
const HEAD: [f32; 3] = [0.0, 1.7, 0.0];
/// Screen pixels per unit of view tangent: about a headset eye (1920 px over 90 degrees).
const PIXELS_PER_TANGENT: f32 = 1000.0;

/// Unity's Quaternion.Euler: degrees, Z then X then Y.
fn unity_euler(v: [f32; 3]) -> glam::Quat {
    let [x, y, z] = v.map(f32::to_radians);
    glam::Quat::from_rotation_y(y) * glam::Quat::from_rotation_x(x) * glam::Quat::from_rotation_z(z)
}

/// The node's world position with the prefab's root spawned at `root`.
fn spawned_position(pf: &Prefab, ni: usize, root: Option<&PrefabRoot>) -> [f32; 3] {
    let mut m = glam::Mat4::IDENTITY;
    let mut at = Some(ni);
    while let Some(i) = at {
        let n = &pf.nodes[i];
        let (mut s, mut r, mut p) = (
            glam::Vec3::from(n.scale),
            glam::Quat::from_array(n.rotation).normalize(),
            glam::Vec3::from(n.position),
        );
        if let (None, Some(root)) = (n.parent, root) {
            s = root.scale.map_or(s, glam::Vec3::from);
            r = root.rotation.map_or(r, unity_euler);
            p = root.position.map_or(p, glam::Vec3::from);
        }
        m = glam::Mat4::from_scale_rotation_translation(s, r, p) * m;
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
    /// head, with the terrain at each of `origins` (the finest detail of them).
    fn terrain_mesh(
        &mut self,
        data: ObjRef,
        pixel_error: f32,
        origins: &[[f32; 3]],
    ) -> Option<usize> {
        let key = (
            data,
            pixel_error.to_bits(),
            origins.iter().map(|o| o.map(f32::to_bits)).collect(),
        );
        if let Some(m) = self.terrain_meshes.get(&key) {
            return *m;
        }
        let mesh = self.heightmap(data).and_then(|h| {
            let eyes: Vec<[f32; 3]> = origins
                .iter()
                .map(|o| std::array::from_fn(|k| HEAD[k] - o[k]))
                .collect();
            let tolerance = |px: usize, pz: usize| {
                eyes.iter()
                    .map(|&eye| pixel_error * h.patch_distance(px, pz, eye) / PIXELS_PER_TANGENT)
                    .fold(f32::MAX, f32::min)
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
            let roots = pf
                .nodes
                .first()
                .and_then(|n| self.prefab_roots.get(&n.game_object))
                .filter(|r| !r.is_empty());
            let mut origins: Vec<[f32; 3]> = match roots {
                Some(roots) => roots
                    .iter()
                    .map(|r| spawned_position(pf, ni, Some(r)))
                    .collect(),
                None => vec![spawned_position(pf, ni, None)],
            };
            origins.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            origins.dedup();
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
                        if let Some(mesh) = self.terrain_mesh(data, pixel_error, &origins) {
                            renderers.push(Renderer {
                                mesh: Some(MeshRef::Bundle(mesh)),
                                materials: vec![self.material(material)],
                                kind: "terrain".into(),
                                enabled: t.int("m_Enabled") != 0 && t.int("m_DrawHeightmap") != 0,
                                skinned: None,
                                cast_shadows: t.get("m_ShadowCastingMode").map_or(1, |v| v.as_i64()),
                                receive_shadows: true,
                                sorting_order: 0,
                                canvas: None,
                                graphic: None,
                                frames: Vec::new(),
                                trail: None,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::PrefabNode;

    fn node(parent: Option<usize>, position: [f32; 3], rotation: [f32; 4]) -> PrefabNode {
        PrefabNode {
            name: String::new(),
            parent,
            active: true,
            layer: 0,
            position,
            rotation,
            scale: [1.0; 3],
            renderers: Vec::new(),
            components: Vec::new(),
            game_object: (0, 0),
            rect: None,
        }
    }

    #[test]
    fn terrains_sit_where_the_event_spawns_the_root() {
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let pf = Prefab {
            nodes: vec![
                node(None, [5.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]),
                node(Some(0), [1000.0, 0.0, 0.0], [0.0, half, 0.0, half]),
            ],
        };
        let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-3);
        assert!(near(spawned_position(&pf, 1, None), [1005.0, 0.0, 0.0]));
        let at = PrefabRoot {
            position: Some([-300.0, -8.0, -300.0]),
            ..Default::default()
        };
        assert!(near(
            spawned_position(&pf, 1, Some(&at)),
            [700.0, -8.0, -300.0]
        ));
        // Quaternion.Euler(0, 90, 0) turns +x to -z
        let turned = PrefabRoot {
            rotation: Some([0.0, 90.0, 0.0]),
            ..Default::default()
        };
        assert!(near(
            spawned_position(&pf, 1, Some(&turned)),
            [5.0, 0.0, -1000.0]
        ));
    }
}
