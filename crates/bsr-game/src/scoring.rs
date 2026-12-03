//! The score as the game's ScoreController counted it in the recorded session, replayed over the replay's frames:
//!
//! - Update: a wall entry (BSOR walls) is a Negative multiplier event and breaks the combo; a cut or miss (at its event
//!   time) spawns a scoring element and leaves the spawned notes waiting for one.
//! - LateUpdate: the elements, sorted by note time (ties by executionOrder: the max cut score, 100 000 for bad cuts and
//!   misses), take their multiplier event in order while `time < songTime + 0.15` or a spawned note before them still
//!   waits; each adds cutScore × multiplier (its max: maxCutScore × the max counter's multiplier).
//! - Good cut scores (CutScoreBuffer) from the recorded swing ratings and center distance.
//!
//! A good cut's score is added when its element takes its multiplier (the game adds it once the after-cut rating
//! finishes, a few tenths of a second later: the same total). Not modelled: the modifiers' total multiplier.
//!
//! Energy (GameEnergyCounter): starts at 0.5 (BE: a battery of 4 lives, IF: 1 life, both from 1). In LateUpdate, while
//! the head is in a wall, `-1.3 · deltaTime`, then the frame's note changes summed; it stops for good at 0. The head is
//! in a wall from a recorded entry (matched to the map's obstacle by its time and BeatLeader's `lineIndex · 100 + width`
//! id) until the frame its head point leaves the wall's bounds or the wall passes its avoided mark.
//!
//! For the UI, as the JS player defines them: the full-combo accuracy (a bad cut or miss counts as a cut at the accuracy
//! so far) and the longest run of 115 cuts.

use bsr_format::bsor::{NoteEventType, Replay, WallEvent};

use crate::level::Level;
use crate::movement::{AVOID_MARK_TIME_OFFSET, MISSED_TIME_OFFSET};
use crate::obstacles::ObstacleState;
use crate::timerow::{GameplayType, ScoringType};
use crate::umath::round_to_int;

/// ScoreModel.NoteScoreDefinition: (maxCenterDistanceCutScore, minBeforeCutScore, maxBeforeCutScore,
/// minAfterCutScore, maxAfterCutScore, fixedCutScore); None = Ignore.
pub fn score_definition(t: ScoringType) -> Option<[i32; 6]> {
    Some(match t {
        ScoringType::Ignore => return None,
        ScoringType::NoScore => [0, 0, 0, 0, 0, 0],
        ScoringType::Normal => [15, 0, 70, 0, 30, 0],
        ScoringType::ArcHead => [15, 0, 70, 30, 30, 0],
        ScoringType::ArcTail => [15, 70, 70, 0, 30, 0],
        ScoringType::ChainHead => [15, 0, 70, 0, 0, 0],
        ScoringType::ChainLink | ScoringType::ChainLinkArcHead => [0, 0, 0, 0, 0, 20],
        ScoringType::ArcHeadArcTail | ScoringType::ChainHeadArcTail | ScoringType::ChainHeadArcHeadArcTail => [15, 70, 70, 30, 30, 0],
        ScoringType::ChainHeadArcHead => [15, 0, 70, 30, 30, 0],
    })
}

/// NoteScoreDefinition.maxCutScore.
fn max_cut_score(d: &[i32; 6]) -> i32 {
    d[0] + d[2] + d[4] + d[5]
}

/// ScoreMultiplierCounter.
#[derive(Clone, Copy, Debug)]
struct MultiplierCounter {
    multiplier: i32,
    progress: i32,
    max_progress: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MultiplierEvent {
    Positive,
    Neutral,
    Negative,
}

impl MultiplierCounter {
    fn new() -> MultiplierCounter {
        MultiplierCounter { multiplier: 1, progress: 0, max_progress: 2 }
    }

    /// ProcessMultiplierEvent.
    fn process(&mut self, e: MultiplierEvent) {
        match e {
            MultiplierEvent::Positive if self.multiplier < 8 => {
                if self.progress < self.max_progress {
                    self.progress += 1;
                }
                if self.progress >= self.max_progress {
                    self.multiplier *= 2;
                    self.progress = 0;
                    self.max_progress = self.multiplier * 2;
                }
            }
            MultiplierEvent::Negative => {
                self.progress = 0;
                if self.multiplier > 1 {
                    self.multiplier /= 2;
                    self.max_progress = self.multiplier * 2;
                }
            }
            _ => {}
        }
    }

