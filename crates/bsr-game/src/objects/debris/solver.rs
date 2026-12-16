//! PhysX 4.1's PGS solver with patch friction and the integration for the debris halves.

use glam::{Quat, Vec3};

use super::colliders::{StaticBox, MAX_BOXES};
use super::contacts::{reset, Actor, Contact, MASS};
use super::GRAVITY;

const INV_MASS: f32 = 1.0 / MASS;
const BOUNCE_THRESHOLD: f32 = 2.0;
const MAX_DEPENETRATION_VELOCITY: f32 = 10.0;
const MAX_ANGULAR_SPEED: f32 = 7.0;
const POSITION_ITERATIONS: u32 = 6;
const FRICTION_ITERATIONS: u32 = 3;
const FRICTION_OFFSET_THRESHOLD: f32 = 0.04;
const CORRELATION_DISTANCE: f32 = 0.025;
const SAME_NORMAL: f32 = 0.999;
/// NoteDebris against NoteDebris: friction 0, bounciness 0.5, combine Average.
const HALF_RESTITUTION: f32 = 0.5;

/// A friction patch kept from the previous step: its anchor in the half's frame and in the
/// world's, the contact normal in both.
#[derive(Clone, Copy, Debug)]
pub(super) struct FrictionPatch {
    body_anchor: Vec3,
    world_anchor: Vec3,
    body_normal: Vec3,
    world_normal: Vec3,
    broken: bool,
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
    actor: usize,
    /// The other dynamic actor (the opposite impulse); None: a static box or a kinematic half.
    other: Option<usize>,
    normal: Vec3,
    row: NormalRow,
    friction: Option<[FrictionRow; 2]>,
    coefficient: f32,
    broken: bool,
    /// The friction patch's box
    patch: Option<usize>,
}

/// One step's velocities, constraints and the solver's delta velocities (linear, and angular
/// scaled by the sqrt of the inertia).
#[derive(Default)]
pub(super) struct Solver {
    lin: Vec<Vec3>,
    ang: Vec<Vec3>,
    constraints: Vec<Constraint>,
    touched: Vec<[bool; MAX_BOXES]>,
    dv: Vec<Vec3>,
    dw: Vec<Vec3>,
    motion: Vec<(Vec3, Vec3)>,
}

impl Solver {
    /// bodyCoreComputeUnconstrainedVelocity
    pub(super) fn unconstrained_velocities(&mut self, actors: &[Actor], dt: f32) {
        let n = actors.len();
        reset(&mut self.lin, n, Vec3::ZERO);
        reset(&mut self.ang, n, Vec3::ZERO);
        for (i, actor) in actors.iter().enumerate() {
            if actor.awake() {
                self.lin[i] = *actor.velocity + GRAVITY * dt;
                let mut angular = *actor.angular_velocity;
                if angular.length_squared() > MAX_ANGULAR_SPEED * MAX_ANGULAR_SPEED {
                    angular *= MAX_ANGULAR_SPEED / angular.length();
                }
                self.ang[i] = angular;
            }
        }
    }

