use super::build::two_constants;
use super::game_random::BatchTable;
use super::Sim;
use crate::curve::curve_at;
use crate::rng::{
    generate_random, GAME_HASH_ROTATION, GAME_HASH_ROTATION_BY_SPEED, GAME_STREAM_MAX,
};

pub(super) const ANCHOR_MIN_PROOF: usize = 4;

pub(super) const PHASE_MAX_US: i64 = 150;

pub(super) const PHASE_STEP_US: i64 = 2;

pub(super) const PHASE_MAX: f64 = PHASE_MAX_US as f64 * 1e-6;

impl Sim {
    pub(super) fn rotation_checkable(&self) -> bool {
        two_constants(self.initial.start_rotation.as_ref())
            && self.noise.is_none()
            && !(self.rotation_separate_axes || self.rotation_curve_mode)
            && self.rotation_by_speed.as_ref().is_none_or(|r| {
                !r.separate_axes
                    && !self.rotation_by_speed_steps()
                    && self.animated.rotation_by_speed.is_none()
            })
    }

    pub fn game_checkable(&self) -> bool {
        two_constants(self.initial.start_size.as_ref())
            || two_constants(self.initial.start_lifetime.as_ref())
            || self.rotation_checkable()
    }

    pub(super) fn game_check(&self, seed: u32, base: i64, dumped: &[f64; 4]) -> bool {
        let block_len = self.initial_block_len;
        let rotation_slot =
            self.initial_block_len - 2 - if self.initial.rotation_3d { 2 } else { 0 };
        if base < 0 || base + block_len >= GAME_STREAM_MAX as i64 {
            return false;
        }
        let streams = &self.streams;
        if two_constants(self.initial.start_size.as_ref())
            && self.size_over_lifetime.is_none()
            && (curve_at(
                self.initial.start_size.as_ref(),
                0.0,
                streams.draw(seed, base + 2),
            ) - dumped[2])
                .abs()
                > 1e-4 * dumped[2].abs().max(1.0)
        {
            return false;
        }
        if two_constants(self.initial.start_lifetime.as_ref())
            && (curve_at(
                self.initial.start_lifetime.as_ref(),
                0.0,
                streams.draw(seed, base + 1),
            ) - dumped[1])
                .abs()
                > 2e-4 * dumped[1].max(1.0)
        {
            return false;
        }
        if self.rotation_checkable() {
            let random_seed = streams.raw(seed, base).unwrap_or(u32::MAX);
            let angular_velocity = self.rotation_over_lifetime.as_ref().map_or(0.0, |r| {
                curve_at(
                    r.curve.as_ref(),
                    0.0,
                    generate_random(random_seed, GAME_HASH_ROTATION, 0),
                )
            }) + self.rotation_by_speed.as_ref().map_or(0.0, |r| {
                let random = generate_random(random_seed, GAME_HASH_ROTATION_BY_SPEED, 0);
                r.angular_velocity(0.0, random, None)[2]
            });
            let r = ((curve_at(
                self.initial.start_rotation.as_ref(),
                0.0,
                streams.draw(seed, base + rotation_slot),
            ) + angular_velocity * dumped[0])
                * 180.0)
                / std::f64::consts::PI;
            if (((((r - dumped[3]) % 360.0) + 540.0) % 360.0) - 180.0).abs() > 0.02 {
                return false;
            }
        }
        true
    }

    pub(super) fn birth_of_index(&mut self, i: usize) -> f64 {
        if self.cap_binds {
            self.ensure_schedule(((i + 16) as f64 / self.rate_const) * 4.0 + 60.0);
            let s = self.schedule.as_ref().unwrap();
            return if i < s.births.len() {
                s.births[i]
            } else {
                f64::NAN
            };
        }
        (i + 1) as f64 / self.rate_const
    }

    pub(super) fn index_at(&mut self, t: f64, age: f64) -> i64 {
        if self.cap_binds {
            self.ensure_schedule(t + 60.0);
            let s = self.schedule.as_ref().unwrap();
            let mut best = -1;
            let mut bd = f64::INFINITY;
            for (i, &b) in s.births.iter().enumerate() {
                let d = (b - (t - age)).abs();
                if d < bd {
                    bd = d;
                    best = i as i64;
                }
            }
            return best;
        }
        ((t - age) * self.rate_const + 0.5).floor() as i64 - 1
    }

