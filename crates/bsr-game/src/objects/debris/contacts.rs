//! PhysX 4.1's simulate() for the halves' Rigidbodies (a SphereCollider at the centroid, layer
//! NoteDebris, which collides with itself and PlayersPlace): PCM sphere-box and sphere-sphere
//! contacts, island sleeping, the PGS solver with patch friction, then the integration
//! (PhysicsManager: 6 position iterations, 1 velocity iteration, bounce threshold 2, max
//! depenetration velocity 10, max angular speed 7, sleep threshold 0.005, contact offset 0.01 per
//! shape). A half in its simple phase is a kinematic Rigidbody moved by its transform: a teleport,
//! no velocity in contacts.

use glam::{Quat, Vec3};

use super::GRAVITY;

/// SphereCollider radius on every near debris prefab.
pub(super) const SPHERE_RADIUS: f32 = 0.08;
const MASS: f32 = 1.0;
const CONTACT_OFFSET: f32 = 0.01;
const CONTACT_DISTANCE: f32 = 2.0 * CONTACT_OFFSET;
const BOUNCE_THRESHOLD: f32 = 2.0;
const MAX_DEPENETRATION_VELOCITY: f32 = 10.0;
const MAX_ANGULAR_SPEED: f32 = 7.0;
const POSITION_ITERATIONS: u32 = 6;
const FRICTION_ITERATIONS: u32 = 3;
const FRICTION_OFFSET_THRESHOLD: f32 = 0.04;
const CORRELATION_DISTANCE: f32 = 0.025;
const SAME_NORMAL: f32 = 0.999;
const SLEEP_THRESHOLD: f32 = 0.005;
/// PxSceneDesc::wakeCounterResetValue (20 steps of 0.02).
const WAKE_COUNTER_RESET: f32 = 0.4;
/// NoteDebris against NoteDebris: friction 0, bounciness 0.5, combine Average.
const HALF_RESTITUTION: f32 = 0.5;
pub(super) const MAX_BOXES: usize = 3;

/// An axis-aligned static box and its material averaged with NoteDebris (friction 0, bounciness
/// 0.5, combine Average).
#[derive(Clone, Copy, Debug)]
pub(super) struct StaticBox {
    center: Vec3,
    half_extents: Vec3,
    friction: f32,
    restitution: f32,
}

/// PlayersPlace (material Ground: friction 1, bounciness 0.5), 3 x 4 x 2 under the platform.
const GROUND_BOX: StaticBox = StaticBox {
    center: Vec3::new(0.0, -2.0, 0.0),
    half_extents: Vec3::new(1.5, 2.0, 1.0),
    friction: 0.5,
    restitution: 0.5,
};

/// Its child Collider at y -0.09, 3 x 0.2 x 2 (the default material: 0.6, 0).
const COLLIDER_BOX: StaticBox = StaticBox {
    center: Vec3::new(0.0, -0.09, 0.0),
    half_extents: Vec3::new(1.5, 0.1, 1.0),
    friction: 0.3,
    restitution: 0.25,
};

const STANDARD: [StaticBox; 2] = [GROUND_BOX, COLLIDER_BOX];

/// Environment/Collider, a 15 x 1 x 15 Ground box under the PlayersPlace.
const GLASS_DESERT: [StaticBox; 3] = [
    StaticBox {
        center: Vec3::new(0.0, -0.6, 0.0),
        half_extents: Vec3::new(7.5, 0.5, 7.5),
        friction: 0.5,
        restitution: 0.5,
    },
    GROUND_BOX,
    COLLIDER_BOX,
];

/// The child Collider is 15 x 0.2 x 15.
const INTERSCOPE: [StaticBox; 2] = [
    GROUND_BOX,
    StaticBox {
        half_extents: Vec3::new(7.5, 0.1, 7.5),
        ..COLLIDER_BOX
    },
];

/// A 37.87 m deep PlayersPlace box, no child Collider.
#[allow(clippy::excessive_precision)]
const COLLIDER: [StaticBox; 1] = [StaticBox {
    center: Vec3::new(0.0, -18.93468475341797, 0.0),
    half_extents: Vec3::new(1.5, 18.93468475341797, 1.0),
    ..GROUND_BOX
}];

