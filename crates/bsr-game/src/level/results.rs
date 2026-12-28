use super::defs::{NoteResult, ObjectOverrides};
use super::placement::{disappear_distances, noodle_filtered};
use super::{FrameChanges, Level};
use crate::level::movement::MISSED_TIME_OFFSET;
use crate::level::time_rows::{GameplayType, ScoringType, CUT_ANY};
use crate::replay::ReplayTrack;
use crate::unity_math::{d, st};
use bsr_format::beatmap::ColorType;
use bsr_format::bsor::{NoteEventType, Replay};

impl Level {
    /// The Noodle spawn filter ([`noodle_filtered`]) over the objects spawning after `from`
    pub(super) fn apply_spawn_filters(&mut self, from: Option<f32>) -> [f32; 3] {
        let mut flipped = [f32::INFINITY; 3];
        let Some(f) = self.spawn_filters.take() else {
            return flipped;
        };
        let pending = |spawn: f32| from.is_none_or(|t| spawn > t);
        for (i, &spawn) in f.note_spawn.iter().enumerate() {
            if !pending(spawn) {
                continue;
            }
            let s = if noodle_filtered(&self.replay, spawn, self.notes[i].time) {
                f32::INFINITY
            } else {
                spawn
            };
            if s.to_bits() != self.notes[i].spawn_time.to_bits() {
                self.notes[i].spawn_time = s;
                self.notes[i].end_bound = self.note_end_bound(i);
                flipped[0] = flipped[0].min(spawn);
            }
        }
        for (o, &end) in self.obstacles.iter_mut().zip(&f.obstacle_end) {
            if !pending(o.spawn_time) {
                continue;
            }
            let b = if noodle_filtered(&self.replay, o.spawn_time, st(d(o.time) + d(o.duration))) {
                f32::NEG_INFINITY
            } else {
                end
            };
            if b.to_bits() != o.end_bound.to_bits() {
                o.end_bound = b;
                flipped[1] = flipped[1].min(o.spawn_time);
            }
        }
        for (a, &end) in self.arcs.iter_mut().zip(&f.arc_end) {
            if !pending(a.spawn_time) {
                continue;
            }
            let b = if noodle_filtered(&self.replay, a.spawn_time, a.tail_time) {
                f32::NEG_INFINITY
            } else {
                end
            };
            if b.to_bits() != a.end_bound.to_bits() {
                a.end_bound = b;
                flipped[2] = flipped[2].min(a.spawn_time);
            }
        }
        self.noodle_filtered = self
            .notes
            .iter()
            .filter(|n| n.spawn_time == f32::INFINITY)
            .count()
            + self
                .obstacles
                .iter()
                .filter(|o| o.end_bound == f32::NEG_INFINITY)
                .count()
            + self
                .arcs
                .iter()
                .filter(|a| a.end_bound == f32::NEG_INFINITY)
                .count();
        self.spawn_filters = Some(f);
        flipped
    }

    /// A Noodle `time` property re-times the despawn
    pub(super) fn retime_bounds(&mut self) {
        let Some(heck) = self.heck.clone() else {
            return;
        };
        if !self.mods.noodle {
            return;
        }
        let timed = |o: &ObjectOverrides| {
            o.tracks()
                .iter()
                .any(|&t| heck.has_prop(t, crate::heck::Prop::Time))
        };
        for o in self.obstacles.iter_mut() {
            if o.end_bound.is_finite() && timed(&o.overrides) {
                o.end_bound = f32::MAX;
            }
        }
        for a in self.arcs.iter_mut() {
            if a.end_bound.is_finite() && timed(&a.overrides) {
                a.end_bound = f32::MAX;
            }
        }
    }
}

