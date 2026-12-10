//! Note cut debris: NoteCutCoreEffectsSpawner, NoteDebrisSpawner and NoteDebris

use bsr_format::beatmap::ColorType;
use bsr_format::bsor::NoteEventType;
use glam::{Mat4, Quat, Vec3, Vec4};

use crate::level::time_rows::GameplayType;
use crate::level::Level;
use crate::lights::FixedSteps;
use crate::objects::notes::{LookState, NoteState};

// NoteDebrisSpawner prefab values.
pub(crate) const ROTATION: f32 = 4.0;
pub(crate) const CUT_DIR_MULTIPLIER: f32 = 0.12;
pub(crate) const FROM_CENTER_SPEED: f32 = 4.0;
pub(crate) const MOVE_SPEED_MULTIPLIER: f32 = 0.5;
pub(crate) const MAX_CUT_POINT_CENTER_DISTANCE: f32 = 0.25;
/// NoteDebris._cutoutCurve: t².
pub(crate) const CUTOUT_CURVE: &[[f32; 4]] = &[[0.0, 0.0, 0.0, 0.0], [1.0, 1.0, 2.0, 2.0]];
const MIN_LIFE: f32 = 0.2;
const MAX_LIFE: f32 = 2.0;
const LIFE_OFFSET: f32 = 0.05;
/// NoteCutCoreEffectsSpawner skips the effects of a note cut more than this after its time
const LATE_CUT: f32 = 0.5;
pub const GRAVITY: Vec3 = Vec3::new(0.0, -9.81, 0.0);
const FIXED_DT: f32 = 0.02;
// The game's own rounded conversions.
const RAD_TO_DEG: f32 = 57.29578;
const DEG_TO_RAD: f32 = std::f32::consts::PI / 180.0;

