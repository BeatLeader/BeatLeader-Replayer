use super::{Alive, Segment, Sim, BURST_INDEX_BASE, SCHEDULE_LIMIT, WINDOW_LIMIT};
use crate::curve::curve_at;
use crate::rng::{channel, hash_random};

pub(super) struct Schedule {
    pub(super) births: Vec<f64>,
    pub(super) lifetimes: Vec<f32>,
    pub(super) indices: Vec<u64>,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct OrdF64(f64);

impl Eq for OrdF64 {}

impl PartialOrd for OrdF64 {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for OrdF64 {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&o.0)
    }
}

/// An Animator-driven rateOverTime: the rate's integral from `origin`, every `step` seconds (the
/// last rate holds past the end).
#[derive(Clone)]
pub(super) struct RateProfile {
    origin: f64,
    step: f64,
    prefix: Vec<f64>,
}

impl RateProfile {
    fn count(&self, t: f64) -> f64 {
        let x = (t - self.origin) / self.step;
        if !(x > 0.0) {
            return 0.0;
        }
        let n = self.prefix.len() - 1;
        let j = x.floor() as usize;
        if j >= n {
            let last = if n > 0 {
                self.prefix[n] - self.prefix[n - 1]
            } else {
                0.0
            };
            return self.prefix[n] + last * (x - n as f64);
        }
        self.prefix[j] + (self.prefix[j + 1] - self.prefix[j]) * (x - j as f64)
    }

    /// The first time the integral reaches `c`.
    fn time_of(&self, c: f64) -> f64 {
        if c <= 0.0 {
            return self.origin;
        }
        let n = self.prefix.len() - 1;
        if c > self.prefix[n] {
            let last = if n > 0 {
                self.prefix[n] - self.prefix[n - 1]
            } else {
                0.0
            };
            if last <= 0.0 {
                return f64::INFINITY;
            }
            return self.origin + (n as f64 + (c - self.prefix[n]) / last) * self.step;
        }
        let j = self.prefix.partition_point(|&p| p < c).max(1);
        let (p0, p1) = (self.prefix[j - 1], self.prefix[j]);
        let f = if p1 > p0 { (c - p0) / (p1 - p0) } else { 1.0 };
        self.origin + ((j - 1) as f64 + f) * self.step
    }
}

impl Sim {
    /// `rates[i]` at `origin + i * step`, in place of the constant rate.
    pub fn set_rate_profile(&mut self, origin: f64, step: f64, rates: &[f64]) {
        if rates.is_empty() || !(step > 0.0) {
            return;
        }
        let mut prefix = Vec::with_capacity(rates.len());
        let mut integral = 0.0;
        for (i, &r) in rates.iter().enumerate() {
            if i > 0 {
                integral += 0.5 * (rates[i - 1].max(0.0) + r.max(0.0)) * step;
            }
            prefix.push(integral);
        }
        if self.gate.is_none() {
            self.gate = Some(self.segments());
        }
        self.rate_const = rates.iter().copied().fold(0.0, f64::max);
        self.emits = self.rate_const > 0.0 || self.burst_per_loop > 0;
        self.cap_binds = self.emits
            && (self.rate_const * self.life_max + self.burst_per_loop as f64
                > self.max_particles as f64
                || self.life_max > self.duration * 50.0);
        self.rate_profile = Some(RateProfile {
            origin,
            step,
            prefix,
        });
        self.schedule = None;
        self.schedule_until = -1.0;
        self.clear_cache();
    }

    /// The k-th rate emission of a segment: the accumulator passing k + 1.
    fn rate_birth(&self, segment: Segment, k: i64) -> f64 {
        match &self.rate_profile {
            Some(p) => p.time_of(p.count(segment.0) + (k + 1) as f64),
            None => segment.0 + (k + 1) as f64 / self.rate_const,
        }
    }

    /// The segment's accumulator at `t`.
    fn rate_count(&self, segment: Segment, t: f64) -> f64 {
        match &self.rate_profile {
            Some(p) => p.count(t) - p.count(segment.0),
            None => (t - segment.0) * self.rate_const,
        }
    }

