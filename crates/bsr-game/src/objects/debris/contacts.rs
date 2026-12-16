//! PhysX 4.1 simulate() for the halves' sphere Rigidbodies: contacts, touches and islands.

use glam::{Quat, Vec3};

use super::colliders::{StaticBox, MAX_BOXES};
use super::solver::{FrictionPatch, Solver};

/// SphereCollider radius on every near debris prefab.
pub(super) const SPHERE_RADIUS: f32 = 0.08;
pub(super) const MASS: f32 = 1.0;
const CONTACT_OFFSET: f32 = 0.01;
const CONTACT_DISTANCE: f32 = 2.0 * CONTACT_OFFSET;
const SLEEP_THRESHOLD: f32 = 0.005;
/// PxSceneDesc::wakeCounterResetValue (20 steps of 0.02).
const WAKE_COUNTER_RESET: f32 = 0.4;

#[derive(Clone, Copy, Debug)]
pub(super) struct Contact {
    pub(super) point: Vec3,
    pub(super) normal: Vec3,
    pub(super) separation: f32,
}

/// pcmContactSphereBox for an axis-aligned box.
fn sphere_box(center: Vec3, radius: f32, static_box: &StaticBox) -> Option<Contact> {
    let local = center - static_box.center;
    let clamped = local.clamp(-static_box.half_extents, static_box.half_extents);
    let away = local - clamped;
    let length_sq = away.length_squared();
    let inflated = radius + CONTACT_DISTANCE;
    if length_sq >= inflated * inflated {
        return None;
    }
    if local.abs().cmple(static_box.half_extents).all() {
        let to_surface = static_box.half_extents - clamped.abs();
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
            point: static_box.center + clamped,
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

/// A half's Rigidbody state across steps: mass 1, the sphere's inertia, its friction patches per
/// box, the sleep filter.
#[derive(Clone, Debug)]
pub(super) struct RigidSphere {
    pub(super) radius: f32,
    pub(super) patches: [Option<FrictionPatch>; MAX_BOXES],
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

    pub(super) fn inv_sqrt_inertia(&self) -> f32 {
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
    pub(super) fn update_wake_counter(
        &mut self,
        rotation: Quat,
        lin: Vec3,
        ang: Vec3,
        dt: f32,
        counted: u32,
    ) {
        let mut wake_counter = self.wake_counter;
        if wake_counter < WAKE_COUNTER_RESET * 0.5 || wake_counter < dt {
            self.sleep_lin += lin;
            self.sleep_ang += rotation.inverse() * ang;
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
        wake_counter = (wake_counter - dt).max(0.0);
        self.wake_counter = wake_counter;
        if wake_counter == 0.0 {
            self.reset_sleep_filter();
        }
    }
}

/// A half in one simulate(): its pose, and a dynamic's velocities (rad/s, world), in and out.
pub(super) struct Actor<'a> {
    pub(super) id: u32,
    /// Off in the simple phase: a kinematic body its transform moves (no contact velocity).
    pub(super) dynamic: bool,
    pub(super) position: &'a mut Vec3,
    pub(super) rotation: &'a mut Quat,
    pub(super) velocity: &'a mut Vec3,
    pub(super) angular_velocity: &'a mut Vec3,
    pub(super) rigid: &'a mut RigidSphere,
}

impl Actor<'_> {
    fn inflated_radius(&self) -> f32 {
        self.rigid.radius + CONTACT_OFFSET
    }

    fn active(&self) -> bool {
        !self.dynamic || !self.rigid.asleep
    }

    pub(super) fn awake(&self) -> bool {
        self.dynamic && !self.rigid.asleep
    }
}

/// The scene's static colliders, the previous step's touching pairs of halves (ids, sorted) and
/// the step's buffers.
#[derive(Default)]
pub(super) struct World {
    boxes: &'static [StaticBox],
    touching: Vec<(u32, u32)>,
    scratch: Scratch,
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
    solver: Solver,
}

fn index_of(index: &[u32], id: u32) -> Option<usize> {
    index
        .get(id as usize)
        .filter(|&&i| i != u32::MAX)
        .map(|&i| i as usize)
}

pub(super) fn reset<T: Clone>(buffer: &mut Vec<T>, len: usize, value: T) {
    buffer.clear();
    buffer.resize(len, value);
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
            if let Some(actor) = actors.iter_mut().find(|actor| actor.id == other) {
                if actor.dynamic {
                    actor.rigid.wake_up();
                }
            }
        }
        self.touching.retain(|&(a, b)| a != id && b != id);
    }

    /// One simulate() of `dt`; kinematic halves are always awake (setGlobalPose with autowake).
    pub(super) fn simulate(&mut self, actors: &mut [Actor], dt: f32) {
        let World {
            boxes,
            touching,
            scratch,
        } = self;
        let boxes: &[StaticBox] = boxes;
        let inv_dt = 1.0 / dt;
        scratch.index_actors(actors);
        scratch.collide_boxes(actors, boxes);
        scratch.collide_pairs(actors, touching);
        scratch.wake_lost_touches(actors, touching);
        scratch.update_islands(actors);
        std::mem::swap(touching, &mut scratch.touching);
        let solver = &mut scratch.solver;
        solver.unconstrained_velocities(actors, dt);
        solver.box_constraints(actors, boxes, &scratch.box_contacts, inv_dt);
        solver.pair_constraints(actors, &scratch.pair_contacts, inv_dt);
        solver.solve(actors);
        solver.integrate(actors, dt, &scratch.counted);
    }
}