#[derive(Clone, Copy, Debug)]
pub struct CutRecord {
    pub event: u32,
    pub note: u32,
    pub gameplay: GameplayType,
    pub color: ColorType,
    pub delivered_at: f32,
    pub song_time: f32,
    /// NoteCutInfo.allIsOK.
    pub all_ok: bool,
    pub cut_point: Vec3,
    pub cut_normal: Vec3,
    pub saber_dir: Vec3,
    pub saber_speed: f32,
    pub saber_type: i32,
    pub note_pos: Vec3,
    pub note_rot: Quat,
    pub note_scale: Vec3,
    pub move_vec: Vec3,
    pub time_to_next_color_note: f32,
    pub chroma_color: Option<Vec4>,
    pub disable_debris: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DebrisState {
    pub note: u32,
    /// SpawnDebris' debris0 (0, along -cutNormal) or debris1 (1).
    pub half: u8,
    pub gameplay: GameplayType,
    pub color: ColorType,
    pub chroma_color: Option<Vec4>,
    /// The NoteDebris transform's position (the Rigidbody's, at the half's centroid).
    pub position: Vec3,
    pub world: Mat4,
    pub cut_plane: Vec4,
    pub cutout: f32,
    pub cutout_offset: Vec3,
    /// SpawnDebris' world cut point and this half's world normal
    pub cut_point: Vec3,
    pub cut_normal: Vec3,
}

#[derive(Clone, Copy, Debug)]
struct Candidate {
    delivered_at: f32,
    seen: f32,
    event: u32,
}

/// A pcref run's own clock: its frames' song times, the capture crossings its harness froze at
#[derive(Clone, Debug, Default)]
pub struct RunClock {
    pub times: Vec<f32>,
    pub freezes: Vec<f32>,
    pub dts: Vec<f32>,
    /// The run's FixedUpdates: Unity's fixed grid runs on its own phase against the song time.
    pub fixed_steps: Option<FixedSteps>,
}

#[derive(Clone, Copy, Debug)]
enum Resolved {
    Pending,
    Skipped,
    /// No pair with Chroma's disableDebris.
    Cut(CutRecord, Option<Pair>),
}

#[derive(Clone, Debug, Default)]
pub struct NoteDebrisSpawner {
    candidates: Vec<Candidate>,
    resolved: Vec<Resolved>,
    /// Every candidate before it is resolved.
    resolved_through: usize,
    eager: bool,
    times: Vec<f32>,
    replay_clock: bool,
    freezes: Vec<f32>,
    shift: Vec<f32>,
    fixed_steps: Option<FixedSteps>,
    time_scale: f32,
    next_color_note_times: Vec<f32>,
    placed: (Option<f32>, u32),
    /// Every IRandom draw (a pcref harness's fixed random), else the stand-ins.
    fixed_random: Option<f32>,
    /// The environment's static colliders on the layers NoteDebris collides with.
    boxes: &'static [StaticBox],
}

/// NoteData.timeToNextColorNote: per 1 ms time slice of color notes
pub fn time_to_next_color_note(level: &Level) -> Vec<f32> {
    let mut out = vec![f32::MAX; level.notes.len()];
    let mut order: Vec<u32> = (0..level.notes.len() as u32)
        .filter(|&i| {
            let n = &level.notes[i as usize];
            n.gameplay != GameplayType::BurstSliderElement
                && n.color != ColorType::None
                && n.cut_direction != 9
        })
        .collect();
    order.sort_by(|&a, &b| {
        level.notes[a as usize]
            .time
            .total_cmp(&level.notes[b as usize].time)
    });
    let mut slice_time = -1.0f32;
    let mut slice: Vec<u32> = Vec::new();
    let finish = |slice: &mut Vec<u32>, next: f32, out: &mut Vec<f32>| {
        for &i in slice.iter() {
            out[i as usize] = next - level.notes[i as usize].time;
        }
        slice.clear();
    };
    for &i in &order {
        let t = level.notes[i as usize].time;
        if t > slice_time + 0.001 {
            finish(&mut slice, t, &mut out);
            slice_time = t;
        }
        slice.push(i);
    }
    finish(&mut slice, f32::MAX, &mut out);
    for c in &level.chains {
        for (k, &l) in c.links.iter().enumerate() {
            out[l as usize] = if k + 1 == c.links.len() { 1.0 } else { 0.4 };
        }
    }
    out
}

/// NoteController.moveVec: worldRotation · (jump end - start) / jumpDuration.
fn move_vec(level: &Level, note: u32, t: f32) -> Vec3 {
    let n = &level.notes[note as usize];
    let sp = &n.spawn;
    let o = n
        .overrides
        .noodle
        .as_deref()
        .filter(|_| level.mods.noodle && level.heck.is_some());
    let missed = n.time + crate::level::movement::MISSED_TIME_OFFSET;
    let (dz, jd, world) = match (o, o.and_then(|o| o.movement)) {
        (Some(o), Some(m)) => (
            -2.0 * m.half_jump_distance,
            m.jump_duration,
            o.init_world_rotation,
        ),
        (o, _) => {
            let mv = level.movement.at(t.min(missed));
            (
                mv.jump_end_z() - mv.move_end_z(),
                mv.jump_duration,
                o.map_or(sp.world_rotation, |o| o.init_world_rotation),
            )
        }
    };
    let diff = (sp.jump_end_offset - sp.move_offset) + Vec3::new(0.0, 0.0, dz);
    world * (diff / jd)
}

pub(crate) fn drawn_note(
    level: &Level,
    note: u32,
    t: f32,
    look: &mut LookState,
    state: &mut NoteState,
    tracks: &mut crate::heck::TrackFrame,
) -> bool {
    t < level.notes[note as usize].cut_at && drawn_uncut_note(level, note, t, look, state, tracks)
}

fn drawn_uncut_note(
    level: &Level,
    note: u32,
    t: f32,
    look: &mut LookState,
    state: &mut NoteState,
    tracks: &mut crate::heck::TrackFrame,
) -> bool {
    match level.heck.as_deref() {
        Some(h) if level.mods.noodle => {
            if h.providers.is_empty() {
                let none = crate::heck::ProviderFrame::default();
                crate::objects::notes::evaluate_uncut_noodle_note(
                    level,
                    note,
                    t,
                    look,
                    &crate::heck::noodle::AtTime {
                        heck: h,
                        t,
                        providers: &none,
                    },
                    state,
                )
            } else {
                h.evaluate(t, &level.replay, &level.provider_inputs, tracks);
                crate::objects::notes::evaluate_uncut_noodle_note(
                    level,
                    note,
                    t,
                    look,
                    &crate::heck::noodle::FrameView {
                        heck: h,
                        frame: tracks,
                    },
                    state,
                )
            }
        }
        _ => crate::objects::notes::evaluate_uncut_note(level, note, t, look, state),
    }
}

fn frame_span(times: &[f32], delivered: f32, now: f32) -> (usize, usize) {
    (
        times.partition_point(|&x| x < delivered),
        times.partition_point(|&x| x < now),
    )
}

/// [`crate::replay::ReplayTrack::delivery`] on a pcref run's frames
fn run_delivery(times: &[f32], freezes: &[f32], queue: f32) -> (f32, f32) {
    let k = times.partition_point(|&x| x < queue);
    let Some(&seen) = times.get(k) else {
        return (queue, queue);
    };
    let crossing = freezes.iter().any(|&f| (f - seen).abs() < 1e-6);
    let at = if crossing {
        seen
    } else {
        times.get(k + 1).copied().unwrap_or(seen)
    };
    (at, seen)
}

/// [`NoteDebrisSpawner::shift`]: the halves run on Time.deltaTime
fn run_shift(times: &[f32], dts: &[f32], time_scale: f32) -> Vec<f32> {
    if !dts.iter().any(|d| d.is_finite()) {
        return Vec::new();
    }
    let mut sum = 0.0f64;
    let mut prev = None;
    times
        .iter()
        .enumerate()
        .map(|(k, &s)| {
            if let (Some(&dt), Some(p)) = (dts.get(k).filter(|d| d.is_finite()), prev) {
                sum += f64::from(dt * time_scale - (s - p));
            }
            prev = Some(s);
            sum as f32
        })
        .collect()
}

impl NoteDebrisSpawner {
    /// Resolves every cut now.
    pub fn new(
        level: &Level,
        notes: &[bsr_format::bsor::NoteEvent],
        clock: Option<RunClock>,
    ) -> NoteDebrisSpawner {
        NoteDebrisSpawner::lazy(level, notes, clock).resolve_all(level, notes)
    }