    fn normalized_progress(&self) -> f32 {
        self.progress as f32 / self.max_progress as f32
    }
}

/// Mathf.LerpUnclamped.
fn lerp_unclamped(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// A good cut's parts (before, after, center distance) and its total with the fixed score (CutScoreBuffer):
/// RoundToInt(LerpUnclamped(min, max, rating)) per part, RoundToInt(maxCenter · (1 − Clamp01(d / 0.3))). BeatLeader
/// records the swing ratings uncapped; SaberSwingRatingCounter caps both at 1.
pub fn cut_score(d: &[i32; 6], before_rating: f32, after_rating: f32, distance_to_center: f32) -> ([i32; 3], i32) {
    let (before_rating, after_rating) = (before_rating.min(1.0), after_rating.min(1.0));
    let center = round_to_int(d[0] as f32 * (1.0 - (distance_to_center / 0.3).clamp(0.0, 1.0)));
    let before = round_to_int(lerp_unclamped(d[1] as f32, d[2] as f32, before_rating));
    let after = round_to_int(lerp_unclamped(d[3] as f32, d[4] as f32, after_rating));
    ([before, after, center], before + after + center + d[5])
}

/// The scoring state from song time `time` on (until the next state).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScoreState {
    pub time: f32,
    /// ScoreController.multipliedScore and immediateMaxPossibleMultipliedScore.
    pub score: i32,
    pub max_score: i32,
    /// The multiplier and its progress to the next (0..1).
    pub multiplier: i32,
    pub multiplier_progress: f32,
    pub combo: i32,
    pub max_combo: i32,
    /// Bad cuts, misses (not bombs), bomb hits and wall entries so far.
    pub mistakes: i32,
    /// GameEnergyCounter.energy (0..1; a battery's lives left / lives).
    pub energy: f32,
    /// The full-combo accuracy (1 before any).
    pub fc_accuracy: f32,
}

impl ScoreState {
    /// The accuracy the game's HUD shows: score / max possible so far (1 before any).
    pub fn accuracy(&self) -> f32 {
        if self.max_score > 0 {
            self.score as f32 / self.max_score as f32
        } else {
            1.0
        }
    }
}

/// A scored note event: what the HUD shows when it lands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteScore {
    /// The replay event (index into [`crate::ReplayTrack::events`]) and its map note.
    pub event: u32,
    pub note: u32,
    /// The song time its multiplier was taken (LateUpdate).
    pub time: f32,
    /// Good cuts: before, after, center distance parts and the cut score; else zeros.
    pub parts: [i32; 3],
    pub cut_score: i32,
    pub multiplier: i32,
    /// The accuracy once it is added.
    pub accuracy: f32,
}

/// The energy rules of the recorded session (GameEnergyCounter.Start).
#[derive(Clone, Copy, Debug)]
struct EnergyRules {
    battery: bool,
    lives: u32,
    insta_fail: bool,
    start: f32,
}

impl EnergyRules {
    fn of(modifiers: &str) -> EnergyRules {
        let has = |m: &str| modifiers.split(',').any(|x| x.trim() == m);
        if has("IF") {
            EnergyRules { battery: true, lives: 1, insta_fail: true, start: 1.0 }
        } else if has("BE") {
            EnergyRules { battery: true, lives: 4, insta_fail: false, start: 1.0 }
        } else {
            EnergyRules { battery: false, lives: 4, insta_fail: false, start: 0.5 }
        }
    }
}

/// GameEnergyCounter's change of one note event: (cut / miss, gameplay type).
fn energy_change(event: NoteEventType, gameplay: GameplayType) -> f32 {
    let element = gameplay == GameplayType::BurstSliderElement;
    match (event, gameplay) {
        (NoteEventType::Bomb, _) | (NoteEventType::Bad, GameplayType::Bomb) => -0.15,
        (NoteEventType::Miss, GameplayType::Bomb) | (NoteEventType::Good, GameplayType::Bomb) => 0.0,
        (NoteEventType::Good, _) => if element { 0.002 } else { 0.01 },
        (NoteEventType::Bad, _) => if element { -0.025 } else { -0.1 },
        (NoteEventType::Miss, _) => if element { -0.03 } else { -0.15 },
        (NoteEventType::Other(_), _) => 0.0,
    }
}

