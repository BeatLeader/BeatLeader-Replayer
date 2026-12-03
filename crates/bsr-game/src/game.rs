//! The per-frame entry point: [`Game::frame`] writes everything live at a song time into a reused [`FrameState`].

use glam::Vec3;

use crate::arcs::{evaluate_arc, ArcState, AttractionCache};
use crate::level::{FrameChanges, Level};
use crate::live::{LiveSet, Schedule};
use crate::notes::{evaluate_note, LookState, NoteState};
use crate::obstacles::{evaluate_obstacle, ObstacleState};
use crate::replay::{Pose, Tracked};
use bsr_format::bsor::NoteEventType;

/// A replay note event BeatLeader's replayer handed to the game recently.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CutState {
    /// Index into [`crate::ReplayTrack::events`].
    pub event: u32,
    pub note: Option<u32>,
    pub event_type: NoteEventType,
    pub is_bomb: bool,
    /// The frame song time it was delivered at, and how long ago.
    pub delivered_at: f32,
    pub age: f32,
    /// World space (good and bad cuts).
    pub cut_point: Option<Vec3>,
    pub cut_normal: Option<Vec3>,
    pub saber_type: i32,
}

/// Everything the renderer needs for one frame, in Unity space (left-handed, +Z forward, metres, seconds of song time).
/// The vectors are refilled each frame without reallocating.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameState {
    pub song_time: f32,
    /// The saber transforms' blade runs from local z 0 to 1.
    pub head: Pose,
    pub left_saber: Pose,
    pub right_saber: Pose,
    /// Live notes, bombs, chain heads and chain links, in spawn order.
    pub notes: Vec<NoteState>,
    pub obstacles: Vec<ObstacleState>,
    pub arcs: Vec<ArcState>,
    /// Replay events delivered within the last [`crate::Options::cut_history`] seconds, oldest first.
    pub cuts: Vec<CutState>,
    /// Noodle's AssignPlayerToTrack Root rig: the game draws the room-space head, sabers and camera at `player × room`.
    pub player: Option<glam::Mat4>,
    /// Chroma's saber colors (A = left): a cut of a note of the saber's own color type recolors it with the note's
    /// colorizer color (alpha 1); None = the scheme's.
    pub saber_colors: [Option<glam::Vec4>; 2],
}

impl FrameState {
    pub fn clear(&mut self) {
        self.notes.clear();
        self.obstacles.clear();
        self.arcs.clear();
        self.cuts.clear();
        self.player = None;
        self.saber_colors = [None, None];
    }
}

/// Chroma's saber colorizer over the replay's cuts (NoteColorizerManager.ColorizeSaber): per saber type the cuts of
/// notes of its own color type in event time order, each cut's color resolved on first use.
#[derive(Default)]
struct SaberColorizer {
    built: bool,
    /// Per saber type: (cut song time, note index).
    cuts: [Vec<(f32, u32)>; 2],
    /// Per saber type, per cut: None = not resolved yet, Some(None) = the scheme's color.
    colors: [Vec<Option<Option<glam::Vec4>>>; 2],
    /// The tracks at a cut time.
    scratch: crate::heck::TrackFrame,
}