    pub(super) fn box_constraints(
        &mut self,
        actors: &mut [Actor],
        boxes: &[StaticBox],
        contacts: &[(usize, usize, Contact)],
        inv_dt: f32,
    ) {
        self.constraints.clear();
        reset(&mut self.touched, actors.len(), [false; MAX_BOXES]);
        for &(i, k, contact) in contacts {
            if !actors[i].awake() {
                continue;
            }
            self.touched[i][k] = true;
            let static_box = &boxes[k];
            let actor = &mut actors[i];
            let (position, rotation) = (*actor.position, *actor.rotation);
            let inv_sqrt_inertia = actor.rigid.inv_sqrt_inertia();
            let (lin, ang) = (self.lin[i], self.ang[i]);
            let ra = contact.point - position;
            let ra_xn = ra.cross(contact.normal);
            let ra_xn_scaled = ra_xn * inv_sqrt_inertia;
            let unit_response = INV_MASS + ra_xn_scaled.length_squared();
            let vrel = contact.normal.dot(lin) + ra_xn.dot(ang);
            let row = normal_row(
                &contact,
                vrel,
                unit_response,
                static_box.restitution,
                inv_dt,
                ra_xn_scaled,
                Vec3::ZERO,
            );
            // getFrictionPatches / growPatches: the previous patch while it holds, else a new
            // anchor at the contact
            let kept = actor.rigid.patches[k].filter(|patch| {
                !patch.broken
                    && (rotation * patch.body_normal).dot(patch.world_normal) > SAME_NORMAL
                    && (patch.body_anchor - rotation.inverse() * (patch.world_anchor - position))
                        .dot(patch.body_normal)
                        .abs()
                        < CORRELATION_DISTANCE
            });
            let patch = kept.or_else(|| {
                (contact.separation < FRICTION_OFFSET_THRESHOLD).then(|| FrictionPatch {
                    body_anchor: rotation.inverse() * (contact.point - position),
                    world_anchor: contact.point,
                    body_normal: rotation.inverse() * contact.normal,
                    world_normal: contact.normal,
                    broken: false,
                })
            });
            actor.rigid.patches[k] = patch;
            let friction = patch.map(|patch| {
                let tangential = lin - contact.normal * contact.normal.dot(lin);
                let fallback = if std::f32::consts::FRAC_1_SQRT_2 > contact.normal.x.abs() {
                    Vec3::new(0.0, -contact.normal.z, contact.normal.y)
                } else {
                    Vec3::new(-contact.normal.y, contact.normal.x, 0.0)
                };
                let t0 = if tangential.length_squared() > 0.0001 {
                    tangential
                } else {
                    fallback
                }
                .normalize();
                let t1 = contact.normal.cross(t0);
                let ra = rotation * patch.body_anchor;
                let error = ra + position - patch.world_anchor;
                [t0, t1].map(|tangent| {
                    let ra_xt = ra.cross(tangent);
                    let scaled = ra_xt * inv_sqrt_inertia;
                    let response = INV_MASS + scaled.length_squared();
                    FrictionRow {
                        tangent,
                        ra_xn: scaled,
                        vel_multiplier: if response > 0.0 { 0.8 / response } else { 0.0 },
                        bias: tangent.dot(error) * inv_dt,
                        target_vel: -(tangent.dot(lin) + ra_xt.dot(ang)),
                        applied: 0.0,
                    }
                })
            });
            self.constraints.push(Constraint {
                actor: i,
                other: None,
                normal: contact.normal,
                row,
                friction,
                coefficient: static_box.friction,
                broken: false,
                patch: Some(k),
            });
        }
        for (i, actor) in actors.iter_mut().enumerate() {
            if actor.awake() {
                for (k, touched) in self.touched[i].iter().enumerate() {
                    if !touched {
                        actor.rigid.patches[k] = None;
                    }
                }
            }
        }
    }

