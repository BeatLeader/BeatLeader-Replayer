//! ScoreController / ComboController / GameEnergyCounter as the recorded session counted

pub mod cut_sounds;
pub mod hit_scores;
mod simulation;
use simulation::Sim;

use bsr_format::bsor::{NoteEventType, Replay, WallEvent};

use crate::level::movement::{AVOID_MARK_TIME_OFFSET, MISSED_TIME_OFFSET};
use crate::level::time_rows::{GameplayType, ScoringType};
use crate::level::Level;
use crate::objects::obstacles::ObstacleState;
use crate::unity_math::round_to_int;

/// ScoreModel.NoteScoreDefinition
pub fn score_definition(t: ScoringType) -> Option<[i32; 6]> {
    Some(match t {
        ScoringType::Ignore => return None,
        ScoringType::NoScore => [0, 0, 0, 0, 0, 0],
        ScoringType::Normal => [15, 0, 70, 0, 30, 0],
        ScoringType::ArcHead => [15, 0, 70, 30, 30, 0],
        ScoringType::ArcTail => [15, 70, 70, 0, 30, 0],
        ScoringType::ChainHead => [15, 0, 70, 0, 0, 0],
        ScoringType::ChainLink | ScoringType::ChainLinkArcHead => [0, 0, 0, 0, 0, 20],
        ScoringType::ArcHeadArcTail
        | ScoringType::ChainHeadArcTail
        | ScoringType::ChainHeadArcHeadArcTail => [15, 70, 70, 30, 30, 0],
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
        MultiplierCounter {
            multiplier: 1,
            progress: 0,
            max_progress: 2,
        }
    }

    /// A counter partway up the ladder: `multiplier` rounds down to 1, 2, 4 or 8.
    fn at(multiplier: i32, progress: i32) -> MultiplierCounter {
        let multiplier = [8, 4, 2].into_iter().find(|&m| multiplier >= m).unwrap_or(1);
        let max_progress = multiplier * 2;
        MultiplierCounter {
            multiplier,
            progress: if multiplier == 8 { 0 } else { progress.clamp(0, max_progress - 1) },
            max_progress,
        }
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

/// Where a recording that begins partway through a play (a clip cut out of it) picks up: the controllers' state at
/// its first frame, from the BSOR custom data [`StartState::KEY`] (JSON with the camelCase field names). Without it a
/// recording starts as the game does, at nothing with full multiplier progress ahead.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StartState {
    pub score: i32,
    pub max_score: i32,
    pub combo: i32,
    pub max_combo: i32,
    pub mistakes: i32,
    pub multiplier: i32,
    /// Notes toward the next multiplier.
    pub multiplier_progress: i32,
    /// The multiplier a full combo would have reached, for the max score.
    pub max_multiplier: i32,
    pub energy: Option<f32>,
    /// The score a full combo would have had; the score when absent.
    pub fc_score: Option<f64>,
}

impl StartState {
    pub const KEY: &'static str = "replayx:start-state";

    pub fn of(replay: &Replay) -> Option<StartState> {
        StartState::parse(replay.custom_data(StartState::KEY)?)
    }

    pub fn parse(bytes: &[u8]) -> Option<StartState> {
        let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
        let object = value.as_object()?;
        let int = |key: &str| {
            object
                .get(key)
                .and_then(serde_json::Value::as_f64)
                .filter(|n| n.is_finite() && *n >= 0.0)
                .map_or(0, |n| n.min(i32::MAX as f64) as i32)
        };
        let number = |key: &str| object.get(key).and_then(serde_json::Value::as_f64).filter(|n| n.is_finite());
        let multiplier = int("multiplier").max(1);
        Some(StartState {
            score: int("score"),
            max_score: int("maxScore"),
            combo: int("combo"),
            max_combo: int("maxCombo").max(int("combo")),
            mistakes: int("mistakes"),
            multiplier,
            multiplier_progress: int("multiplierProgress"),
            max_multiplier: if object.contains_key("maxMultiplier") { int("maxMultiplier").max(1) } else { 8 },
            energy: number("energy").map(|e| e.clamp(0.0, 1.0) as f32),
            fc_score: number("fcScore").filter(|n| *n >= 0.0),
        })
    }
}

/// Mathf.LerpUnclamped.
fn lerp_unclamped(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// CutScoreBuffer: (before, after, center distance) and the total with the fixed score.
pub fn cut_score(
    d: &[i32; 6],
    before_rating: f32,
    after_rating: f32,
    distance_to_center: f32,
) -> ([i32; 3], i32) {
    let (before_rating, after_rating) = (before_rating.min(1.0), after_rating.min(1.0));
    let center = round_to_int(d[0] as f32 * (1.0 - (distance_to_center / 0.3).clamp(0.0, 1.0)));
    let before = round_to_int(lerp_unclamped(d[1] as f32, d[2] as f32, before_rating));
    let after = round_to_int(lerp_unclamped(d[3] as f32, d[4] as f32, after_rating));
    ([before, after, center], before + after + center + d[5])
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScoreState {
    pub time: f32,
    /// ScoreController.multipliedScore and immediateMaxPossibleMultipliedScore.
    pub score: i32,
    pub max_score: i32,
    pub multiplier: i32,
    pub multiplier_progress: f32,
    pub combo: i32,
    pub max_combo: i32,
    pub mistakes: i32,
    /// GameEnergyCounter.energy (0..1; a battery's lives left / lives).
    pub energy: f32,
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteScore {
    pub event: u32,
    pub note: u32,
    /// The song time its multiplier was taken (LateUpdate).
    pub time: f32,
    pub parts: [i32; 3],
    pub cut_score: i32,
    pub multiplier: i32,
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
            EnergyRules {
                battery: true,
                lives: 1,
                insta_fail: true,
                start: 1.0,
            }
        } else if has("BE") {
            EnergyRules {
                battery: true,
                lives: 4,
                insta_fail: false,
                start: 1.0,
            }
        } else {
            EnergyRules {
                battery: false,
                lives: 4,
                insta_fail: false,
                start: 0.5,
            }
        }
    }
}

/// GameEnergyCounter's change of one note event: (cut / miss, gameplay type).
fn energy_change(event: NoteEventType, gameplay: GameplayType) -> f32 {
    let element = gameplay == GameplayType::BurstSliderElement;
    match (event, gameplay) {
        (NoteEventType::Bomb, _) | (NoteEventType::Bad, GameplayType::Bomb) => -0.15,
        (NoteEventType::Miss, GameplayType::Bomb) | (NoteEventType::Good, GameplayType::Bomb) => {
            0.0
        }
        (NoteEventType::Good, _) => {
            if element {
                0.002
            } else {
                0.01
            }
        }
        (NoteEventType::Bad, _) => {
            if element {
                -0.025
            } else {
                -0.1
            }
        }
        (NoteEventType::Miss, _) => {
            if element {
                -0.03
            } else {
                -0.15
            }
        }
        (NoteEventType::Other(_), _) => 0.0,
    }
}

/// PlayerHeadAndObstacleInteraction.RefreshIntersectingObstacles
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
                if let Some(m) = crate::heck::noodle::player_matrix(
                    &crate::heck::noodle::FrameView {
                        heck: h,
                        frame: tracks,
                    },
                    crate::heck::PLAYER_ROOT,
                ) {
                    head = m.transform_point3(head);
                }
            }
            crate::objects::obstacles::evaluate_noodle_obstacle(level, o, t, tracks, &mut st)
        }
        None => crate::objects::obstacles::evaluate_obstacle(level, o, t, &mut st),
    };
    if !alive {
        return false;
    }
    let p = st.world.inverse().transform_point3(head);
    let hw = st.render_width * 0.5;
    (-hw..=hw).contains(&p.x)
        && (0.0..=st.height).contains(&p.y)
        && (0.0..=st.length).contains(&p.z)
}

