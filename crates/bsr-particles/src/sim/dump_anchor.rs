use super::build::two_constants;
use super::game_random::{BatchTable, GameSequence, PrewarmPlan};
use super::particle_init::ParticleInit;
use super::Sim;
use crate::curve::{curve_is_zero, integral_at, CurveMode};
use crate::rng::GAME_STREAM_MAX;
use crate::vecmath::Vector3;
use std::collections::HashMap;

/// Comparison-only: a listed particle of a pcref freeze dump (rotation in degrees).
type DumpChain = (Vec<(i64, u8, i64, f64)>, usize, usize);

#[derive(Clone, Copy, Debug, Default)]
pub struct DumpParticle {
    pub age: f64,
    pub life: f64,
    pub random_seed: Option<u32>,
    pub size: Option<f64>,
    pub rotation_3d: Option<Vector3>,
}

impl Sim {
    /// Comparison-only: the game's sequence from a freeze dump (rate <= 30/s, no bursts or gate).
    pub fn anchor_dump(
        &mut self,
        seed: u32,
        tau: f64,
        parts: &[DumpParticle],
    ) -> Result<String, String> {
        let r = self.rate_const;
        if !(r > 0.0 && r <= 30.0) {
            return Err(format!("rate {r}/s: not one emission per frame"));
        }
        if !self.bursts.is_empty()
            || self.gate.is_some()
            || self.sub_emitter.is_some()
            || self.cap_binds
            || (self.prewarm && self.procedural_prewarm())
        {
            return Err(
                "bursts, a gate, a parent, a binding cap or a procedural prewarm: not modelled"
                    .into(),
            );
        }
        let mut dumped: Vec<DumpParticle> = parts
            .iter()
            .copied()
            .filter(|p| p.age.is_finite())
            .collect();
        dumped.sort_by(|x, y| x.age.total_cmp(&y.age));
        if dumped.is_empty() {
            return Err("no listed particles".into());
        }
        if !dumped
            .iter()
            .any(|p| p.random_seed.is_some() || self.dump_checkable(p))
        {
            return Err("the dump shows none of the draws (no randomSeed, constant lifetime / size / rotation)".into());
        }
        self.game_sequence = Some(GameSequence {
            seed,
            init_offset: 0,
            plan: PrewarmPlan::default(),
            jumps: None,
            batch_table: None,
        });
        self.tau_shift = 0.0;
        let block_len = self.initial_block_len;
        let max_block = (((tau - self.start_delay) * r).ceil() as i64 + 256)
            .clamp(0, GAME_STREAM_MAX as i64 / block_len - 1);
        let mut by_rs: HashMap<u32, (u8, i64)> = HashMap::new();
        if dumped.iter().any(|p| p.random_seed.is_some()) {
            for lane in 0..4u8 {
                let ls = seed.wrapping_add(367 * lane as u32);
                for blk in 0..=max_block {
                    if let Some(v) = self.streams.raw(ls, blk * block_len) {
                        by_rs.entry(v).or_insert((lane, blk));
                    }
                }
            }
        }
        let k_of = |age: f64| ((tau - self.start_delay - age) * r).round() as i64 - 1;
        let firsts: Vec<Option<i64>> = match dumped.iter().position(|p| k_of(p.age) >= 0) {
            Some(j) if dumped[j].random_seed.is_none() => {
                let k = k_of(dumped[j].age);
                let c: Vec<Option<i64>> = (0..=max_block)
                    .filter(|&blk| self.dump_check(k, 0, blk, &dumped[j]).is_some())
                    .map(Some)
                    .collect();
                if c.is_empty() {
                    vec![None]
                } else {
                    c
                }
            }
            _ => vec![None],
        };
        let mut best: Option<DumpChain> = None;
        for first in firsts {
            let (found, by_seed, lost) = self.dump_chain(tau, &dumped, &by_rs, max_block, first);
            if best.as_ref().is_none_or(|bb| found.len() > bb.0.len()) {
                best = Some((found, by_seed, lost));
            }
        }
        let (mut found, by_seed, lost) = best.unwrap_or_default();
        if found.is_empty() {
            self.game_sequence = None;
            self.clear_cache();
            return Err(format!(
                "no listed particle's block found ({} listed)",
                dumped.len()
            ));
        }
        let (ky, ay) = found
            .iter()
            .min_by(|x, y| x.3.total_cmp(&y.3))
            .map(|f| (f.0, f.3))
            .unwrap();
        let shift = self.start_delay + (ky + 1) as f64 / r + ay - tau;
        let resid = found
            .iter()
            .map(|f| ((tau + shift - self.start_delay - f.3) * r - (f.0 + 1) as f64).abs() / r)
            .fold(0.0, f64::max);
        // a random or animated rate emits off the grid; a two-constant lifetime matches by chance
        if resid > 0.002 || (by_seed == 0 && found.len() < 4) {
            let n = found.len();
            self.game_sequence = None;
            self.tau_shift = 0.0;
            self.clear_cache();
            return Err(format!(
                "{n} of {} listed found, ages {:.1} ms off the rate grid: not anchored",
                dumped.len(),
                resid * 1000.0
            ));
        }
        found.sort_by_key(|f| f.0);
        let (k0, k1) = (found[0].0, found[found.len() - 1].0);
        let n = (k1 - k0 + 1) as usize;
        let at: HashMap<i64, (u8, i64)> = found.iter().map(|f| (f.0, (f.1, f.2))).collect();
        let (mut off, mut lane) = (vec![0i32; n], vec![0u8; n]);
        let mut cur = (found[found.len() - 1].2 - k1) as i32;
        for q in (0..n).rev() {
            let k = k0 + q as i64;
            if let Some(&(l, blk)) = at.get(&k) {
                cur = (blk - k) as i32;
                lane[q] = l;
            }
            off[q] = cur;
        }
        let (omin, omax) = (
            off.iter().min().copied().unwrap_or(0),
            off.iter().max().copied().unwrap_or(0),
        );
        let lanes = lane.iter().filter(|&&l| l != 0).count();
        let g = self.game_sequence.as_mut().unwrap();
        g.batch_table = Some(BatchTable {
            first_index: k0,
            block_offset: off,
            lane,
        });
        self.tau_shift = shift;
        self.clear_cache();
        Ok(format!(
            "game sequence seed {seed}: {} of {} listed found ({by_seed} by randomSeed, {} by draws, {lost} not), emissions {k0}..{k1}, block - emission {omin}..{omax}, {lanes} on lanes 1-3, time shift {shift:+.4} s (grid residual {:.2} ms)",
            found.len(),
            dumped.len(),
            found.len() - by_seed,
            resid * 1000.0
        ))
    }

