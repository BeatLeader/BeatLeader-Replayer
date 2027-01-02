use crate::{class, AssetBundle, Error, ObjRef};

#[derive(Debug, Clone)]
pub enum RendererKind {
    Mesh,
    Skinned,
    Particles,
    Trail,
    Other(i32),
}

#[derive(Debug, Clone)]
pub struct RendererRef {
    pub reference: ObjRef,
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
    pub trail: Option<serde_json::Value>,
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
    pub rect: Option<RectLayout>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RectAnchors {
    pub anchor_min: [f32; 2],
    pub anchor_max: [f32; 2],
    pub anchored_position: [f32; 2],
    pub size_delta: [f32; 2],
    pub pivot: [f32; 2],
}

impl RectAnchors {
    fn read(t: &crate::Value) -> RectAnchors {
        let v2 = |name: &str, default: f32| {
            t.get(name).map_or([default; 2], |v| {
                let [x, y, _] = v.vec3();
                [x, y]
            })
        };
        RectAnchors {
            anchor_min: v2("m_AnchorMin", 0.5),
            anchor_max: v2("m_AnchorMax", 0.5),
            anchored_position: v2("m_AnchoredPosition", 0.0),
            size_delta: v2("m_SizeDelta", 0.0),
            pivot: v2("m_Pivot", 0.5),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RectLayout {
    pub rect: [f32; 4],
    pub anchor_reference: [f32; 2],
}

impl RectLayout {
    /// Unity: a parent without a RectTransform counts as a zero-size rect at its origin.
    pub fn place(anchors: &RectAnchors, parent: Option<[f32; 4]>) -> RectLayout {
        let parent = parent.unwrap_or([0.0; 4]);
        let mut rect = [0.0; 4];
        let mut anchor_reference = [0.0; 2];
        for axis in 0..2 {
            let (min, size) = (parent[axis], parent[axis + 2]);
            let low = min + anchors.anchor_min[axis] * size;
            let high = min + anchors.anchor_max[axis] * size;
            let extent = high - low + anchors.size_delta[axis];
            anchor_reference[axis] = low + (high - low) * anchors.pivot[axis];
            rect[axis] = -anchors.pivot[axis] * extent;
            rect[axis + 2] = extent;
        }
        RectLayout {
            rect,
            anchor_reference,
        }
    }

    pub fn local_xy(&self, anchors: &RectAnchors) -> [f32; 2] {
        [
            self.anchor_reference[0] + anchors.anchored_position[0],
            self.anchor_reference[1] + anchors.anchored_position[1],
        ]
    }
}

#[derive(Debug, Clone)]
pub struct Prefab {
    pub nodes: Vec<PrefabNode>,
}

impl Prefab {
    pub fn load(ab: &AssetBundle, root: ObjRef) -> Result<Prefab, Error> {
        let mut nodes: Vec<PrefabNode> = Vec::new();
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
                rect: None,
            };
            let mut anchors = None;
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
                        if cid == class::RECT_TRANSFORM {
                            anchors = Some(RectAnchors::read(&t));
                        }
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
                    | class::PARTICLE_SYSTEM_RENDERER
                    | class::TRAIL_RENDERER => {
                        let r = ab.read(cref)?;
                        let materials = r
                            .array("m_Materials")
                            .iter()
                            .map(|m| ab.resolve(cref.0, m))
                            .collect();
                        let kind = match cid {
                            class::MESH_RENDERER => RendererKind::Mesh,
                            class::SKINNED_MESH_RENDERER => RendererKind::Skinned,
                            class::TRAIL_RENDERER => RendererKind::Trail,
                            _ => RendererKind::Particles,
                        };
                        let mesh = if cid == class::MESH_RENDERER || cid == class::TRAIL_RENDERER {
                            None
                        } else {
                            r.get("m_Mesh").and_then(|p| ab.resolve(cref.0, p))
                        };
                        node.renderers.push(RendererRef {
                            reference: cref,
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
                            trail: (cid == class::TRAIL_RENDERER).then(|| trail_settings(&r)),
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
            // the serialized m_LocalPosition x / y of a RectTransform are not its position
            if let Some(a) = anchors {
                let parent_rect = parent.and_then(|p| nodes[p].rect.map(|r| r.rect));
                let layout = RectLayout::place(&a, parent_rect);
                let [x, y] = layout.local_xy(&a);
                node.position[0] = x;
                node.position[1] = y;
                node.rect = Some(layout);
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

fn trail_settings(r: &crate::Value) -> serde_json::Value {
    let keys = [
        "m_Time",
        "m_MinVertexDistance",
        "m_Emitting",
        "m_ApplyActiveColorSpace",
        "m_Parameters",
    ];
    serde_json::Value::Object(
        keys.iter()
            .filter_map(|&k| Some((k.to_string(), super::particles::psys_value(r.get(k)?))))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::{RectAnchors, RectLayout};

    fn anchors(min: [f32; 2], max: [f32; 2], at: [f32; 2], size: [f32; 2]) -> RectAnchors {
        RectAnchors {
            anchor_min: min,
            anchor_max: max,
            anchored_position: at,
            size_delta: size,
            pivot: [0.5, 0.5],
        }
    }

    #[test]
    fn under_a_plain_transform_the_anchored_position_is_the_position() {
        let a = anchors([0.5; 2], [0.5; 2], [-0.315, 1.228], [70.04, 12.15]);
        let l = RectLayout::place(&a, None);
        assert_eq!(l.local_xy(&a), [-0.315, 1.228]);
        assert_eq!(l.rect, [-35.02, -6.075, 70.04, 12.15]);
    }

    #[test]
    fn anchors_sit_in_the_parent_rect() {
        let canvas = RectLayout::place(
            &anchors([0.0; 2], [0.0; 2], [0.0, 3.0], [320.0, 100.0]),
            None,
        );
        assert_eq!(canvas.rect, [-160.0, -50.0, 320.0, 100.0]);
        let a = anchors([0.0, 1.0], [0.0, 1.0], [190.0, 80.0], [200.0, 80.0]);
        let l = RectLayout::place(&a, Some(canvas.rect));
        assert_eq!(l.local_xy(&a), [30.0, 130.0]);
        assert_eq!(l.rect, [-100.0, -40.0, 200.0, 80.0]);
    }

    #[test]
    fn stretched_anchors_add_the_size_delta_to_the_span() {
        let a = RectAnchors {
            pivot: [0.0, 1.0],
            ..anchors([0.0; 2], [1.0; 2], [0.0; 2], [-20.0, -10.0])
        };
        let l = RectLayout::place(&a, Some([-50.0, -25.0, 100.0, 50.0]));
        assert_eq!(l.local_xy(&a), [-50.0, 25.0]);
        assert_eq!(l.rect, [0.0, -40.0, 80.0, 40.0]);
    }
}