impl Scratch {
    fn index_actors(&mut self, actors: &[Actor]) {
        let ids = actors.iter().map(|a| a.id as usize + 1).max().unwrap_or(0);
        reset(&mut self.index, ids, u32::MAX);
        for (i, actor) in actors.iter().enumerate() {
            self.index[actor.id as usize] = i as u32;
        }
        reset(&mut self.counted, actors.len(), 0);
    }

    /// The narrow phase against the static boxes, for the dynamic halves.
    fn collide_boxes(&mut self, actors: &mut [Actor], boxes: &[StaticBox]) {
        self.box_contacts.clear();
        for (i, actor) in actors.iter_mut().enumerate() {
            if !actor.dynamic {
                continue;
            }
            for (k, static_box) in boxes.iter().enumerate() {
                // the broad phase's pairs (bounds inflated by the contact offset) count for the
                // sleep threshold's cluster
                let reach =
                    static_box.half_extents + Vec3::splat(CONTACT_OFFSET + actor.inflated_radius());
                if (*actor.position - static_box.center)
                    .abs()
                    .cmplt(reach)
                    .all()
                {
                    self.counted[i] += 1;
                }
                let contact = sphere_box(*actor.position, actor.rigid.radius, static_box);
                if !actor.rigid.asleep {
                    // managerLostTouch against a static body wakes the half
                    if actor.rigid.box_touch[k] && contact.is_none() {
                        actor.rigid.wake_up();
                    }
                    actor.rigid.box_touch[k] = contact.is_some();
                }
                if let Some(contact) = contact {
                    self.box_contacts.push((i, k, contact));
                }
            }
        }
    }

