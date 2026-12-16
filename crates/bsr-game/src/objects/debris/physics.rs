use super::contacts::{Actor, RigidSphere, SPHERE_RADIUS};
use super::{
    CutRecord, CUT_DIR_MULTIPLIER, DEG_TO_RAD, FIXED_DT, FROM_CENTER_SPEED, GRAVITY, LIFE_OFFSET,
    MAX_CUT_POINT_CENTER_DISTANCE, MAX_LIFE, MIN_LIFE, MOVE_SPEED_MULTIPLIER, RAD_TO_DEG, ROTATION,
};
use crate::objects::GAMEPLAY_CORE_OFFSET;
use crate::unity_math::euler_deg;
use glam::{Quat, Vec3, Vec4};

/// NoteDebris._centroidComputationMesh vertices.
#[allow(clippy::excessive_precision)]
pub(super) const CENTROID_MESH: [[f32; 3]; 23] = [
    [
        1.4872992615266867e-08,
        0.28284263610839844,
        0.2828427255153656,
    ],
    [
        1.4872992615266867e-08,
        0.3999999761581421,
        -2.3963321993392128e-08,
    ],
    [
        1.4872992615266867e-08,
        0.28284263610839844,
        -0.2828427255153656,
    ],
    [-0.22113533318042755, 0.1763494908809662, 0.2828427255153656],
    [
        -0.31273260712623596,
        0.24939583241939545,
        -2.3963321993392128e-08,
    ],
    [
        -0.22113533318042755,
        0.1763494908809662,
        -0.2828427255153656,
    ],
    [
        -0.2757512629032135,
        -0.06293851882219315,
        0.2828427255153656,
    ],
    [
        -0.38997116684913635,
        -0.08900848031044006,
        -2.3963321993392128e-08,
    ],
    [
        -0.2757512629032135,
        -0.06293851882219315,
        -0.2828427255153656,
    ],
    [
        -0.12272084504365921,
        -0.2548326253890991,
        0.2828427255153656,
    ],
    [
        -0.1735534816980362,
        -0.3603877127170563,
        -2.3963321993392128e-08,
    ],
    [
        -0.12272084504365921,
        -0.2548326253890991,
        -0.2828427255153656,
    ],
    [0.12272090464830399, -0.2548326253890991, 0.2828427255153656],
    [
        0.17355357110500336,
        -0.3603877127170563,
        -2.3963321993392128e-08,
    ],
    [
        0.12272090464830399,
        -0.2548326253890991,
        -0.2828427255153656,
    ],
    [
        4.8965361543196195e-08,
        -9.22948615311725e-08,
        0.4000000059604645,
    ],
    [
        0.27575135231018066,
        -0.06293851137161255,
        0.2828427255153656,
    ],
    [
        0.3899712860584259,
        -0.08900845795869827,
        -2.3963321993392128e-08,
    ],
    [
        0.27575135231018066,
        -0.06293851137161255,
        -0.2828427255153656,
    ],
    [0.2211354374885559, 0.17634953558444977, 0.2828427255153656],
    [
        0.3127326965332031,
        0.24939590692520142,
        -2.3963321993392128e-08,
    ],
    [0.2211354374885559, 0.17634953558444977, -0.2828427255153656],
    [
        1.4872992615266867e-08,
        -8.451350907989763e-08,
        -0.4000000059604645,
    ],
];

#[derive(Clone, Copy, Debug)]
pub(super) struct Half {
    pub(super) position: Vec3,
    pub(super) rotation: Quat,
    pub(super) scale: Vec3,
    /// The NoteDebrisMesh child's localPosition (-centroid).
    pub(super) mesh_offset: Vec3,
    pub(super) cut_plane: Vec4,
    pub(super) velocity: Vec3,
    pub(super) angular_deg: Vec3,
    pub(super) cutout_offset: Vec3,
    pub(super) cut_normal: Vec3,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Pair {
    pub(super) life: f32,
    pub(super) halves: [Half; 2],
}

pub(super) fn draw(event: u32, k: u32) -> f32 {
    let mut v = event.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85EB_CA6B) ^ 0x27d4_eb2f;
    v ^= v >> 16;
    v = v.wrapping_mul(0x7FEB_352D);
    v ^= v >> 15;
    v = v.wrapping_mul(0x846C_A68B);
    v ^= v >> 16;
    (v >> 8) as f32 / (1u32 << 24) as f32
}

pub(super) fn on_unit_sphere(event: u32, k: u32) -> Vec3 {
    let z = draw(event, k) * 2.0 - 1.0;
    let phi = draw(event, k + 1) * std::f32::consts::TAU;
    let r = (1.0 - z * z).max(0.0).sqrt();
    Vec3::new(r * phi.cos(), r * phi.sin(), z)
}

pub(super) fn inside_unit_sphere(event: u32, k: u32) -> Vec3 {
    on_unit_sphere(event, k) * draw(event, k + 2).cbrt()
}

/// InsideUnitSphere when every draw is `p`: (2p - 1, 2p - 1, 2p - 1); OnUnitSphere normalizes it.
pub(super) fn fixed_inside_unit_sphere(p: f32) -> Vec3 {
    Vec3::splat(p * 2.0 - 1.0)
}

/// Vector3.ProjectOnPlane.
pub(super) fn project_on_plane(v: Vec3, n: Vec3) -> Vec3 {
    let num = n.dot(n);
    if num < f32::EPSILON {
        return v;
    }
    v - n * v.dot(n) / num
}