/// The static colliders NoteDebris collides with in an environment's scene (its pack or scene
/// name): every base environment's PlayersPlace but these four (MultiplayerEnvironment has none).
pub(super) fn players_place(environment: &str) -> &'static [StaticBox] {
    let name = environment.to_ascii_lowercase();
    match name.strip_suffix("environment").unwrap_or(&name) {
        "glassdesert" => &GLASS_DESERT,
        "interscope" => &INTERSCOPE,
        "collider" => &COLLIDER,
        "multiplayer" => &[],
        _ => &STANDARD,
    }
}

/// A friction patch kept from the previous step: its anchor in the half's frame and in the
/// world's, the contact normal in both.
#[derive(Clone, Copy, Debug)]
struct FrictionPatch {
    body_anchor: Vec3,
    world_anchor: Vec3,
    body_normal: Vec3,
    world_normal: Vec3,
    broken: bool,
}

#[derive(Clone, Copy, Debug)]
struct Contact {
    point: Vec3,
    normal: Vec3,
    separation: f32,
}

/// pcmContactSphereBox for an axis-aligned box.
fn sphere_box(center: Vec3, radius: f32, b: &StaticBox) -> Option<Contact> {
    let local = center - b.center;
    let clamped = local.clamp(-b.half_extents, b.half_extents);
    let away = local - clamped;
    let length_sq = away.length_squared();
    let inflated = radius + CONTACT_DISTANCE;
    if length_sq >= inflated * inflated {
        return None;
    }
    if local.abs().cmple(b.half_extents).all() {
        let to_surface = b.half_extents - clamped.abs();
        let sign = Vec3::new(
            1f32.copysign(clamped.x),
            1f32.copysign(clamped.y),
            1f32.copysign(clamped.z),
        );
        let (normal, depth) = if to_surface.cmpge(Vec3::splat(to_surface.z)).all() {
            (Vec3::Z * sign.z, to_surface.z)
        } else if to_surface.cmpge(Vec3::splat(to_surface.x)).all() {
            (Vec3::X * sign.x, to_surface.x)
        } else {
            (Vec3::Y * sign.y, to_surface.y)
        };
        let dist = -depth;
        Some(Contact {
            point: center - normal * dist,
            normal,
            separation: dist - radius,
        })
    } else {
        let length = length_sq.sqrt();
        Some(Contact {
            point: b.center + clamped,
            normal: away / length,
            separation: length - radius,
        })
    }
}

/// pcmContactSphereSphere: the normal from sphere 1 to sphere 0, the point on sphere 1.
fn sphere_sphere(p0: Vec3, r0: f32, p1: Vec3, r1: f32) -> Option<Contact> {
    let delta = p0 - p1;
    let distance_sq = delta.dot(delta);
    let radius_sum = r0 + r1;
    let inflated = radius_sum + CONTACT_DISTANCE;
    if inflated * inflated <= distance_sq {
        return None;
    }
    let dist = distance_sq.sqrt();
    let normal = if 0.00001 >= dist {
        Vec3::X
    } else {
        delta / dist
    };
    Some(Contact {
        point: normal * r1 + p1,
        normal,
        separation: dist - radius_sum,
    })
}

struct NormalRow {
    ra_xn: Vec3,
    rb_xn: Vec3,
    vel_multiplier: f32,
    biased_err: f32,
    unbiased_err: f32,
    applied: f32,
}

struct FrictionRow {
    tangent: Vec3,
    ra_xn: Vec3,
    vel_multiplier: f32,
    bias: f32,
    target_vel: f32,
    applied: f32,
}

struct Constraint {
    a: usize,
    /// The other dynamic actor (the opposite impulse); None: a static box or a kinematic half.
    b: Option<usize>,
    normal: Vec3,
    row: NormalRow,
    friction: Option<[FrictionRow; 2]>,
    coefficient: f32,
    broken: bool,
    /// The friction patch's box
    patch: Option<usize>,
}

/// A half's Rigidbody state across steps: mass 1, the sphere's inertia, its friction patches per
/// box, the sleep filter.
#[derive(Clone, Debug)]
pub(super) struct RigidSphere {
    pub(super) radius: f32,
    patches: [Option<FrictionPatch>; MAX_BOXES],
    box_touch: [bool; MAX_BOXES],
    /// PxsBodyCore.wakeCounter, sleepLinVelAcc, sleepAngVelAcc (body frame)
    wake_counter: f32,
    sleep_lin: Vec3,
    sleep_ang: Vec3,
    pub(super) asleep: bool,
}

