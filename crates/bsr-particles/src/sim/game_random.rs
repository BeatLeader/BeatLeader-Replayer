use super::{Sim, BURST_INDEX_BASE, PREWARM_FIXED_DT};
use crate::curve::{curve_at, f32_round};

pub(super) const PREWARM_PHANTOM_BASE: u64 = 1 << 40;

/// GenerateProcedural counts down only on live groups, so a step's last live one writes past its count.
#[derive(Clone, Copy, Debug)]
pub(super) struct PrewarmPhantom {
    pub(super) birth: f64,
    pub(super) lane: u32,
    pub(super) draw_base: i64,
    pub(super) shape_lane: u32,
    pub(super) shape_block: i64,
}

#[derive(Clone, Debug, Default)]
pub struct PrewarmPlan {
    pub count: usize,
    pub(super) indices: Vec<u64>,
    pub(super) lane: Vec<u32>,
    pub(super) draw_base: Vec<i64>,
    pub procedural: bool,
    pub(super) shape_lane: Vec<u32>,
    pub(super) shape_block: Vec<i64>,
    pub(super) index_end: u64,
    pub(super) draws_end: i64,
    pub(super) shape_end: i64,
    pub(super) phantoms: Vec<PrewarmPhantom>,
}

impl PrewarmPlan {
    fn sort_by_index(&mut self) {
        let mut order: Vec<usize> = (0..self.indices.len()).collect();
        order.sort_by_key(|&p| self.indices[p]);
        self.indices = order.iter().map(|&p| self.indices[p]).collect();
        self.lane = order.iter().map(|&p| self.lane[p]).collect();
        self.draw_base = order.iter().map(|&p| self.draw_base[p]).collect();
        self.shape_lane = order.iter().map(|&p| self.shape_lane[p]).collect();
        self.shape_block = order.iter().map(|&p| self.shape_block[p]).collect();
    }
}

