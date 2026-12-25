use super::{
    head_in_obstacle, Combo, Element, EnergyRules, MultiplierCounter, MultiplierEvent, NoteScore,
    ScoreState, StartState, Waiting,
};
use crate::level::Level;

/// The ScoreController / ComboController replay: its inputs
#[derive(Clone, Debug)]
pub(super) struct Sim {
    pub(super) created: Vec<(f32, Element)>,
    pub(super) spawns: Vec<(f32, Waiting)>,
    pub(super) walls: Vec<f32>,
    pub(super) counter: MultiplierCounter,
    pub(super) max_counter: MultiplierCounter,
    pub(super) start: Option<StartState>,
    pub(super) pending: Vec<Element>,
    pub(super) waiting: std::collections::BinaryHeap<Waiting>,
    pub(super) state: ScoreState,
    pub(super) next_created: usize,
    pub(super) next_spawn: usize,
    pub(super) next_wall: usize,
    pub(super) frames: usize,
    pub(super) last: f32,
    pub(super) energy_changes: Vec<(f32, f32)>,
    pub(super) entries: Vec<(f32, Vec<u32>)>,
    pub(super) rules: EnergyRules,
    pub(super) time_scale: f32,
    pub(super) next_change: usize,
    pub(super) next_entry: usize,
    pub(super) inside: Vec<(u32, f32)>,
    pub(super) dwells: Vec<(f32, f32)>,
    pub(super) tracks: crate::heck::TrackFrame,
    pub(super) reached0: bool,
    pub(super) fail_time: Option<f32>,
    pub(super) fc_score: f64,
    pub(super) streak: (u32, f32),
    pub(super) max_streak: (u32, f32),
}

impl Sim {
    pub(super) fn initial(&self) -> ScoreState {
        let Some(start) = self.start else {
            return ScoreState {
                multiplier: 1,
                energy: self.rules.start,
                fc_accuracy: 1.0,
                ..ScoreState::default()
            };
        };
        let counter = self.counters().0;
        ScoreState {
            score: start.score,
            max_score: start.max_score,
            multiplier: counter.multiplier,
            multiplier_progress: counter.normalized_progress(),
            combo: start.combo,
            max_combo: start.max_combo,
            mistakes: start.mistakes,
            energy: start.energy.unwrap_or(self.rules.start),
            fc_accuracy: if start.max_score > 0 {
                (self.start_fc_score() / start.max_score as f64) as f32
            } else {
                1.0
            },
            ..ScoreState::default()
        }
    }

    /// The multiplier counter and the full-combo one the recording starts with.
    fn counters(&self) -> (MultiplierCounter, MultiplierCounter) {
        match self.start {
            Some(s) => (
                MultiplierCounter::at(s.multiplier, s.multiplier_progress),
                MultiplierCounter::at(s.max_multiplier, 0),
            ),
            None => (MultiplierCounter::new(), MultiplierCounter::new()),
        }
    }

    fn start_fc_score(&self) -> f64 {
        self.start.map_or(0.0, |s| s.fc_score.unwrap_or(s.score as f64))
    }

    pub(super) fn reset(&mut self) {
        (self.counter, self.max_counter) = self.counters();
        self.pending.clear();
        self.waiting.clear();
        self.state = self.initial();
        (
            self.next_created,
            self.next_spawn,
            self.next_wall,
            self.frames,
            self.last,
        ) = (0, 0, 0, 0, f32::NEG_INFINITY);
        (
            self.next_change,
            self.next_entry,
            self.reached0,
            self.fail_time,
            self.fc_score,
        ) = (0, 0, false, None, self.start_fc_score());
        self.inside.clear();
        self.dwells.clear();
        (self.streak, self.max_streak) = ((0, 0.0), (0, 0.0));
    }

    /// GameEnergyCounter.ProcessEnergyChange at frame time `t`.
    pub(super) fn process_energy(&mut self, change: f32, t: f32) {
        let st = &mut self.state;
        if self.reached0 {
            return;
        }
        if change < 0.0 {
            if st.energy <= 0.0 {
                return;
            }
            if self.rules.insta_fail {
                st.energy = 0.0;
            } else if self.rules.battery {
                st.energy -= 1.0 / self.rules.lives as f32;
            } else {
                st.energy += change;
            }
            if st.energy <= 1e-5 {
                st.energy = 0.0;
                self.reached0 = true;
                self.fail_time = Some(t);
            }
        } else if !self.rules.battery {
            if st.energy >= 1.0 {
                return;
            }
            st.energy = (st.energy + change).min(1.0);
        }
    }