    /// Resolves every cut of a lazy spawner now.
    pub fn resolve_all(
        mut self,
        level: &Level,
        notes: &[bsr_format::bsor::NoteEvent],
    ) -> NoteDebrisSpawner {
        self.eager = true;
        self.resolve(level, notes, 0..self.candidates.len());
        self
    }

    pub fn lazy(
        level: &Level,
        notes: &[bsr_format::bsor::NoteEvent],
        clock: Option<RunClock>,
    ) -> NoteDebrisSpawner {
        let replay_clock = clock.is_none();
        let RunClock {
            times,
            freezes,
            dts,
            fixed_steps,
        } = clock.unwrap_or_default();
        let next_color_note_times = time_to_next_color_note(level);
        let time_scale = level.replay.time_scale.max(1e-3);
        let shift = run_shift(&times, &dts, time_scale);
        let mut s = NoteDebrisSpawner {
            time_scale,
            next_color_note_times,
            times,
            replay_clock,
            freezes,
            shift,
            fixed_steps,
            boxes: players_place(""),
            ..Default::default()
        };
        s.place(level, notes, None);
        s
    }

    /// The halves collide with environment `name`'s PlayersPlace (an environment's or its
    /// scene's name).
    pub fn with_environment(mut self, name: &str) -> NoteDebrisSpawner {
        self.set_environment(name);
        self
    }

    pub fn set_environment(&mut self, name: &str) {
        self.boxes = players_place(name);
    }

    /// Every IRandom draw `p` (a pcref harness's fixed random)
    pub fn with_fixed_random(mut self, p: Option<f32>) -> NoteDebrisSpawner {
        assert!(!self.eager, "with_fixed_random on a resolved spawner");
        self.fixed_random = p;
        self
    }