impl RigidSphere {
    pub(super) fn new(radius: f32) -> RigidSphere {
        RigidSphere {
            radius,
            patches: [None; MAX_BOXES],
            box_touch: [false; MAX_BOXES],
            wake_counter: 0.0,
            sleep_lin: Vec3::ZERO,
            sleep_ang: Vec3::ZERO,
            asleep: false,
        }
    }

    fn inv_sqrt_inertia(&self) -> f32 {
        1.0 / (0.4 * MASS * self.radius * self.radius).sqrt()
    }

    /// BodySim::internalWakeUp: the wake counter raised to the reset value.
    pub(super) fn wake_up(&mut self) {
        if self.wake_counter < WAKE_COUNTER_RESET {
            self.wake_counter = WAKE_COUNTER_RESET;
            self.asleep = false;
        }
    }

    fn reset_sleep_filter(&mut self) {
        self.sleep_lin = Vec3::ZERO;
        self.sleep_ang = Vec3::ZERO;
    }

    /// updateWakeCounter (no stabilization) with the step's motion velocities.
    fn update_wake_counter(&mut self, q: Quat, lin: Vec3, ang: Vec3, dt: f32, counted: u32) {
        let mut wc = self.wake_counter;
        if wc < WAKE_COUNTER_RESET * 0.5 || wc < dt {
            self.sleep_lin += lin;
            self.sleep_ang += q.inverse() * ang;
            let inertia = 0.4 * MASS * self.radius * self.radius;
            let angular = (self.sleep_ang * self.sleep_ang).dot(Vec3::splat(inertia)) / MASS;
            let linear = self.sleep_lin.length_squared();
            let energy = 0.5 * (angular + linear);
            let cluster = (1 + counted) as f32;
            let threshold = cluster * SLEEP_THRESHOLD;
            if energy >= threshold {
                self.reset_sleep_filter();
                let factor = (energy / threshold).min(2.0);
                self.wake_counter = factor * 0.5 * WAKE_COUNTER_RESET + dt * (cluster - 1.0);
                return;
            }
        }
        wc = (wc - dt).max(0.0);
        self.wake_counter = wc;
        if wc == 0.0 {
            self.reset_sleep_filter();
        }
    }
}

/// A half in one simulate(): its pose, and a dynamic's velocities (rad/s, world), in and out.
pub(super) struct Actor<'a> {
    pub(super) id: u32,
    pub(super) dynamic: bool,
    pub(super) p: &'a mut Vec3,
    pub(super) q: &'a mut Quat,
    pub(super) v: &'a mut Vec3,
    pub(super) w: &'a mut Vec3,
    pub(super) rigid: &'a mut RigidSphere,
}

/// The scene's static colliders, the previous step's touching pairs of halves (ids, sorted) and
/// the step's buffers.
#[derive(Default)]
pub(super) struct World {
    boxes: &'static [StaticBox],
    touching: Vec<(u32, u32)>,
    s: Scratch,
}

#[derive(Default)]
struct Scratch {
    index: Vec<u32>,
    box_contacts: Vec<(usize, usize, Contact)>,
    order: Vec<usize>,
    pair_contacts: Vec<(usize, usize, Contact)>,
    touching: Vec<(u32, u32)>,
    kept: Vec<bool>,
    counted: Vec<u32>,
    parent: Vec<usize>,
    held: Vec<bool>,
    island_awake: Vec<bool>,
    lin: Vec<Vec3>,
    ang: Vec<Vec3>,
    constraints: Vec<Constraint>,
    touched: Vec<[bool; MAX_BOXES]>,
    dv: Vec<Vec3>,
    dw: Vec<Vec3>,
    motion: Vec<(Vec3, Vec3)>,
}

fn index_of(index: &[u32], id: u32) -> Option<usize> {
    index
        .get(id as usize)
        .filter(|&&i| i != u32::MAX)
        .map(|&i| i as usize)
}

fn reset<T: Clone>(v: &mut Vec<T>, n: usize, value: T) {
    v.clear();
    v.resize(n, value);
}

