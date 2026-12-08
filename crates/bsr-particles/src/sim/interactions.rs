use super::particle_init::ParticleInit;
use super::stepped_path::StepTable;
use super::{Sim, SystemFrame};
use crate::collide::{self, CollisionParams, CollisionWorld, Plane, Sweep};
use crate::field::ActingField;
use crate::rng::{channel, hash_random};
use crate::vecmath::Vector3;
use std::rc::Rc;

impl Sim {
    /// A field that only moves keeps the step tables; a changed set restarts them.
    pub fn set_fields(&mut self, fields: Vec<ActingField>, ids: Vec<u64>) {
        if ids != self.field_ids {
            self.field_epoch += 1;
            self.field_ids = ids;
        }
        self.fields = fields;
    }

    pub fn has_fields(&self) -> bool {
        !self.fields.is_empty()
    }

    pub fn set_collision_world(&mut self, world: Option<Rc<CollisionWorld>>) {
        if !self.collision.as_ref().is_some_and(|c| c.world) {
            return;
        }
        let ids = world.as_ref().map(|w| w.ids.clone()).unwrap_or_default();
        if ids != self.collider_ids {
            self.collider_epoch += 1;
            self.collider_ids = ids;
        }
        self.collision_world = world.filter(|w| !w.is_empty());
    }

    pub fn set_planes(&mut self, planes: Vec<Plane>, ids: Vec<u64>) {
        if self.collision.as_ref().is_none_or(|c| c.world) {
            return;
        }
        if ids != self.collider_ids {
            self.collider_epoch += 1;
            self.collider_ids = ids;
        }
        self.planes = planes;
    }

    pub fn set_collision_frame(&mut self, frame: SystemFrame) {
        self.collision_frame = frame;
    }

    pub fn collides(&self) -> bool {
        self.collision.as_ref().is_some_and(|c| {
            c.mode == 0
                && if c.world {
                    self.collision_world.is_some()
                } else {
                    !self.planes.is_empty()
                }
        })
    }

    pub fn kill_age(&mut self, k: u64, birth: f64, age: f64, life: f64) -> f64 {
        if !self.collides() {
            return f64::INFINITY;
        }
        let frame = self.collision_frame;
        let (ei, ..) = self.path(k, birth, age.clamp(0.0, life.max(0.0)), life, &frame);
        self.entries[ei]
            .orbit_table
            .kill_age
            .unwrap_or(f64::INFINITY)
    }

    pub fn collision_hits(
        &mut self,
        k: u64,
        birth: f64,
        age: f64,
        life: f64,
        out: &mut Vec<(f64, Vector3, Vector3)>,
    ) {
        if !self.collides() {
            return;
        }
        let frame = self.collision_frame;
        let (ei, ..) = self.path(k, birth, age.clamp(0.0, life.max(0.0)), life, &frame);
        out.extend(
            self.entries[ei]
                .orbit_table
                .hits
                .iter()
                .filter(|h| h.0 <= age + 1e-9)
                .copied(),
        );
    }