impl Level {
    /// Every BSOR note event to its map object
    pub(super) fn match_replay(&mut self) -> usize {
        let game_minor = self.replay.game_minor_version;
        let mut scoring: Vec<u32> = (0..self.notes.len() as u32)
            .filter(|&i| {
                let n = &self.notes[i as usize];
                !n.fake && n.gameplay != GameplayType::Bomb && n.color != ColorType::None
            })
            .collect();
        scoring.sort_by(|&a, &b| {
            self.notes[a as usize]
                .beat
                .total_cmp(&self.notes[b as usize].beat)
        });
        let ids: Vec<[i32; 4]> = scoring
            .iter()
            .map(|&i| self.note_ids(i, game_minor))
            .collect();

        let mut event_note: Vec<Option<u32>> = vec![None; self.replay.events.len()];
        let mut remaining: Vec<u32> = (0..self.replay.events.len() as u32)
            .filter(|&e| !self.replay.events[e as usize].is_bomb)
            .collect();
        remaining.sort_by(|&a, &b| {
            self.replay.events[a as usize]
                .spawn_time
                .total_cmp(&self.replay.events[b as usize].spawn_time)
        });
        let mut found = vec![false; scoring.len()];
        for (j, &ni) in scoring.iter().enumerate() {
            let t = self.notes[ni as usize].time;
            let mut m = 0;
            while m < remaining.len() {
                let ev = &self.replay.events[remaining[m] as usize];
                let diff = d(ev.spawn_time) - d(t);
                if diff > 1.0 {
                    break;
                }
                if diff.abs() < 0.0005 && ids[j].contains(&ev.id) {
                    event_note[remaining[m] as usize] = Some(ni);
                    found[j] = true;
                    remaining.remove(m);
                    break;
                }
                m += 1;
            }
        }
        let broken = remaining.len();
        for (j, &ni) in scoring.iter().enumerate() {
            if found[j] {
                continue;
            }
            if let Some(pos) = remaining
                .iter()
                .position(|&e| ids[j].contains(&self.replay.events[e as usize].id))
            {
                event_note[remaining[pos] as usize] = Some(ni);
                found[j] = true;
                remaining.remove(pos);
            }
        }
        for bi in 0..self.notes.len() {
            let n = &self.notes[bi];
            if n.gameplay != GameplayType::Bomb || n.fake {
                continue;
            }
            let id = n.line_index * 1000 + n.line_layer * 100 + 3 * 10 + CUT_ANY;
            let id_scoring = id + (ScoringType::NoScore.value() + 2) * 10000;
            let hit = self.replay.events.iter().position(|e| {
                e.is_bomb
                    && e.spawn_time < n.time + 0.01
                    && e.spawn_time > n.time - 0.01
                    && (e.id == 0 || e.id == id || e.id == id_scoring)
            });
            if let Some(e) = hit {
                if event_note[e].is_none() {
                    event_note[e] = Some(bi as u32);
                }
            }
        }
        self.unmatched_events = remaining.len();
        self.unmatched_notes = found.iter().filter(|f| !**f).count();
        self.event_note = event_note;
        broken
    }

    /// The BeatLeader note ids a map scoring object can carry: plain, with scoring
    pub(crate) fn note_ids(&self, i: u32, game_minor: i32) -> [i32; 4] {
        self.note_id_forms(i, game_minor).map(|f| f.0)
    }

    pub fn event_scoring(&self, e: usize) -> Option<ScoringType> {
        let ni = self.event_note(e)?;
        let id = self.replay.events[e].id;
        let forms = self.note_id_forms(ni, self.replay.game_minor_version);
        Some(match forms.iter().position(|f| f.0 == id) {
            Some(k) if k > 0 => {
                ScoringType::from_value(forms[k].1 - 2).unwrap_or(self.notes[ni as usize].scoring)
            }
            _ => self.notes[ni as usize].scoring,
        })
    }

