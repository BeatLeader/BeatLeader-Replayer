use super::batch_slot::NOMINAL_FRAME;
use super::emission::Schedule;
use super::game_random::BatchTable;
use super::stepped_path::MAX_PARTICLE_DT;
use super::{Sim, SCHEDULE_LIMIT};

const PERCENT_CAP: f32 = 100.00001;

struct Steps {
    schedule: Schedule,
    live: Vec<(f32, f32)>,
    time: f32,
    leftover: f32,
    delay: f32,
    count: u64,
    block: i64,
}

impl Sim {
    pub(super) fn frame_steps_modelled(&self) -> bool {
        self.looping
            && self.slot_hold == 0.0
            && self.looping_off.is_none()
            && (!self.prewarm || (!self.procedural_prewarm() && self.start_delay == 0.0))
            && self.rate_profile.is_none()
            && self.bursts.is_empty()
            && self.sub_emitter.is_none()
            && self.segments()[..] == [(self.start_delay, f64::INFINITY, 0)]
    }

    /// Update1Incremental in float32: a step kills, then starts the youngest emissions that fit.
    pub(super) fn frame_schedule(&mut self, frames: &[f64], shift: f64, until: f64) -> BatchTable {
        self.schedule_until = until;
        self.clear_cache();
        let empty = || BatchTable {
            first_index: 0,
            block_offset: Vec::new(),
            lane: Vec::new(),
        };
        let mut st = Steps {
            schedule: Schedule {
                births: Vec::new(),
                lifetimes: Vec::new(),
                indices: Vec::new(),
            },
            live: Vec::new(),
            time: 0.0,
            leftover: 0.0,
            delay: self.start_delay as f32,
            count: 0,
            block: 0,
        };
        let bound = self.rate_const * until;
        if bound > SCHEDULE_LIMIT {
            self.mark_over_limit("emission schedule", bound, SCHEDULE_LIMIT);
            self.schedule = Some(st.schedule);
            self.schedule_until = f64::INFINITY;
            return empty();
        }
        if let Some(g) = self.game_sequence.as_mut() {
            g.batch_table = Some(empty());
        }
        let (mut prev, mut rest) = (0.0, 0.0f32);
        if self.prewarm {
            // BeginUpdate's prewarm: one update over the start lifetime's maximum
            rest = self.prewarm_span as f32;
            let (sub, from_rest) = (particle_step(rest), st.time == 0.0);
            self.incremental(&mut st, &mut rest, sub, from_rest);
            prev = self.prewarm_span;
        }
        let run_end = frames.last().map_or(0.0, |&f| f + shift).max(prev);
        let mut ends: Vec<f64> = frames
            .iter()
            .map(|&f| f + shift)
            .filter(|&e| e > prev && e <= until + 1e-6)
            .collect();
        if run_end < until {
            let n = ((until - run_end) / NOMINAL_FRAME).ceil() as usize;
            ends.extend((1..=n).map(|i| run_end + i as f64 * NOMINAL_FRAME));
        }
        for end in ends {
            let dt = (end - prev) as f32;
            prev = end;
            let sub = particle_step(dt);
            if !(sub >= 1e-5) {
                continue;
            }
            let from_rest = st.time == 0.0;
            rest += dt;
            self.incremental(&mut st, &mut rest, sub, from_rest);
        }
        self.schedule = Some(st.schedule);
        self.game_sequence
            .as_ref()
            .and_then(|g| g.batch_table.clone())
            .unwrap_or_else(empty)
    }

    /// Large remainders (a prewarm, a long hitch) step at least 1 s above 10 s left, 0.2 s above 5.
    fn incremental(&mut self, st: &mut Steps, rest: &mut f32, sub: f32, from_rest: bool) {
        let duration = self.duration as f32;
        let mut step = sub;
        while *rest >= 1e-6 {
            step = if *rest > 10.0 {
                if step > 1.0 {
                    step
                } else {
                    duration.min(1.0)
                }
            } else if *rest > 5.0 {
                if step > 0.2 {
                    step
                } else {
                    duration.min(0.2)
                }
            } else {
                rest.min(sub)
            };
            self.frame_step(st, step, from_rest);
            *rest -= step;
        }
    }

    fn frame_step(&mut self, st: &mut Steps, step: f32, from_rest: bool) {
        let (rate, duration, cap) = (
            self.rate_const as f32,
            self.duration as f32,
            self.max_particles,
        );
        let mut t0 = st.time.min(duration);
        if !(duration > step) {
            t0 += 1e-6;
        }
        if step > st.delay {
            st.time += step - st.delay;
            while st.time >= duration {
                st.time -= duration;
            }
        }
        let advance = 100.0 * step;
        for (p, inv) in st.live.iter_mut() {
            if *p <= 100.0 {
                *p = (*inv * advance + *p).min(PERCENT_CAP);
            }
        }
        st.live.retain(|&(p, _)| p <= 100.0);
        let mut span = step;
        if from_rest && st.delay > 0.0 {
            span = (step - st.delay).max(0.0);
            st.delay = (st.delay - step).max(0.0);
        }
        if !(span > 0.0) {
            return;
        }
        let time = st.time;
        let to_emit = if t0 > time {
            rate * time.max(0.0) + rate * (duration - t0)
        } else {
            rate * (time - t0)
        };
        let total = to_emit + st.leftover;
        st.leftover = total - total.trunc();
        let n = total.trunc() as u64;
        let per = if to_emit >= 1e-4 { 1.0 / to_emit } else { 1.0 };
        let k = (n as usize).min(cap.saturating_sub(st.live.len()));
        let segment = (self.start_delay, f64::INFINITY, 0);
        for lane in (0..k).rev() {
            let index = st.count + n - 1 - lane as u64;
            let i = st.schedule.births.len();
            let table = self
                .game_sequence
                .as_mut()
                .and_then(|g| g.batch_table.as_mut());
            if let Some(table) = table {
                table
                    .block_offset
                    .push((st.block + (lane / 4) as i64 - i as i64) as i32);
                table.lane.push((lane % 4) as u8);
            }
            let birth = self.rate_birth(segment, index as i64);
            let life = self.lifetime_of(index, birth, Some(i)) as f32;
            let frac = ((lane as f32 + st.leftover) * per).clamp(1e-6, 1.0);
            let inv = inverse_lifetime(life);
            st.live
                .push(((inv * (span * frac * 100.0)).min(PERCENT_CAP), inv));
            st.schedule.births.push(birth);
            st.schedule.lifetimes.push(life);
            st.schedule.indices.push(index);
        }
        st.block += k.div_ceil(4) as i64;
        st.count += n;
    }
}

fn particle_step(dt: f32) -> f32 {
    let max = MAX_PARTICLE_DT as f32;
    if dt > max {
        dt / (dt / max).ceil()
    } else {
        dt
    }
}

/// InitialModule::Start: rcpps then two Newton steps (the exact quotient stands in for rcpps).
fn inverse_lifetime(life: f32) -> f32 {
    let life = life.max(1e-5);
    let x0 = 1.0 / life;
    let x1 = x0 * (2.000_000_2 - life * x0);
    x1 * (2.0 - life * x1)
}
