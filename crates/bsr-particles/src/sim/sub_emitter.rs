use super::{Alive, Sim, SubEmitterLink, WINDOW_LIMIT};
use crate::rng::{channel, hash_random};
use serde_json::Value;

impl Sim {
    pub fn attach_to_parent(&mut self, entry: &Value) {
        self.sub_emitter = Some(SubEmitterLink {
            kind: entry["type"].as_i64().unwrap_or(0),
            probability: entry["emitProbability"].as_f64().unwrap_or(1.0),
        });
    }

    /// A child with its EmissionModule disabled still gets one particle per parent birth.
    pub fn alive_sub(&self, tau: f64, parent_born: &[(u64, f64, f64, f64)], out: &mut Vec<Alive>) {
        let Some(link) = &self.sub_emitter else {
            return;
        };
        if link.kind == 2 && self.death_sub_emitters {
            self.alive_death(tau, parent_born, out);
            return;
        }
        if link.kind != 0 || (!self.emits && !self.emission_disabled) {
            return;
        }
        let life_max = self.life_max;
        for &(pk, p_birth, p_life, p_death) in parent_born {
            if link.probability < 1.0
                && hash_random(self.seed, pk, channel::SUB) >= link.probability
            {
                continue;
            }
            if self.emission_disabled {
                let k = pk * 4096;
                let life = self.lifetime_of(k, 0.0, None);
                let age = tau - p_birth;
                if age < life {
                    out.push(Alive {
                        index: k,
                        birth: p_birth,
                        age,
                        life,
                        parent: Some((pk, p_birth, p_life)),
                    });
                }
                continue;
            }
            let seg = (p_birth, p_birth + p_death, pk * 4096);
            if self.births_bound(seg, tau - life_max - 1e-6, tau, u64::MAX) > WINDOW_LIMIT {
                continue;
            }
            self.births(seg, tau - life_max - 1e-6, tau, u64::MAX, |k, birth| {
                let life = self.lifetime_of(k, birth - p_birth, None);
                let age = tau - birth;
                if age < life {
                    out.push(Alive {
                        index: k,
                        birth,
                        age,
                        life,
                        parent: Some((pk, p_birth, p_life)),
                    });
                }
            });
        }
    }

    /// A triggered sub-emitter emits its bursts, not its rate.
    pub fn alive_death(
        &self,
        tau: f64,
        parent_born: &[(u64, f64, f64, f64)],
        out: &mut Vec<Alive>,
    ) {
        let per_death: u64 = if self.emission_disabled {
            1
        } else {
            self.bursts.iter().map(|e| e.count).sum()
        };
        if self.sub_emitter.is_none()
            || per_death == 0
            || per_death as f64 * parent_born.len() as f64 > WINDOW_LIMIT
        {
            return;
        }
        for &(pk, p_birth, p_life, p_death) in parent_born {
            self.emit_triggered(tau, pk, p_birth, p_life, p_birth + p_death, pk * 4096, out);
        }
    }

    pub fn alive_collision(&self, tau: f64, hits: &[(u64, f64, f64, f64)], out: &mut Vec<Alive>) {
        let per_hit: u64 = if self.emission_disabled {
            1
        } else {
            self.bursts.iter().map(|e| e.count).sum()
        };
        if self.sub_emitter_kind() != Some(1)
            || per_hit == 0
            || per_hit as f64 * hits.len() as f64 > WINDOW_LIMIT
        {
            return;
        }
        let mut n = 0u64;
        for (i, &(pk, p_birth, p_life, age)) in hits.iter().enumerate() {
            n = if i > 0 && hits[i - 1].0 == pk && hits[i - 1].1 == p_birth {
                n + 1
            } else {
                0
            };
            if n < 16 {
                self.emit_triggered(
                    tau,
                    pk,
                    p_birth,
                    p_life,
                    p_birth + age,
                    pk * 4096 + 256 * n,
                    out,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn emit_triggered(
        &self,
        tau: f64,
        pk: u64,
        p_birth: f64,
        p_life: f64,
        at: f64,
        k0: u64,
        out: &mut Vec<Alive>,
    ) {
        let Some(link) = &self.sub_emitter else {
            return;
        };
        if at > tau || tau - at >= self.life_max + 1e-6 {
            return;
        }
        if link.probability < 1.0 && hash_random(self.seed, pk, channel::SUB) >= link.probability {
            return;
        }
        let mut q = 0u64;
        let emit = |k: u64, out: &mut Vec<Alive>| {
            let life = self.lifetime_of(k, 0.0, None);
            let age = tau - at;
            if age < life {
                out.push(Alive {
                    index: k,
                    birth: at,
                    age,
                    life,
                    parent: Some((pk, p_birth, p_life)),
                });
            }
        };
        if self.emission_disabled {
            emit(k0, out);
            return;
        }
        for e in &self.bursts {
            for _ in 0..e.count {
                let k = k0 + q;
                q += 1;
                if e.probability < 1.0 && hash_random(self.seed, k, channel::BURST) >= e.probability
                {
                    continue;
                }
                emit(k, out);
            }
        }
    }

    pub fn born_since(&mut self, from: f64, to: f64, out: &mut Vec<(u64, f64, f64, f64)>) {
        let first = out.len();
        if self.cap_binds {
            self.ensure_schedule(to);
            let schedule = self.schedule.as_ref().unwrap();
            for i in 0..schedule.births.len() {
                if schedule.births[i] > to {
                    break;
                }
                if schedule.births[i] >= from {
                    out.push((
                        schedule.indices[i],
                        schedule.births[i],
                        schedule.lifetimes[i] as f64,
                        schedule.lifetimes[i] as f64,
                    ));
                }
            }
        } else {
            let segments = self.segments();
            let n: f64 = segments
                .iter()
                .map(|&schedule| self.births_bound(schedule, from, to, u64::MAX))
                .sum();
            if n > WINDOW_LIMIT {
                self.mark_over_limit("sub-emitter parent window", n, WINDOW_LIMIT);
                return;
            }
            for seg in segments {
                self.births(seg, from, to, u64::MAX, |k, birth| {
                    if self.prewarm_dropped(k) {
                        return;
                    }
                    let life = self.lifetime_of(k, birth, None);
                    out.push((k, birth, life, life))
                });
            }
            for (k, birth) in self.prewarm_phantoms(from, to) {
                let life = self.lifetime_of(k, birth, None);
                out.push((k, birth, life, life));
            }
        }
        if self.collides() {
            for born in out[first..].iter_mut() {
                let (k, birth, life, _) = *born;
                born.3 = life.min(self.kill_age(k, birth, (to - birth).min(life), life));
            }
        }
    }
}
