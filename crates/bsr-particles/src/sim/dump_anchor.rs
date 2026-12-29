use super::build::two_constants;
use super::game_random::{BatchTable, GameSequence};
use super::particle_init::ParticleInit;
use super::{Segment, Sim, SystemFrame, BURST_INDEX_BASE, GRAVITY};
use crate::curve::{curve_is_zero, integral_at, CurveMode, GradientMode, MinMaxCurve};
use crate::rng::GAME_STREAM_MAX;
use crate::shape;
use crate::vecmath::Vector3;
use std::collections::{HashMap, HashSet};

/// Comparison-only: a listed particle of a pcref freeze dump (rotation in degrees).
type DumpChain = (Vec<(i64, u8, i64, f64)>, usize, usize);

const CAP_SHIFT_SLOTS: i64 = 32;
const PROFILE_BIRTH_SLACK: f64 = 1.0 / 60.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct DumpParticle {
    pub age: f64,
    pub life: f64,
    pub random_seed: Option<u32>,
    pub size: Option<f64>,
    pub rotation_3d: Option<Vector3>,
    pub start_color: Option<[u8; 4]>,
    /// Particle.velocity: the start velocity, VelocityOverLifetime not in it.
    pub velocity: Option<Vector3>,
    pub position: Option<Vector3>,
}

fn batch_layout(cuts: &[usize]) -> (Vec<i64>, Vec<u8>) {
    let n = cuts.last().copied().unwrap_or(0);
    let (mut block_of, mut lane) = (vec![0i64; n], vec![0u8; n]);
    let (mut block, mut i) = (0i64, 0usize);
    for &j in cuts {
        for (q, x) in (i..j).rev().enumerate() {
            block_of[x] = block + (q / 4) as i64;
            lane[x] = (q % 4) as u8;
        }
        block += (j - i).div_ceil(4) as i64;
        i = j;
    }
    (block_of, lane)
}

#[derive(Clone, Copy)]
struct OriginRun {
    lo: usize,
    hi: usize,
    origin: i64,
    n: usize,
}

fn run_origin(kept: &[OriginRun], x: usize) -> i64 {
    let j = kept.partition_point(|r| r.hi < x);
    match (j.checked_sub(1).map(|i| kept[i]), kept.get(j)) {
        (_, Some(b)) if b.lo <= x => b.origin,
        (Some(a), Some(b)) if b.lo - x < x - a.hi => b.origin,
        (Some(a), _) => a.origin,
        (None, b) => b.map_or(0, |b| b.origin),
    }
}

fn found_table(found: &[(i64, u8, i64, f64)]) -> BatchTable {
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
    BatchTable {
        first_index: k0,
        block_offset: off,
        lane,
    }
}