/// The map obstacles a recorded wall entry can be: BSOR `spawnTime` = the obstacle's time, `wallID`
fn entry_candidates(level: &Level, w: &WallEvent) -> Vec<u32> {
    let near: Vec<u32> = (0..level.obstacles.len() as u32)
        .filter(|&i| (level.obstacles[i as usize].time - w.spawn_time).abs() < 2e-3)
        .collect();
    let by_id: Vec<u32> = near
        .iter()
        .copied()
        .filter(|&i| {
            level.obstacles[i as usize].line_index * 100 + level.obstacles[i as usize].width
                == w.wall_id
        })
        .collect();
    if by_id.is_empty() {
        near
    } else {
        by_id
    }
}

#[derive(Clone, Debug)]
pub struct Scoring {
    states: Vec<ScoreState>,
    pub notes: Vec<NoteScore>,
    controllers: Sim,
}

/// What a note event does to the combo (ComboController).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Combo {
    Good,
    Break,
    Keep,
}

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
        o.time
            .total_cmp(&self.time)
            .then(o.until.total_cmp(&self.until))
    }
}

impl Scoring {
    pub fn new(level: &Level, replay: &Replay) -> Scoring {
        let track = &level.replay;
        let mut created: Vec<(f32, Element)> = Vec::new();
        let mut event_time = vec![f32::INFINITY; level.notes.len()];
        for (e, ev) in track.events.iter().enumerate() {
            let Some(ni) = level.event_note(e) else {
                continue;
            };
            let n = &level.notes[ni as usize];
            // the scoring type of the recorded session's game version
            let scoring = level.event_scoring(e).unwrap_or(n.scoring);
            let Some(def) = score_definition(scoring) else {
                continue;
            };
            event_time[ni as usize] = event_time[ni as usize].min(ev.event_time);
            let max_cut = max_cut_score(&def);
            let scored = !matches!(scoring, ScoringType::NoScore);
            let (multiplier_event, best, order, parts, cut) = match ev.event_type {
                NoteEventType::Good => {
                    let c = replay
                        .notes
                        .get(ev.index as usize)
                        .and_then(|x| x.cut.as_ref());
                    let (parts, cut) = c.map_or(([0; 3], 0), |c| {
                        cut_score(
                            &def,
                            c.before_cut_rating,
                            c.after_cut_rating,
                            c.cut_distance_to_center,
                        )
                    });
                    let m = if scored {
                        MultiplierEvent::Positive
                    } else {
                        MultiplierEvent::Neutral
                    };
                    (m, m, max_cut, parts, cut)
                }
                // bad cuts and bomb hits (BadCutScoringElement: NoScore -> Negative, no best)
                NoteEventType::Bad | NoteEventType::Bomb => (
                    MultiplierEvent::Negative,
                    if scored {
                        MultiplierEvent::Positive
                    } else {
                        MultiplierEvent::Neutral
                    },
                    100_000,
                    [0; 3],
                    0,
                ),
                NoteEventType::Miss => {
                    if scored {
                        (
                            MultiplierEvent::Negative,
                            MultiplierEvent::Positive,
                            100_000,
                            [0; 3],
                            0,
                        )
                    } else {
                        (
                            MultiplierEvent::Neutral,
                            MultiplierEvent::Neutral,
                            100_000,
                            [0; 3],
                            0,
                        )
                    }
                }
                NoteEventType::Other(_) => continue,
            };
            // ComboController: a good cut counts, a bad cut / bomb hit / missed note breaks it
            let combo = match ev.event_type {
                NoteEventType::Good => Combo::Good,
                NoteEventType::Miss if n.gameplay == GameplayType::Bomb => Combo::Keep,
                _ => Combo::Break,
            };
            created.push((
                ev.event_time,
                Element {
                    time: n.time,
                    order,
                    event: e as u32,
                    note: ni,
                    multiplier_event,
                    best,
                    max_cut,
                    parts,
                    cut,
                    combo,
                },
            ));
        }
        created.sort_by(|a, b| a.0.total_cmp(&b.0));
        // HandleNoteWasSpawned (scoring type not Ignore): waiting until its event
        let mut spawns: Vec<(f32, Waiting)> = level
            .notes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.spawn_time.is_finite() && score_definition(n.scoring).is_some())
            .map(|(i, n)| {
                let until = if event_time[i].is_finite() {
                    event_time[i]
                } else {
                    n.time + MISSED_TIME_OFFSET
                };
                (
                    n.spawn_time,
                    Waiting {
                        time: n.time,
                        until,
                    },
                )
            })
            .collect();
        spawns.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut walls: Vec<f32> = replay.walls.iter().map(|w| w.time).collect();
        walls.sort_by(f32::total_cmp);
        // GameEnergyCounter's inputs: every note event's change
        let mut energy_changes: Vec<(f32, f32)> = track
            .events
            .iter()
            .enumerate()
            .map(|(e, ev)| {
                let gameplay = level.event_note(e).map_or(
                    if ev.is_bomb {
                        GameplayType::Bomb
                    } else {
                        GameplayType::Normal
                    },
                    |n| level.notes[n as usize].gameplay,
                );
                (ev.event_time, energy_change(ev.event_type, gameplay))
            })
            .filter(|c| c.1 != 0.0)
            .collect();
        energy_changes.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut entries: Vec<(f32, Vec<u32>)> = replay
            .walls
            .iter()
            .map(|w| (w.time, entry_candidates(level, w)))
            .collect();
        entries.sort_by(|a, b| a.0.total_cmp(&b.0));
        let rules = EnergyRules::of(&replay.info.modifiers);
        let mut controllers = Sim {
            created,
            spawns,
            walls,
            counter: MultiplierCounter::new(),
            max_counter: MultiplierCounter::new(),
            start: StartState::of(replay),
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
            time_scale: if track.time_scale > 0.0 {
                track.time_scale
            } else {
                1.0
            },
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
        controllers.reset();
        let mut out = Scoring {
            states: Vec::new(),
            notes: Vec::new(),
            controllers,
        };
        out.extend(level, &track.times);
        out
    }