    /// A frame hitch or a cap tie lets the stream lag the grid behind a young reference: `jumps`.
    pub fn game_anchor(&mut self, parts: &[[f64; 4]], tau: f64, window: i64) -> Option<i64> {
        let sequence = self.game_sequence.as_ref()?;
        if parts.is_empty() || !self.game_checkable() {
            return None;
        }
        let seed = sequence.seed;
        let (plan_count, draws_end) = (self.prewarm_index_end(), sequence.plan.draws_end);
        let block_len = self.initial_block_len;
        let base_of = |i: i64| draws_end + (i - plan_count) * block_len;
        let expected = plan_count.max((tau * self.rate_const).floor() as i64 - 1);
        const MAX_JUMP: i64 = 8;
        for r0 in 0..parts.len().min(4) {
            let p0 = parts[r0];
            for d in 0..=window {
                for sgn in if d == 0 { &[1i64][..] } else { &[1, -1][..] } {
                    let i = expected + sgn * d;
                    if i < plan_count || !self.game_check(seed, base_of(i), &p0) {
                        continue;
                    }
                    let t = self.birth_of_index(i as usize) + p0[0];
                    if !t.is_finite() {
                        continue;
                    }
                    let (mut off, mut last_i, mut tested, mut matched) = (0i64, i, 0usize, 0usize);
                    let mut jumps = Vec::new();
                    for pj in &parts[r0 + 1..] {
                        let ij = self.index_at(t, pj[0]);
                        if ij < plan_count {
                            continue;
                        }
                        tested += 1;
                        let mut o = off;
                        while o <= off + MAX_JUMP && !self.game_check(seed, base_of(ij + o), pj) {
                            o += 1;
                        }
                        if o <= off + MAX_JUMP {
                            matched += 1;
                            if o != off {
                                jumps.push(((last_i + ij) >> 1, o - off));
                                off = o;
                            }
                            last_i = ij;
                        }
                    }
                    if (matched as f64) < (0.7 * tested as f64).ceil() {
                        continue;
                    }
                    self.game_sequence.as_mut().unwrap().jumps =
                        (!jumps.is_empty()).then_some(jumps);
                    self.tau_shift = t - tau;
                    self.clear_cache();
                    return Some(i);
                }
            }
        }
        None
    }