impl Sim {
    /// Comparison-only: the game's sequence from a freeze dump (no bursts, stop / play gate or parent);
    /// `frames`: the run's frame ends on the sim's clock, where known.
    pub fn anchor_dump(
        &mut self,
        seed: u32,
        tau: f64,
        parts: &[DumpParticle],
        frames: &[f64],
    ) -> Result<String, String> {
        let r = self.rate_const;
        if !(r > 0.0) {
            return Err(format!("rate {r}/s: no rate emission"));
        }
        let seg = match self.dump_segment() {
            Some(seg) if self.bursts.is_empty() && self.sub_emitter.is_none() => seg,
            _ => return Err("bursts, a stop / play gate or a parent: not modelled".into()),
        };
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
            return Err("the dump shows none of the draws (no randomSeed, constant lifetime / size / rotation / start color)".into());
        }
        let plan = self.prewarm_plan(seed);
        let (first_block, draws_end) = (plan.index_end as i64, plan.draws_end);
        self.game_sequence = Some(GameSequence {
            seed,
            init_offset: 0,
            plan,
            jumps: None,
            batch_table: None,
        });
        self.tau_shift = 0.0;
        if self.cap_binds {
            return self.anchor_schedule(seed, tau, &dumped, frames);
        }
        let block_len = self.initial_block_len;
        let max_block = (self.rate_count(seg, tau).ceil() as i64 + 256).clamp(
            first_block,
            (GAME_STREAM_MAX as i64 - draws_end) / block_len + first_block - 1,
        );
        let mut by_rs: HashMap<u32, (u8, i64)> = HashMap::new();
        if dumped.iter().any(|p| p.random_seed.is_some()) {
            for lane in 0..4u8 {
                let ls = seed.wrapping_add(367 * lane as u32);
                for blk in first_block..=max_block {
                    if let Some(v) = self
                        .streams
                        .raw(ls, draws_end + (blk - first_block) * block_len)
                    {
                        by_rs.entry(v).or_insert((lane, blk));
                    }
                }
            }
        }
        // the listed ages share one emission grid: at a half-step phase, rounding each alone splits them
        let grid_tau = self.dump_grid_tau(seg, tau, dumped[0].age);
        let ks: HashMap<u64, i64> = dumped
            .iter()
            .map(|p| (p.age.to_bits(), self.dump_k(seg, grid_tau - p.age)))
            .collect();
        let k_of = |age: f64| ks[&age.to_bits()];
        let (prewarmed, dumped): (Vec<DumpParticle>, Vec<DumpParticle>) = dumped
            .into_iter()
            .partition(|p| (0..first_block).contains(&k_of(p.age)));
        let (mut plan_found, mut plan_lost) = (0usize, 0usize);
        for p in &prewarmed {
            let k = k_of(p.age);
            if !self.prewarm_dropped(k as u64) && self.dump_check(k, 0, k, p).is_some() {
                plan_found += 1;
            } else {
                plan_lost += 1;
            }
        }
        let plan_proven = plan_found >= 4 && plan_found * 10 >= prewarmed.len() * 7;
        let plan_note = if prewarmed.is_empty() {
            String::new()
        } else {
            format!(", prewarm {plan_found} of {} listed found", prewarmed.len())
        };
        let firsts: Vec<Option<(u8, i64)>> = match dumped.iter().position(|p| k_of(p.age) >= 0) {
            Some(j) if dumped[j].random_seed.is_none() => {
                let k = k_of(dumped[j].age);
                let c: Vec<Option<(u8, i64)>> = (first_block..=max_block)
                    .flat_map(|blk| (0..4u8).map(move |lane| (lane, blk)))
                    .filter(|&(lane, blk)| self.dump_check(k, lane, blk, &dumped[j]).is_some())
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
            let (found, by_seed, lost) =
                self.dump_chain(grid_tau, &dumped, &by_rs, max_block, first);
            if best.as_ref().is_none_or(|bb| found.len() > bb.0.len()) {
                best = Some((found, by_seed, lost));
            }
        }
        let (mut found, by_seed, lost) = best.unwrap_or_default();
        let lost = lost + plan_lost;
        let in_order = |s: &mut Self| {
            s.game_sequence.as_mut().unwrap().batch_table = None;
            s.tau_shift = 0.0;
            s.clear_cache();
            format!("game sequence seed {seed}{plan_note}, the stream in emission order after the Play ({} listed after it)", dumped.len())
        };
        if found.is_empty() {
            if plan_proven {
                return Ok(in_order(self));
            }
            self.game_sequence = None;
            self.clear_cache();
            return Err(format!(
                "no listed particle's block found ({} listed{plan_note})",
                dumped.len() + prewarmed.len()
            ));
        }
        // a rate edge a frame off moves single births: the median ignores them
        let mut shifts: Vec<f64> = found
            .iter()
            .map(|f| self.rate_birth(seg, f.0) + f.3 - tau)
            .collect();
        shifts.sort_by(f64::total_cmp);
        let shift = shifts[shifts.len() / 2];
        let resid = found
            .iter()
            .map(|f| (tau + shift - f.3 - self.rate_birth(seg, f.0)).abs())
            .fold(0.0, f64::max);
        // a random rate emits off the grid, an Animator's within a frame (inferred); lifetimes match by chance
        let slack = if self.rate_profile.is_some() {
            PROFILE_BIRTH_SLACK
        } else {
            0.002
        };
        if resid > slack || (by_seed == 0 && found.len() * self.dump_shown_draws(&dumped[0]) < 4) {
            if plan_proven {
                return Ok(in_order(self));
            }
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
        let mut table = found_table(&found);
        let mut placed_note = String::new();
        if let Some((by_frames, unframed)) =
            self.rate_frame_table(seg, frames, shift, tau + shift, &found)
        {
            self.game_sequence.as_mut().unwrap().batch_table = Some(by_frames.clone());
            self.clear_cache();
            let placed_ks: HashSet<u64> = dumped
                .iter()
                .filter(|p| {
                    let k = k_of(p.age);
                    k >= first_block && self.dump_placed(k, p)
                })
                .map(|p| p.age.to_bits())
                .collect();
            let placed = placed_ks.len();
            let missed: Vec<bool> = found
                .iter()
                .map(|f| !placed_ks.contains(&f.3.to_bits()))
                .collect();
            let lone = missed.iter().filter(|&&m| m).count();
            let paired = missed.windows(2).any(|w| w[0] && w[1]);
            // the chain's lone hits on a weak draw are chance matches
            if placed >= found.len() || (!paired && lone * 8 <= found.len()) {
                table = by_frames;
                placed_note = if placed >= found.len() {
                    format!(", the run's frames place {placed}")
                } else {
                    format!(", the run's frames place {placed} ({lone} lone misses)")
                };
            } else {
                placed_note = format!(", the run's frames place {placed} only");
            }
            if unframed > 0 {
                placed_note += &format!(", {unframed} born before its first frame");
            }
        }
        let at = |k: i64| {
            let q = k - table.first_index;
            let qi = q.clamp(0, table.block_offset.len() as i64 - 1) as usize;
            let lane = usize::try_from(q).ok().and_then(|q| table.lane.get(q));
            (table.block_offset[qi], lane.copied().unwrap_or(0))
        };
        let (omin, omax) = (
            (k0..=k1).map(|k| at(k).0).min().unwrap_or(0),
            (k0..=k1).map(|k| at(k).0).max().unwrap_or(0),
        );
        let lanes = (k0..=k1).filter(|&k| at(k).1 != 0).count();
        self.game_sequence.as_mut().unwrap().batch_table = Some(table);
        self.tau_shift = shift;
        self.clear_cache();
        Ok(format!(
            "game sequence seed {seed}: {} of {} listed found ({by_seed} by randomSeed, {} by draws, {lost} not){plan_note}, emissions {k0}..{k1}, block - emission {omin}..{omax}, {lanes} on lanes 1-3{placed_note}, time shift {shift:+.4} s (grid residual {:.2} ms)",
            found.len() + plan_found,
            dumped.len() + prewarmed.len(),
            found.len() - by_seed,
            resid * 1000.0
        ))
    }

    /// Comparison-only: an auto-seeded single burst draws from a freeze dump's seed.
    pub fn anchor_burst_dump(
        &mut self,
        seed: u32,
        parts: &[DumpParticle],
    ) -> Result<String, String> {
        let Some(seg) = self.dump_segment() else {
            return Err("no single play segment".into());
        };
        if !self.set_game_burst(Some(seed)) {
            return Err("not a single burst".into());
        }
        let (birth, count) = (seg.0 + self.bursts[0].time, self.bursts[0].count);
        let listed: Vec<u32> = parts.iter().filter_map(|p| p.random_seed).collect();
        let (found, total, order) = if !listed.is_empty() {
            let drawn: std::collections::HashSet<u32> = (0..count)
                .map(|q| self.random_seed_of(BURST_INDEX_BASE + q, birth))
                .collect();
            let found = listed.iter().filter(|s| drawn.contains(s)).count();
            (found, listed.len(), "")
        } else if !parts.is_empty() && parts.iter().all(|p| self.dump_shown_draws(p) > 0) {
            // a burst fills the buffer in emission order until a death swaps the last one in
            let found = (0..parts.len().min(count as usize))
                .filter(|&q| {
                    self.dump_match_at(BURST_INDEX_BASE + q as u64, birth, &parts[q])
                        .is_some()
                })
                .count();
            (found, parts.len(), " in buffer order")
        } else {
            self.set_game_burst(None);
            return Err("the dump shows none of the draws".into());
        };
        if found < total {
            self.set_game_burst(None);
            return Err(format!(
                "dump seed {seed}: {found} of {total} listed found{order}"
            ));
        }
        Ok(format!(
            "game burst draws, dump seed {seed}: {found} of {total} listed found{order}"
        ))
    }

    /// One play segment from the start: the stream counts its emissions, at any Animator rate.
    fn dump_segment(&self) -> Option<Segment> {
        match self.segments()[..] {
            [seg] if seg.2 == 0 => Some(seg),
            _ => None,
        }
    }

    fn dump_k(&self, seg: Segment, birth: f64) -> i64 {
        self.rate_count(seg, birth).round() as i64 - 1
    }

    fn dump_grid_tau(&self, seg: Segment, tau: f64, age: f64) -> f64 {
        self.rate_birth(seg, self.dump_k(seg, tau - age)) + age
    }

    /// A binding cap: a full system rejects emissions without a draw, the stream in schedule order.
    fn anchor_schedule(
        &mut self,
        seed: u32,
        tau: f64,
        dumped: &[DumpParticle],
        frames: &[f64],
    ) -> Result<String, String> {
        let stepped = !frames.is_empty() && self.frame_steps_modelled();
        let random_life = self
            .initial
            .start_lifetime
            .as_ref()
            .is_some_and(|c| matches!(c.mode, CurveMode::TwoConstants | CurveMode::TwoCurves));
        // the deaths, so the steps' acceptances, follow the drawn lifetimes
        let redraw = stepped && random_life;
        self.schedule = None;
        self.schedule_until = -1.0;
        if !stepped {
            self.ensure_schedule(tau);
        }
        let seg = self.dump_segment().ok_or("no play segment")?;
        let youngest = dumped[0].age;
        let ky = self.dump_k(seg, self.dump_grid_tau(seg, tau, youngest) - youngest);
        let slots =
            || (0..=2 * CAP_SHIFT_SLOTS).map(|j| (j + 1) / 2 * if j % 2 == 0 { 1 } else { -1 });
        let mut best: Option<(usize, f64, i64, BatchTable)> = None;
        // the run's clock may lead or trail the game's by whole emissions, and the game's draws
        // start whole blocks off ours (draws before the Play not modelled)
        'shifts: for d in slots() {
            if ky + d < 0 {
                continue;
            }
            let g = self.rate_birth(seg, ky + d) + youngest;
            let table = if stepped {
                self.game_sequence.as_mut().unwrap().init_offset = 0;
                self.frame_schedule(frames, g - tau, g)
            } else {
                let Some(table) = self.frame_batches(frames, g - tau, g) else {
                    continue;
                };
                table
            };
            self.game_sequence.as_mut().unwrap().batch_table = Some(table.clone());
            for blocks in slots() {
                self.game_sequence.as_mut().unwrap().init_offset = blocks;
                if redraw {
                    let table = self.frame_schedule(frames, g - tau, g);
                    self.game_sequence.as_mut().unwrap().batch_table = Some(table);
                }
                self.clear_cache();
                let mut n = 0;
                for (j, p) in dumped.iter().enumerate() {
                    if j == 4 && n == 0 {
                        break;
                    }
                    let k = self.dump_k(seg, g - p.age);
                    if k >= 0 && self.dump_match(k, p).is_some() {
                        n += 1;
                    }
                }
                if best.as_ref().is_none_or(|b| n > b.0) {
                    best = Some((n, g, blocks, table.clone()));
                    if n == dumped.len() {
                        break 'shifts;
                    }
                }
            }
        }
        let (found, grid_tau, blocks, table) = best.ok_or("no emission before the freeze")?;
        if found * self.dump_shown_draws(&dumped[0]) >= 4 && found * 10 >= dumped.len() * 7 {
            self.game_sequence.as_mut().unwrap().init_offset = blocks;
            if stepped {
                self.frame_schedule(frames, grid_tau - tau, grid_tau + 60.0);
            } else {
                self.game_sequence.as_mut().unwrap().batch_table = Some(table);
            }
            self.clear_cache();
            self.tau_shift = grid_tau - tau;
            return Ok(format!(
                "game sequence seed {seed}: {found} of {} listed found in the binding cap's {}, time shift {:+.4} s, draws {blocks:+} blocks",
                dumped.len(),
                if stepped {
                    "float32 frame steps"
                } else {
                    "schedule order"
                },
                self.tau_shift
            ));
        }
        self.game_sequence = None;
        self.schedule = None;
        self.schedule_until = -1.0;
        self.clear_cache();
        Err(format!(
            "binding cap: {found} of {} listed found in schedule order: not anchored",
            dumped.len()
        ))
    }