    pub(super) fn dump_chain(
        &mut self,
        tau: f64,
        dumped: &[DumpParticle],
        by_rs: &HashMap<u32, (u8, i64)>,
        max_block: i64,
        first: Option<i64>,
    ) -> DumpChain {
        let r = self.rate_const;
        let (mut found, mut by_seed, mut lost): DumpChain = (Vec::new(), 0, 0);
        let mut off_prev: Option<i64> = None;
        for p in dumped {
            let k = ((tau - self.start_delay - p.age) * r).round() as i64 - 1;
            if k < 0 || found.iter().any(|f| f.0 == k) {
                lost += 1;
                continue;
            }
            let hit = match p.random_seed {
                Some(rs) => by_rs.get(&rs).copied().inspect(|_| by_seed += 1),
                None => {
                    let candidates: Vec<i64> = match (off_prev, first) {
                        (None, Some(f)) => vec![f],
                        (None, None) => (0..=max_block).collect(),
                        (Some(o), _) => (-2..=8)
                            .map(|d| k + o + d)
                            .filter(|&x| (0..=max_block).contains(&x))
                            .collect(),
                    };
                    let mut best: Option<(f64, i64)> = None;
                    for blk in candidates {
                        if let Some(err) = self.dump_check(k, 0, blk, p) {
                            if best.is_none_or(|bb| err < bb.0) {
                                best = Some((err, blk));
                            }
                        }
                    }
                    best.map(|(_, blk)| (0u8, blk))
                }
            };
            match hit {
                Some((l, blk)) => {
                    off_prev = Some(blk - k);
                    found.push((k, l, blk, p.age));
                }
                None => lost += 1,
            }
        }
        (found, by_seed, lost)
    }