    pub(super) fn note_id_forms(&self, i: u32, game_minor: i32) -> [(i32, i32); 4] {
        let n = &self.notes[i as usize];
        let color = match n.color {
            ColorType::A => 0,
            ColorType::B => 1,
            ColorType::None => 3,
        };
        let link = n.gameplay == GameplayType::BurstSliderElement;
        // links carry the chain's HEAD lane in the id; from game 1.29 on the last link uses its own
        let (line, layer) = match n.chain {
            Some(c) if link => (
                self.chains[c as usize].head_line_index,
                self.chains[c as usize].head_line_layer,
            ),
            _ => (n.line_index, n.line_layer),
        };
        let cut = if link { CUT_ANY } else { n.cut_direction };
        let mut id = line * 1000 + layer * 100 + color * 10 + cut;
        // a link is ChainLinkArcHead when an arc starts on it
        let mut scoring = n.scoring;
        if link
            && self.arcs.iter().any(|a| {
                (a.beat - n.beat).abs() < 0.005
                    && a.head_line_index == line
                    && a.head_line_layer == layer
            })
        {
            scoring = ScoringType::ChainLinkArcHead;
        }
        let st_v = scoring.value() + 2;
        let id_with_scoring = id + st_v * 10000;
        let last_link = link
            && n.chain
                .is_some_and(|c| n.slice_index == self.chains[c as usize].slice_count - 1);
        let alt = match scoring {
            ScoringType::ChainHead => ScoringType::ArcHead.value() + 2,
            ScoringType::ArcHead => ScoringType::ChainHead.value() + 2,
            ScoringType::ChainHeadArcTail => ScoringType::ArcTail.value() + 2,
            ScoringType::ChainHeadArcHead => ScoringType::ArcHead.value() + 2,
            ScoringType::ChainHeadArcHeadArcTail => ScoringType::ArcTail.value() + 2,
            ScoringType::ChainLinkArcHead => {
                if game_minor >= 29 && last_link {
                    id = n.line_index * 1000 + n.line_layer * 100 + color * 10 + cut;
                }
                ScoringType::ChainLink.value() + 2
            }
            ScoringType::ArcHeadArcTail => ScoringType::ArcHead.value() + 2,
            ScoringType::ChainLink if game_minor >= 29 && last_link => {
                id = n.line_index * 1000 + n.line_layer * 100 + color * 10 + cut;
                st_v
            }
            _ => st_v,
        };
        let legacy = match scoring {
            ScoringType::ArcTail => ScoringType::Normal.value() + 2,
            ScoringType::ArcHeadArcTail => ScoringType::ArcTail.value() + 2,
            ScoringType::ChainHeadArcTail => ScoringType::ChainHead.value() + 2,
            ScoringType::ChainLinkArcHead => ScoringType::ChainLink.value() + 2,
            ScoringType::ChainHeadArcHead => ScoringType::ChainHead.value() + 2,
            ScoringType::ChainHeadArcHeadArcTail => ScoringType::ChainHeadArcTail.value() + 2,
            _ => st_v,
        };
        let base = line * 1000 + layer * 100 + color * 10 + cut;
        [
            (base, 0),
            (id_with_scoring, st_v),
            (id + alt * 10000, alt),
            (id + legacy * 10000, legacy),
        ]
    }

    pub(super) fn finish_replay_results(&mut self) {
        for (e, note) in self.event_note.iter().enumerate() {
            let Some(ni) = note else { continue };
            let ev = &self.replay.events[e];
            let n = &mut self.notes[*ni as usize];
            n.replay_event = Some(e as u32);
            n.result = if ev.is_bomb {
                NoteResult::Bomb
            } else {
                match ev.event_type {
                    NoteEventType::Good => NoteResult::Good,
                    NoteEventType::Bad => NoteResult::Bad,
                    NoteEventType::Miss => NoteResult::Miss,
                    NoteEventType::Bomb => NoteResult::Bomb,
                    NoteEventType::Other(_) => NoteResult::None,
                }
            };
            if matches!(
                n.result,
                NoteResult::Good | NoteResult::Bad | NoteResult::Bomb
            ) {
                n.cut_at = ev.delivered_at;
            }
        }
        for i in 0..self.notes.len() {
            self.notes[i].end_bound = self.note_end_bound(i);
        }
        for a in self.arcs.iter_mut() {
            let head = a.head_note.map(|h| &self.notes[h as usize]);
            a.head_result = head.and_then(|h| h.replay_event).map(|e| {
                let ev = &self.replay.events[e as usize];
                (ev.event_time, ev.event_type != NoteEventType::Good)
            });
            // SliderController.SetSaberAttraction: on at the head note's good cut
            a.attract_from = if self.options.preview {
                f32::INFINITY
            } else if !a.has_head_note {
                a.time
            } else if a.head_note.is_none() {
                f32::INFINITY
            } else {
                match a.head_result {
                    Some((t, true)) => {
                        t + crate::objects::arcs::FADE_OUT_DURATION
                            + crate::objects::arcs::STAY_OFF_DURATION
                    }
                    Some((t, false)) => t,
                    None => a.time,
                }
            };
        }
        let mut by_delivery: Vec<u32> = (0..self.replay.events.len() as u32).collect();
        by_delivery.sort_by(|&a, &b| {
            self.replay.events[a as usize]
                .delivered_at
                .total_cmp(&self.replay.events[b as usize].delivered_at)
        });
        self.events_by_delivery = by_delivery;
    }