    pub(super) fn pair_constraints(
        &mut self,
        actors: &[Actor],
        contacts: &[(usize, usize, Contact)],
        inv_dt: f32,
    ) {
        for &(i0, i1, contact) in contacts {
            let (a, b) = (&actors[i0], &actors[i1]);
            let b_dynamic = b.awake();
            if !a.awake() {
                continue;
            }
            let ra_xn = (contact.point - *a.position).cross(contact.normal);
            let ra_xn_scaled = ra_xn * a.rigid.inv_sqrt_inertia();
            let (rb_xn, rb_xn_scaled, inv_mass_b) = if b_dynamic {
                let rb_xn = (contact.point - *b.position).cross(contact.normal);
                (rb_xn, rb_xn * b.rigid.inv_sqrt_inertia(), INV_MASS)
            } else {
                (Vec3::ZERO, Vec3::ZERO, 0.0)
            };
            let unit_response = INV_MASS
                + ra_xn_scaled.length_squared()
                + inv_mass_b
                + rb_xn_scaled.length_squared();
            let vrel = contact.normal.dot(self.lin[i0]) + ra_xn.dot(self.ang[i0])
                - (contact.normal.dot(self.lin[i1]) + rb_xn.dot(self.ang[i1]));
            self.constraints.push(Constraint {
                actor: i0,
                other: b_dynamic.then_some(i1),
                normal: contact.normal,
                row: normal_row(
                    &contact,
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
    }

    /// The position iterations (friction in the last ones), concludeContact, the velocity one.
    pub(super) fn solve(&mut self, actors: &mut [Actor]) {
        let n = actors.len();
        reset(&mut self.dv, n, Vec3::ZERO);
        reset(&mut self.dw, n, Vec3::ZERO);
        for iteration in (1..=POSITION_ITERATIONS).rev() {
            solve_iteration(
                &mut self.constraints,
                &mut self.dv,
                &mut self.dw,
                iteration <= FRICTION_ITERATIONS,
            );
        }
        for constraint in self.constraints.iter_mut() {
            constraint.row.biased_err = constraint.row.unbiased_err;
            if let Some(rows) = constraint.friction.as_mut() {
                for row in rows.iter_mut() {
                    row.bias = 0.0;
                }
            }
        }
        self.motion.clear();
        self.motion.extend((0..n).map(|i| {
            (
                self.lin[i] + self.dv[i],
                self.ang[i] + self.dw[i] * actors[i].rigid.inv_sqrt_inertia(),
            )
        }));
        solve_iteration(&mut self.constraints, &mut self.dv, &mut self.dw, true);
        for constraint in &self.constraints {
            if let Some(k) = constraint.patch {
                if let Some(patch) = actors[constraint.actor].rigid.patches[k].as_mut() {
                    patch.broken = constraint.broken;
                }
            }
        }
    }

    /// integrateCore, then sleepCheck on the motion velocities.
    pub(super) fn integrate(&self, actors: &mut [Actor], dt: f32, counted: &[u32]) {
        for (i, actor) in actors.iter_mut().enumerate() {
            if !actor.awake() {
                continue;
            }
            let (motion_lin, motion_ang) = self.motion[i];
            let rotation = *actor.rotation;
            *actor.position += motion_lin * dt;
            if motion_ang != Vec3::ZERO {
                *actor.rotation =
                    (Quat::from_scaled_axis(motion_ang * dt) * *actor.rotation).normalize();
            }
            *actor.velocity = self.lin[i] + self.dv[i];
            *actor.angular_velocity = self.ang[i] + self.dw[i] * actor.rigid.inv_sqrt_inertia();
            actor
                .rigid
                .update_wake_counter(rotation, motion_lin, motion_ang, dt, counted[i]);
        }
    }
}

fn solve_iteration(
    constraints: &mut [Constraint],
    dv: &mut [Vec3],
    dw: &mut [Vec3],
    friction: bool,
) {
    for constraint in constraints.iter_mut() {
        let row = &mut constraint.row;
        let a = constraint.actor;
        let normal_vel = match constraint.other {
            None => constraint.normal.dot(dv[a]) + row.ra_xn.dot(dw[a]),
            Some(b) => {
                constraint.normal.dot(dv[a]) + row.ra_xn.dot(dw[a])
                    - (constraint.normal.dot(dv[b]) + row.rb_xn.dot(dw[b]))
            }
        };
        let delta = (row.biased_err - normal_vel * row.vel_multiplier).max(-row.applied);
        let applied = row.applied + delta;
        dv[a] += constraint.normal * (delta * INV_MASS);
        dw[a] += row.ra_xn * delta;
        if let Some(b) = constraint.other {
            dv[b] -= constraint.normal * (delta * INV_MASS);
            dw[b] -= row.rb_xn * delta;
        }
        row.applied = applied;
        let Some(rows) = constraint.friction.as_mut().filter(|_| friction) else {
            continue;
        };
        let max_impulse = constraint.coefficient * applied;
        let mut broken = false;
        for row in rows.iter_mut() {
            let vel = row.tangent.dot(dv[a]) + row.ra_xn.dot(dw[a]);
            let total = row.applied
                - (row.bias - row.target_vel) * row.vel_multiplier
                - vel * row.vel_multiplier;
            let clamp = total.abs() > max_impulse;
            let new = if clamp {
                total.clamp(-max_impulse, max_impulse)
            } else {
                total
            };
            broken |= clamp;
            let delta = new - row.applied;
            dv[a] += row.tangent * (delta * INV_MASS);
            dw[a] += row.ra_xn * delta;
            row.applied = new;
        }
        constraint.broken = broken;
    }
}

/// The contact's normal row: restitution above the bounce threshold, else the penetration bias.
fn normal_row(
    contact: &Contact,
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
    let penetration = contact.separation;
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
