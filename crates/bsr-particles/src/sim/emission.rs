use super::{
    Alive, Segment, Sim, BURST_INDEX_BASE, SCHEDULE_LIMIT, SEGMENT_INDEX_STRIDE, WINDOW_LIMIT,
};
use crate::curve::{curve_at, curve_at_scalars};
use crate::rng::{channel, hash_random};

/// A rate accumulator this close below a count emits it.
const RATE_COUNT_TOLERANCE: f64 = 1e-7;

const LOOP_OVERLAP_HORIZON: f64 = 3600.0;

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

/// An Animator-driven rateOverTime: Unity emits each frame over its interval at the rate the
/// Animator wrote that frame, `rates[i]` over (`times[i - 1]`, `times[i]`] after `origin` (the
/// last rate holds past the end).
#[derive(Clone)]
pub(super) struct RateProfile {
    origin: f64,
    times: Vec<f64>,
    rates: Vec<f64>,
    prefix: Vec<f64>,
}

impl RateProfile {
    fn interval(&self, i: usize) -> (f64, f64, f64) {
        let n = self.times.len() - 1;
        match i {
            0 => (0.0, 0.0, self.rates[0]),
            i if i > n => (self.times[n], self.prefix[n], self.rates[n]),
            i => (self.times[i - 1], self.prefix[i - 1], self.rates[i]),
        }
    }

    fn count(&self, t: f64) -> f64 {
        let u = t - self.origin;
        if !(u > 0.0) {
            return 0.0;
        }
        let (t0, p0, r) = self.interval(self.times.partition_point(|&x| x < u));
        p0 + r * (u - t0)
    }

    /// The first time the integral reaches `c` (within the count tolerance).
    fn time_of(&self, c: f64) -> f64 {
        if c <= 0.0 {
            return self.origin;
        }
        let i = self
            .prefix
            .partition_point(|&p| p < c - RATE_COUNT_TOLERANCE);
        let (t0, p0, r) = self.interval(i);
        let end = self.times.get(i).copied().unwrap_or(f64::INFINITY);
        if !(r > 0.0) {
            return self.origin + end;
        }
        self.origin + (t0 + ((c - p0) / r).max(0.0)).min(end)
    }
}

impl Sim {
    pub fn own_rate(&self) -> f64 {
        self.own_rate
    }

    /// `rates[i]` written at `origin + times[i]` on the Animator's clock (`times` rising from 0),
    /// in place of the constant rate.
    pub fn set_rate_profile(&mut self, origin: f64, times: &[f64], rates: &[f64]) {
        if rates.is_empty() || times.len() != rates.len() {
            return;
        }
        let rate = |i: usize| rates[i].max(0.0);
        let held: Vec<usize> = (0..rates.len())
            .filter(|&i| i + 1 == rates.len() || rate(i + 1) != rate(i))
            .collect();
        let times: Vec<f64> = held.iter().map(|&i| times[i]).collect();
        let rates: Vec<f64> = held.iter().map(|&i| rate(i)).collect();
        let mut prefix = Vec::with_capacity(rates.len());
        let (mut integral, mut prev) = (0.0, 0.0);
        for (&t, &r) in times.iter().zip(&rates) {
            integral += r * (t - prev).max(0.0);
            prev = prev.max(t);
            prefix.push(integral);
        }
        if self.gate.is_none() {
            self.gate = Some(self.segments());
        }
        self.rate_const = rates.iter().copied().fold(0.0, f64::max);
        self.emits = self.rate_const > 0.0 || self.burst_per_loop > 0;
        self.cap_binds = self.cap_can_bind();
        self.rate_profile = Some(RateProfile {
            origin,
            times,
            rates,
            prefix,
        });
        self.schedule = None;
        self.schedule_until = -1.0;
        self.clear_cache();
    }

    /// The Animator's clock: a system it activates late plays on its own from then.
    fn animator_time(&self, t: f64) -> f64 {
        t + self.force_origin
    }

    /// The k-th rate emission of a segment: the accumulator passing k + 1.
    pub(super) fn rate_birth(&self, segment: Segment, k: i64) -> f64 {
        match &self.rate_profile {
            Some(p) => {
                p.time_of(p.count(self.animator_time(segment.0)) + (k + 1) as f64)
                    - self.force_origin
            }
            None => segment.0 + (k + 1) as f64 / self.rate_const,
        }
    }