    pub fn append_frames(&mut self, level: &Level, notes: &[bsr_format::bsor::NoteEvent]) {
        let (last, reordered) = self.placed;
        let from = if reordered != level.replay.reordered_frames {
            None
        } else {
            last
        };
        let keep = self.place(level, notes, from);
        if self.eager {
            self.resolve(level, notes, keep..self.candidates.len());
        }
    }

    pub fn prepare(&mut self, level: &Level, notes: &[bsr_format::bsor::NoteEvent], now: f32) {
        let (lo, hi) = self.window(now);
        if self.resolved[lo..hi]
            .iter()
            .any(|r| matches!(r, Resolved::Pending))
        {
            self.resolve(level, notes, lo..hi);
        }
    }

    /// Resolves every cut delivered by `now`; the count of candidates that is, in delivery order
    /// ([`NoteDebrisSpawner::cut`]).
    pub fn prepare_through(
        &mut self,
        level: &Level,
        notes: &[bsr_format::bsor::NoteEvent],
        now: f32,
    ) -> usize {
        let hi = self.candidates.partition_point(|c| c.delivered_at <= now);
        if self.resolved_through < hi {
            self.resolve(level, notes, self.resolved_through..hi);
            self.resolved_through = hi;
        }
        hi
    }

    /// Candidate `i`'s cut, once resolved (None: skipped).
    pub fn cut(&self, i: usize) -> Option<&CutRecord> {
        match self.resolved.get(i)? {
            Resolved::Cut(c, _) => Some(c),
            _ => None,
        }
    }

    /// The candidates delivered before `t`: they stay as they are when frames are appended after
    /// `t`.
    pub fn delivered_before(&self, t: f32) -> usize {
        self.candidates.partition_point(|c| c.delivered_at < t)
    }

    pub fn cuts(&self) -> impl Iterator<Item = &CutRecord> {
        self.resolved.iter().filter_map(|r| match r {
            Resolved::Cut(c, _) => Some(c),
            _ => None,
        })
    }

    /// Each half's NoteDebris.Init position for a resolved cut (diagnostics).
    pub fn init_positions(&self, note: u32) -> Option<[Vec3; 2]> {
        self.resolved.iter().find_map(|r| match r {
            Resolved::Cut(c, Some(p)) if c.note == note => Some(p.halves.map(|h| h.position)),
            _ => None,
        })
    }

    /// Each half's Init velocities (linear m/s, angular deg/s) for a resolved cut.
    pub fn init_velocities(&self, note: u32) -> Option<[(Vec3, Vec3); 2]> {
        self.resolved.iter().find_map(|r| match r {
            Resolved::Cut(c, Some(p)) if c.note == note => {
                Some(p.halves.map(|h| (h.velocity, h.angular_deg)))
            }
            _ => None,
        })
    }

    /// The cuts a frame's PhysX scene can hold: the ones alive and those they met.
    fn window(&self, now: f32) -> (usize, usize) {
        let window = 2.0 * (MAX_LIFE * self.time_scale + 0.5);
        let lo = self
            .candidates
            .partition_point(|c| c.delivered_at < now - window);
        let hi = self.candidates.partition_point(|c| c.delivered_at <= now);
        (lo, hi.max(lo))
    }