impl SaberColorizer {
    fn build(&mut self, level: &Level) {
        self.built = true;
        let mut cuts: [Vec<(f32, u32)>; 2] = [Vec::new(), Vec::new()];
        for (e, ev) in level.replay.events.iter().enumerate() {
            if !matches!(ev.event_type, NoteEventType::Good | NoteEventType::Bad) || !(0..=1).contains(&ev.saber_type) {
                continue;
            }
            let Some(n) = level.event_note(e) else { continue };
            let note = &level.notes[n as usize];
            // the note's (possibly mirrored) color type equals the saber type
            let ty = match note.color {
                bsr_format::beatmap::ColorType::A => 0,
                bsr_format::beatmap::ColorType::B => 1,
                bsr_format::beatmap::ColorType::None => continue,
            };
            if ty == ev.saber_type {
                cuts[ty as usize].push((ev.event_time, n));
            }
        }
        for c in &mut cuts {
            c.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        self.colors = [vec![None; cuts[0].len()], vec![None; cuts[1].len()]];
        self.cuts = cuts;
    }

    /// The note colorizer's Color at the cut: the animated color at NoteJump's num2, else the static one, else the
    /// scheme's.
    fn resolve(&mut self, level: &Level, heck: &crate::heck::Heck, t: f32, note: u32) -> Option<glam::Vec4> {
        let n = &level.notes[note as usize];
        let (init, animated) = crate::notes::chroma_color_sources(level, n);
        if let Some(o) = n.overrides.noodle.as_deref().filter(|o| animated && o.animated()) {
            heck.evaluate(t, &level.replay, &level.provider_inputs, &mut self.scratch);
            let view = crate::noodle::FrameView { heck, frame: &self.scratch };
            let (hjd, jd) = match o.movement.filter(|_| level.mods.noodle) {
                Some(m) => (m.half_jump_duration, m.jump_duration),
                None => {
                    let mv = level.movement.at(t);
                    (mv.half_jump_duration, mv.jump_duration)
                }
            };
            // a Noodle `time` property re-times num2
            let time = crate::noodle::time_property(o, &view).filter(|_| level.mods.noodle).unwrap_or((t - (n.time - hjd)) / jd);
            if let Some(c) = crate::noodle::color_offset(o, &view, time) {
                return Some(c);
            }
        }
        n.overrides.color().filter(|_| init)
    }

    fn frame(&mut self, level: &Level, heck: &crate::heck::Heck, s: f32) -> [Option<glam::Vec4>; 2] {
        if !self.built {
            self.build(level);
        }
        let mut out = [None, None];
        for (k, o) in out.iter_mut().enumerate() {
            let i = self.cuts[k].partition_point(|c| c.0 <= s);
            let Some(i) = i.checked_sub(1) else { continue };
            let (t, note) = self.cuts[k][i];
            let c = match self.colors[k][i] {
                Some(c) => c,
                None => {
                    let c = self.resolve(level, heck, t, note);
                    self.colors[k][i] = Some(c);
                    c
                }
            };
            // SaberColorizerManager.Colorize: alpha 1
            *o = c.map(|c| glam::Vec4::new(c.x, c.y, c.z, 1.0));
        }
        out
    }
}

/// A level plus the state that makes evaluating it cheap: the live windows and the per-note look recursion caches.
pub struct Game {
    level: Level,
    note_schedule: Schedule,
    obstacle_schedule: Schedule,
    arc_schedule: Schedule,
    notes: LiveSet<LookState>,
    obstacles: LiveSet<()>,
    arcs: LiveSet<()>,
    attraction: AttractionCache,
    /// The song time of the last [`Game::frame`].
    last_time: Option<f32>,
    /// Heck's tracks at the last frame.
    tracks: crate::heck::TrackFrame,
    sabers: SaberColorizer,
}

impl Game {
    pub fn new(level: Level) -> Game {
        let note_schedule = Schedule::new(level.notes.iter().map(|n| (n.spawn_time, n.end_bound)));
        let obstacle_schedule = Schedule::new(level.obstacles.iter().map(|o| (o.spawn_time, o.end_bound)));
        let arc_schedule = Schedule::new(level.arcs.iter().map(|a| (a.spawn_time, a.end_bound)));
        Game {
            level,
            note_schedule,
            obstacle_schedule,
            arc_schedule,
            notes: LiveSet::default(),
            obstacles: LiveSet::default(),
            arcs: LiveSet::default(),
            attraction: AttractionCache::default(),
            last_time: None,
            tracks: crate::heck::TrackFrame::default(),
            sabers: SaberColorizer::default(),
        }
    }

    pub fn level(&self) -> &Level {
        &self.level
    }

    /// A pcref game run's clock for the arcs' saber attraction; None = normal viewing.
    pub fn set_arc_run_clock(&mut self, clock: Option<crate::arcs::RunClock>) {
        self.attraction = AttractionCache::default();
        self.attraction.run_clock = clock;
    }

    /// The tracks as the last [`Game::frame`] evaluated them.
    pub fn track_frame(&self) -> &crate::heck::TrackFrame {
        &self.tracks
    }