fn union_find_root(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

impl World {
    pub(super) fn new(boxes: &'static [StaticBox]) -> World {
        World {
            boxes,
            ..World::default()
        }
    }

    /// processLostTouchPairs for a removed half: the halves it touched wake.
    pub(super) fn removed(&mut self, id: u32, actors: &mut [Actor]) {
        for &(a, b) in &self.touching {
            let other = if a == id {
                b
            } else if b == id {
                a
            } else {
                continue;
            };
            if let Some(o) = actors.iter_mut().find(|o| o.id == other) {
                if o.dynamic {
                    o.rigid.wake_up();
                }
            }
        }
        self.touching.retain(|&(a, b)| a != id && b != id);
    }

    /// One simulate() of `dt` over the halves in the scene, kinematic ones always awake (a
    /// transform write is setGlobalPose with autowake).
    pub(super) fn simulate(&mut self, actors: &mut [Actor], dt: f32) {
        let n = actors.len();
        let World {
            boxes,
            touching: before,
            s,
        } = self;
        let inv_dt = 1.0 / dt;
        let inflated = |a: &Actor| a.rigid.radius + CONTACT_OFFSET;
        let active = |a: &Actor| !a.dynamic || !a.rigid.asleep;
        let ids = actors.iter().map(|a| a.id as usize + 1).max().unwrap_or(0);
        reset(&mut s.index, ids, u32::MAX);
        for (i, a) in actors.iter().enumerate() {
            s.index[a.id as usize] = i as u32;
        }
        reset(&mut s.counted, n, 0);
        // the narrow phase runs the pairs with an active half; a woken sleeper's run in the
        // second pass finds what its last one did
        s.box_contacts.clear();
        for (i, a) in actors.iter_mut().enumerate() {
            if !a.dynamic {
                continue;
            }
            for (k, b) in boxes.iter().enumerate() {
                // the broad phase's pairs (bounds inflated by the contact offset) count for the
                // sleep threshold's cluster
                let reach = b.half_extents + Vec3::splat(CONTACT_OFFSET + inflated(a));
                if (*a.p - b.center).abs().cmplt(reach).all() {
                    s.counted[i] += 1;
                }
                let contact = sphere_box(*a.p, a.rigid.radius, b);
                if !a.rigid.asleep {
                    // managerLostTouch against a static body wakes the half
                    if a.rigid.box_touch[k] && contact.is_none() {
                        a.rigid.wake_up();
                    }
                    a.rigid.box_touch[k] = contact.is_some();
                }
                if let Some(c) = contact {
                    s.box_contacts.push((i, k, c));
                }
            }
        }
        s.order.clear();
        s.order.extend(0..n);
        s.order
            .sort_by(|&i, &j| actors[i].p.x.total_cmp(&actors[j].p.x));
        s.pair_contacts.clear();
        s.touching.clear();
        reset(&mut s.kept, before.len(), false);
        for (o, &i) in s.order.iter().enumerate() {
            for &j in &s.order[o + 1..] {
                let (a, b) = (&actors[i], &actors[j]);
                let reach = inflated(a) + inflated(b);
                if b.p.x - a.p.x > reach {
                    break;
                }
                if (*a.p - *b.p).abs().cmplt(Vec3::splat(reach)).all() {
                    s.counted[i] += 1;
                    s.counted[j] += 1;
                }
                // the dynamic half is shape 0
                let (i0, i1) = match (a.dynamic, b.dynamic) {
                    (true, true) => (i.min(j), i.max(j)),
                    (true, false) => (i, j),
                    (false, true) => (j, i),
                    (false, false) => continue,
                };
                let (s0, s1) = (&actors[i0], &actors[i1]);
                let key = (s0.id.min(s1.id), s0.id.max(s1.id));
                let was = before.binary_search(&key).ok();
                let contact = sphere_sphere(*s0.p, s0.rigid.radius, *s1.p, s1.rigid.radius);
                let touch = if active(s0) || active(s1) {
                    contact.is_some()
                } else {
                    was.is_some()
                };
                if let Some(k) = was {
                    s.kept[k] = touch;
                }
                if touch {
                    s.touching.push(key);
                }
                if let Some(c) = contact {
                    s.pair_contacts.push((i0, i1, c));
                }
            }
        }
        s.pair_contacts.sort_by_key(|&(i0, i1, _)| (i0, i1));
        s.touching.sort_unstable();
        for (k, &(a, b)) in before.iter().enumerate() {
            let (Some(ia), Some(ib)) = (index_of(&s.index, a), index_of(&s.index, b)) else {
                continue;
            };
            if s.kept[k] {
                continue;
            }
            // a lost touch with one half inactive wakes both
            if active(&actors[ia]) != active(&actors[ib]) {
                for i in [ia, ib] {
                    if actors[i].dynamic {
                        actors[i].rigid.wake_up();
                    }
                }
            }
        }
        // island gen: islands of touching dynamic halves; one stays awake while a node isn't
        // ready for sleeping or an active kinematic touches it
        s.parent.clear();
        s.parent.extend(0..n);
        reset(&mut s.held, n, false);
        for &(a, b) in &s.touching {
            let (Some(ia), Some(ib)) = (index_of(&s.index, a), index_of(&s.index, b)) else {
                continue;
            };
            match (actors[ia].dynamic, actors[ib].dynamic) {
                (true, true) => {
                    let (ra, rb) = (
                        union_find_root(&mut s.parent, ia),
                        union_find_root(&mut s.parent, ib),
                    );
                    s.parent[ra] = rb;
                }
                (true, false) => s.held[ia] = true,
                (false, true) => s.held[ib] = true,
                (false, false) => {}
            }
        }
        for i in 0..n {
            let root = union_find_root(&mut s.parent, i);
            s.parent[i] = root;
        }
        reset(&mut s.island_awake, n, false);
        for (i, a) in actors.iter().enumerate() {
            if a.dynamic && (s.held[i] || (!a.rigid.asleep && a.rigid.wake_counter > 0.0)) {
                s.island_awake[s.parent[i]] = true;
            }
        }
        for (i, a) in actors.iter_mut().enumerate() {
            if !a.dynamic {
                continue;
            }
            if s.island_awake[s.parent[i]] {
                a.rigid.asleep = false;
            } else if !a.rigid.asleep {
                // every node ready for sleeping: the island deactivates
                a.rigid.asleep = true;
                *a.v = Vec3::ZERO;
                *a.w = Vec3::ZERO;
            }
        }
        std::mem::swap(before, &mut s.touching);
        let awake = |a: &Actor| a.dynamic && !a.rigid.asleep;
        // bodyCoreComputeUnconstrainedVelocity
        reset(&mut s.lin, n, Vec3::ZERO);
        reset(&mut s.ang, n, Vec3::ZERO);
        let (lin, ang) = (&mut s.lin, &mut s.ang);
        for (i, a) in actors.iter().enumerate() {
            if awake(a) {
                lin[i] = *a.v + GRAVITY * dt;
                let mut w = *a.w;
                if w.length_squared() > MAX_ANGULAR_SPEED * MAX_ANGULAR_SPEED {
                    w *= MAX_ANGULAR_SPEED / w.length();
                }
                ang[i] = w;
            }
        }
        let inv_mass = 1.0 / MASS;
        let constraints = &mut s.constraints;
        constraints.clear();
        reset(&mut s.touched, n, [false; MAX_BOXES]);
        let touched = &mut s.touched;
        for &(i, k, c) in &s.box_contacts {
            if !awake(&actors[i]) {
                continue;
            }
            touched[i][k] = true;
            let b = &boxes[k];
            let a = &mut actors[i];
            let (p, q) = (*a.p, *a.q);
            let inv_sqrt_inertia = a.rigid.inv_sqrt_inertia();
            let (lin, ang) = (lin[i], ang[i]);
            let ra = c.point - p;
            let ra_xn = ra.cross(c.normal);
            let ra_xn_scaled = ra_xn * inv_sqrt_inertia;
            let unit_response = inv_mass + ra_xn_scaled.length_squared();
            let vrel = c.normal.dot(lin) + ra_xn.dot(ang);
            let row = normal_row(
                &c,
                vrel,
                unit_response,
                b.restitution,
                inv_dt,
                ra_xn_scaled,
                Vec3::ZERO,
            );
            // getFrictionPatches / growPatches: the previous patch while it holds, else a new
            // anchor at the contact
            let kept = a.rigid.patches[k].filter(|f| {
                !f.broken
                    && (q * f.body_normal).dot(f.world_normal) > SAME_NORMAL
                    && (f.body_anchor - q.inverse() * (f.world_anchor - p))
                        .dot(f.body_normal)
                        .abs()
                        < CORRELATION_DISTANCE
            });
            let patch = kept.or_else(|| {
                (c.separation < FRICTION_OFFSET_THRESHOLD).then(|| FrictionPatch {
                    body_anchor: q.inverse() * (c.point - p),
                    world_anchor: c.point,
                    body_normal: q.inverse() * c.normal,
                    world_normal: c.normal,
                    broken: false,
                })
            });
            a.rigid.patches[k] = patch;
            let friction = patch.map(|f| {
                let tangential = lin - c.normal * c.normal.dot(lin);
                let fallback = if std::f32::consts::FRAC_1_SQRT_2 > c.normal.x.abs() {
                    Vec3::new(0.0, -c.normal.z, c.normal.y)
                } else {
                    Vec3::new(-c.normal.y, c.normal.x, 0.0)
                };
                let t0 = if tangential.length_squared() > 0.0001 {
                    tangential
                } else {
                    fallback
                }
                .normalize();
                let t1 = c.normal.cross(t0);
                let ra = q * f.body_anchor;
                let error = ra + p - f.world_anchor;
                [t0, t1].map(|t| {
                    let ra_xt = ra.cross(t);
                    let scaled = ra_xt * inv_sqrt_inertia;
                    let resp = inv_mass + scaled.length_squared();
                    FrictionRow {
                        tangent: t,
                        ra_xn: scaled,
                        vel_multiplier: if resp > 0.0 { 0.8 / resp } else { 0.0 },
                        bias: t.dot(error) * inv_dt,
                        target_vel: -(t.dot(lin) + ra_xt.dot(ang)),
                        applied: 0.0,
                    }
                })
            });
            constraints.push(Constraint {
                a: i,
                b: None,
                normal: c.normal,
                row,
                friction,
                coefficient: b.friction,
                broken: false,
                patch: Some(k),
            });
        }
        for (i, a) in actors.iter_mut().enumerate() {
            if awake(a) {
                for (k, t) in touched[i].iter().enumerate() {
                    if !t {
                        a.rigid.patches[k] = None;
                    }
                }
            }
        }
        for &(i0, i1, c) in &s.pair_contacts {
            let (a, b) = (&actors[i0], &actors[i1]);
            let b_dynamic = awake(b);
            if !awake(a) {
                continue;
            }
            let ra_xn = (c.point - *a.p).cross(c.normal);
            let ra_xn_scaled = ra_xn * a.rigid.inv_sqrt_inertia();
            let (rb_xn, rb_xn_scaled, inv_mass_b) = if b_dynamic {
                let rb_xn = (c.point - *b.p).cross(c.normal);
                (rb_xn, rb_xn * b.rigid.inv_sqrt_inertia(), inv_mass)
            } else {
                (Vec3::ZERO, Vec3::ZERO, 0.0)
            };
            let unit_response = inv_mass
                + ra_xn_scaled.length_squared()
                + inv_mass_b
                + rb_xn_scaled.length_squared();
            let vrel = c.normal.dot(lin[i0]) + ra_xn.dot(ang[i0])
                - (c.normal.dot(lin[i1]) + rb_xn.dot(ang[i1]));
            constraints.push(Constraint {
                a: i0,
                b: b_dynamic.then_some(i1),
                normal: c.normal,
                row: normal_row(
                    &c,
                    vrel,
                    unit_response,
                    HALF_RESTITUTION,
                    inv_dt,
                    ra_xn_scaled,
                    rb_xn_scaled,
                ),
                friction: None,
                coefficient: 0.0,
                broken: false,
                patch: None,
            });
        }
        // the solver's delta velocities: linear, and angular scaled by the sqrt of the inertia
        reset(&mut s.dv, n, Vec3::ZERO);
        reset(&mut s.dw, n, Vec3::ZERO);
        let (dv, dw) = (&mut s.dv, &mut s.dw);
        let solve = |cs: &mut [Constraint], dv: &mut [Vec3], dw: &mut [Vec3], friction: bool| {
            for c in cs.iter_mut() {
                let r = &mut c.row;
                let normal_vel = match c.b {
                    None => c.normal.dot(dv[c.a]) + r.ra_xn.dot(dw[c.a]),
                    Some(b) => {
                        c.normal.dot(dv[c.a]) + r.ra_xn.dot(dw[c.a])
                            - (c.normal.dot(dv[b]) + r.rb_xn.dot(dw[b]))
                    }
                };
                let delta = (r.biased_err - normal_vel * r.vel_multiplier).max(-r.applied);
                let applied = r.applied + delta;
                dv[c.a] += c.normal * (delta * inv_mass);
                dw[c.a] += r.ra_xn * delta;
                if let Some(b) = c.b {
                    dv[b] -= c.normal * (delta * inv_mass);
                    dw[b] -= r.rb_xn * delta;
                }
                r.applied = applied;
                let Some(rows) = c.friction.as_mut().filter(|_| friction) else {
                    continue;
                };
                let max_impulse = c.coefficient * applied;
                let mut broken = false;
                for f in rows.iter_mut() {
                    let vel = f.tangent.dot(dv[c.a]) + f.ra_xn.dot(dw[c.a]);
                    let total = f.applied
                        - (f.bias - f.target_vel) * f.vel_multiplier
                        - vel * f.vel_multiplier;
                    let clamp = total.abs() > max_impulse;
                    let new = if clamp {
                        total.clamp(-max_impulse, max_impulse)
                    } else {
                        total
                    };
                    broken |= clamp;
                    let delta = new - f.applied;
                    dv[c.a] += f.tangent * (delta * inv_mass);
                    dw[c.a] += f.ra_xn * delta;
                    f.applied = new;
                }
                c.broken = broken;
            }
        };
        for iteration in (1..=POSITION_ITERATIONS).rev() {
            solve(constraints, dv, dw, iteration <= FRICTION_ITERATIONS);
        }
        // concludeContact
        for c in constraints.iter_mut() {
            c.row.biased_err = c.row.unbiased_err;
            if let Some(rows) = c.friction.as_mut() {
                for f in rows.iter_mut() {
                    f.bias = 0.0;
                }
            }
        }
        s.motion.clear();
        s.motion.extend((0..n).map(|i| {
            (
                lin[i] + dv[i],
                ang[i] + dw[i] * actors[i].rigid.inv_sqrt_inertia(),
            )
        }));
        solve(constraints, dv, dw, true);
        for c in constraints.iter() {
            if let Some(k) = c.patch {
                if let Some(patch) = actors[c.a].rigid.patches[k].as_mut() {
                    patch.broken = c.broken;
                }
            }
        }
        // integrateCore, then sleepCheck on the motion velocities
        for (i, a) in actors.iter_mut().enumerate() {
            if !awake(a) {
                continue;
            }
            let (motion_lin, motion_ang) = s.motion[i];
            let q0 = *a.q;
            *a.p += motion_lin * dt;
            if motion_ang != Vec3::ZERO {
                *a.q = (Quat::from_scaled_axis(motion_ang * dt) * *a.q).normalize();
            }
            *a.v = lin[i] + dv[i];
            *a.w = ang[i] + dw[i] * a.rigid.inv_sqrt_inertia();
            a.rigid
                .update_wake_counter(q0, motion_lin, motion_ang, dt, s.counted[i]);
        }
    }
}

/// The contact's normal row: restitution above the bounce threshold, else the penetration bias.
fn normal_row(
    c: &Contact,
    vrel: f32,
    unit_response: f32,
    restitution: f32,
    inv_dt: f32,
    ra_xn: Vec3,
    rb_xn: Vec3,
) -> NormalRow {
    let vel_multiplier = if unit_response > 0.0 {
        1.0 / unit_response
    } else {
        0.0
    };
    let penetration = c.separation;
    let penetration_inv_dt = penetration * inv_dt;
    let penetration_inv_dt_pt8 = (penetration * inv_dt * 0.8).max(-MAX_DEPENETRATION_VELOCITY);
    let bounce = restitution > 0.0 && -BOUNCE_THRESHOLD > vrel && -vrel > penetration_inv_dt;
    let scaled_bias = if bounce {
        0.0
    } else {
        vel_multiplier * penetration_inv_dt_pt8
    };
    let target_velocity = if bounce { -vrel * restitution } else { 0.0 } - vrel;
    NormalRow {
        ra_xn,
        rb_xn,
        vel_multiplier,
        biased_err: target_velocity * vel_multiplier - scaled_bias,
        unbiased_err: target_velocity * vel_multiplier
            - if bounce { 0.0 } else { scaled_bias.max(0.0) },
        applied: 0.0,
    }
}