    fn place(
        &mut self,
        level: &Level,
        notes: &[bsr_format::bsor::NoteEvent],
        from: Option<f32>,
    ) -> usize {
        self.placed = (
            level.replay.last_frame_time(),
            level.replay.reordered_frames,
        );
        if self.replay_clock {
            self.times.clone_from(&level.replay.times);
        }
        let keep = from.map_or(0, |f| {
            self.candidates.partition_point(|c| c.delivered_at < f)
        });
        self.candidates.truncate(keep);
        self.resolved.truncate(keep);
        self.resolved_through = self.resolved_through.min(keep);
        let lo = from.unwrap_or(f32::NEG_INFINITY);
        let track = &level.replay;
        let delivery = |e: u32| {
            let ev = &track.events[e as usize];
            let (at, seen) = if self.replay_clock {
                (ev.delivered_at, track.frame_before(ev.delivered_at))
            } else {
                run_delivery(&self.times, &self.freezes, ev.queue_time)
            };
            (at, seen, e)
        };
        let mut events: Vec<(f32, f32, u32)> = (0..track.events.len() as u32)
            .map(delivery)
            .filter(|d| d.0 >= lo)
            .collect();
        events.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (delivered_at, seen, e) in events {
            let ev = &track.events[e as usize];
            if !matches!(ev.event_type, NoteEventType::Good | NoteEventType::Bad) || ev.is_bomb {
                continue;
            }
            let Some(note) = level.event_note(e as usize) else {
                continue;
            };
            if level.notes[note as usize].gameplay == GameplayType::Bomb {
                continue;
            }
            if !notes
                .get(ev.index as usize)
                .is_some_and(|b| b.cut.is_some())
                || ev.cut_point.is_none()
                || ev.cut_normal.is_none()
            {
                continue;
            }
            self.candidates.push(Candidate {
                delivered_at,
                seen,
                event: e,
            });
            self.resolved.push(Resolved::Pending);
        }
        keep
    }

    fn resolve(
        &mut self,
        level: &Level,
        notes: &[bsr_format::bsor::NoteEvent],
        range: std::ops::Range<usize>,
    ) {
        let track = &level.replay;
        let heck = level.heck.as_deref();
        let noodle = level.mods.noodle && heck.is_some();
        let chroma = level.mods.chroma && heck.is_some();
        let mut tracks = crate::heck::TrackFrame::default();
        let direct = heck.is_some_and(|h| h.providers.is_empty());
        let no_providers = crate::heck::ProviderFrame::default();
        for i in range {
            if !matches!(self.resolved[i], Resolved::Pending) {
                continue;
            }
            self.resolved[i] = Resolved::Skipped;
            let Candidate {
                delivered_at,
                seen: t,
                event: e,
            } = self.candidates[i];
            let ev = &track.events[e as usize];
            let Some(note) = level.event_note(e as usize) else {
                continue;
            };
            let n = &level.notes[note as usize];
            let Some(info) = notes.get(ev.index as usize).and_then(|b| b.cut.as_ref()) else {
                continue;
            };
            let (Some(cut_point), Some(cut_normal)) = (ev.cut_point, ev.cut_normal) else {
                continue;
            };
            if n.time + LATE_CUT < t {
                continue;
            }
            let o = n.overrides.noodle.as_deref();
            let animated = o.is_some_and(|o| o.animated());
            let mut look = LookState::default();
            let mut state = NoteState::default();
            let drawn = match heck {
                // the note lives until its cut's delivering frame: a pcref run's
                _ if self.replay_clock && t >= n.cut_at => false,
                Some(_) if noodle => {
                    drawn_uncut_note(level, note, t, &mut look, &mut state, &mut tracks)
                }
                Some(h) if chroma => {
                    let drawn = crate::objects::notes::evaluate_uncut_note(
                        level, note, t, &mut look, &mut state,
                    );
                    state.chroma_color = if direct {
                        crate::objects::notes::chroma_note_color(
                            level,
                            n,
                            t,
                            &crate::heck::noodle::AtTime {
                                heck: h,
                                t,
                                providers: &no_providers,
                            },
                        )
                    } else {
                        if animated {
                            h.evaluate(t, track, &level.provider_inputs, &mut tracks);
                        }
                        crate::objects::notes::chroma_note_color(
                            level,
                            n,
                            t,
                            &crate::heck::noodle::FrameView {
                                heck: h,
                                frame: &tracks,
                            },
                        )
                    };
                    drawn
                }
                _ => crate::objects::notes::evaluate_uncut_note(
                    level, note, t, &mut look, &mut state,
                ),
            };
            if !drawn {
                continue;
            }
            let (cut_point, cut_normal, saber_dir) = if level.options.preview {
                crate::replay::preview::cut_geometry(
                    state.position,
                    state.rotation,
                    state.root_rotation,
                )
            } else {
                (
                    cut_point,
                    cut_normal,
                    Vec3::new(info.saber_dir.x, info.saber_dir.y, info.saber_dir.z),
                )
            };
            let rec = CutRecord {
                event: e,
                note,
                gameplay: n.gameplay,
                color: n.color,
                delivered_at,
                song_time: t,
                all_ok: info.speed_ok
                    && info.direction_ok
                    && info.saber_type_ok
                    && !info.was_cut_too_soon,
                cut_point,
                cut_normal,
                saber_dir,
                saber_speed: info.saber_speed,
                saber_type: info.saber_type,
                note_pos: state.position,
                note_rot: state.rotation,
                note_scale: Vec3::splat(n.spawn.uniform_scale),
                move_vec: move_vec(level, note, t),
                time_to_next_color_note: self.next_color_note_times[note as usize],
                chroma_color: if chroma { state.chroma_color } else { None },
                disable_debris: chroma
                    && n.overrides
                        .chroma
                        .as_ref()
                        .is_some_and(|c| c.disable_debris),
            };
            self.resolved[i] = Resolved::Cut(
                rec,
                (!rec.disable_debris).then(|| spawn(&rec, self.fixed_random)),
            );
        }
    }