    /// AddNewParticles: one batch per frame, lanes from 0, the youngest first.
    pub fn game_anchor_frames(
        &mut self,
        parts: &[[f64; 4]],
        tau: f64,
        window: i64,
        ages: &[f64],
        proof_age: f64,
    ) -> Option<i64> {
        let sequence = self.game_sequence.as_ref()?;
        if parts.is_empty() || !self.game_checkable() || ages.is_empty() {
            return None;
        }
        let rate = self.rate_const;
        let (sequence_seed, plan_count, draws_end) = (
            sequence.seed,
            self.prewarm_index_end(),
            sequence.plan.draws_end,
        );
        let a0 = parts[0][0];
        let seed_of = |lane: u8| sequence_seed.wrapping_add(367 * lane as u32);
        let block_len = self.initial_block_len;
        let base_of = |b: i64| draws_end + (b - plan_count) * block_len;
        let expected = plan_count.max((tau * rate).floor() as i64 - 1);
        let mut candidates: [Vec<i64>; 4] = Default::default();
        for lane in 0..4u8 {
            let seed = seed_of(lane);
            for d in 0..=window {
                for sgn in if d == 0 { &[1i64][..] } else { &[1, -1][..] } {
                    let b = expected + sgn * d;
                    if b >= plan_count && self.game_check(seed, base_of(b), &parts[0]) {
                        candidates[lane as usize].push(b);
                    }
                }
            }
        }
        let rel_min = -((a0 + PHASE_MAX) * rate).floor() as i64;
        let rel_max = ((self.life_max - a0) * rate).ceil() as i64 + 1;
        let count = (rel_max - rel_min + 1).max(0) as usize;
        let refx = (-rel_min) as usize;
        let mut block_at = vec![0i32; count];
        let mut lane_at = vec![0u8; count];
        let rel_of = |p: &[f64; 4]| ((p[0] - a0) * rate + 0.5).floor() as i64 - rel_min;
        let lay_out = |phase: f64, block_at: &mut [i32], lane_at: &mut [u8]| {
            let mut top: i32 = 0;
            let mut f = 0usize;
            let age_of = |x: usize| a0 + phase + (x as i64 + rel_min) as f64 / rate;
            let mut rr = 0usize;
            while rr < count && age_of(rr) < 0.0 {
                block_at[rr] = 0;
                lane_at[rr] = 0;
                rr += 1;
            }
            while rr < count {
                while f + 1 < ages.len() && ages[f + 1] <= age_of(rr) {
                    f += 1;
                }
                let mut n = 1;
                while rr + n < count && (f + 1 >= ages.len() || age_of(rr + n) < ages[f + 1]) {
                    n += 1;
                }
                let blocks = ((n + 3) >> 2) as i32;
                for q in 0..n {
                    block_at[rr + q] = top - (blocks - 1) + (q >> 2) as i32;
                    lane_at[rr + q] = (q & 3) as u8;
                }
                top -= blocks;
                rr += n;
            }
        };
        if refx >= count {
            return None;
        }
        let mut sweep: Vec<(i64, i64, i64)> = Vec::new();
        let mut ph = -PHASE_MAX_US;
        while ph <= PHASE_MAX_US {
            lay_out(ph as f64 * 1e-6, &mut block_at, &mut lane_at);
            let (mut bi, mut bo) = (-1i64, -1i64);
            for &i in &candidates[lane_at[refx] as usize] {
                let mut proven = if a0 < proof_age { 1 } else { 0 };
                let mut bad = proven == 0;
                let mut older = 0;
                for pj in &parts[1..] {
                    if bad {
                        break;
                    }
                    let x = rel_of(pj);
                    if x < 0 || x as usize >= count {
                        continue;
                    }
                    let x = x as usize;
                    let hit = self.game_check(
                        seed_of(lane_at[x]),
                        base_of(i + (block_at[x] - block_at[refx]) as i64),
                        pj,
                    );
                    if pj[0] < proof_age {
                        proven += 1;
                        bad = !hit;
                    } else if hit {
                        older += 1;
                    }
                }
                if !bad && proven >= ANCHOR_MIN_PROOF && older > bo {
                    bi = i;
                    bo = older;
                }
            }
            sweep.push((ph, bi, bo));
            ph += PHASE_STEP_US;
        }
        let best_older = sweep.iter().map(|e| e.2).max().unwrap_or(-1);
        if best_older < 0 {
            return None;
        }
        let (mut best_i, mut from, mut to) = (-1i64, 0i64, -1i64);
        let mut a = 0;
        while a < sweep.len() {
            if sweep[a].2 != best_older {
                a += 1;
                continue;
            }
            let mut b = a;
            while b + 1 < sweep.len()
                && sweep[b + 1].2 == best_older
                && sweep[b + 1].1 == sweep[a].1
            {
                b += 1;
            }
            if (b - a) as f64 > (to - from) as f64 / PHASE_STEP_US as f64 {
                best_i = sweep[a].1;
                from = sweep[a].0;
                to = sweep[b].0;
            }
            a = b + 1;
        }
        let phase = ((from + to) as f64 / 2.0) * 1e-6;
        lay_out(phase, &mut block_at, &mut lane_at);
        // older than the recorded span a frame only has its song step
        let i = best_i;
        let mut fix = 0i64;
        let mut fixes: Vec<(usize, i64)> = Vec::new();
        for pj in parts {
            let x = rel_of(pj);
            if x < 0 || x as usize >= count {
                continue;
            }
            let x = x as usize;
            let seed = seed_of(lane_at[x]);
            let b = i + (block_at[x] - block_at[refx]) as i64 + fix;
            if self.game_check(seed, base_of(b), pj) {
                continue;
            }
            for o in 1..=8 {
                let hit = if self.game_check(seed, base_of(b + o), pj) {
                    o
                } else if self.game_check(seed, base_of(b - o), pj) {
                    -o
                } else {
                    0
                };
                if hit != 0 {
                    fix += hit;
                    fixes.push((x, fix));
                    break;
                }
            }
        }
        let mut off = vec![0i32; count];
        let mut lane = vec![0u8; count];
        let (mut fq, mut cur) = (0usize, 0i64);
        for x in 0..count {
            while fq < fixes.len() && fixes[fq].0 <= x {
                cur = fixes[fq].1;
                fq += 1;
            }
            let q = count - 1 - x;
            off[q] =
                (block_at[x] - block_at[refx]) as i32 + cur as i32 + (x as i64 + rel_min) as i32;
            lane[q] = lane_at[x];
        }
        let game = self.game_sequence.as_mut().unwrap();
        game.batch_table = Some(BatchTable {
            first_index: i - rel_max,
            block_offset: off,
            lane,
        });
        game.jumps = None;
        self.tau_shift = (i + 1) as f64 / rate + a0 - tau;
        self.clear_cache();
        Some(i)
    }
}