    /// Each run frame draws its accepted emissions in one batch, the youngest first, four lanes a
    /// block; past the frames (`shift` onto the sim's clock) each emission is its own batch.
    fn frame_batches(&self, frames: &[f64], shift: f64, until: f64) -> Option<BatchTable> {
        let births = &self.schedule.as_ref()?.births;
        let first = self.prewarm_index_end() as usize;
        let end = births.partition_point(|&b| b <= until).max(first);
        let mut block_offset = vec![0i32; (end - first).max(1)];
        let mut lane = vec![0u8; block_offset.len()];
        let (mut block, mut i, mut f) = (0i64, first, 0usize);
        while i < end {
            while f < frames.len() && frames[f] + shift < births[i] {
                f += 1;
            }
            let last = frames.get(f).map_or(births[i], |&e| e + shift);
            let j = i + births[i..end].partition_point(|&b| b <= last).max(1);
            for (q, x) in (i..j).rev().enumerate() {
                let after = (x - first) as i64;
                block_offset[x - first] = (block + (q / 4) as i64 - after) as i32;
                lane[x - first] = (q % 4) as u8;
            }
            block += (j - i).div_ceil(4) as i64;
            (i, f) = (j, f + 1);
        }
        Some(BatchTable {
            first_index: first as i64,
            block_offset,
            lane,
        })
    }