    pub fn frame(&self, now: f32, out: &mut Vec<DebrisState>) {
        self.frame_frozen(now, 0, 0.0, out);
    }

    /// `frame` after `frozen` more frames of real `dt` at the paused song time `now`
    pub fn frame_frozen(&self, now: f32, frozen: u32, dt: f32, out: &mut Vec<DebrisState>) {
        out.clear();
        let (lo, hi) = self.window(now);
        let cuts: Vec<(&CutRecord, &Pair, Lifetime)> = self.resolved[lo..hi]
            .iter()
            .filter_map(|r| match r {
                Resolved::Cut(c, Some(p)) => Some((c, p, self.lifetime(c, p, now, frozen, dt))),
                _ => None,
            })
            .collect();
        // the halves share one PhysX scene: every cut still in it after the first Init of the
        // ones alive
        let Some(first_alive) = cuts
            .iter()
            .filter(|(_, p, l)| l.alive(p.life))
            .map(|(.., l)| l.born)
            .min()
        else {
            return;
        };
        let group: Vec<(&CutRecord, &Pair, Lifetime)> = cuts
            .into_iter()
            .filter(|(.., l)| l.last_step > first_alive)
            .collect();
        let drawn = self.simulate(&group, now, frozen, dt);
        for ((c, p, _), halves) in group.iter().zip(drawn) {
            for (half, (h, d)) in p.halves.iter().zip(halves).enumerate() {
                let Some((body, cutout)) = d else {
                    continue;
                };
                let world = Mat4::from_scale_rotation_translation(h.scale, body.q, body.p)
                    * Mat4::from_translation(h.mesh_offset);
                out.push(DebrisState {
                    note: c.note,
                    half: half as u8,
                    gameplay: c.gameplay,
                    color: c.color,
                    chroma_color: c.chroma_color,
                    position: body.p,
                    world,
                    cut_plane: h.cut_plane,
                    cutout,
                    cutout_offset: h.cutout_offset,
                    cut_point: c.cut_point,
                    cut_normal: h.cut_normal,
                });
            }
        }
    }