    pub fn extend(&mut self, level: &Level, frames: &[f32]) {
        let controllers = &mut self.controllers;
        let consistent = controllers.frames <= frames.len()
            && (controllers.frames == 0
                || frames[controllers.frames - 1].to_bits() == controllers.last.to_bits());
        if !consistent {
            controllers.reset();
            self.states.clear();
            self.notes.clear();
        }
        for &t in &frames[self.controllers.frames..] {
            if self.controllers.frame(level, t, &mut self.notes) || self.states.is_empty() {
                self.states.push(self.controllers.state);
            }
        }
    }

    pub fn final_scores(&self, level: &Level) -> (i32, i32) {
        let mut controllers = self.controllers.clone();
        controllers.frame(level, f32::INFINITY, &mut Vec::new());
        (controllers.state.score, controllers.state.max_score)
    }

    /// Heck's ScoreGetter: Combo, MultipliedScore, ImmediateMaxPossibleMultipliedScore, ModifiedScore,
    /// ImmediateMaxPossibleModifiedScore, RelativeScore, Multiplier, Energy
    pub(crate) fn provider_values(&self, modifiers: &str) -> Vec<(f32, [f32; 8])> {
        let values = |s: &ScoreState| {
            let total = modifiers_multiplier(modifiers, s.energy);
            let modified = |score: i32| (score as f32 * total).floor();
            let relative = if s.max_score > 0 {
                s.score as f32 / s.max_score as f32
            } else {
                1.0
            };
            [
                s.combo as f32,
                s.score as f32,
                s.max_score as f32,
                modified(s.score),
                modified(s.max_score),
                relative,
                s.multiplier as f32,
                s.energy,
            ]
        };
        std::iter::once((f32::NEG_INFINITY, values(&self.controllers.initial())))
            .chain(self.states.iter().map(|s| (s.time, values(s))))
            .collect()
    }