/// NoteDebris.Init for one half.
pub(super) fn init_half(
    c: &CutRecord,
    normal: Vec3,
    velocity: Vec3,
    angular: Vec3,
    cutout_offset: Vec3,
) -> Half {
    let q = c.note_rot.inverse();
    let mut p = q * (c.cut_point - c.note_pos);
    let n = q * normal;
    let sq = p.length_squared();
    if sq > MAX_CUT_POINT_CENTER_DISTANCE * MAX_CUT_POINT_CENTER_DISTANCE {
        p = MAX_CUT_POINT_CENTER_DISTANCE * p / sq.sqrt();
    }
    let plane = Vec4::new(n.x, n.y, n.z, -n.dot(p));
    // the game takes the plane's length as a Vector3 (w dropped)
    let len = n.dot(n).sqrt();
    let count = CENTROID_MESH.len() as f32;
    let mut zero = Vec3::ZERO;
    for v in CENTROID_MESH {
        let v = Vec3::from(v);
        let d = n.dot(v) + plane.w;
        if d < 0.0 {
            zero += (v - n * (d / len)) / count;
        } else {
            zero += v / count;
        }
    }
    // positionOffset = the spawner's world position: the halves sit that far off the note
    Half {
        position: c.note_pos + Vec3::from_array(GAMEPLAY_CORE_OFFSET) + c.note_rot * zero,
        rotation: c.note_rot,
        scale: c.note_scale,
        mesh_offset: -zero,
        cut_plane: plane,
        velocity,
        angular_deg: angular * RAD_TO_DEG,
        cutout_offset,
        cut_normal: normal,
    }
}

/// NoteDebrisSpawner.SpawnDebris.
pub(super) fn spawn(c: &CutRecord, fixed_random: Option<f32>) -> Pair {
    let next_color_note_times = c.time_to_next_color_note;
    let magnitude = c.move_vec.length();
    let life = (next_color_note_times + LIFE_OFFSET).clamp(MIN_LIFE, MAX_LIFE);
    let v = project_on_plane(c.saber_dir, c.move_vec / magnitude);
    let mut v2 = v * (c.saber_speed * CUT_DIR_MULTIPLIER) + c.move_vec * MOVE_SPEED_MULTIPLIER;
    if c.cut_point.y < 1.3 {
        v2.y = v2.y.min(0.0);
    } else if c.cut_point.y > 1.3 {
        v2.y = v2.y.max(0.0);
    }
    let e = c.event;
    let (jitter, jitter2, cutout, cutout2) = match fixed_random {
        Some(p) => {
            let inside = fixed_inside_unit_sphere(p);
            (inside.normalize(), inside.normalize(), inside, inside)
        }
        None => (
            on_unit_sphere(e, 0),
            on_unit_sphere(e, 3),
            inside_unit_sphere(e, 6),
            inside_unit_sphere(e, 9),
        ),
    };
    let force = -(c.cut_normal + jitter * 0.1) * FROM_CENTER_SPEED + v2;
    let force2 = (c.cut_normal + jitter2 * 0.1) * FROM_CENTER_SPEED + v2;
    let torque = c.cut_normal.cross(v) * ROTATION / (next_color_note_times * 2.0).max(1.0);
    Pair {
        life,
        halves: [
            init_half(c, -c.cut_normal, force, -torque, cutout),
            init_half(c, c.cut_normal, force2, torque, cutout2),
        ],
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Body {
    pub(super) position: Vec3,
    pub(super) rotation: Quat,
}

pub(super) struct Sim {
    pub(super) body: Body,
    velocity: Vec3,
    angular_deg: Vec3,
    pub(super) simple_first: bool,
    rigid_first: bool,
    pub(super) rigid: bool,
    pub(super) prev: Body,
    /// The Rigidbody's angular velocity (rad/s, world) from the hand-over.
    angular_velocity: Vec3,
    sphere: RigidSphere,
}

impl Sim {
    pub(super) fn new(half: &Half) -> Sim {
        let body = Body {
            position: half.position,
            rotation: half.rotation,
        };
        Sim {
            body,
            velocity: half.velocity,
            angular_deg: half.angular_deg,
            simple_first: true,
            rigid_first: true,
            rigid: false,
            prev: body,
            angular_velocity: Vec3::ZERO,
            sphere: RigidSphere::new(SPHERE_RADIUS * half.scale.abs().max_element()),
        }
    }

    /// NoteDebrisSimplePhysics.LateUpdate.
    pub(super) fn simple_step(&mut self, dt: f32) {
        self.body.position += self.velocity * dt;
        let euler = self.angular_deg * dt;
        self.body.rotation =
            (self.body.rotation * euler_deg(euler.x, euler.y, euler.z)).normalize();
        self.velocity += GRAVITY * dt;
    }

    /// NoteDebrisRigidbodyPhysics.FixedUpdate: the first one after the Init does nothing, the
    /// next one runs one more simple step, then hands the half to its Rigidbody.
    pub(super) fn fixed_update(&mut self) {
        if !self.rigid {
            if self.rigid_first {
                self.rigid_first = false;
                return;
            }
            if self.simple_first {
                self.simple_first = false;
            } else {
                self.simple_step(FIXED_DT);
            }
            self.rigid = true;
            self.angular_velocity = self.angular_deg * DEG_TO_RAD;
            // isKinematic off and the velocities set with autowake
            self.sphere.wake_up();
        }
        self.prev = self.body;
    }

    /// The half in the next simulate(): kinematic until the hand-over.
    pub(super) fn actor(&mut self, id: u32) -> Actor<'_> {
        Actor {
            id,
            dynamic: self.rigid,
            position: &mut self.body.position,
            rotation: &mut self.body.rotation,
            velocity: &mut self.velocity,
            angular_velocity: &mut self.angular_velocity,
            rigid: &mut self.sphere,
        }
    }
}