    /// A cut's frames from its Init through the frame at `now`.
    fn lifetime(&self, c: &CutRecord, p: &Pair, now: f32, frozen: u32, dt: f32) -> Lifetime {
        let delivered = c.delivered_at;
        let (k0, end) = frame_span(&self.times, delivered, now);
        let first = if self.times.get(k0) == Some(&delivered) {
            k0 + 1
        } else {
            k0
        };
        let first = first.min(end);
        let shift = |k: usize| self.shift.get(k).copied().unwrap_or(0.0);
        let base = first.checked_sub(1).map_or(0.0, shift);
        let has_now = now > delivered;
        let count = end - first + usize::from(has_now) + frozen as usize;
        let life = p.life * self.time_scale;
        // despawned in the recorded frame after the first whose elapsed time reached its life (on
        // the song clock: never earlier than on the run's)
        let reached =
            first + self.times[first..end].partition_point(|&t| t - delivered < life + 1e-4);
        let last_step = match reached + 1 {
            k if k < end => self.steps_before(self.times[k], self.entry(k, end, now, dt, 0.0).1),
            _ => i64::MAX,
        };
        // NoteDebris.Update reads the elapsed time before this frame
        let before_last = match count {
            0 => None,
            1 => Some(delivered),
            _ => {
                let i = count - 2;
                let k = if i < end - first {
                    first + i
                } else {
                    end + usize::from(!has_now) + (i - (end - first))
                };
                Some(self.entry(k, end, now, dt, base).1)
            }
        };
        Lifetime {
            delivered,
            first,
            base,
            has_now,
            elapsed: before_last.map(|t| (t - delivered) / self.time_scale),
            born: self.steps_before(delivered, delivered + base),
            last_step,
        }
    }

    /// The FixedUpdates before a frame at `song`, `moved` on the run's clock: Unity's grid, or a
    /// run's own record of it.
    fn steps_before(&self, song: f32, moved: f32) -> i64 {
        match self.fixed_steps.as_ref().filter(|f| !f.cuts.is_empty()) {
            Some(f) => f.cuts.partition_point(|&c| c < song) as i64,
            None => (moved / (FIXED_DT * self.time_scale)).floor() as i64,
        }
    }

    /// The frame entry `k` (a recorded frame below `end`, then the frame at `now`, then the
    /// frozen ones): its song time and its time on the run's own clock (Time.time · timeScale)
    /// less `base`.
    fn entry(&self, k: usize, end: usize, now: f32, dt: f32, base: f32) -> (f32, f32) {
        let shift = |k: usize| self.shift.get(k).copied().unwrap_or(0.0);
        if k < end {
            return (self.times[k], self.times[k] + (shift(k) - base));
        }
        let now_moved = if self.times.get(end) == Some(&now) {
            self.times[end] + (shift(end) - base)
        } else {
            now + end.checked_sub(1).map_or(0.0, |k| shift(k) - base)
        };
        if k == end {
            return (now, now_moved);
        }
        (now, now_moved + (k - end) as f32 * dt * self.time_scale)
    }