    /// Unity: one rate accumulator from the segment start, across loop boundaries.
    pub(super) fn births(
        &self,
        segment: Segment,
        from: f64,
        to: f64,
        burst_cap: u64,
        mut emit: impl FnMut(u64, f64),
    ) {
        if let Some((k0, k1)) = self.rate_grid(segment, from, to) {
            for k in k0..=k1 {
                emit(segment.2 + k as u64, self.rate_birth(segment, k));
            }
        }
        self.burst_births(segment, from, to, burst_cap, emit);
    }

    pub(super) fn birth_window(&self, segment: Segment, from: f64, to: f64) -> Option<(f64, f64)> {
        let s1 = if self.looping {
            segment.1
        } else {
            segment.1.min(segment.0 + self.duration)
        };
        let (a, b) = (from.max(segment.0), to.min(s1 - 1e-9));
        (a <= b).then_some((a, b))
    }

    pub(super) fn rate_grid(&self, segment: Segment, from: f64, to: f64) -> Option<(i64, i64)> {
        let (a, b) = self.birth_window(segment, from, to)?;
        if self.rate_const <= 0.0 {
            return None;
        }
        let k0 = (self.rate_count(segment, a) - 1.0 - 1e-7).ceil().max(0.0) as i64;
        let k1 = (self.rate_count(segment, b) - 1.0 + 1e-7).floor() as i64;
        (k0 <= k1).then_some((k0, k1))
    }

    pub(super) fn burst_births(
        &self,
        segment: Segment,
        from: f64,
        to: f64,
        burst_cap: u64,
        mut emit: impl FnMut(u64, f64),
    ) {
        let start = segment.0;
        let Some((a, b)) = self.birth_window(segment, from, to) else {
            return;
        };
        if !self.bursts.is_empty() {
            let duration = self.duration;
            let first_loop = (((a - start) / duration).floor() - 1.0).max(0.0) as i64;
            let last_loop = if self.looping {
                ((b - start) / duration).floor() as i64
            } else {
                0
            };
            for l in first_loop..=last_loop {
                for burst in &self.bursts {
                    let t = start + l as f64 * duration + burst.time;
                    if t < a || t > b {
                        continue;
                    }
                    let mut taken = 0u64;
                    for q in 0..burst.count {
                        if taken >= burst_cap {
                            break;
                        }
                        let k = segment.2
                            + BURST_INDEX_BASE
                            + l as u64 * self.burst_per_loop
                            + burst.slot
                            + q;
                        if burst.probability < 1.0
                            && hash_random(self.seed, k, channel::BURST) >= burst.probability
                        {
                            continue;
                        }
                        emit(k, t);
                        taken += 1;
                    }
                }
            }
        }
    }

    pub(super) fn births_bound(&self, segment: Segment, from: f64, to: f64, burst_cap: u64) -> f64 {
        let s0 = segment.0;
        let s1 = if self.looping {
            segment.1
        } else {
            segment.1.min(s0 + self.duration)
        };
        let (a, b) = (from.max(s0), to.min(s1));
        if !(b >= a) {
            return 0.0;
        }
        let loops = if self.bursts.is_empty() {
            0.0
        } else if self.looping {
            (b - a) / self.duration + 2.0
        } else {
            1.0
        };
        let per_loop: u64 = self.bursts.iter().map(|e| e.count.min(burst_cap)).sum();
        let rate = match &self.rate_profile {
            Some(p) => p.count(b) - p.count(a),
            None => self.rate_const * (b - a),
        };
        rate + 1.0 + loops * per_loop as f64
    }

    pub(super) fn burst_bound(&self, segment: Segment, from: f64, to: f64, burst_cap: u64) -> f64 {
        self.births_bound(segment, from, to, burst_cap) - self.births_bound(segment, from, to, 0)
    }

    pub(super) fn mark_over_limit(&mut self, what: &str, n: f64, limit: f64) {
        if self.over_limit.is_none() {
            self.over_limit = Some(format!("{what}: {n:.0} emissions past the viewer's limit {limit:.0} (rate {}/s, bursts {} per {} s loop, maxParticles {}, lifetime up to {} s)", self.rate_const, self.burst_per_loop, self.duration, self.max_particles, self.life_max));
        }
    }