/// Whether the head is in wall `o` at frame time `t` (PlayerHeadAndObstacleInteraction.RefreshIntersectingObstacles:
/// the head's world position in the wall transform's local bounds, until the wall passes its avoided mark).
fn head_in_obstacle(level: &Level, o: u32, t: f32, tracks: &mut crate::heck::TrackFrame) -> bool {
    let ob = &level.obstacles[o as usize];
    if t > ob.time + ob.duration + AVOID_MARK_TIME_OFFSET {
        return false;
    }
    let mut st = ObstacleState::default();
    let mut head = level.replay.head_position(t);
    let alive = match level.heck.as_deref() {
        Some(h) => {
            h.evaluate(t, &level.replay, &level.provider_inputs, tracks);
            if !h.player[crate::heck::PLAYER_ROOT].is_empty() {
                if let Some(m) = crate::noodle::player_matrix(&crate::noodle::FrameView { heck: h, frame: tracks }, crate::heck::PLAYER_ROOT) {
                    head = m.transform_point3(head);
                }
            }
            crate::obstacles::evaluate_noodle_obstacle(level, o, t, tracks, &mut st)
        }
        None => crate::obstacles::evaluate_obstacle(level, o, t, &mut st),
    };
    if !alive {
        return false;
    }
    // Bounds(center (0, h / 2, l / 2), size (w, h, l)).Contains: inclusive
    let p = st.world.inverse().transform_point3(head);
    let hw = st.render_width * 0.5;
    (-hw..=hw).contains(&p.x) && (0.0..=st.height).contains(&p.y) && (0.0..=st.length).contains(&p.z)
}

/// The map obstacles a recorded wall entry can be: BSOR `spawnTime` is the obstacle's time, `wallID` its `lineIndex ·
/// 100 + width` (all at that time when none has the id). The entry frame picks the one the head is in.
fn entry_candidates(level: &Level, w: &WallEvent) -> Vec<u32> {
    let near: Vec<u32> = (0..level.obstacles.len() as u32).filter(|&i| (level.obstacles[i as usize].time - w.spawn_time).abs() < 2e-3).collect();
    let by_id: Vec<u32> = near.iter().copied().filter(|&i| level.obstacles[i as usize].line_index * 100 + level.obstacles[i as usize].width == w.wall_id).collect();
    if by_id.is_empty() {
        near
    } else {
        by_id
    }
}

/// The replay's score over song time. Built on the frames received so far; a streamed replay's later frames continue
/// it ([`Scoring::extend`]).
#[derive(Clone, Debug)]
pub struct Scoring {
    states: Vec<ScoreState>,
    pub notes: Vec<NoteScore>,
    sim: Sim,
}

/// What a note event does to the combo (ComboController).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Combo {
    Good,
    Break,
    /// A bomb passed by.
    Keep,
}

/// A scoring element waiting for its multiplier.
#[derive(Clone, Copy, Debug)]
struct Element {
    time: f32,
    order: i32,
    event: u32,
    note: u32,
    multiplier_event: MultiplierEvent,
    best: MultiplierEvent,
    max_cut: i32,
    parts: [i32; 3],
    cut: i32,
    combo: Combo,
}

/// A spawned note waiting for its element; the heap's top is the earliest note time.
#[derive(Clone, Copy, Debug)]
struct Waiting {
    time: f32,
    until: f32,
}

impl PartialEq for Waiting {
    fn eq(&self, o: &Waiting) -> bool {
        self.cmp(o) == std::cmp::Ordering::Equal
    }
}
impl Eq for Waiting {}
impl PartialOrd for Waiting {
    fn partial_cmp(&self, o: &Waiting) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Waiting {
    // reversed: BinaryHeap is a max-heap
    fn cmp(&self, o: &Waiting) -> std::cmp::Ordering {
        o.time.total_cmp(&self.time).then(o.until.total_cmp(&self.until))
    }
}

/// The ScoreController / ComboController replay: its inputs (fixed at setup) and its state after the frames so far.
#[derive(Clone, Debug)]
struct Sim {
    /// The elements by event time.
    created: Vec<(f32, Element)>,
    /// (spawn time, waiting) by spawn time.
    spawns: Vec<(f32, Waiting)>,
    walls: Vec<f32>,
    counter: MultiplierCounter,
    max_counter: MultiplierCounter,
    pending: Vec<Element>,
    waiting: std::collections::BinaryHeap<Waiting>,
    state: ScoreState,
    next_created: usize,
    next_spawn: usize,
    next_wall: usize,
    /// The frames processed and the last one's time.
    frames: usize,
    last: f32,
    /// Energy: the note events' changes (event time, change) and the wall entries (time, candidate obstacles), both by
    /// time; the rules; the replay's timeScale.
    energy_changes: Vec<(f32, f32)>,
    entries: Vec<(f32, Vec<u32>)>,
    rules: EnergyRules,
    time_scale: f32,
    next_change: usize,
    next_entry: usize,
    /// The walls the head is in and since when (u32::MAX: an unmatched entry, for its frame only).
    inside: Vec<(u32, f32)>,
    /// Each finished stay in a wall: (the entry time, the frame time the head was out).
    dwells: Vec<(f32, f32)>,
    tracks: crate::heck::TrackFrame,
    reached0: bool,
    fail_time: Option<f32>,
    fc_score: f64,
    /// The current and the longest run of 115 cuts: (count, the first one's note time).
    streak: (u32, f32),
    max_streak: (u32, f32),
}

impl Sim {
    fn initial(&self) -> ScoreState {
        ScoreState { multiplier: 1, energy: self.rules.start, fc_accuracy: 1.0, ..ScoreState::default() }
    }