    pub(super) fn note_end_bound(&self, i: usize) -> f32 {
        let n = &self.notes[i];
        let hjd = match n.overrides.noodle.as_ref().and_then(|o| o.movement) {
            Some(m) => m.half_jump_duration,
            None => {
                self.movement
                    .at(st(d(n.time) + d(MISSED_TIME_OFFSET)))
                    .half_jump_duration
            }
        };
        if !n.spawn_time.is_finite() {
            return f32::NEG_INFINITY;
        }
        // a Noodle `time` property re-times the despawn: the evaluation decides
        if let (true, Some(h)) = (self.mods.noodle, self.heck.as_ref()) {
            if n.overrides
                .tracks()
                .iter()
                .any(|&t| h.has_prop(t, crate::heck::Prop::Time))
            {
                return n.cut_at.min(f32::MAX);
            }
        }
        n.cut_at.min(n.time + hjd + 1e-3)
    }

    /// Adds frames of a streamed replay
    pub fn append_frames(&mut self, frames: &[bsr_format::bsor::Frame]) -> FrameChanges {
        let previous_last = self.replay.last_frame_time();
        let reordered = self.replay.reordered_frames;
        let changed = self.replay.append_frames(frames);
        let from = if self.replay.reordered_frames != reordered {
            None
        } else {
            previous_last
        };
        let moved = self.apply_deliveries(&changed);
        let refiltered = self.apply_spawn_filters(from);
        self.refresh_spawn_head(from);
        FrameChanges { moved, refiltered }
    }

    pub fn finish_frames(&mut self) -> FrameChanges {
        let previous_last = self.replay.last_frame_time();
        let changed = self.replay.finish_frames();
        let moved = self.apply_deliveries(&changed);
        let refiltered = self.apply_spawn_filters(previous_last);
        self.refresh_spawn_head(previous_last);
        FrameChanges { moved, refiltered }
    }

    pub(super) fn refresh_spawn_head(&mut self, from: Option<f32>) {
        if self.rotation_mode {
            return;
        }
        for i in 0..self.notes.len() {
            let n = &self.notes[i];
            let spawn = self
                .spawn_filters
                .as_ref()
                .map_or(n.spawn_time, |f| f.note_spawn[i]);
            if from.is_some_and(|f| spawn < f) {
                continue;
            }
            let hz = self.replay.head_position(spawn).z;
            let (min, max) = disappear_distances(
                &self.movement,
                hz,
                n.spawn.visual,
                spawn,
                n.spawn.move_offset.z,
            );
            let sp = &mut self.notes[i].spawn;
            sp.disappear_min = min;
            sp.disappear_max = max;
        }
    }

    pub(super) fn apply_deliveries(&mut self, events: &[u32]) -> Vec<(u32, f32)> {
        let mut moved = Vec::new();
        for &e in events {
            let Some(ni) = self.event_note(e as usize) else {
                continue;
            };
            let i = ni as usize;
            if !matches!(
                self.notes[i].result,
                NoteResult::Good | NoteResult::Bad | NoteResult::Bomb
            ) {
                continue;
            }
            let previous = self.notes[i].end_bound;
            self.notes[i].cut_at = self.replay.events[e as usize].delivered_at;
            self.notes[i].end_bound = self.note_end_bound(i);
            if self.notes[i].end_bound.to_bits() != previous.to_bits() {
                moved.push((ni, previous));
            }
        }
        if !events.is_empty() {
            let ev = &self.replay.events;
            self.events_by_delivery.sort_by(|&a, &b| {
                ev[a as usize]
                    .delivered_at
                    .total_cmp(&ev[b as usize].delivered_at)
                    .then(a.cmp(&b))
            });
        }
        moved
    }

    /// BeatLeader's cut delivery on a pcref run's own frames, the debris spawner's
    pub fn set_run_deliveries(&mut self, times: &[f32], freezes: &[f32]) {
        for i in 0..self.notes.len() {
            let Some(e) = self.notes[i].replay_event else {
                continue;
            };
            if !matches!(
                self.notes[i].result,
                NoteResult::Good | NoteResult::Bad | NoteResult::Bomb
            ) {
                continue;
            }
            let queue = self.replay.events[e as usize].queue_time;
            self.notes[i].cut_at = crate::objects::debris::run_delivery(times, freezes, queue).0;
            self.notes[i].end_bound = self.note_end_bound(i);
        }
    }

    pub fn rematch(&mut self, replay: &Replay) {
        self.replay = ReplayTrack::new(replay);
        for n in self.notes.iter_mut() {
            n.replay_event = None;
            n.result = NoteResult::None;
            n.cut_at = f32::INFINITY;
        }
        self.match_replay();
        self.finish_replay_results();
    }
}