    /// See [`Level::set_provider_colors`].
    pub fn set_provider_colors(&mut self, colors: [[f32; 4]; 11]) {
        self.level.set_provider_colors(colors);
        // the track tables cache provider-fed values: evaluate afresh
        self.tracks = crate::heck::TrackFrame::default();
        self.sabers = SaberColorizer::default();
    }

    /// The viewer's drawing options, from the next frame on. Switching the jumps restarts the live notes' look
    /// recursions (they cached the other rotations).
    pub fn set_view(&mut self, options: crate::view::ViewOptions) {
        if options == self.level.view.options {
            return;
        }
        if options.no_jumps != self.level.view.options.no_jumps {
            self.notes = LiveSet::default();
        }
        self.level.view = self.level.view.with_options(options);
    }

    /// Chroma's settings on the level as it is (a change of what Chroma runs on needs the level set up again). True when
    /// the note colors changed: what the objects precomputed from them (spawn flashes, debris) is the owner's to redo.
    pub fn set_chroma(&mut self, chroma: crate::ChromaSettings) -> bool {
        self.level.options.chroma = chroma;
        let no_note_colors = self.level.mods.chroma && chroma.note_colors_disabled;
        if no_note_colors == self.level.mods.no_note_colors {
            return false;
        }
        self.level.mods.no_note_colors = no_note_colors;
        self.sabers = SaberColorizer::default();
        true
    }

    pub fn set_tricks(&mut self, tricks: Option<std::sync::Arc<crate::view::TrickPoses>>) {
        self.level.view.tricks = tricks;
    }

    pub fn set_highlights(&mut self, highlights: Option<std::sync::Arc<crate::view::Highlights>>) {
        self.level.view.highlights = highlights;
    }

    /// Adds frames of a streamed replay; they may arrive while it plays.
    pub fn append_frames(&mut self, frames: &[bsr_format::bsor::Frame]) {
        let reordered = self.level.replay.reordered_frames;
        let changes = self.level.append_frames(frames);
        self.apply_changes(&changes, self.level.replay.reordered_frames != reordered);
    }

    /// The streamed replay's last frame is in.
    pub fn finish_frames(&mut self) {
        let changes = self.level.finish_frames();
        self.apply_changes(&changes, false);
    }

    /// The schedules take the moved live bounds and spawn-filter flips. When a bound at or before the last evaluated time
    /// moved, a flipped object spawned by then, or frames were inserted under the look recursions, the live set is
    /// rebuilt (seek-pure). A later flip leaves the spawn-order positions up to the live cursor as they were.
    fn apply_changes(&mut self, changes: &FrameChanges, reordered: bool) {
        let [notes, obstacles, arcs] = changes.refiltered;
        let moved = &changes.moved;
        let level = &self.level;
        if !moved.is_empty() || notes.is_finite() {
            self.note_schedule = Schedule::new(level.notes.iter().map(|n| (n.spawn_time, n.end_bound)));
        }
        if obstacles.is_finite() {
            self.obstacle_schedule = Schedule::new(level.obstacles.iter().map(|o| (o.spawn_time, o.end_bound)));
        }
        if arcs.is_finite() {
            self.arc_schedule = Schedule::new(level.arcs.iter().map(|a| (a.spawn_time, a.end_bound)));
        }
        let passed = |spawn: f32| self.last_time.is_some_and(|t| spawn <= t);
        let stale = self.last_time.is_some_and(|t| moved.iter().any(|&(n, old)| old <= t || level.notes[n as usize].end_bound <= t));
        if stale || reordered || passed(notes) {
            self.notes = LiveSet::default();
        }
        if passed(obstacles) {
            self.obstacles = LiveSet::default();
        }
        if passed(arcs) {
            self.arcs = LiveSet::default();
        }
    }