    /// The segment's accumulator at `t`.
    pub(super) fn rate_count(&self, segment: Segment, t: f64) -> f64 {
        match &self.rate_profile {
            Some(p) => p.count(self.animator_time(t)) - p.count(self.animator_time(segment.0)),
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

    // Unity: a system whose time reaches its duration with looping off stops emitting until
    // played again; looping written back on later does not restart it.
    fn emission_end(&self, segment: Segment) -> f64 {
        let (s0, duration) = (segment.0, self.duration);
        let Some(off) = &self.looping_off else {
            return if self.looping {
                segment.1
            } else {
                segment.1.min(s0 + duration)
            };
        };
        let shift = self.prewarm_span - self.force_origin;
        for &(lo, hi) in off {
            let n = ((lo + shift - s0) / duration).floor().max(0.0) + 1.0;
            let end = s0 + n * duration;
            if end <= hi + shift {
                return segment.1.min(end);
            }
        }
        segment.1
    }

    pub(super) fn birth_window(&self, segment: Segment, from: f64, to: f64) -> Option<(f64, f64)> {
        let s1 = self.emission_end(segment);
        let (a, b) = (from.max(segment.0), to.min(s1 - 1e-9));
        (a <= b).then_some((a, b))
    }

    pub(super) fn rate_grid(&self, segment: Segment, from: f64, to: f64) -> Option<(i64, i64)> {
        let (a, b) = self.birth_window(segment, from, to)?;
        if self.rate_const <= 0.0 {
            return None;
        }
        let k0 = (self.rate_count(segment, a) - 1.0 - RATE_COUNT_TOLERANCE)
            .ceil()
            .max(0.0) as i64;
        let k1 = (self.rate_count(segment, b) - 1.0 + RATE_COUNT_TOLERANCE).floor() as i64;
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
            let last_loop = if self.looping || self.looping_off.is_some() {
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
        let s1 = self.emission_end(segment);
        let (a, b) = (from.max(s0), to.min(s1));
        if !(b >= a) {
            return 0.0;
        }
        let loops = if self.bursts.is_empty() {
            0.0
        } else if self.looping || self.looping_off.is_some() {
            (b - a) / self.duration + 2.0
        } else {
            1.0
        };
        let per_loop: u64 = self.bursts.iter().map(|e| e.count.min(burst_cap)).sum();
        let rate = match &self.rate_profile {
            Some(p) => p.count(self.animator_time(b)) - p.count(self.animator_time(a)),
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
                if self.prewarm_dropped(k) {
                    return;
                }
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
        let phantoms = self.prewarm_phantoms(from, tau);
        if !phantoms.is_empty() {
            for (k, birth) in phantoms {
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
            }
            out[first..].sort_by(|a, b| a.birth.total_cmp(&b.birth));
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
        let r = if u >= 0.0 {
            u
        } else {
            hash_random(self.seed, k, channel::LIFE)
        };
        let curve = self.initial.start_lifetime.as_ref();
        match &self.animated.start_lifetime {
            Some(a) => {
                let (scalar, min_scalar) = a.at(self.profile_time(birth), 0);
                curve_at_scalars(curve, self.loop_time(birth), r, scalar, min_scalar)
            }
            None => curve_at(curve, self.loop_time(birth), r),
        }
    }

    pub(super) fn cap_can_bind(&self) -> bool {
        if !self.emits {
            return false;
        }
        let span = self.life_max * (1.0 + self.slot_hold);
        let loops = if self.looping {
            let reachable = (LOOP_OVERLAP_HORIZON / self.duration).floor() + 1.0;
            (span / self.duration).ceil().clamp(1.0, reachable)
        } else {
            1.0
        };
        self.rate_const * span + self.burst_per_loop as f64 * loops > self.max_particles as f64
            || self.life_max > self.duration * 50.0
    }

    pub fn set_slot_hold(&mut self, lifetimes: f64) {
        if lifetimes == self.slot_hold {
            return;
        }
        self.slot_hold = lifetimes;
        self.cap_binds = self.cap_can_bind();
        self.schedule = None;
        self.schedule_until = -1.0;
        self.clear_cache();
    }

    pub fn slot_life_max(&self) -> f64 {
        self.life_max * (1.0 + self.slot_hold)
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
                let slot_end = t + lifetime * (1.0 + self.slot_hold);
                heap.push(std::cmp::Reverse(OrdF64(slot_end)));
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
                let slot_end = t + lifetime * (1.0 + self.slot_hold);
                heap.push(std::cmp::Reverse(OrdF64(slot_end)));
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
        for &(t, play) in events {
            if play && !playing {
                playing = true;
                start = t;
            } else if !play && playing {
                playing = false;
                if t > start {
                    segments.push((start, t, k_base));
                    k_base += SEGMENT_INDEX_STRIDE;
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

    /// An Animator's main.loop, `values[i]` written in the frame at `i * step` on its clock.
    pub fn set_looping_profile(&mut self, step: f64, values: &[f64]) {
        // ParticleSystemPropertyBinding: looping = |value| > 0.001
        let on: Vec<bool> = values.iter().map(|v| v.abs() > 0.001).collect();
        let mut off: Vec<(f64, f64)> = Vec::new();
        for (i, _) in on.iter().enumerate().filter(|(_, &v)| !v) {
            let lo = if i == 0 {
                f64::NEG_INFINITY
            } else {
                (i - 1) as f64 * step
            };
            let hi = if i + 1 == on.len() {
                f64::INFINITY
            } else {
                i as f64 * step
            };
            match off.last_mut() {
                Some(last) if last.1 == lo => last.1 = hi,
                _ => off.push((lo, hi)),
            }
        }
        self.looping_off = (step > 0.0 && on.iter().any(|&v| v != self.looping)).then_some(off);
        self.schedule = None;
        self.schedule_until = -1.0;
        self.clear_cache();
    }

    pub fn set_animator_origin(&mut self, origin: f64) {
        if origin == self.force_origin {
            return;
        }
        self.force_origin = origin;
        self.schedule = None;
        self.schedule_until = -1.0;
        self.clear_cache();
    }
}