    pub fn at(&self, t: f32) -> ScoreState {
        let i = self.states.partition_point(|s| s.time <= t);
        i.checked_sub(1)
            .map_or(self.controllers.initial(), |i| self.states[i])
    }

    /// When the energy reached 0 in the frames so far
    pub fn fail_time(&self) -> Option<f32> {
        self.controllers.fail_time
    }

    pub fn max_streak(&self) -> Option<(u32, f32)> {
        (self.controllers.max_streak.0 > 0).then_some(self.controllers.max_streak)
    }

    pub fn states(&self) -> &[ScoreState] {
        &self.states
    }

    /// Each finished stay in a wall: (entry time, the frame time the head was out).
    pub fn dwells(&self) -> &[(f32, f32)] {
        &self.controllers.dwells
    }
}

/// GameplayModifiersModelSO.GetTotalMultiplier over BeatLeader's replay modifiers (substring tests,
/// SS before SF before FS); the GameplayModifierParamsSO multipliers of 1.44.1, summed in the model's order.
fn modifiers_multiplier(modifiers: &str, energy: f32) -> f32 {
    let has = |m: &str| modifiers.contains(m);
    let speed = if has("SS") {
        -0.3
    } else if has("SF") {
        0.1
    } else if has("FS") {
        0.08
    } else {
        0.0
    };
    let mut total = 1.0f32;
    for (on, m) in [
        (has("NF") && energy <= 1e-5, -0.5),
        (has("NO"), -0.05),
        (has("NB"), -0.1),
        (has("DA"), 0.07),
        (speed != 0.0, speed),
        (has("NA"), -0.3),
        (has("GN"), 0.11),
    ] {
        if on {
            total += m;
        }
    }
    total.max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifiers_multipliers() {
        assert_eq!(modifiers_multiplier("", 0.5), 1.0);
        assert_eq!(modifiers_multiplier("FS,GN", 0.5), 1.0 + 0.08 + 0.11);
        assert_eq!(modifiers_multiplier("NF", 0.5), 1.0);
        assert_eq!(modifiers_multiplier("NF", 0.0), 0.5);
        assert_eq!(modifiers_multiplier("SS,NA,NB,NO,NF", 0.0), 0.0);
    }

    #[test]
    fn multiplier_ladder() {
        let mut c = MultiplierCounter::new();
        let mut seen = Vec::new();
        for _ in 0..14 {
            c.process(MultiplierEvent::Positive);
            seen.push(c.multiplier);
        }
        assert_eq!(seen, [1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 4, 4, 4, 8]);
        c.process(MultiplierEvent::Negative);
        assert_eq!((c.multiplier, c.progress, c.max_progress), (4, 0, 8));
    }

    #[test]
    fn start_state() {
        let s = StartState::parse(
            br#"{"score":51230,"maxScore":55890,"combo":412,"mistakes":2,"multiplier":8,"energy":0.85}"#,
        )
        .unwrap();
        assert_eq!((s.score, s.max_score, s.combo, s.max_combo, s.mistakes), (51230, 55890, 412, 412, 2));
        assert_eq!((s.max_multiplier, s.energy, s.fc_score), (8, Some(0.85), None));
        assert_eq!(StartState::parse(b"[1]"), None);
        let c = MultiplierCounter::at(5, 9);
        assert_eq!((c.multiplier, c.progress, c.max_progress), (4, 7, 8));
        let mut c = MultiplierCounter::at(2, 3);
        c.process(MultiplierEvent::Positive);
        assert_eq!((c.multiplier, c.progress), (4, 0));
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