    /// The group's halves from their Inits through the frame at `now`, FixedUpdates and
    /// simulate() shared: each one's pose and _Cutout, None once despawned.
    fn simulate(
        &self,
        group: &[(&CutRecord, &Pair, Lifetime)],
        now: f32,
        frozen: u32,
        dt: f32,
    ) -> Vec<[Option<(Body, f32)>; 2]> {
        let ts = self.time_scale;
        let span = FIXED_DT * ts;
        let end = self.times.partition_point(|&x| x < now);
        let fixed = self.fixed_steps.as_ref().filter(|f| !f.cuts.is_empty());
        let mut runs: Vec<Run> = group
            .iter()
            .enumerate()
            .flat_map(|(g, (_, p, l))| {
                p.halves.iter().enumerate().map(move |(half, h)| {
                    let mut sim = Sim::new(h);
                    // the Init frame's LateUpdate is skipped
                    sim.simple_first = false;
                    Run {
                        id: (g * 2 + half) as u32,
                        life: p.life,
                        lifetime: *l,
                        // the FixedUpdates run before a frame's Update: the Init frame's own
                        // never reach the half
                        born: l.born,
                        sim,
                        prev_time: l.delivered,
                        last_frame: l.delivered,
                        elapsed: None,
                        dead: false,
                    }
                })
            })
            .collect();
        let mut world = World::new(self.boxes);
        let mut step = runs.iter().map(|r| r.born).min().unwrap_or(0);
        let start = runs.iter().map(|r| r.lifetime.first).min().unwrap_or(end);
        let mut last_moved = None;
        for k in start..=end + frozen as usize {
            if !runs.iter().any(|r| r.lifetime.frame(k, end)) {
                continue;
            }
            let (song, moved) = self.entry(k, end, now, dt, 0.0);
            let target = self.steps_before(song, moved);
            while step < target {
                step += 1;
                for r in runs.iter_mut().filter(|r| r.present(step)) {
                    r.sim.fixed_update();
                }
                let mut actors: Vec<_> = runs
                    .iter_mut()
                    .filter(|r| r.present(step))
                    .map(|r| r.sim.actor(r.id))
                    .collect();
                world.simulate(&mut actors, FIXED_DT);
            }
            for i in 0..runs.len() {
                let r = &mut runs[i];
                if r.dead || !r.lifetime.frame(k, end) {
                    continue;
                }
                let elapsed = (r.last_frame - r.lifetime.delivered) / ts;
                if elapsed >= r.life {
                    r.dead = true;
                    let id = r.id;
                    let mut actors: Vec<_> = runs
                        .iter_mut()
                        .filter(|r| r.present(step))
                        .map(|r| r.sim.actor(r.id))
                        .collect();
                    world.removed(id, &mut actors);
                    continue;
                }
                r.elapsed = Some(elapsed);
                let s = self.entry(k, end, now, dt, r.lifetime.base).1;
                if !r.sim.rigid && s > r.prev_time {
                    r.sim.simple_step((s - r.prev_time) / ts);
                    r.prev_time = s;
                }
                r.last_frame = s;
            }
            last_moved = Some(moved);
        }
        // RigidbodyInterpolation.Interpolate: (Time.time - Time.fixedTime) / fixedDeltaTime, which
        // a run's freeze dump gives as TimeHelper.InterpolationFactor
        let a = match (fixed, last_moved) {
            (Some(f), _) => f.interp_at(now).unwrap_or(1.0),
            (None, Some(m)) => ((m - step as f32 * span) / span).clamp(0.0, 1.0),
            (None, None) => 1.0,
        };
        let drawn = |r: &Run| -> Option<(Body, f32)> {
            if r.dead {
                return None;
            }
            let Some(elapsed) = r.elapsed else {
                return Some((r.sim.body, eval_curve(CUTOUT_CURVE, 0.0)));
            };
            let body = if r.sim.rigid {
                Body {
                    p: r.sim.prev.p.lerp(r.sim.body.p, a),
                    q: r.sim.prev.q.slerp(r.sim.body.q, a),
                }
            } else {
                r.sim.body
            };
            Some((body, eval_curve(CUTOUT_CURVE, elapsed / r.life)))
        };
        runs.chunks(2)
            .map(|h| [drawn(&h[0]), drawn(&h[1])])
            .collect()
    }
}

/// A cut's frames: the first after its Init, its clock's offset there, and the elapsed time its
/// halves' last Update read (None before their first).
#[derive(Clone, Copy, Debug)]
struct Lifetime {
    delivered: f32,
    first: usize,
    base: f32,
    has_now: bool,
    elapsed: Option<f32>,
    /// The FixedUpdates before the Init frame, and the last one before the halves despawn.
    born: i64,
    last_step: i64,
}

impl Lifetime {
    fn alive(&self, life: f32) -> bool {
        self.elapsed.is_none_or(|e| e < life)
    }

    /// Whether the halves run frame entry `k`.
    fn frame(&self, k: usize, end: usize) -> bool {
        match k.cmp(&end) {
            std::cmp::Ordering::Less => k >= self.first,
            std::cmp::Ordering::Equal => self.has_now,
            std::cmp::Ordering::Greater => true,
        }
    }
}

struct Run {
    id: u32,
    life: f32,
    lifetime: Lifetime,
    /// The FixedUpdates before the Init frame.
    born: i64,
    sim: Sim,
    prev_time: f32,
    last_frame: f32,
    elapsed: Option<f32>,
    dead: bool,
}

impl Run {
    fn present(&self, step: i64) -> bool {
        !self.dead && step > self.born
    }
}

mod contacts;
mod physics;
#[cfg(test)]
mod tests;
use crate::objects::beat_effects::eval_curve;
use contacts::{players_place, StaticBox, World};
use physics::{spawn, Body, Pair, Sim};