    pub(super) fn dump_checkable(&self, p: &DumpParticle) -> bool {
        two_constants(self.initial.start_lifetime.as_ref())
            || (p.size.is_some() && self.dump_size_random())
            || (p.rotation_3d.is_some() && self.dump_rotation_random())
    }

    pub(super) fn dump_size_random(&self) -> bool {
        two_constants(self.initial.start_size.as_ref())
            && self.size_over_lifetime.as_ref().is_none_or(|s| {
                [&s.curve, &s.y, &s.z]
                    .iter()
                    .all(|c| c.as_ref().is_none_or(|c| c.mode != CurveMode::TwoConstants))
            })
    }

    pub(super) fn dump_rotation_random(&self) -> bool {
        let noise_turn = self.noise.as_ref().is_some_and(|n| {
            n.rotation_amount.is_some() && !curve_is_zero(n.rotation_amount.as_ref())
        });
        let start = [
            &self.initial.start_rotation,
            &self.initial.start_rotation_x,
            &self.initial.start_rotation_y,
        ]
        .iter()
        .any(|c| two_constants(c.as_ref()));
        let rate = self.rotation_over_lifetime.as_ref().is_some_and(|ro| {
            [&ro.curve, &ro.x, &ro.y]
                .iter()
                .any(|c| two_constants(c.as_ref()))
        });
        !noise_turn && (start || rate)
    }

    /// The dump's rounding is the tolerance.
    pub(super) fn dump_check(
        &mut self,
        k: i64,
        lane: u8,
        block: i64,
        dumped: &DumpParticle,
    ) -> Option<f64> {
        self.game_sequence.as_mut()?.batch_table = Some(BatchTable {
            first_index: k,
            block_offset: vec![(block - k) as i32],
            lane: vec![lane],
        });
        self.clear_cache();
        let index = k as u64;
        let birth = self.start_delay + (k + 1) as f64 / self.rate_const;
        let life = self.lifetime_of(index, birth, None);
        let mut err: f64 = 0.0;
        if two_constants(self.initial.start_lifetime.as_ref()) {
            let error = (life - dumped.life).abs() / dumped.life.abs().max(1.0);
            if error > 2e-4 {
                return None;
            }
            err = err.max(error);
        }
        let loop_time = self.loop_time(birth);
        let entry = self.particle_init(index, birth, loop_time);
        let x = if life > 0.0 {
            (dumped.age / life).min(1.0)
        } else {
            0.0
        };
        if let (Some(s), true) = (dumped.size, self.dump_size_random()) {
            let ours = self.size_at(&self.entries[entry], x)[0];
            let error = (ours - s).abs();
            if error > 1e-4 + 1e-4 * s.abs() {
                return None;
            }
            err = err.max(error / s.abs().max(1e-3));
        }
        if let (Some(r3), true) = (dumped.rotation_3d, self.dump_rotation_random()) {
            let ours = self.dump_rotation_degrees(&self.entries[entry], x, life);
            for a in if self.rotation_3d { 0..3 } else { 2..3 } {
                let d = (((ours[a] - r3[a]) % 360.0) + 540.0) % 360.0 - 180.0;
                if d.abs() > 0.03 {
                    return None;
                }
                err = err.max(d.abs() / 360.0);
            }
        }
        Some(err)
    }

    pub(super) fn dump_rotation_degrees(
        &self,
        particle: &ParticleInit,
        x: f64,
        life: f64,
    ) -> Vector3 {
        let (mut rot, mut rot_x, mut rot_y) =
            (particle.rotation, particle.rotation_x, particle.rotation_y);
        if let Some(ro) = &self.rotation_over_lifetime {
            let (r, sgn) = (particle.rotation_random, particle.rotation_sign);
            rot +=
                sgn * integral_at(ro.curve.as_ref(), ro.curve_integrals.as_ref(), x, r, 1) * life;
            if ro.x.is_some() {
                rot_x += sgn * integral_at(ro.x.as_ref(), ro.x_integrals.as_ref(), x, r, 1) * life;
            }
            if ro.y.is_some() {
                rot_y += sgn * integral_at(ro.y.as_ref(), ro.y_integrals.as_ref(), x, r, 1) * life;
            }
        }
        [rot_x.to_degrees(), rot_y.to_degrees(), rot.to_degrees()]
    }
}
