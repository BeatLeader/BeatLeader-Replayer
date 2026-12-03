//! Humanoid clips: an Avatar's muscle values -> its bones' local rotations.
//!
//! A humanoid clip animates the Animator's human values (bindings class 95, customType 8, `attribute` = the index):
//! 0-6 root motion (never in a clip), 7-9 RootT (the body's center of mass, in human-scale units), 10-13 RootQ, 14-41
//! the IK goals (unused), 42-136 the 95 muscles in HumanTrait.MuscleName's order.
//!
//! A muscle m in [-1, 1] is the angle `m * max` (m >= 0) or `-m * min` on its axis of the bone's Axes; the three
//! angles (times the signs) make `swing(y, z) * twist(x)` (half-angle-tangent quaternions, normalized: ZYRoll) and the
//! local rotation is `pre * that * post^-1`. The body places the hips: `body * rootX^-1 * hips(default pose)`. Bone
//! translations are not animated.

use crate::pack::AvatarT;

pub const HUMAN_VALUES: usize = 137;
pub const ROOT_T: usize = 7;
pub const ROOT_Q: usize = 10;
pub const MUSCLES: usize = 42;

/// Per body bone (Mecanim's order: [`AvatarT::body`]) the muscles on its x, y, z axes (-1: none). Which muscle drives
/// which axis follows from the Avatars' limits (a free axis has min = max = 0).
const BODY_DOF: [[i16; 3]; 25] = [
    [-1, -1, -1], // Hips (the body's RootQ)
    [23, 22, 21], // LeftUpperLeg: Twist, In-Out, Front-Back
    [31, 30, 29], // RightUpperLeg
    [25, -1, 24], // LeftLowerLeg: Twist, -, Stretch
    [33, -1, 32], // RightLowerLeg
    [-1, 27, 26], // LeftFoot: -, Twist, Up-Down
    [-1, 35, 34], // RightFoot
    [2, 1, 0],    // Spine: Twist, Left-Right, Front-Back
    [5, 4, 3],    // Chest
    [8, 7, 6],    // UpperChest
    [11, 10, 9],  // Neck: Turn, Tilt, Nod
    [14, 13, 12], // Head
    [-1, 38, 37], // LeftShoulder: -, Front-Back, Down-Up
    [-1, 47, 46], // RightShoulder
    [41, 40, 39], // LeftUpperArm: Twist, Front-Back, Down-Up
    [50, 49, 48], // RightUpperArm
    [43, -1, 42], // LeftLowerArm: Twist, -, Stretch
    [52, -1, 51], // RightLowerArm
    [-1, 45, 44], // LeftHand: -, In-Out, Down-Up
    [-1, 54, 53], // RightHand
    [-1, -1, 28], // LeftToes: Up-Down
    [-1, -1, 36], // RightToes
    [-1, 16, 15], // LeftEye: -, In-Out, Down-Up
    [-1, 18, 17], // RightEye
    [-1, 20, 19], // Jaw: -, Left-Right, Close
];

type Q = [f32; 4];

fn qmul(a: Q, b: Q) -> Q {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

fn qconj(a: Q) -> Q {
    [-a[0], -a[1], -a[2], a[3]]
}

fn qnorm(a: Q) -> Q {
    let n = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2] + a[3] * a[3]).sqrt().max(1e-12);
    [a[0] / n, a[1] / n, a[2] / n, a[3] / n]
}

fn qrot(q: Q, v: [f32; 3]) -> [f32; 3] {
    let p = qmul(qmul(q, [v[0], v[1], v[2], 0.0]), qconj(q));
    [p[0], p[1], p[2]]
}

/// Translation, rotation, scale; composed parent * child.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Xf {
    pub t: [f32; 3],
    pub q: Q,
    pub s: [f32; 3],
}

impl Xf {
    pub const IDENTITY: Xf = Xf { t: [0.0; 3], q: [0.0, 0.0, 0.0, 1.0], s: [1.0; 3] };

