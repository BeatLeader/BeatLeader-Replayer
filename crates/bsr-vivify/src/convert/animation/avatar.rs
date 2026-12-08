use super::clip::data;
use crate::convert::builder::Builder;
use crate::pack::{Avatar, AvatarNode, MuscleAxes};
use crate::{class, ObjRef};

impl Builder<'_> {
    pub fn avatar(&mut self, r: ObjRef) -> Option<usize> {
        if let Some(i) = self.out.avatars.iter().position(|a| a.source == r.1) {
            return Some(i);
        }
        if self.win.class_of(r) != class::AVATAR {
            return None;
        }
        let v = self.win.read(r).ok()?;
        let h = v.path("m_Avatar.m_Human").map(data)?;
        let sk = h.get("m_Skeleton").map(data)?;
        let ids = sk.words("m_ID");
        let pose = h
            .get("m_SkeletonPose")
            .map_or(&[][..], |p| data(p).array("m_X"));
        let nodes: Vec<AvatarNode> = sk
            .array("m_Node")
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let x = pose.get(i);
                AvatarNode {
                    path: ids.get(i).copied().unwrap_or(0),
                    parent: n.int("m_ParentId") as i32,
                    axes: n.int("m_AxesId") as i32,
                    t: x.and_then(|x| x.get("t")).map_or([0.0; 3], |t| t.vec3()),
                    q: x.and_then(|x| x.get("q"))
                        .map_or([0.0, 0.0, 0.0, 1.0], |q| q.vec4()),
                    s: x.and_then(|x| x.get("s")).map_or([1.0; 3], |s| s.vec3()),
                }
            })
            .collect();
        let body: Vec<i32> = h
            .array("m_HumanBoneIndex")
            .iter()
            .map(|x| x.as_i64() as i32)
            .collect();
        if nodes.is_empty() || body.first().is_none_or(|&b| b < 0) {
            return None;
        }
        let axes: Vec<MuscleAxes> = sk
            .array("m_AxesArray")
            .iter()
            .map(|a| MuscleAxes {
                pre: a.get("m_PreQ").map_or([0.0, 0.0, 0.0, 1.0], |q| q.vec4()),
                post: a.get("m_PostQ").map_or([0.0, 0.0, 0.0, 1.0], |q| q.vec4()),
                sgn: a.get("m_Sgn").map_or([1.0; 3], |s| s.vec3()),
                min: a.path("m_Limit.m_Min").map_or([0.0; 3], |s| s.vec3()),
                max: a.path("m_Limit.m_Max").map_or([0.0; 3], |s| s.vec3()),
                length: a.float("m_Length"),
                kind: a.int("m_Type") as u32,
            })
            .collect();
        let hand = |key: &str| -> Vec<i32> {
            h.get(key)
                .map(|x| {
                    data(x)
                        .array("m_HandBoneIndex")
                        .iter()
                        .map(|i| i.as_i64() as i32)
                        .collect()
                })
                .unwrap_or_default()
        };
        let hands = vec![hand("m_LeftHand"), hand("m_RightHand")];
        let rx = h.get("m_RootX");
        let a = Avatar {
            name: v.string("m_Name").to_string(),
            source: r.1,
            nodes,
            axes,
            body,
            hands,
            root_t: rx.and_then(|x| x.get("t")).map_or([0.0; 3], |t| t.vec3()),
            root_q: rx
                .and_then(|x| x.get("q"))
                .map_or([0.0, 0.0, 0.0, 1.0], |q| q.vec4()),
            scale: h.float("m_Scale"),
        };
        if h.get("m_HasTDoF").is_some_and(|x| x.as_f64() != 0.0) {
            self.out
                .log
                .push(format!("avatar {}: translation DoF not applied", a.name));
        }
        self.out.avatars.push(a);
        Some(self.out.avatars.len() - 1)
    }
}