    /// Any time can follow any other (seek-pure): only the live windows and the look caches carry over, and they give
    /// the same result as a fresh evaluation.
    pub fn frame(&mut self, song_time: f64, out: &mut FrameState) {
        let s = song_time as f32;
        self.last_time = Some(s);
        out.clear();
        out.song_time = s;
        let level = &self.level;
        let track = &level.replay;
        // the viewer's smoothing / offset / tricks move the drawn sabers only; the head stays the recorded one
        out.head = track.pose_at(s, Tracked::Head).unwrap_or_default();
        out.left_saber = level.view.saber_pose(track, s, Tracked::Left).unwrap_or_default();
        out.right_saber = level.view.saber_pose(track, s, Tracked::Right).unwrap_or_default();

        // Heck: every track property and path once for this time; the objects read the table
        let heck = level.heck.as_deref();
        if let Some(h) = heck {
            h.evaluate(s, track, &level.provider_inputs, &mut self.tracks);
            if !h.player[crate::heck::PLAYER_ROOT].is_empty() {
                let view = crate::noodle::FrameView { heck: h, frame: &self.tracks };
                out.player = crate::noodle::player_matrix(&view, crate::heck::PLAYER_ROOT);
            }
        }
        let noodle = level.mods.noodle && heck.is_some();
        let chroma = level.mods.chroma && heck.is_some();
        if let (true, Some(h)) = (chroma, heck) {
            out.saber_colors = self.sabers.frame(level, h, s);
        }
        let frame = &self.tracks;
        let view = heck.map(|heck| crate::noodle::FrameView { heck, frame });

        self.notes.update(&self.note_schedule, s);
        for (entry, look) in self.notes.entries.iter_mut() {
            let index = LiveSet::<LookState>::object(&self.note_schedule, *entry);
            let mut state = NoteState::default();
            let drawn = match &view {
                Some(view) if noodle => crate::notes::evaluate_noodle_note(level, index, s, look, view, &mut state),
                view => {
                    let drawn = evaluate_note(level, index, s, look, &mut state);
                    if let (true, Some(view)) = (drawn && chroma, view) {
                        state.chroma_color = crate::notes::chroma_note_color(level, &level.notes[index as usize], s, view);
                    }
                    drawn
                }
            };
            if drawn {
                // marked for the whole flight
                state.highlight = level.view.note_highlight(index);
                out.notes.push(state);
            }
        }

        self.obstacles.update(&self.obstacle_schedule, s);
        for (entry, _) in &self.obstacles.entries {
            let index = LiveSet::<()>::object(&self.obstacle_schedule, *entry);
            let mut state = ObstacleState::default();
            let drawn = if heck.is_some() { crate::obstacles::evaluate_noodle_obstacle(level, index, s, frame, &mut state) } else { evaluate_obstacle(level, index, s, &mut state) };
            if drawn {
                if level.view.highlights.is_some() {
                    let base = state.chroma_color.unwrap_or_else(|| glam::Vec4::from_array(level.provider_inputs.colors[2]));
                    if let Some(c) = level.view.obstacle_highlight(index, base) {
                        state.chroma_color = Some(c);
                    }
                }
                out.obstacles.push(state);
            }
        }

        self.arcs.update(&self.arc_schedule, s);
        for (entry, _) in &self.arcs.entries {
            let index = LiveSet::<()>::object(&self.arc_schedule, *entry);
            let mut state = ArcState::default();
            let drawn = if heck.is_some() {
                crate::arcs::evaluate_noodle_arc(level, index, s, &mut self.attraction, frame, &mut state)
            } else {
                evaluate_arc(level, index, s, &mut self.attraction, &mut state)
            };
            if drawn {
                out.arcs.push(state);
            }
        }

        // recent deliveries: delivered_at in (s - history, s]
        let order = &level.events_by_delivery;
        let events = &track.events;
        let hi = order.partition_point(|&e| events[e as usize].delivered_at <= s);
        let from = s - level.options.cut_history;
        let lo = order[..hi].partition_point(|&e| events[e as usize].delivered_at <= from);
        for &e in &order[lo..hi] {
            let ev = &events[e as usize];
            out.cuts.push(CutState {
                event: e,
                note: level.event_note(e as usize),
                event_type: ev.event_type,
                is_bomb: ev.is_bomb,
                delivered_at: ev.delivered_at,
                age: s - ev.delivered_at,
                cut_point: ev.cut_point,
                cut_normal: ev.cut_normal,
                saber_type: ev.saber_type,
            });
        }
    }
}