    pub fn mul(&self, c: &Xf) -> Xf {
        let st = [c.t[0] * self.s[0], c.t[1] * self.s[1], c.t[2] * self.s[2]];
        let r = qrot(self.q, st);
        Xf { t: [self.t[0] + r[0], self.t[1] + r[1], self.t[2] + r[2]], q: qnorm(qmul(self.q, c.q)), s: [self.s[0] * c.s[0], self.s[1] * c.s[1], self.s[2] * c.s[2]] }
    }

    /// The inverse, ignoring scale.
    pub fn inverse_rigid(&self) -> Xf {
        let qi = qconj(self.q);
        let t = qrot(qi, self.t);
        Xf { t: [-t[0], -t[1], -t[2]], q: qi, s: [1.0; 3] }
    }
}

/// An Avatar's rest: RootT / RootQ at its default body, every muscle 0.
pub fn rest_values(a: &AvatarT) -> Vec<f32> {
    let mut v = vec![0.0; HUMAN_VALUES];
    let s = a.scale.max(1e-6);
    v[ROOT_T..ROOT_T + 3].copy_from_slice(&[a.root_t[0] / s, a.root_t[1] / s, a.root_t[2] / s]);
    v[ROOT_Q..ROOT_Q + 4].copy_from_slice(&a.root_q);
    v
}

/// A bone's local rotation for its x, y, z muscle values.
pub fn bone_rotation(a: &crate::pack::AxesT, m: [f32; 3]) -> Q {
    let mut h = [0f32; 3];
    for k in 0..3 {
        let angle = if m[k] >= 0.0 { m[k] * a.max[k] } else { -m[k] * a.min[k] };
        h[k] = (0.5 * angle * a.sgn[k]).tan();
    }
    // ZYRoll: swing(y, z) * twist(x)
    let dof = qnorm([h[0], h[1] + h[0] * h[2], h[2] - h[0] * h[1], 1.0]);
    qnorm(qmul(qmul(a.pre, dof), qconj(a.post)))
}

/// The skeleton the human values make: the bones' local rotations and the hips in the Animator's space.
#[derive(Debug, Clone, Default)]
pub struct HumanPose {
    /// (human skeleton node, local rotation)
    pub rotations: Vec<(usize, Q)>,
    /// (the hips' node, its transform)
    pub hips: Option<(usize, Xf)>,
}

/// The pose for `values` ([`HUMAN_VALUES`] long).
pub fn pose(a: &AvatarT, values: &[f32]) -> HumanPose {
    let mut out = HumanPose::default();
    let muscle = |i: i16| if i < 0 { 0.0 } else { values.get(MUSCLES + i as usize).copied().unwrap_or(0.0) };
    let mut bone = |node: i32, dof: [i16; 3]| {
        let Ok(n) = usize::try_from(node) else { return };
        let Some(ax) = a.nodes.get(n).and_then(|x| usize::try_from(x.axes).ok()).and_then(|k| a.axes.get(k)) else { return };
        out.rotations.push((n, bone_rotation(ax, [muscle(dof[0]), muscle(dof[1]), muscle(dof[2])])));
    };
    for (b, dof) in BODY_DOF.iter().enumerate().skip(1) {
        bone(a.body.get(b).copied().unwrap_or(-1), *dof);
    }
    for (h, hand) in a.hands.iter().enumerate().take(2) {
        // from muscle 55, per finger: 1 Stretched, Spread, 2 Stretched, 3 Stretched
        let base = 55 + 20 * h as i16;
        for f in 0..5 {
            let m = base + 4 * f as i16;
            // proximal: Spread (y), 1 Stretched (z); intermediate: 2 Stretched; distal: 3 Stretched
            bone(hand.get(3 * f).copied().unwrap_or(-1), [-1, m + 1, m]);
            bone(hand.get(3 * f + 1).copied().unwrap_or(-1), [-1, -1, m + 2]);
            bone(hand.get(3 * f + 2).copied().unwrap_or(-1), [-1, -1, m + 3]);
        }
    }
    if let Some(h) = a.body.first().and_then(|&h| usize::try_from(h).ok()) {
        let s = a.scale;
        let v = |i: usize| values.get(i).copied().unwrap_or(0.0);
        let body = Xf { t: [v(ROOT_T) * s, v(ROOT_T + 1) * s, v(ROOT_T + 2) * s], q: qnorm([v(ROOT_Q), v(ROOT_Q + 1), v(ROOT_Q + 2), v(ROOT_Q + 3)]), s: [1.0; 3] };
        let root = Xf { t: a.root_t, q: qnorm(a.root_q), s: [1.0; 3] };
        out.hips = Some((h, body.mul(&root.inverse_rigid()).mul(&default_global(a, h))));
    }
    out
}