    fn reset(&mut self) {
        self.counter = MultiplierCounter::new();
        self.max_counter = MultiplierCounter::new();
        self.pending.clear();
        self.waiting.clear();
        self.state = self.initial();
        (self.next_created, self.next_spawn, self.next_wall, self.frames, self.last) = (0, 0, 0, 0, f32::NEG_INFINITY);
        (self.next_change, self.next_entry, self.reached0, self.fail_time, self.fc_score) = (0, 0, false, None, 0.0);
        self.inside.clear();
        self.dwells.clear();
        (self.streak, self.max_streak) = ((0, 0.0), (0, 0.0));
    }

    /// GameEnergyCounter.ProcessEnergyChange at frame time `t`.
    fn process_energy(&mut self, change: f32, t: f32) {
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

    /// GameEnergyCounter over frame `t`: the walls the head left (PlayerHeadAndObstacleInteraction.Update) and the
    /// frame's recorded entries, then LateUpdate's wall drain and the frame's note changes.
    fn energy_frame(&mut self, level: &Level, t: f32) {
        let dt = if self.last.is_finite() { (t - self.last) / self.time_scale } else { 0.0 };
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
            let o = pool.iter().copied().find(|&i| head_in_obstacle(level, i, t, &mut self.tracks)).or(pool.first().copied()).unwrap_or(u32::MAX);
            if o == u32::MAX || !inside.iter().any(|x| x.0 == o) {
                inside.push((o, self.entries[self.next_entry].0));
            }
            self.next_entry += 1;
        }
        let in_wall = !inside.is_empty();
        self.inside = inside;
        let mut change = 0.0f32;
        while self.next_change < self.energy_changes.len() && self.energy_changes[self.next_change].0 <= t {
            change += self.energy_changes[self.next_change].1;
            self.next_change += 1;
        }
        if in_wall {
            self.process_energy(dt * -1.3, t);
        }
        // !Mathf.Approximately(change, 0): Mathf.Epsilon is the smallest denormal, so any non-zero sum
        if change != 0.0 {
            self.process_energy(change, t);
        }
    }