    /// A run frame draws its emissions in one batch, the youngest first, four lanes a block.
    fn rate_frame_table(
        &self,
        seg: Segment,
        frames: &[f64],
        shift: f64,
        until: f64,
        found: &[(i64, u8, i64, f64)],
    ) -> Option<(BatchTable, usize)> {
        if frames.is_empty() {
            return None;
        }
        let first = self.prewarm_index_end();
        let lo = (self.rate_count(seg, until - self.life_max).floor() as i64 - 1).max(first);
        let end = (self.rate_count(seg, until) + 1e-9).floor() as i64;
        if end <= lo {
            return None;
        }
        let ends: Vec<f64> = frames.iter().map(|&e| e + shift).collect();
        let f0 = ends.partition_point(|&e| e < self.rate_birth(seg, lo));
        let mut start = lo;
        if f0 > 0 {
            while start > first && self.rate_birth(seg, start - 1) > ends[f0 - 1] {
                start -= 1;
            }
        }
        let births: Vec<f64> = (start..end).map(|k| self.rate_birth(seg, k)).collect();
        let mut cuts = Vec::new();
        let (mut i, mut f) = (0usize, f0);
        while i < births.len() {
            while f < ends.len() && ends[f] < births[i] {
                f += 1;
            }
            let last = ends.get(f).copied().unwrap_or(births[i]);
            let j = i + births[i..].partition_point(|&b| b <= last).max(1);
            cuts.push(j);
            (i, f) = (j, f + 1);
        }
        let unframed = if f0 == 0 { cuts[0] } else { 0 };
        if unframed >= births.len() {
            return None;
        }
        let listed: Vec<(usize, u8, i64)> = found
            .iter()
            .filter_map(|&(k, l, blk, _)| {
                let x = usize::try_from(k - start)
                    .ok()
                    .filter(|&x| (unframed..births.len()).contains(&x))?;
                Some((x, l, blk - first))
            })
            .collect();
        let fit = |(block_of, lane): &(Vec<i64>, Vec<u8>)| {
            let mut runs: Vec<OriginRun> = Vec::new();
            for &(x, l, b) in &listed {
                if lane[x] != l {
                    continue;
                }
                let origin = b - block_of[x];
                match runs.last_mut() {
                    Some(r) if r.origin == origin => (r.hi, r.n) = (x, r.n + 1),
                    _ => runs.push(OriginRun {
                        lo: x,
                        hi: x,
                        origin,
                        n: 1,
                    }),
                }
            }
            // a catch-up or a merged frame shifts every later block (inferred)
            let mut kept: Vec<OriginRun> = runs.iter().copied().filter(|r| r.n >= 2).collect();
            if kept.is_empty() {
                let mut votes: HashMap<i64, usize> = HashMap::new();
                for r in &runs {
                    *votes.entry(r.origin).or_default() += r.n;
                }
                let origin = votes
                    .into_iter()
                    .max_by_key(|&(b, n)| (n, std::cmp::Reverse(b)))?
                    .0;
                kept.push(OriginRun {
                    lo: 0,
                    hi: usize::MAX,
                    origin,
                    n: 0,
                });
            }
            let score = listed
                .iter()
                .filter(|&&(x, l, b)| lane[x] == l && run_origin(&kept, x) + block_of[x] == b)
                .count();
            Some((kept, score))
        };
        let mut layout = batch_layout(&cuts);
        let (mut kept, mut score) = fit(&layout)?;
        // a birth near a frame end can fall in the next frame's batch
        for _ in 0..4 {
            let mut moved = false;
            for &(x, l, b) in &listed {
                let d = b - run_origin(&kept, x) - layout.0[x];
                if (layout.1[x] == l && d == 0) || d.abs() > 1 {
                    continue;
                }
                let c = cuts.partition_point(|&j| j <= x);
                let mut best = None;
                for edge in [c.checked_sub(1), Some(c)].into_iter().flatten() {
                    if edge + 1 >= cuts.len() || (edge == 0 && unframed > 0) {
                        continue;
                    }
                    let lo = if edge == 0 { 0 } else { cuts[edge - 1] };
                    for to in cuts[edge].saturating_sub(3)..=cuts[edge] + 3 {
                        if to == cuts[edge] || to <= lo || to >= cuts[edge + 1] {
                            continue;
                        }
                        let mut trial = cuts.clone();
                        trial[edge] = to;
                        let lay = batch_layout(&trial);
                        let Some((k, s)) = fit(&lay) else {
                            continue;
                        };
                        if s > best.as_ref().map_or(score, |b: &(usize, _, _, _)| b.0) {
                            best = Some((s, k, trial, lay));
                        }
                    }
                }
                if let Some((s, k, trial, lay)) = best {
                    (score, kept, cuts, layout) = (s, k, trial, lay);
                    moved = true;
                }
            }
            if !moved {
                break;
            }
        }
        let (block_of, mut lane) = layout;
        let mut block_offset: Vec<i32> = (0..births.len())
            .map(|x| (first + run_origin(&kept, x) + block_of[x] - (start + x as i64)) as i32)
            .collect();
        // births before the run's first frame came in frames it does not list (the level's load)
        let held: HashMap<usize, (u8, i32)> = found
            .iter()
            .filter_map(|&(k, l, blk, _)| {
                let x = usize::try_from(k - start).ok().filter(|&x| x < unframed)?;
                Some((x, (l, (blk - k) as i32)))
            })
            .collect();
        let mut cur = block_offset[unframed];
        for x in (0..unframed).rev() {
            let l = held.get(&x).map_or(0, |&(l, o)| {
                cur = o;
                l
            });
            (block_offset[x], lane[x]) = (cur, l);
        }
        Some((
            BatchTable {
                first_index: start,
                block_offset,
                lane,
            },
            unframed,
        ))
    }