    /// GameEnergyCounter over frame `t`: the walls the head left, the frame's entries
    pub(super) fn energy_frame(&mut self, level: &Level, t: f32) {
        let dt = if self.last.is_finite() {
            (t - self.last) / self.time_scale
        } else {
            0.0
        };
        let mut inside = std::mem::take(&mut self.inside);
        inside.retain(|&(o, since)| {
            let stays = o != u32::MAX && head_in_obstacle(level, o, t, &mut self.tracks);
            if !stays {
                self.dwells.push((since, t));
            }
            stays
        });
        while self.next_entry < self.entries.len() && self.entries[self.next_entry].0 <= t {
            let pool = &self.entries[self.next_entry].1;
            let o = pool
                .iter()
                .copied()
                .find(|&i| head_in_obstacle(level, i, t, &mut self.tracks))
                .or(pool.first().copied())
                .unwrap_or(u32::MAX);
            if o == u32::MAX || !inside.iter().any(|x| x.0 == o) {
                inside.push((o, self.entries[self.next_entry].0));
            }
            self.next_entry += 1;
        }
        let in_wall = !inside.is_empty();
        self.inside = inside;
        let mut change = 0.0f32;
        while self.next_change < self.energy_changes.len()
            && self.energy_changes[self.next_change].0 <= t
        {
            change += self.energy_changes[self.next_change].1;
            self.next_change += 1;
        }
        if in_wall {
            self.process_energy(dt * -1.3, t);
        }
        // !Mathf.Approximately(change, 0): Mathf.Epsilon is the smallest denormal
        if change != 0.0 {
            self.process_energy(change, t);
        }
    }

    /// One frame: Update (wall entries, cuts and misses), then LateUpdate
    pub(super) fn frame(&mut self, level: &Level, t: f32, scored: &mut Vec<NoteScore>) -> bool {
        let before = self.state;
        self.energy_frame(level, t);
        let st = &mut self.state;
        while self.next_wall < self.walls.len() && self.walls[self.next_wall] <= t {
            // headDidEnterObstaclesEvent: ScoreController (Negative) and ComboController
            self.counter.process(MultiplierEvent::Negative);
            st.combo = 0;
            st.mistakes += 1;
            self.next_wall += 1;
        }
        while self.next_created < self.created.len() && self.created[self.next_created].0 <= t {
            let el = self.created[self.next_created].1;
            match el.combo {
                Combo::Good => {
                    st.combo += 1;
                    st.max_combo = st.max_combo.max(st.combo);
                }
                Combo::Break => {
                    st.combo = 0;
                    st.mistakes += 1;
                }
                Combo::Keep => {}
            }
            // InsertIntoSortedListFromEnd: after the equal ones
            let at = self
                .pending
                .partition_point(|p| (p.time, p.order) <= (el.time, el.order));
            self.pending.insert(at, el);
            self.next_created += 1;
        }
        // _sortedNoteTimesWithoutScoringElements[0]
        while self.next_spawn < self.spawns.len() && self.spawns[self.next_spawn].0 <= t {
            self.waiting.push(self.spawns[self.next_spawn].1);
            self.next_spawn += 1;
        }
        while self.waiting.peek().is_some_and(|w| w.until <= t) {
            self.waiting.pop();
        }
        let num = self.waiting.peek().map_or(f32::MAX, |w| w.time);
        let window = t + 0.15;
        let mut k = 0;
        while k < self.pending.len()
            && (self.pending[k].time < window || self.pending[k].time > num)
        {
            let el = self.pending[k];
            self.counter.process(el.multiplier_event);
            if el.best == MultiplierEvent::Positive {
                self.max_counter.process(MultiplierEvent::Positive);
            }
            if el.max_cut > 0 {
                let good = el.combo == Combo::Good;
                let fc_cut = if good {
                    el.cut as f64
                } else {
                    st.accuracy() as f64 * el.max_cut as f64
                };
                self.fc_score += fc_cut * self.max_counter.multiplier as f64;
                st.score += el.cut * self.counter.multiplier;
                st.max_score += el.max_cut * self.max_counter.multiplier;
                st.fc_accuracy = (self.fc_score / st.max_score as f64) as f32;
                if el.max_cut == 115 || !good {
                    if good && el.cut == 115 {
                        if self.streak.0 == 0 {
                            self.streak.1 = el.time;
                        }
                        self.streak.0 += 1;
                        if self.streak.0 > self.max_streak.0 {
                            self.max_streak = self.streak;
                        }
                    } else {
                        self.streak = (0, 0.0);
                    }
                }
            }
            scored.push(NoteScore {
                event: el.event,
                note: el.note,
                time: t,
                parts: el.parts,
                cut_score: el.cut,
                multiplier: self.counter.multiplier,
                accuracy: st.accuracy(),
            });
            k += 1;
        }
        self.pending.drain(..k);
        st.multiplier = self.counter.multiplier;
        st.multiplier_progress = self.counter.normalized_progress();
        st.time = t;
        self.frames += 1;
        self.last = t;
        let mut a = *st;
        a.time = before.time;
        a != before
    }
}