#[derive(Clone, Debug)]
pub(super) struct BatchTable {
    pub(super) first_index: i64,
    pub(super) block_offset: Vec<i32>,
    pub(super) lane: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct GameSequence {
    pub seed: u32,
    pub(super) init_offset: i64,
    pub plan: PrewarmPlan,
    pub jumps: Option<Vec<(i64, i64)>>,
    pub(super) batch_table: Option<BatchTable>,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct StreamPlace {
    pub(super) seed: u32,
    pub(super) block_base: i64,
    pub(super) random_seed_draw: i64,
    pub(super) lifetime_draw: i64,
    pub(super) shape_seed: u32,
    pub(super) shape_block: i64,
}

impl Sim {
    /// maximumParticleDeltaTime 0.3: a frame is one EmitOverTime and one InitialModule batch.
    pub fn game_eligible(&self) -> bool {
        self.rate_const > 0.0
            && (self.rate_const <= 30.0 || self.fast_anchored)
            && self.bursts.is_empty()
            && self.gate.is_none()
            && self.sub_emitter.is_none()
    }

    pub fn fast_candidate(&self) -> bool {
        self.rate_const > 30.0
            && !self.cap_binds
            && self.bursts.is_empty()
            && self.gate.is_none()
            && self.sub_emitter.is_none()
    }

    pub fn set_game_random(&mut self, opts: Option<(u32, i64)>) {
        self.game_sequence = match opts {
            Some((seed, init_offset)) if self.game_eligible() => {
                let plan = self.prewarm_plan(seed);
                Some(GameSequence {
                    seed,
                    init_offset,
                    plan,
                    jumps: None,
                    batch_table: None,
                })
            }
            _ => None,
        };
        self.tau_shift = 0.0;
        self.clear_cache();
        if self.cap_binds {
            self.schedule = None;
            self.schedule_until = -1.0;
        }
    }

    /// Update1Incremental / StartParticlesProcedural / GenerateProcedural's float32 prewarm.
    pub(super) fn prewarm_plan(&self, seed: u32) -> PrewarmPlan {
        let block_len = self.initial_block_len;
        let mut plan = PrewarmPlan::default();
        if !self.prewarm
            || !(self.rate_const > 0.0)
            || self.rate_profile.is_some()
            || !self.procedural_prewarm()
        {
            return plan;
        }
        plan.procedural = true;
        let rate = f32_round(self.rate_const);
        let duration = f32_round(self.duration);
        let fixed_dt = PREWARM_FIXED_DT;
        let mut time = f32_round(-self.life_max);
        if time < 0.0 {
            time = f32_round(time + f32_round(-time / duration).ceil() * duration);
        }
        time = f32_round(time % duration);
        let mut remaining = f32_round(self.life_max);
        let mut step = fixed_dt;
        let mut left = 0.0;
        let mut k_count: u64 = 0;
        let mut total: usize = 0;
        struct Rec {
            k: u64,
            n: usize,
            alive: f64,
            left: f64,
            sp: f64,
        }
        let mut recs: Vec<Rec> = Vec::new();
        while remaining >= step {
            let s0 = remaining.min(fixed_dt);
            if remaining > 10.0 {
                step = if step > 1.0 { step } else { duration.min(1.0) };
            } else if remaining > 5.0 {
                step = if step > 0.2 {
                    step
                } else {
                    duration.min(f32_round(0.2))
                };
            } else {
                step = s0;
            }
            let mut from = time.min(duration);
            if !(duration > step) {
                from = f32_round(from + 1e-6);
            }
            let mut t2 = f32_round(step + time);
            while t2 >= duration {
                t2 = f32_round(t2 - duration);
            }
            time = t2;
            for r in &mut recs {
                r.alive = f32_round(r.alive + step);
            }
            let continuous = if from > time {
                f32_round(f32_round(rate * time) + f32_round(rate * f32_round(duration - from)))
            } else {
                f32_round(rate * f32_round(time - from))
            };
            let x = f32_round(continuous + left);
            let emitted = x.trunc();
            left = f32_round(x - emitted);
            let inverse = if continuous >= 1e-4 {
                f32_round(1.0 / continuous)
            } else {
                1.0
            };
            if emitted > 0.0 {
                let emitted = emitted as usize;
                let room = (total + emitted).min(self.max_particles) - total;
                if room > 0 {
                    recs.push(Rec {
                        k: k_count,
                        n: room,
                        alive: 0.0,
                        left,
                        sp: f32_round(step * inverse),
                    });
                    total += room;
                }
                k_count += emitted as u64;
            }
            remaining = f32_round(remaining - step);
        }
        plan.index_end = k_count;
        let mut draws: i64 = 0;
        let mut shapes: i64 = 0;
        for r in &recs {
            let mut count_left = r.n;
            let mut i = 0;
            while i < r.n {
                let mut dead = true;
                let mut j = 0;
                while dead && j < 4 {
                    let u = self.streams.draw(seed.wrapping_add(367 * j as u32), draws);
                    let life = curve_at(
                        self.initial.start_lifetime.as_ref(),
                        0.0,
                        if u < 0.0 { 0.5 } else { u },
                    );
                    let offs = if i + j < r.n {
                        f32_round(f32_round((i + j) as f64 + r.left) * r.sp)
                    } else {
                        0.0
                    };
                    dead = life - r.alive - offs <= 0.0;
                    j += 1;
                }
                if dead {
                    draws += 1;
                    i += 4;
                    continue;
                }
                let written = count_left.min(4);
                for j in 0..written {
                    let q = shapes + j as i64;
                    if i + j < r.n {
                        // a step's batch lists its youngest emission first
                        plan.indices.push(r.k + (r.n - 1 - (i + j)) as u64);
                        plan.lane.push(j as u32);
                        plan.draw_base.push(draws);
                        plan.shape_lane.push((q & 3) as u32);
                        plan.shape_block.push(q >> 2);
                    } else {
                        plan.phantoms.push(PrewarmPhantom {
                            birth: (r.k + r.n as u64) as f64 / self.rate_const + r.left * r.sp,
                            lane: j as u32,
                            draw_base: draws,
                            shape_lane: (q & 3) as u32,
                            shape_block: q >> 2,
                        });
                    }
                }
                shapes += written as i64;
                count_left = count_left.saturating_sub(4);
                draws += block_len;
                i += 4;
            }
        }
        plan.sort_by_index();
        plan.count = plan.indices.len();
        plan.draws_end = draws;
        plan.shape_end = (shapes + 3) >> 2;
        plan
    }

    pub(super) fn prewarm_phantoms(&self, from: f64, to: f64) -> Vec<(u64, f64)> {
        let Some(g) = &self.game_sequence else {
            return Vec::new();
        };
        g.plan
            .phantoms
            .iter()
            .enumerate()
            .map(|(p, ph)| (PREWARM_PHANTOM_BASE + p as u64, self.start_delay + ph.birth))
            .filter(|&(_, birth)| birth >= from && birth <= to)
            .collect()
    }

    /// A prewarm group of four all dead before the Play was never created.
    pub(super) fn prewarm_dropped(&self, k: u64) -> bool {
        !self.cap_binds
            && self
                .game_sequence
                .as_ref()
                .is_some_and(|g| k < g.plan.index_end && g.plan.indices.binary_search(&k).is_err())
    }

    pub(super) fn prewarm_index_end(&self) -> i64 {
        self.game_sequence.as_ref().map_or(0, |g| {
            if self.cap_binds {
                g.plan.count as i64
            } else {
                g.plan.index_end as i64
            }
        })
    }

    pub(super) fn schedule_index(&self, k: u64) -> Option<usize> {
        let s = self.schedule.as_ref()?;
        let i = s.indices.partition_point(|&x| x < k);
        (i < s.indices.len() && s.indices[i] == k).then_some(i)
    }

    pub(super) fn stream_place(&self, k: u64, idx: Option<usize>) -> Option<StreamPlace> {
        if let Some(q) = self.burst_index(k) {
            let seed = self.burst_seed.unwrap().wrapping_add(367 * (q & 3) as u32);
            let base = self.initial_block_len * (q >> 2) as i64;
            return Some(StreamPlace {
                seed,
                shape_seed: seed,
                block_base: base,
                random_seed_draw: base,
                lifetime_draw: base + 1,
                shape_block: (q >> 2) as i64,
            });
        }
        let sequence = self.game_sequence.as_ref()?;
        let plan = &sequence.plan;
        let block_len = self.initial_block_len;
        if let Some(phantom) = k
            .checked_sub(PREWARM_PHANTOM_BASE)
            .and_then(|p| plan.phantoms.get(p as usize))
        {
            let offset = sequence.init_offset
                + sequence
                    .jumps
                    .as_ref()
                    .map_or(0, |jumps| jumps.iter().map(|j| j.1).sum());
            let base = phantom.draw_base + offset * block_len;
            return (base >= 0).then_some(StreamPlace {
                seed: sequence.seed.wrapping_add(367 * phantom.lane),
                shape_seed: sequence.seed.wrapping_add(367 * phantom.shape_lane),
                block_base: base,
                random_seed_draw: base + 1,
                lifetime_draw: base,
                shape_block: phantom.shape_block + offset,
            });
        }
        let (i, slot, after) = match idx {
            Some(i) => (i as i64, i, i as i64 - plan.count as i64),
            None if self.cap_binds => {
                let i = self.schedule_index(k)?;
                (i as i64, i, i as i64 - plan.count as i64)
            }
            None => {
                let slot = if k < plan.index_end {
                    plan.indices.binary_search(&k).ok()?
                } else {
                    plan.count
                };
                (k as i64, slot, k as i64 - plan.index_end as i64)
            }
        };
        let mut offset = sequence.init_offset;
        if let Some(jumps) = &sequence.jumps {
            for &(ji, jo) in jumps {
                if i <= ji {
                    offset += jo;
                }
            }
        }
        let loc = if after < 0 && slot < plan.count {
            let index = slot;
            let base = plan.draw_base[index] + offset * block_len;
            StreamPlace {
                seed: sequence.seed.wrapping_add(367 * plan.lane[index]),
                shape_seed: sequence.seed.wrapping_add(367 * plan.shape_lane[index]),
                block_base: base,
                random_seed_draw: base + 1,
                lifetime_draw: base,
                shape_block: plan.shape_block[index] + offset,
            }
        } else {
            let mut seed = sequence.seed;
            if let Some(table) = &sequence.batch_table {
                let q = i - table.first_index;
                let qi = q.clamp(0, table.block_offset.len() as i64 - 1) as usize;
                offset += table.block_offset[qi] as i64;
                if q >= 0 && (q as usize) < table.lane.len() && table.lane[q as usize] != 0 {
                    seed = seed.wrapping_add(367 * table.lane[q as usize] as u32);
                }
            }
            let base = plan.draws_end + (after + offset) * block_len;
            StreamPlace {
                seed,
                shape_seed: seed,
                block_base: base,
                random_seed_draw: base,
                lifetime_draw: base + 1,
                shape_block: plan.shape_end + after + offset,
            }
        };
        (loc.block_base >= 0).then_some(loc)
    }

    pub fn game_burst_eligible(&self) -> bool {
        !(self.rate_const > 0.0)
            && self.bursts.len() == 1
            && self.gate.is_none()
            && self.sub_emitter.is_none()
    }

    /// Burst particle q: lane q % 4, block q >> 2 of both streams.
    pub fn set_game_burst(&mut self, seed: Option<u32>) -> bool {
        let ok = seed.is_some() && self.game_burst_eligible();
        self.burst_seed = if ok { seed } else { None };
        self.clear_cache();
        ok
    }

    pub fn game_burst_seed(&self) -> Option<u32> {
        self.burst_seed
    }

    /// The stream index of burst particle k.
    pub(super) fn burst_index(&self, k: u64) -> Option<u64> {
        self.burst_seed?;
        let burst = &self.bursts[0];
        let q = k.checked_sub(BURST_INDEX_BASE)?;
        let (cycle, within) = (q / burst.count.max(1), q % burst.count.max(1));
        let accepted = burst.count.min(self.max_particles as u64);
        if within >= accepted {
            return None;
        }
        if cycle == 0 {
            return Some(within);
        }
        // a batch takes whole blocks of four and the streams run on across cycles, prewarm included (5129a Tvs Particles)
        (self.life_max <= self.duration && burst.probability >= 1.0)
            .then(|| cycle * 4 * accepted.div_ceil(4) + within)
    }
}
