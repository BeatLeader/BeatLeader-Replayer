use crate::{class, AssetBundle, Error, ObjRef};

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
    /// Unity built-in mesh path id (10202 Cube ... 10210 Quad)
    pub builtin_mesh: Option<i64>,
    pub materials: Vec<Option<ObjRef>>,
    pub sorting_order: i64,
    pub bones: Vec<Option<ObjRef>>,
    pub root_bone: Option<ObjRef>,
    pub aabb: ([f32; 3], [f32; 3]),
    pub quality: i64,
    pub update_when_offscreen: bool,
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
    pub components: Vec<(i32, ObjRef)>,
    pub game_object: ObjRef,
}

#[derive(Debug, Clone)]
pub struct Prefab {
    pub nodes: Vec<PrefabNode>,
}

impl Prefab {
    pub fn load(ab: &AssetBundle, root: ObjRef) -> Result<Prefab, Error> {
        let mut nodes = Vec::new();
        let mut stack: Vec<(ObjRef, Option<usize>)> = vec![(root, None)];
        while let Some((go_ref, parent)) = stack.pop() {
            let go = ab.read(go_ref)?;
            let mut node = PrefabNode {
                name: go.string("m_Name").to_string(),
                parent,
                active: go
                    .get("m_IsActive")
                    .map(|v| v.as_i64() != 0)
                    .unwrap_or(true),
                layer: go.int("m_Layer"),
                position: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0; 3],
                renderers: Vec::new(),
                components: Vec::new(),
                game_object: go_ref,
            };
            let mut children = Vec::new();
            for c in go.array("m_Component") {
                let Some(cref) = c.get("component").and_then(|p| ab.resolve(go_ref.0, p)) else {
                    continue;
                };
                let cid = ab.class_of(cref);
                node.components.push((cid, cref));
                match cid {
                    class::TRANSFORM | class::RECT_TRANSFORM => {
                        let t = ab.read(cref)?;
                        node.position = t
                            .get("m_LocalPosition")
                            .map(|v| v.vec3())
                            .unwrap_or([0.0; 3]);
                        node.rotation = t
                            .get("m_LocalRotation")
                            .map(|v| v.vec4())
                            .unwrap_or([0.0, 0.0, 0.0, 1.0]);
                        node.scale = t.get("m_LocalScale").map(|v| v.vec3()).unwrap_or([1.0; 3]);
                        children.extend(t.array("m_Children").iter().filter_map(|ch| {
                            let tr = ab.resolve(cref.0, ch)?;
                            ab.read(tr)
                                .ok()?
                                .get("m_GameObject")
                                .and_then(|p| ab.resolve(tr.0, p))
                        }));
                    }
                    class::MESH_RENDERER
                    | class::SKINNED_MESH_RENDERER
                    | class::PARTICLE_SYSTEM_RENDERER => {
                        let r = ab.read(cref)?;
                        let materials = r
                            .array("m_Materials")
                            .iter()
                            .map(|m| ab.resolve(cref.0, m))
                            .collect();
                        let kind = match cid {
                            class::MESH_RENDERER => RendererKind::Mesh,
                            class::SKINNED_MESH_RENDERER => RendererKind::Skinned,
                            _ => RendererKind::Particles,
                        };
                        let mesh = if cid == class::MESH_RENDERER {
                            None
                        } else {
                            r.get("m_Mesh").and_then(|p| ab.resolve(cref.0, p))
                        };
                        node.renderers.push(RendererRef {
                            kind,
                            enabled: r.get("m_Enabled").map(|v| v.as_i64() != 0).unwrap_or(true),
                            mesh,
                            builtin_mesh: None,
                            materials,
                            sorting_order: r.int("m_SortingOrder"),
                            bones: r
                                .array("m_Bones")
                                .iter()
                                .map(|b| ab.resolve(cref.0, b))
                                .collect(),
                            root_bone: r.get("m_RootBone").and_then(|p| ab.resolve(cref.0, p)),
                            aabb: r.get("m_AABB").map_or(([0.0; 3], [0.0; 3]), |a| {
                                (
                                    a.get("m_Center").map_or([0.0; 3], |v| v.vec3()),
                                    a.get("m_Extent").map_or([0.0; 3], |v| v.vec3()),
                                )
                            }),
                            quality: r.int("m_Quality"),
                            update_when_offscreen: r
                                .get("m_UpdateWhenOffscreen")
                                .is_some_and(|v| v.as_i64() != 0),
                            cast_shadows: r.get("m_CastShadows").map_or(1, |v| v.as_i64()),
                            receive_shadows: r
                                .get("m_ReceiveShadows")
                                .is_none_or(|v| v.as_i64() != 0),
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
                for r in node
                    .renderers
                    .iter_mut()
                    .filter(|r| matches!(r.kind, RendererKind::Mesh))
                {
                    r.mesh = mesh;
                    r.builtin_mesh = builtin;
                }
            }
            let index = nodes.len();
            nodes.push(node);
            for g in children.into_iter().rev() {
                stack.push((g, Some(index)));
            }
        }
        Ok(Prefab { nodes })
    }
}