    pub fn alive(&mut self, tau: f64, out: &mut Vec<Alive>) {
        self.alive_until(tau, 0.0, out);
    }

    pub fn alive_until(&mut self, tau: f64, grace: f64, out: &mut Vec<Alive>) {
        if !self.emits || tau < self.start_delay || self.over_limit.is_some() {
            return;
        }
        if self.cap_binds {
            self.ensure_schedule(tau);
            if self.over_limit.is_some() {
                return;
            }
            let schedule = self.schedule.as_ref().unwrap();
            let from = tau - self.life_max - grace - 1e-6;
            let lo = schedule.births.partition_point(|&b| b < from);
            let first = out.len();
            for i in lo..schedule.births.len() {
                if schedule.births[i] > tau {
                    break;
                }
                let age = tau - schedule.births[i];
                let life = schedule.lifetimes[i] as f64;
                if age < life + grace {
                    out.push(Alive {
                        index: schedule.indices[i],
                        birth: schedule.births[i],
                        age,
                        life,
                        parent: None,
                    });
                }
            }
            self.drop_killed(out, first);
            return;
        }
        let segments = self.segments();
        let from = tau - self.life_max - grace - 1e-6;
        let n: f64 = segments
            .iter()
            .map(|&schedule| self.births_bound(schedule, from, tau, u64::MAX))
            .sum();
        if n > WINDOW_LIMIT {
            self.mark_over_limit("live window", n, WINDOW_LIMIT);
            return;
        }
        let first = out.len();
        for seg in segments {
            self.births(seg, from, tau, u64::MAX, |k, birth| {
                let life = self.lifetime_of(k, birth, None);
                let age = tau - birth;
                if age < life + grace {
                    out.push(Alive {
                        index: k,
                        birth,
                        age,
                        life,
                        parent: None,
                    });
                }
            });
        }
        self.drop_killed(out, first);
    }

    /// Gone at the end of the hit's frame.
    pub(super) fn drop_killed(&mut self, out: &mut Vec<Alive>, first: usize) {
        if !self.collides() {
            return;
        }
        let mut w = first;
        for r in first..out.len() {
            let a = out[r];
            if a.age < self.kill_age(a.index, a.birth, a.age, a.life) {
                out[w] = a;
                w += 1;
            }
        }
        out.truncate(w);
    }

    pub(super) fn segments(&self) -> Vec<Segment> {
        if let Some(g) = &self.gate {
            return g.clone();
        }
        if !self.play_on_awake {
            return Vec::new();
        }
        vec![(self.start_delay, f64::INFINITY, 0)]
    }

    pub(super) fn lifetime_of(&self, k: u64, birth: f64, idx: Option<usize>) -> f64 {
        let loc = if self.burst_seed.is_some() || self.game_sequence.is_some() {
            self.stream_place(k, idx)
        } else {
            None
        };
        let u = loc.map_or(-1.0, |l| self.streams.draw(l.seed, l.lifetime_draw));
        curve_at(
            self.initial.start_lifetime.as_ref(),
            self.loop_time(birth),
            if u >= 0.0 {
                u
            } else {
                hash_random(self.seed, k, channel::LIFE)
            },
        )
    }