    /// One frame at song time `t`: Update (wall entries, this frame's cuts and misses), then LateUpdate. Returns whether
    /// the state changed; the elements that took their multiplier go to `scored`.
    fn frame(&mut self, level: &Level, t: f32, scored: &mut Vec<NoteScore>) -> bool {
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
            let at = self.pending.partition_point(|p| (p.time, p.order) <= (el.time, el.order));
            self.pending.insert(at, el);
            self.next_created += 1;
        }
        // _sortedNoteTimesWithoutScoringElements[0]: the earliest spawned note still waiting for its element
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
        while k < self.pending.len() && (self.pending[k].time < window || self.pending[k].time > num) {
            let el = self.pending[k];
            self.counter.process(el.multiplier_event);
            if el.best == MultiplierEvent::Positive {
                self.max_counter.process(MultiplierEvent::Positive);
            }
            if el.max_cut > 0 {
                let good = el.combo == Combo::Good;
                // the full-combo score: a bad cut or miss as a cut at the accuracy so far
                let fc_cut = if good { el.cut as f64 } else { st.accuracy() as f64 * el.max_cut as f64 };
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
            scored.push(NoteScore { event: el.event, note: el.note, time: t, parts: el.parts, cut_score: el.cut, multiplier: self.counter.multiplier, accuracy: st.accuracy() });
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

impl Scoring {
    /// Replays the scoring over `level`'s frames so far; `replay` gives the cut ratings and the wall entries.
    pub fn new(level: &Level, replay: &Replay) -> Scoring {
        let track = &level.replay;
        let mut created: Vec<(f32, Element)> = Vec::new();
        // per note: the song time of its cut / miss event (infinity: none)
        let mut event_time = vec![f32::INFINITY; level.notes.len()];
        for (e, ev) in track.events.iter().enumerate() {
            let Some(ni) = level.event_note(e) else { continue };
            let n = &level.notes[ni as usize];
            // the scoring type the recorded session used (its game version's rules: the combined chain / arc types came
            // later), from the BeatLeader id form the event matched
            let scoring = level.event_scoring(e).unwrap_or(n.scoring);
            let Some(def) = score_definition(scoring) else { continue };
            event_time[ni as usize] = event_time[ni as usize].min(ev.event_time);
            let max_cut = max_cut_score(&def);
            let scored = !matches!(scoring, ScoringType::NoScore);
            let (multiplier_event, best, order, parts, cut) = match ev.event_type {
                NoteEventType::Good => {
                    let c = replay.notes.get(ev.index as usize).and_then(|x| x.cut.as_ref());
                    let (parts, cut) = c.map_or(([0; 3], 0), |c| cut_score(&def, c.before_cut_rating, c.after_cut_rating, c.cut_distance_to_center));
                    let m = if scored { MultiplierEvent::Positive } else { MultiplierEvent::Neutral };
                    (m, m, max_cut, parts, cut)
                }
                // bad cuts and bomb hits (BadCutScoringElement: NoScore -> Negative, no best), misses (MissScoringElement:
                // NoScore -> Neutral)
                NoteEventType::Bad | NoteEventType::Bomb => {
                    (MultiplierEvent::Negative, if scored { MultiplierEvent::Positive } else { MultiplierEvent::Neutral }, 100_000, [0; 3], 0)
                }
                NoteEventType::Miss => {
                    if scored {
                        (MultiplierEvent::Negative, MultiplierEvent::Positive, 100_000, [0; 3], 0)
                    } else {
                        (MultiplierEvent::Neutral, MultiplierEvent::Neutral, 100_000, [0; 3], 0)
                    }
                }
                NoteEventType::Other(_) => continue,
            };
            // ComboController: a good cut counts, a bad cut / bomb hit / missed note breaks it, a passed bomb does not
            let combo = match ev.event_type {
                NoteEventType::Good => Combo::Good,
                NoteEventType::Miss if n.gameplay == GameplayType::Bomb => Combo::Keep,
                _ => Combo::Break,
            };
            created.push((ev.event_time, Element { time: n.time, order, event: e as u32, note: ni, multiplier_event, best, max_cut, parts, cut, combo }));
        }
        created.sort_by(|a, b| a.0.total_cmp(&b.0));
        // HandleNoteWasSpawned (scoring type not Ignore): waiting until its event (a note without one, a bomb passed by:
        // its missed marker)
        let mut spawns: Vec<(f32, Waiting)> = level
            .notes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.spawn_time.is_finite() && score_definition(n.scoring).is_some())
            .map(|(i, n)| {
                let until = if event_time[i].is_finite() { event_time[i] } else { n.time + MISSED_TIME_OFFSET };
                (n.spawn_time, Waiting { time: n.time, until })
            })
            .collect();
        spawns.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut walls: Vec<f32> = replay.walls.iter().map(|w| w.time).collect();
        walls.sort_by(f32::total_cmp);
        // GameEnergyCounter's inputs: every note event's change (an unmatched event as a color note / bomb), the wall
        // entries with their obstacles
        let mut energy_changes: Vec<(f32, f32)> = track
            .events
            .iter()
            .enumerate()
            .map(|(e, ev)| {
                let gameplay = level.event_note(e).map_or(if ev.is_bomb { GameplayType::Bomb } else { GameplayType::Normal }, |n| level.notes[n as usize].gameplay);
                (ev.event_time, energy_change(ev.event_type, gameplay))
            })
            .filter(|c| c.1 != 0.0)
            .collect();
        energy_changes.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut entries: Vec<(f32, Vec<u32>)> = replay.walls.iter().map(|w| (w.time, entry_candidates(level, w))).collect();
        entries.sort_by(|a, b| a.0.total_cmp(&b.0));
        let rules = EnergyRules::of(&replay.info.modifiers);
        let mut sim = Sim {
            created,
            spawns,
            walls,
            counter: MultiplierCounter::new(),
            max_counter: MultiplierCounter::new(),
            pending: Vec::new(),
            waiting: Default::default(),
            state: ScoreState::default(),
            next_created: 0,
            next_spawn: 0,
            next_wall: 0,
            frames: 0,
            last: f32::NEG_INFINITY,
            energy_changes,
            entries,
            rules,
            time_scale: if track.time_scale > 0.0 { track.time_scale } else { 1.0 },
            next_change: 0,
            next_entry: 0,
            inside: Vec::new(),
            dwells: Vec::new(),
            tracks: Default::default(),
            reached0: false,
            fail_time: None,
            fc_score: 0.0,
            streak: (0, 0.0),
            max_streak: (0, 0.0),
        };
        sim.state = sim.initial();
        let mut out = Scoring { states: Vec::new(), notes: Vec::new(), sim };
        out.extend(level, &track.times);
        out
    }

    /// Continues over the frames `level` received since (`frames` = every frame song time so far, ascending); frames
    /// inserted before the last one processed replay it from the start.
    pub fn extend(&mut self, level: &Level, frames: &[f32]) {
        let sim = &mut self.sim;
        let consistent = sim.frames <= frames.len() && (sim.frames == 0 || frames[sim.frames - 1].to_bits() == sim.last.to_bits());
        if !consistent {
            sim.reset();
            self.states.clear();
            self.notes.clear();
        }
        for &t in &frames[self.sim.frames..] {
            if self.sim.frame(level, t, &mut self.notes) || self.states.is_empty() {
                self.states.push(self.sim.state);
            }
        }
    }

    /// The score and max possible score once every element took its multiplier (the frames after the last one so far).
    pub fn final_scores(&self, level: &Level) -> (i32, i32) {
        let mut sim = self.sim.clone();
        sim.frame(level, f32::INFINITY, &mut Vec::new());
        (sim.state.score, sim.state.max_score)
    }

    /// The state at song time `t` (the last change at or before it).
    pub fn at(&self, t: f32) -> ScoreState {
        let i = self.states.partition_point(|s| s.time <= t);
        i.checked_sub(1).map_or(self.sim.initial(), |i| self.states[i])
    }

    /// When the energy reached 0 in the frames so far (the game fails the level there unless No Fail).
    pub fn fail_time(&self) -> Option<f32> {
        self.sim.fail_time
    }

    /// The longest run of 115 cuts so far: (count, the first one's note time); None without one.
    pub fn max_streak(&self) -> Option<(u32, f32)> {
        (self.sim.max_streak.0 > 0).then_some(self.sim.max_streak)
    }

    /// Every state change so far (the timeline's accuracy graph).
    pub fn states(&self) -> &[ScoreState] {
        &self.states
    }

    /// Each finished stay in a wall so far: (the recorded entry time, the frame time the head was out). BeatLeader
    /// records the energy of the frame before the exit (headDidLeaveObstacleEvent, before that frame's LateUpdate).
    pub fn dwells(&self) -> &[(f32, f32)] {
        &self.sim.dwells
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiplier_ladder() {
        let mut c = MultiplierCounter::new();
        let mut seen = Vec::new();
        for _ in 0..14 {
            c.process(MultiplierEvent::Positive);
            seen.push(c.multiplier);
        }
        // x2 after 2, x4 after 4 more, x8 after 8 more
        assert_eq!(seen, [1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 4, 4, 4, 8]);
        c.process(MultiplierEvent::Negative);
        assert_eq!((c.multiplier, c.progress, c.max_progress), (4, 0, 8));
    }

    #[test]
    fn cut_scores() {
        let normal = score_definition(ScoringType::Normal).unwrap();
        assert_eq!(cut_score(&normal, 1.0, 1.0, 0.0), ([70, 30, 15], 115));
        // RoundToInt rounds half to even: 0.5 · 15 = 7.5 -> 8, 0.5 · 30 = 15, 0.5 · 70 = 35
        assert_eq!(cut_score(&normal, 0.5, 0.5, 0.15).0, [35, 15, 8]);
        let link = score_definition(ScoringType::ChainLink).unwrap();
        assert_eq!(cut_score(&link, 0.3, 0.9, 0.2).1, 20);
        let arc_tail = score_definition(ScoringType::ArcTail).unwrap();
        assert_eq!(cut_score(&arc_tail, 0.0, 1.0, 0.0).0[0], 70);
    }
}