    fn dump_placed(&mut self, k: i64, p: &DumpParticle) -> bool {
        match (p.random_seed, self.dump_segment()) {
            (Some(rs), Some(seg)) => {
                let birth = self.rate_birth(seg, k);
                self.random_seed_of(k as u64, birth) == rs
            }
            (Some(_), None) => false,
            (None, _) => self.dump_match(k, p).is_some(),
        }
    }

    pub(super) fn dump_chain(
        &mut self,
        tau: f64,
        dumped: &[DumpParticle],
        by_rs: &HashMap<u32, (u8, i64)>,
        max_block: i64,
        first: Option<(u8, i64)>,
    ) -> DumpChain {
        let Some(seg) = self.dump_segment() else {
            return DumpChain::default();
        };
        let first_block = self.prewarm_index_end();
        let (mut found, mut by_seed, mut lost): DumpChain = (Vec::new(), 0, 0);
        let mut off_prev: Option<(i64, i64)> = None;
        for p in dumped {
            let k = self.dump_k(seg, tau - p.age);
            if k < first_block || found.iter().any(|f| f.0 == k) {
                lost += 1;
                continue;
            }
            let hit = match p.random_seed {
                Some(rs) => by_rs.get(&rs).copied().inspect(|_| by_seed += 1),
                None => {
                    // a frame emitting several fills lanes 1-3 of its blocks
                    let candidates: Vec<(u8, i64)> = match (off_prev, first) {
                        (None, Some(f)) => vec![f],
                        (None, None) => (first_block..=max_block)
                            .flat_map(|blk| (0..4u8).map(move |lane| (lane, blk)))
                            .collect(),
                        // a block holds 1 - 4 emissions: up to 3/4 of a block per emission back
                        (Some((o, k_prev)), _) => (-2..=((3 * (k - k_prev).abs() + 3) / 4 + 2)
                            .max(8))
                            .map(|d| k + o + d)
                            .filter(|&x| (first_block..=max_block).contains(&x))
                            .flat_map(|blk| (0..4u8).map(move |lane| (lane, blk)))
                            .collect(),
                    };
                    let mut best: Option<(f64, u8, i64)> = None;
                    for (lane, blk) in candidates {
                        if let Some(err) = self.dump_check(k, lane, blk, p) {
                            if best.is_none_or(|bb| err < bb.0) {
                                best = Some((err, lane, blk));
                            }
                        }
                    }
                    best.map(|(_, lane, blk)| (lane, blk))
                }
            };
            match hit {
                Some((l, blk)) => {
                    off_prev = Some((blk - k, k));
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
            || (p.start_color.is_some() && self.dump_color_random())
            || self.dump_motion_draws(p) > 0
    }

    fn dump_shown_draws(&self, p: &DumpParticle) -> usize {
        let spread = |c: &Option<MinMaxCurve>| {
            two_constants(c.as_ref()) && c.as_ref().is_some_and(|c| c.scalar != c.min_scalar)
        };
        let i = &self.initial;
        let rotation = if p.rotation_3d.is_some() && self.dump_rotation_random() {
            let axes = if self.rotation_3d {
                [&i.start_rotation_x, &i.start_rotation_y, &i.start_rotation]
                    .into_iter()
                    .filter(|c| spread(c))
                    .count()
            } else {
                usize::from(spread(&i.start_rotation))
            };
            axes.max(1)
        } else {
            0
        };
        usize::from(spread(&i.start_lifetime))
            + usize::from(p.size.is_some() && self.dump_size_random())
            + usize::from(p.start_color.is_some() && self.dump_color_random())
            + rotation
            + self.dump_motion_draws(p)
    }

    fn dump_motion_plain(&self) -> bool {
        self.simulation_space == 0
            && curve_is_zero(self.gravity_modifier.as_ref())
            && self
                .force_over_lifetime
                .as_ref()
                .is_none_or(|f| f.curves.iter().all(|c| curve_is_zero(c.as_ref())))
            && self.force_profile.is_none()
            && self.limit_velocity.is_none()
            && (self.noise.is_none() || self.dump_shows_only_positions())
            && self.externals.is_none()
            && self.collision.is_none()
            && self.fields.is_empty()
            && (self.orbital.is_none() || self.orbital_on)
            && !self.animated.orbits()
            && self
                .velocity_over_lifetime
                .as_ref()
                .is_none_or(|v| !v.world_space)
    }

    fn dump_shows_only_positions(&self) -> bool {
        !two_constants(self.initial.start_lifetime.as_ref())
            && !self.dump_size_random()
            && !self.dump_rotation_random()
            && !self.dump_color_random()
    }

    fn dump_motion_draws(&self, p: &DumpParticle) -> usize {
        if p.velocity.is_none() && p.position.is_none() {
            return 0;
        }
        let (velocity, position) = self.dump_motion_shown();
        usize::from(p.velocity.is_some()) * velocity + usize::from(p.position.is_some() && position)
    }

    fn dump_motion_shown(&self) -> (usize, bool) {
        if !self.dump_motion_plain() {
            return (0, false);
        }
        let (moves, aims) = self.dump_shape_varies();
        let speed = self.initial.start_speed.as_ref();
        if curve_is_zero(speed) || self.orbital.is_some() {
            return (0, moves);
        }
        let random_speed = two_constants(speed) && speed.is_some_and(|c| c.scalar != c.min_scalar);
        (usize::from(random_speed) + usize::from(aims), moves)
    }

    fn dump_shape_varies(&self) -> (bool, bool) {
        let at = |seed: u32| {
            let mut g = [0.0; 7];
            if shape::game_shape_draws(self.shape.as_ref(), &self.streams, seed, 0, &mut g) == 0 {
                return None;
            }
            let (mut pos, mut dir) = ([0.0; 3], [0.0, 0.0, 1.0]);
            shape::sample(
                self.shape.as_ref(),
                0,
                0,
                &mut pos,
                &mut dir,
                Some(&g),
                None,
            )
            .then_some((pos, dir))
        };
        let apart = |a: &Vector3, b: &Vector3| (0..3).any(|i| (a[i] - b[i]).abs() > 1e-6);
        match (at(1), at(2)) {
            (Some(a), Some(b)) => (apart(&a.0, &b.0), apart(&a.1, &b.1)),
            _ => (false, false),
        }
    }

    pub(super) fn dump_color_random(&self) -> bool {
        self.start_color_override.is_none()
            && self.initial.start_color.as_ref().is_some_and(|g| {
                matches!(
                    g.mode,
                    GradientMode::TwoColors
                        | GradientMode::TwoGradients
                        | GradientMode::RandomColor
                )
            })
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
        }) || self
            .rotation_by_speed
            .as_ref()
            .is_some_and(|r| r.draws_random());
        !noise_turn && !self.rotation_by_speed_steps() && (start || rate)
    }

    pub(super) fn dump_check(
        &mut self,
        k: i64,
        lane: u8,
        block: i64,
        dumped: &DumpParticle,
    ) -> Option<f64> {
        let first_index = if self.cap_binds {
            self.schedule_index(k as u64)? as i64
        } else {
            k
        };
        self.game_sequence.as_mut()?.batch_table = Some(BatchTable {
            first_index,
            block_offset: vec![(block - first_index) as i32],
            lane: vec![lane],
        });
        self.clear_cache();
        self.dump_match(k, dumped)
    }

    pub(super) fn dump_match(&mut self, k: i64, dumped: &DumpParticle) -> Option<f64> {
        let birth = self.rate_birth(self.dump_segment()?, k);
        self.dump_match_at(k as u64, birth, dumped)
    }

    /// The dump's rounding is the tolerance.
    fn dump_match_at(&mut self, index: u64, birth: f64, dumped: &DumpParticle) -> Option<f64> {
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
            let ours = self.dump_rotation_degrees(&self.entries[entry], x, life, dumped.age);
            for a in if self.rotation_3d { 0..3 } else { 2..3 } {
                let d = (((ours[a] - r3[a]) % 360.0) + 540.0) % 360.0 - 180.0;
                // the game sums a turn per frame in f32: ~1e-5 of it off after 30 s
                if d.abs() > 0.03 + 2e-5 * r3[a].abs() {
                    return None;
                }
                err = err.max(d.abs() / 360.0);
            }
        }
        if let (Some(c), true) = (dumped.start_color, self.dump_color_random()) {
            let ours = self.entries[entry].start_color;
            let off = (0..4)
                .map(|i| (i32::from(ours[i]) - i32::from(c[i])).abs())
                .max()
                .unwrap_or(0);
            if off > 1 {
                return None;
            }
            err = err.max(f64::from(off) / 255.0);
        }
        let (velocity_draws, position_shown) =
            if dumped.velocity.is_some() || dumped.position.is_some() {
                self.dump_motion_shown()
            } else {
                (0, false)
            };
        if velocity_draws > 0 || position_shown {
            let (dir, speed, born) = {
                let p = &self.entries[entry];
                (p.direction, p.speed, p.position)
            };
            if let (Some(v), true) = (dumped.velocity, velocity_draws > 0) {
                for a in 0..3 {
                    let d = (dir[a] * speed - v[a]).abs();
                    if d > 1e-3 + 1e-4 * speed.abs() {
                        return None;
                    }
                    err = err.max(d / speed.abs().max(1.0));
                }
            }
            if let (Some(q), true) = (dumped.position, position_shown) {
                let frame = SystemFrame::identity([0.0, -GRAVITY, 0.0]);
                let ours = self.position_at(index, birth, dumped.age, life, &frame);
                for a in 0..3 {
                    let d = (ours[a] - q[a]).abs();
                    // the game moves a particle frame by frame
                    if d > 2e-3 + 0.05 * (ours[a] - born[a]).abs() {
                        return None;
                    }
                    err = err.max(d / q[a].abs().max(1.0));
                }
            }
        }
        Some(err)
    }

    pub(super) fn dump_rotation_degrees(
        &self,
        particle: &ParticleInit,
        x: f64,
        life: f64,
        age: f64,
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
        let [spin_x, spin_y, spin] = self.rotation_by_speed_turn(particle, age);
        [
            (rot_x + spin_x).to_degrees(),
            (rot_y + spin_y).to_degrees(),
            (rot + spin).to_degrees(),
        ]
    }
}