    pub(super) fn ensure_schedule(&mut self, tau: f64) {
        if self.schedule.is_some() && tau <= self.schedule_until {
            return;
        }
        let until = (tau + 60.0).max(self.schedule_until * 2.0).max(600.0);
        let mut birth: Vec<f64> = Vec::new();
        let mut life: Vec<f32> = Vec::new();
        let mut index_list: Vec<u64> = Vec::new();
        let mut heap: std::collections::BinaryHeap<std::cmp::Reverse<OrdF64>> =
            std::collections::BinaryHeap::new();
        // no slot frees during the prewarm
        let plan = self.game_sequence.as_ref().map(|g| g.plan.clone());
        if let Some(p) = &plan {
            for (i, &index) in p.indices.iter().enumerate().take(p.count) {
                let t = self.start_delay + (index + 1) as f64 / self.rate_const;
                let lifetime = self.lifetime_of(index, t, Some(i));
                heap.push(std::cmp::Reverse(OrdF64(t + lifetime)));
                birth.push(t);
                life.push(lifetime as f32);
                index_list.push(index);
            }
        }
        let cap = self.max_particles as u64;
        for segment in self.segments() {
            let mut burst_instants: Vec<(f64, u64)> = Vec::new();
            let from = match &plan {
                Some(p) => self.start_delay + p.index_end as f64 / self.rate_const,
                None => segment.0,
            };
            let n = self.burst_bound(segment, from, until, cap);
            if n > SCHEDULE_LIMIT {
                self.mark_over_limit("emission schedule", n, SCHEDULE_LIMIT);
                self.schedule = Some(Schedule {
                    births: Vec::new(),
                    lifetimes: Vec::new(),
                    indices: Vec::new(),
                });
                self.schedule_until = f64::INFINITY;
                return;
            }
            self.burst_births(segment, from, until, cap, |k, t| {
                if plan.as_ref().is_none_or(|p| k >= p.index_end) {
                    burst_instants.push((t, k));
                }
            });
            burst_instants.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
            // a full cap rejects every emission before the earliest death without a draw: jump
            // there
            let (mut rate_index, rate_index_end) =
                self.rate_grid(segment, from, until).unwrap_or((0, -1));
            let mut burst_at = 0;
            loop {
                let rate = (rate_index <= rate_index_end).then(|| {
                    (
                        self.rate_birth(segment, rate_index),
                        segment.2 + rate_index as u64,
                    )
                });
                let (t, k, from_rate) = match (rate, burst_instants.get(burst_at)) {
                    (Some(a), Some(&b)) if a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).is_le() => {
                        (a.0, a.1, true)
                    }
                    (_, Some(&b)) => (b.0, b.1, false),
                    (Some(a), None) => (a.0, a.1, true),
                    (None, None) => break,
                };
                if from_rate {
                    rate_index += 1;
                } else {
                    burst_at += 1;
                }
                if from_rate && plan.as_ref().is_some_and(|p| k < p.index_end) {
                    continue;
                }
                // a particle dying at this instant frees its slot first
                while heap.peek().is_some_and(|d| d.0 .0 <= t + 1e-9) {
                    heap.pop();
                }
                if heap.len() >= self.max_particles {
                    let Some(d) = heap.peek().map(|d| d.0 .0) else {
                        break;
                    };
                    if d > until {
                        break;
                    }
                    rate_index =
                        rate_index.max((self.rate_count(segment, d - 1e-9) - 2.0).floor() as i64);
                    while burst_instants.get(burst_at).is_some_and(|b| b.0 + 1e-9 < d) {
                        burst_at += 1;
                    }
                    continue;
                }
                let lifetime = self.lifetime_of(k, t, Some(birth.len()));
                heap.push(std::cmp::Reverse(OrdF64(t + lifetime)));
                birth.push(t);
                life.push(lifetime as f32);
                index_list.push(k);
                if birth.len() as f64 > SCHEDULE_LIMIT {
                    self.mark_over_limit("emission schedule", birth.len() as f64, SCHEDULE_LIMIT);
                    self.schedule = Some(Schedule {
                        births: Vec::new(),
                        lifetimes: Vec::new(),
                        indices: Vec::new(),
                    });
                    self.schedule_until = f64::INFINITY;
                    return;
                }
            }
        }
        self.schedule = Some(Schedule {
            births: birth,
            lifetimes: life,
            indices: index_list,
        });
        self.schedule_until = until;
    }

    /// ParticleSystemContinuousEventEffect: Stop(StopEmitting) lets the live particles finish.
    pub fn set_gate(&mut self, events: &[(f64, bool)]) {
        let mut segments = Vec::new();
        let mut playing = self.play_on_awake;
        let mut start = self.start_delay;
        let mut k_base = 0u64;
        const K_STRIDE: u64 = 1 << 24;
        for &(t, play) in events {
            if play && !playing {
                playing = true;
                start = t;
            } else if !play && playing {
                playing = false;
                if t > start {
                    segments.push((start, t, k_base));
                    k_base += K_STRIDE;
                }
            }
        }
        if playing {
            segments.push((start, f64::INFINITY, k_base));
        }
        self.gate = Some(segments);
        self.schedule = None;
        self.schedule_until = -1.0;
        self.clear_cache();
    }
}