    /// CollisionModule::Update after the position step; age % + loss x 100 past 100 kills.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn collide_step(
        &self,
        collision: &CollisionParams,
        particle: &ParticleInit,
        table: &mut StepTable,
        s0: &Vector3,
        s1: &Vector3,
        h: f64,
        age1: f64,
        life: f64,
        smv: f64,
        r_up: f64,
        frame: &SystemFrame,
    ) -> Option<(Vector3, Vector3)> {
        let x1 = if life > 0.0 {
            (age1 / life).min(1.0)
        } else {
            0.0
        };
        let vt = [
            (s1[0] - s0[0]) / h,
            (s1[1] - s0[1]) / h,
            (s1[2] - s0[2]) / h,
        ];
        let (hp, n) = if collision.world {
            let collision_world = self.collision_world.as_ref()?;
            let (a, b) = (frame.point_to_world(s0), frame.point_to_world(s1));
            let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            if table.clearance > l + r_up.max(1e-6) {
                table.clearance -= l;
                return None;
            }
            // the radius is not scaled into the world (a Local-space ray's ends are)
            let radius = self
                .size_at(particle, x1)
                .iter()
                .fold(0.0f64, |m, s| m.max(s.abs()))
                * collision.radius_scale;
            let skin = collide::SKIN * radius;
            let s = (radius - skin).max(1e-6);
            let reach = l + skin + s;
            let cl = collision_world.clearance(&a, collision.mask);
            if cl > reach {
                table.clearance = cl - l;
                return None;
            }
            table.clearance = 0.0;
            if !(l > 1e-6) {
                return None;
            }
            let dir = [d[0] / l, d[1] / l, d[2] / l];
            match collision_world.sweep(&a, &dir, l + skin, s, collision.mask) {
                Sweep::Hit {
                    distance: th,
                    normal,
                } => {
                    let hw = [
                        a[0] + dir[0] * (th - skin),
                        a[1] + dir[1] * (th - skin),
                        a[2] + dir[2] * (th - skin),
                    ];
                    (frame.point_to_frame(&hw), frame.normal_to_frame(&normal))
                }
                // PhysX's MTD; the normal is stored negated
                Sweep::Overlap { depth, normal } => {
                    let k = skin + depth;
                    let hw = [
                        a[0] + normal[0] * k,
                        a[1] + normal[1] * k,
                        a[2] + normal[2] * k,
                    ];
                    let n = frame.normal_to_frame(&normal);
                    (frame.point_to_frame(&hw), [-n[0], -n[1], -n[2]])
                }
                Sweep::Miss => return None,
            }
        } else {
            let radius = self
                .size_at(particle, x1)
                .iter()
                .fold(0.0f64, |m, s| m.max(s.abs()))
                * collision.radius_scale;
            collide::plane_hit(&self.planes, s1, &vt, radius)?
        };
        let hits = table.hits.len() as u64 + table.kill_age.is_some() as u64;
        let u = [0, 1, 2].map(|i| {
            hash_random(
                self.seed,
                particle.index ^ (hits << 40),
                channel::COLLISION + i,
            )
        });
        let (dampen, bounce, loss) = collision.factors(u);
        let pct = if life > 0.0 {
            100.0 * age1 / life
        } else {
            100.0
        };
        let sp2 = vt[0] * vt[0] + vt[1] * vt[1] + vt[2] * vt[2];
        let kill = pct + loss * 100.0 > 100.0
            || sp2 < collision.min_kill * collision.min_kill
            || sp2 > collision.max_kill * collision.max_kill;
        let (np, nv) = collide::respond(s1, &vt, &hp, &n, dampen, bounce);
        let k = if smv != 0.0 { 1.0 / smv } else { 0.0 };
        let du = [
            (nv[0] - vt[0]) * k,
            (nv[1] - vt[1]) * k,
            (nv[2] - vt[2]) * k,
        ];
        if pct <= 100.0 {
            table.hits.push((age1, np, nv));
        }
        if kill {
            table.kill_age = Some(age1);
        }
        table.clearance = 0.0;
        Some((np, du))
    }

    /// World space normalizes the directions in the world, Local in its frame.
    pub(super) fn field_velocity_change(
        &self,
        particle: &ParticleInit,
        p: &Vector3,
        x: f64,
        h: f64,
        frame: &SystemFrame,
    ) -> Vector3 {
        let mut dv = [0.0; 3];
        let Some(externals) = &self.externals else {
            return dv;
        };
        let mult = externals.multiplier_at(x, particle.random_seed);
        if !(mult != 0.0) {
            return dv;
        }
        let pw = frame.point_to_world(p);
        for field in &self.fields {
            let pf = field.inv.point(&pw);
            let Some((q, d, tn)) = field.params.inside(&pf) else {
                continue;
            };
            let qw = field.world.vector(&q);
            let mut dir = if self.simulation_space == 1 {
                qw
            } else {
                frame.vector_to_frame(&qw)
            };
            let l2 = dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2];
            if !(l2 > 1e-30) {
                continue;
            }
            let inv = 1.0 / l2.sqrt();
            for a in dir.iter_mut() {
                *a *= inv;
            }
            if self.simulation_space == 1 {
                dir = frame.vector_to_frame(&dir);
            }
            let k = field.params.gravity_at(d, tn, particle.random_seed) * mult * h;
            for a in 0..3 {
                dv[a] += k * dir[a];
            }
        }
        dv
    }
}