    /// The sweep over the halves by x; a pair with no active half keeps its last touch (a woken
    /// sleeper's run in the second pass finds what its last one did).
    fn collide_pairs(&mut self, actors: &[Actor], before: &[(u32, u32)]) {
        self.order.clear();
        self.order.extend(0..actors.len());
        self.order
            .sort_by(|&i, &j| actors[i].position.x.total_cmp(&actors[j].position.x));
        self.pair_contacts.clear();
        self.touching.clear();
        reset(&mut self.kept, before.len(), false);
        for (o, &i) in self.order.iter().enumerate() {
            for &j in &self.order[o + 1..] {
                let (left, right) = (&actors[i], &actors[j]);
                let reach = left.inflated_radius() + right.inflated_radius();
                if right.position.x - left.position.x > reach {
                    break;
                }
                if (*left.position - *right.position)
                    .abs()
                    .cmplt(Vec3::splat(reach))
                    .all()
                {
                    self.counted[i] += 1;
                    self.counted[j] += 1;
                }
                // the dynamic half is shape 0
                let (i0, i1) = match (left.dynamic, right.dynamic) {
                    (true, true) => (i.min(j), i.max(j)),
                    (true, false) => (i, j),
                    (false, true) => (j, i),
                    (false, false) => continue,
                };
                let (shape0, shape1) = (&actors[i0], &actors[i1]);
                let key = (shape0.id.min(shape1.id), shape0.id.max(shape1.id));
                let was = before.binary_search(&key).ok();
                let contact = sphere_sphere(
                    *shape0.position,
                    shape0.rigid.radius,
                    *shape1.position,
                    shape1.rigid.radius,
                );
                let touch = if shape0.active() || shape1.active() {
                    contact.is_some()
                } else {
                    was.is_some()
                };
                if let Some(k) = was {
                    self.kept[k] = touch;
                }
                if touch {
                    self.touching.push(key);
                }
                if let Some(contact) = contact {
                    self.pair_contacts.push((i0, i1, contact));
                }
            }
        }
        self.pair_contacts.sort_by_key(|&(i0, i1, _)| (i0, i1));
        self.touching.sort_unstable();
    }

    /// A lost touch with one half inactive wakes both.
    fn wake_lost_touches(&self, actors: &mut [Actor], before: &[(u32, u32)]) {
        for (k, &(a, b)) in before.iter().enumerate() {
            let (Some(ia), Some(ib)) = (index_of(&self.index, a), index_of(&self.index, b)) else {
                continue;
            };
            if self.kept[k] {
                continue;
            }
            if actors[ia].active() != actors[ib].active() {
                for i in [ia, ib] {
                    if actors[i].dynamic {
                        actors[i].rigid.wake_up();
                    }
                }
            }
        }
    }

    /// Island gen: an island of touching dynamic halves stays awake while a node isn't ready for
    /// sleeping or an active kinematic touches it.
    fn update_islands(&mut self, actors: &mut [Actor]) {
        let n = actors.len();
        self.parent.clear();
        self.parent.extend(0..n);
        reset(&mut self.held, n, false);
        for &(a, b) in &self.touching {
            let (Some(ia), Some(ib)) = (index_of(&self.index, a), index_of(&self.index, b)) else {
                continue;
            };
            match (actors[ia].dynamic, actors[ib].dynamic) {
                (true, true) => {
                    let (ra, rb) = (
                        union_find_root(&mut self.parent, ia),
                        union_find_root(&mut self.parent, ib),
                    );
                    self.parent[ra] = rb;
                }
                (true, false) => self.held[ia] = true,
                (false, true) => self.held[ib] = true,
                (false, false) => {}
            }
        }
        for i in 0..n {
            let root = union_find_root(&mut self.parent, i);
            self.parent[i] = root;
        }
        reset(&mut self.island_awake, n, false);
        for (i, actor) in actors.iter().enumerate() {
            if actor.dynamic
                && (self.held[i] || (!actor.rigid.asleep && actor.rigid.wake_counter > 0.0))
            {
                self.island_awake[self.parent[i]] = true;
            }
        }
        for (i, actor) in actors.iter_mut().enumerate() {
            if !actor.dynamic {
                continue;
            }
            if self.island_awake[self.parent[i]] {
                actor.rigid.asleep = false;
            } else if !actor.rigid.asleep {
                // every node ready for sleeping: the island deactivates
                actor.rigid.asleep = true;
                *actor.velocity = Vec3::ZERO;
                *actor.angular_velocity = Vec3::ZERO;
            }
        }
    }
}
