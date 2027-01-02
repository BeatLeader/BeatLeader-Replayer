mod live;

use glam::Vec3;

use crate::game::live::{LiveSet, Schedule};
use crate::level::{FrameChanges, Level};
use crate::objects::arcs::{evaluate_arc, ArcState, AttractionCache};
use crate::objects::notes::{evaluate_note, NoteLooks, NoteState};
use crate::objects::obstacles::{evaluate_obstacle, ObstacleState};
use crate::replay::{Pose, Tracked};
use bsr_format::bsor::NoteEventType;

/// A replay note event BeatLeader's replayer delivered recently.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CutState {
    pub event: u32,
    pub note: Option<u32>,
    pub event_type: NoteEventType,
    pub is_bomb: bool,
    pub delivered_at: f32,
    pub age: f32,
    pub cut_point: Option<Vec3>,
    pub cut_normal: Option<Vec3>,
    pub saber_type: i32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameState {
    pub song_time: f32,
    pub head: Pose,
    pub left_saber: Pose,
    pub right_saber: Pose,
    pub notes: Vec<NoteState>,
    pub obstacles: Vec<ObstacleState>,
    pub arcs: Vec<ArcState>,
    pub cuts: Vec<CutState>,
    /// Noodle's AssignPlayerToTrack Root rig: the game draws the room-space head
    pub player: Option<glam::Mat4>,
    /// Chroma's saber colors (A = left) from cuts of notes of the saber's own color type; None
    pub saber_colors: [Option<glam::Vec4>; 2],
    /// The map editor's track layout: no spawns, so no spawn flashes.
    pub editor_track: bool,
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

fn cut_color<V: crate::heck::noodle::TrackView>(
    level: &Level,
    note: &crate::level::NoteDef,
    noodle: &crate::heck::noodle::NoodleObject,
    view: &V,
    cut_time: f32,
) -> Option<glam::Vec4> {
    let (half_jump_duration, jump_duration) = match noodle.movement.filter(|_| level.mods.noodle) {
        Some(m) => (m.half_jump_duration, m.jump_duration),
        None => {
            let movement = level.movement.at(cut_time);
            (movement.half_jump_duration, movement.jump_duration)
        }
    };
    // a Noodle `time` property re-times num2
    let time = crate::heck::noodle::time_property(noodle, view)
        .filter(|_| level.mods.noodle)
        .unwrap_or((cut_time - (note.time - half_jump_duration)) / jump_duration);
    crate::heck::noodle::color_offset(noodle, view, time)
}

/// NoteColorizerManager.ColorizeSaber over the replay's cuts
#[derive(Default)]
struct SaberColorizer {
    built: bool,
    cuts: [Vec<(f32, u32)>; 2],
    colors: [Vec<Option<Option<glam::Vec4>>>; 2],
    cut_tracks: crate::heck::TrackFrame,
}

impl SaberColorizer {
    fn build(&mut self, level: &Level) {
        self.built = true;
        let mut cuts: [Vec<(f32, u32)>; 2] = [Vec::new(), Vec::new()];
        for (event_index, event) in level.replay.events.iter().enumerate() {
            if !matches!(event.event_type, NoteEventType::Good | NoteEventType::Bad)
                || !(0..=1).contains(&event.saber_type)
            {
                continue;
            }
            let Some(note_index) = level.event_note(event_index) else {
                continue;
            };
            let note = &level.notes[note_index as usize];
            let color_index = match note.color {
                bsr_format::beatmap::ColorType::A => 0,
                bsr_format::beatmap::ColorType::B => 1,
                bsr_format::beatmap::ColorType::None => continue,
            };
            if color_index == event.saber_type {
                cuts[color_index as usize].push((event.event_time, note_index));
            }
        }
        for saber_cuts in &mut cuts {
            saber_cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        self.colors = [vec![None; cuts[0].len()], vec![None; cuts[1].len()]];
        self.cuts = cuts;
    }

    /// The note colorizer's Color at the cut: the animated color at NoteJump's num2
    fn resolve(
        &mut self,
        level: &Level,
        heck: &crate::heck::Heck,
        cut_time: f32,
        note_index: u32,
    ) -> Option<glam::Vec4> {
        let note = &level.notes[note_index as usize];
        let (init, animated) = crate::objects::notes::chroma_color_sources(level, note);
        if let Some(noodle) = note
            .overrides
            .noodle
            .as_deref()
            .filter(|noodle| animated && noodle.animated())
        {
            let c = if heck.providers.is_empty() {
                let providers = crate::heck::ProviderFrame::default();
                let view = crate::heck::noodle::AtTime {
                    heck,
                    t: cut_time,
                    providers: &providers,
                };
                cut_color(level, note, noodle, &view, cut_time)
            } else {
                heck.evaluate(
                    cut_time,
                    &level.replay,
                    &level.provider_inputs,
                    &mut self.cut_tracks,
                );
                let view = crate::heck::noodle::FrameView {
                    heck,
                    frame: &self.cut_tracks,
                };
                cut_color(level, note, noodle, &view, cut_time)
            };
            if c.is_some() {
                return c;
            }
        }
        note.overrides.color().filter(|_| init)
    }

    fn frame(
        &mut self,
        level: &Level,
        heck: &crate::heck::Heck,
        song_time: f32,
    ) -> [Option<glam::Vec4>; 2] {
        if !self.built {
            self.build(level);
        }
        let mut out = [None, None];
        for (saber, saber_color) in out.iter_mut().enumerate() {
            let cut_index = self.cuts[saber].partition_point(|c| c.0 <= song_time);
            let Some(cut_index) = cut_index.checked_sub(1) else {
                continue;
            };
            let (cut_time, note) = self.cuts[saber][cut_index];
            let c = match self.colors[saber][cut_index] {
                Some(c) => c,
                None => {
                    let c = self.resolve(level, heck, cut_time, note);
                    self.colors[saber][cut_index] = Some(c);
                    c
                }
            };
            // SaberColorizerManager.Colorize: alpha 1
            *saber_color = c.map(|c| glam::Vec4::new(c.x, c.y, c.z, 1.0));
        }
        out
    }
}

/// What one frame leaves for the next.
struct Aside {
    notes: LiveSet<()>,
    looks: NoteLooks,
    obstacles: LiveSet<()>,
    arcs: LiveSet<()>,
    attraction: AttractionCache,
    last_time: Option<f32>,
    tracks: crate::heck::TrackFrame,
    track: Option<crate::editor::TrackLayout>,
}

impl Aside {
    fn new(level: &Level) -> Aside {
        Aside {
            notes: LiveSet::default(),
            looks: NoteLooks::new(level),
            obstacles: LiveSet::default(),
            arcs: LiveSet::default(),
            attraction: AttractionCache::default(),
            last_time: None,
            tracks: crate::heck::TrackFrame::default(),
            track: None,
        }
    }
}

pub struct Game {
    level: Level,
    note_schedule: Schedule,
    obstacle_schedule: Schedule,
    arc_schedule: Schedule,
    notes: LiveSet<()>,
    looks: NoteLooks,
    obstacles: LiveSet<()>,
    arcs: LiveSet<()>,
    attraction: AttractionCache,
    last_time: Option<f32>,
    tracks: crate::heck::TrackFrame,
    sabers: SaberColorizer,
    track: Option<crate::editor::TrackLayout>,
    placed: Option<crate::inspect::PlacedLevel>,
    aside: Aside,
}

impl Game {
    pub fn new(level: Level) -> Game {
        let note_schedule = Schedule::new(level.notes.iter().map(|n| (n.spawn_time, n.end_bound)));
        let obstacle_schedule =
            Schedule::new(level.obstacles.iter().map(|o| (o.spawn_time, o.end_bound)));
        let arc_schedule = Schedule::new(level.arcs.iter().map(|a| (a.spawn_time, a.end_bound)));
        let looks = NoteLooks::new(&level);
        let aside = Aside::new(&level);
        Game {
            level,
            note_schedule,
            obstacle_schedule,
            arc_schedule,
            notes: LiveSet::default(),
            looks,
            obstacles: LiveSet::default(),
            arcs: LiveSet::default(),
            attraction: AttractionCache::default(),
            last_time: None,
            tracks: crate::heck::TrackFrame::default(),
            sabers: SaberColorizer::default(),
            track: None,
            placed: None,
            aside,
        }
    }

    pub fn level(&self) -> &Level {
        &self.level
    }

    /// A pcref game run's clock for the arcs' saber attraction; None = normal viewing.
    pub fn set_arc_run_clock(&mut self, clock: Option<crate::objects::arcs::RunClock>) {
        self.attraction = AttractionCache::default();
        self.attraction.run_clock = clock;
    }

    pub fn track_frame(&self) -> &crate::heck::TrackFrame {
        &self.tracks
    }

    pub fn set_provider_colors(&mut self, colors: [[f32; 4]; 11]) {
        self.level.set_provider_colors(colors);
        self.tracks = crate::heck::TrackFrame::default();
        self.sabers = SaberColorizer::default();
        self.aside = Aside::new(&self.level);
    }

    pub fn set_view(&mut self, options: crate::replay::view::ViewOptions) {
        if options == self.level.view.options {
            return;
        }
        if options.no_jumps != self.level.view.options.no_jumps
            || options.no_note_look != self.level.view.options.no_note_look
        {
            self.notes = LiveSet::default();
            self.looks.clear();
            self.aside = Aside::new(&self.level);
        }
        self.level.view = self.level.view.with_options(options);
    }

    /// Notes and arcs drawn where the cuts say they stood; None: where the recording's header puts them.
    pub fn place_notes(&mut self, placement: Option<&crate::inspect::NotePlacement>) {
        if let Some(placed) = self.placed.take() {
            placed.restore(&mut self.level);
        } else if placement.is_none() {
            return;
        }
        self.placed = placement
            .map(|placement| crate::inspect::PlacedLevel::place(&mut self.level, placement));
        self.notes = LiveSet::default();
        self.looks.clear();
        self.arcs = LiveSet::default();
        self.attraction = AttractionCache::default();
        self.aside = Aside::new(&self.level);
    }

    pub fn notes_placed(&self) -> bool {
        self.placed.is_some()
    }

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

    pub fn set_tricks(&mut self, tricks: Option<std::sync::Arc<crate::replay::view::TrickPoses>>) {
        self.level.view.tricks = tricks;
    }

    /// The map editor's track (None: the game's jumps).
    pub fn editor_track(&self) -> Option<crate::editor::TrackLayout> {
        self.track
    }

    pub fn set_editor_track(&mut self, layout: Option<crate::editor::TrackLayout>) {
        if layout == self.track {
            return;
        }
        self.track = layout;
        self.notes = LiveSet::default();
        self.obstacles = LiveSet::default();
        self.arcs = LiveSet::default();
    }

    pub fn set_marks(&mut self, marks: Option<std::sync::Arc<crate::editor::Marks>>) {
        self.level.view.marks = marks;
    }

    pub fn set_highlights(
        &mut self,
        highlights: Option<std::sync::Arc<crate::replay::view::Highlights>>,
    ) {
        self.level.view.highlights = highlights;
    }

    pub fn append_frames(&mut self, frames: &[bsr_format::bsor::Frame]) {
        let reordered = self.level.replay.reordered_frames;
        let changes = self.level.append_frames(frames);
        self.apply_changes(&changes, self.level.replay.reordered_frames != reordered);
    }

    pub fn finish_frames(&mut self) {
        let changes = self.level.finish_frames();
        self.apply_changes(&changes, false);
    }

    fn apply_changes(&mut self, changes: &FrameChanges, reordered: bool) {
        self.aside = Aside::new(&self.level);
        let [notes, obstacles, arcs] = changes.refiltered;
        let moved = &changes.moved;
        let level = &self.level;
        if !moved.is_empty() || notes.is_finite() {
            self.note_schedule =
                Schedule::new(level.notes.iter().map(|n| (n.spawn_time, n.end_bound)));
        }
        if obstacles.is_finite() {
            self.obstacle_schedule =
                Schedule::new(level.obstacles.iter().map(|o| (o.spawn_time, o.end_bound)));
        }
        if arcs.is_finite() {
            self.arc_schedule =
                Schedule::new(level.arcs.iter().map(|a| (a.spawn_time, a.end_bound)));
        }
        let passed = |spawn: f32| self.last_time.is_some_and(|t| spawn <= t);
        let stale = self.last_time.is_some_and(|t| {
            moved
                .iter()
                .any(|&(n, old)| old <= t || level.notes[n as usize].end_bound <= t)
        });
        if stale || reordered || passed(notes) {
            self.notes = LiveSet::default();
        }
        if !moved.is_empty() || notes.is_finite() || reordered {
            self.looks.clear();
        }
        if passed(obstacles) {
            self.obstacles = LiveSet::default();
        }
        if passed(arcs) {
            self.arcs = LiveSet::default();
        }
    }

    /// [`Self::frame`] for a second view at another time, on its own track: the played view's
    /// state stays, so its next frame goes on from its last.
    pub fn frame_aside(
        &mut self,
        song_time: f64,
        track: Option<crate::editor::TrackLayout>,
        out: &mut FrameState,
    ) {
        self.swap_aside();
        self.set_editor_track(track);
        self.frame(song_time, out);
        self.swap_aside();
    }

    fn swap_aside(&mut self) {
        use std::mem::swap;
        let aside = &mut self.aside;
        swap(&mut self.notes, &mut aside.notes);
        swap(&mut self.looks, &mut aside.looks);
        swap(&mut self.obstacles, &mut aside.obstacles);
        swap(&mut self.arcs, &mut aside.arcs);
        swap(&mut self.attraction, &mut aside.attraction);
        swap(&mut self.last_time, &mut aside.last_time);
        swap(&mut self.tracks, &mut aside.tracks);
        swap(&mut self.track, &mut aside.track);
    }

    pub fn frame(&mut self, song_time: f64, out: &mut FrameState) {
        let time = song_time as f32;
        self.last_time = Some(time);
        out.clear();
        out.song_time = time;
        let level = &self.level;
        let track = &level.replay;
        out.head = track.pose_at(time, Tracked::Head).unwrap_or_default();
        out.left_saber = level
            .view
            .saber_pose(track, time, Tracked::Left)
            .unwrap_or_default();
        out.right_saber = level
            .view
            .saber_pose(track, time, Tracked::Right)
            .unwrap_or_default();

        // Heck: every track property and path once for this time; the objects read the table
        let heck = level.heck.as_deref();
        if let Some(h) = heck {
            h.evaluate(time, track, &level.provider_inputs, &mut self.tracks);
            if !h.player[crate::heck::PLAYER_ROOT].is_empty() {
                let view = crate::heck::noodle::FrameView {
                    heck: h,
                    frame: &self.tracks,
                };
                out.player = crate::heck::noodle::player_matrix(&view, crate::heck::PLAYER_ROOT);
            }
        }
        let noodle = level.mods.noodle && heck.is_some();
        let chroma = level.mods.chroma && heck.is_some();
        if let (true, Some(h)) = (chroma, heck) {
            out.saber_colors = self.sabers.frame(level, h, time);
        }
        let frame = &self.tracks;
        let view = heck.map(|heck| crate::heck::noodle::FrameView { heck, frame });

        out.editor_track = self.track.is_some();
        if let Some(layout) = &self.track {
            crate::editor::track_objects(level, time, layout, view.as_ref(), out);
        } else {
            let schedule_time = if level.view.options.no_note_look || level.options.preview {
                time - 2e-4
            } else {
                time
            };
            if self.notes.update(&self.note_schedule, schedule_time) {
                self.looks.window_rebuilt();
            }
            if let (true, Some(h)) = (noodle, heck) {
                let schedule = &self.note_schedule;
                let notes = self.notes.entries.iter();
                let notes = notes.map(|(entry, ())| LiveSet::<()>::object(schedule, *entry));
                self.looks
                    .catch_up(level, notes, time, h, &self.tracks.providers);
            }
            for (entry, ()) in &self.notes.entries {
                let index = LiveSet::<()>::object(&self.note_schedule, *entry);
                let look = self.looks.get(index);
                let mut state = NoteState::default();
                let drawn = match &view {
                    Some(view) if noodle => crate::objects::notes::evaluate_noodle_note(
                        level, index, time, look, view, &mut state,
                    ),
                    view => {
                        let drawn = evaluate_note(level, index, time, look, &mut state);
                        if let (true, Some(view)) = (drawn && chroma, view) {
                            state.chroma_color = crate::objects::notes::chroma_note_color(
                                level,
                                &level.notes[index as usize],
                                time,
                                view,
                            );
                        }
                        drawn
                    }
                };
                if drawn {
                    state.highlight = level.view.note_highlight(index);
                    out.notes.push(state);
                }
            }

            self.obstacles.update(&self.obstacle_schedule, time);
            for (entry, _) in &self.obstacles.entries {
                let index = LiveSet::<()>::object(&self.obstacle_schedule, *entry);
                let mut state = ObstacleState::default();
                let drawn = if heck.is_some() {
                    crate::objects::obstacles::evaluate_noodle_obstacle(
                        level, index, time, frame, &mut state,
                    )
                } else {
                    evaluate_obstacle(level, index, time, &mut state)
                };
                if drawn {
                    crate::objects::obstacles::highlight(level, index, &mut state);
                    out.obstacles.push(state);
                }
            }

            self.arcs.update(&self.arc_schedule, time);
            for (entry, _) in &self.arcs.entries {
                let index = LiveSet::<()>::object(&self.arc_schedule, *entry);
                let mut state = ArcState::default();
                let drawn = if heck.is_some() {
                    crate::objects::arcs::evaluate_noodle_arc(
                        level,
                        index,
                        time,
                        &mut self.attraction,
                        frame,
                        &mut state,
                    )
                } else {
                    evaluate_arc(level, index, time, &mut self.attraction, &mut state)
                };
                if drawn {
                    crate::objects::arcs::highlight(level, index, &mut state);
                    out.arcs.push(state);
                }
            }
        }

        let cut_time = if level.view.options.no_note_look || level.options.preview {
            time - 1e-4
        } else {
            time
        };
        let order = &level.events_by_delivery;
        let events = &track.events;
        let hi = order
            .partition_point(|&event_index| events[event_index as usize].delivered_at <= cut_time);
        let from = time - level.options.cut_history;
        let lo = order[..hi]
            .partition_point(|&event_index| events[event_index as usize].delivered_at <= from);
        for &event_index in &order[lo..hi] {
            let replay_event = &events[event_index as usize];
            out.cuts.push(CutState {
                event: event_index,
                note: level.event_note(event_index as usize),
                event_type: replay_event.event_type,
                is_bomb: replay_event.is_bomb,
                delivered_at: replay_event.delivered_at,
                age: time - replay_event.delivered_at,
                cut_point: replay_event.cut_point,
                cut_normal: replay_event.cut_normal,
                saber_type: replay_event.saber_type,
            });
        }
    }
}