/// A human node's default-pose transform in the Avatar root's space.
pub fn default_global(a: &AvatarT, node: usize) -> Xf {
    let mut chain = Vec::new();
    let mut n = Some(node);
    while let Some(k) = n {
        let Some(x) = a.nodes.get(k) else { break };
        chain.push(Xf { t: x.t, q: x.q, s: x.s });
        n = usize::try_from(x.parent).ok();
    }
    chain.iter().rev().fold(Xf::IDENTITY, |acc, x| acc.mul(x))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::{AxesT, HumanNodeT};

    fn axes(pre: Q, post: Q) -> AxesT {
        let d = 40f32.to_radians();
        AxesT { pre, post, sgn: [1.0; 3], min: [-d, -d, -d], max: [d, d, d], length: 0.1, kind: 1 }
    }

    #[test]
    fn muscle_angles_on_their_axes() {
        let a = axes([0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0, 1.0]);
        // z = 1: +40 degrees about z
        let q = bone_rotation(&a, [0.0, 0.0, 1.0]);
        let h = (20f32.to_radians()).sin();
        assert!((q[2] - h).abs() < 1e-5 && q[0].abs() < 1e-6, "{q:?}");
        // x = -0.5: -20 degrees about x (the twist)
        let q = bone_rotation(&a, [-0.5, 0.0, 0.0]);
        assert!((q[0] + (10f32.to_radians()).sin()).abs() < 1e-5, "{q:?}");
        // pre / post: a frame turned 90 degrees about y: z muscles turn about the frame's z (the parent's x)
        let r = [0.0, std::f32::consts::FRAC_1_SQRT_2, 0.0, std::f32::consts::FRAC_1_SQRT_2];
        let q = bone_rotation(&axes(r, r), [0.0, 0.0, 1.0]);
        assert!((q[0] - h).abs() < 1e-5 && q[2].abs() < 1e-5, "{q:?}");
    }

    #[test]
    fn hips_follow_the_body() {
        let node = |parent: i32, t: [f32; 3]| HumanNodeT { path: 0, parent, axes: -1, t, q: [0.0, 0.0, 0.0, 1.0], s: [1.0; 3] };
        let a = AvatarT {
            name: "a".into(),
            source: 0,
            nodes: vec![node(-1, [0.0, 0.0, 0.0]), node(0, [0.0, 1.0, 0.1])],
            axes: vec![],
            body: vec![1],
            hands: vec![],
            root_t: [0.0, 1.0, 0.0],
            root_q: [0.0, 0.0, 0.0, 1.0],
            scale: 1.0,
        };
        let mut v = rest_values(&a);
        let p = pose(&a, &v);
        let (n, x) = p.hips.unwrap();
        assert_eq!(n, 1);
        assert!((x.t[1] - 1.0).abs() < 1e-6 && (x.t[2] - 0.1).abs() < 1e-6);
        // the body raised by 0.5 and turned 180 degrees about y: the hips' offset turns with it
        v[ROOT_T + 1] = 1.5;
        v[ROOT_Q..ROOT_Q + 4].copy_from_slice(&[0.0, 1.0, 0.0, 0.0]);
        let (_, x) = pose(&a, &v).hips.unwrap();
        assert!((x.t[1] - 1.5).abs() < 1e-5 && (x.t[2] + 0.1).abs() < 1e-5, "{x:?}");
    }
}
