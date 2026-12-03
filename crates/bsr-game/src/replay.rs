//! The replay as the gameplay logic reads it: head and hand poses at any song time (BeatLeader's replayer pose
//! interpolation), the player height track, the frame timeline, and when BeatLeader's replayer hands a recorded note
//! event to the game.
//!
//! Streaming ([`ReplayTrack::streaming`]): playback starts with the first seconds of frames and more are appended while
//! it plays. Reads past the last frame received hold its pose; deliveries that need frames not received yet are
//! provisional until [`ReplayTrack::append_frames`] brings them.
//!
//! BSOR poses are the game's own (Unity space, room space under the player origin), used as recorded.

use bsr_format::bsor::{NoteEventType, Replay};
use glam::{Quat, Vec3};

use crate::movement::jump_offset_y_for_height;
use crate::umath::{d, nlerp, st};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub position: Vec3,
    pub rotation: Quat,
}

impl Default for Pose {
    fn default() -> Pose {
        Pose { position: Vec3::ZERO, rotation: Quat::IDENTITY }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tracked {
    Head,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug)]
struct FramePoses {
    head: Pose,
    left: Pose,
    right: Pose,
}

/// A recorded note event with BeatLeader's replayer timing.
#[derive(Clone, Copy, Debug)]
pub struct ReplayNoteEvent {
    /// Index in the BSOR note events.
    pub index: u32,
    pub event_type: NoteEventType,
    /// BeatLeader's note id, bomb ids normalized.
    pub id: i32,
    pub spawn_time: f32,
    pub event_time: f32,
    /// When it leaves BeatLeader's replayer queue.
    pub queue_time: f32,
    /// The frame song time at which the game handles it ([`ReplayTrack::delivery`]).
    pub delivered_at: f32,
    pub is_bomb: bool,
    /// Good and bad cuts only.
    pub cut_point: Option<Vec3>,
    pub cut_normal: Option<Vec3>,
    pub saber_type: i32,
    pub time_deviation: f32,
}

/// The replay's poses, heights and events.
#[derive(Clone, Debug)]
pub struct ReplayTrack {
    /// Frame song times, ascending (as the decoder keeps them: time-0 and repeated frames dropped).
    pub times: Vec<f32>,
    frames: Vec<FramePoses>,
    /// (time, height) of the automatic player height track.
    heights: Vec<(f32, f32)>,
    info_height: f32,
    pub events: Vec<ReplayNoteEvent>,
    /// Practice speed or the speed modifier: game seconds = song seconds / time_scale.
    pub time_scale: f32,
    /// replay.info.gameVersion minor (1.29 -> 29), 0 when unknown.
    pub game_minor_version: i32,
    pub left_handed: bool,
    frames_complete: bool,
    /// Events [0, settled) have their final delivery; later ones depend on frames not received yet.
    settled: usize,
    /// Frames that arrived out of time order (inserted, not appended).
    pub reordered_frames: u32,
}

impl Default for ReplayTrack {
    fn default() -> ReplayTrack {
        ReplayTrack {
            times: Vec::new(),
            frames: Vec::new(),
            heights: Vec::new(),
            info_height: 1.8,
            events: Vec::new(),
            time_scale: 1.0,
            game_minor_version: 0,
            left_handed: false,
            frames_complete: true,
            settled: 0,
            reordered_frames: 0,
        }
    }
}

fn quat(q: bsr_format::bsor::Quat) -> Quat {
    Quat::from_xyzw(q.x, q.y, q.z, q.w)
}

fn vec3(v: bsr_format::bsor::Vec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

fn pose(p: bsr_format::bsor::Pose) -> Pose {
    Pose { position: vec3(p.position), rotation: quat(p.rotation) }
}

fn frame_poses(f: &bsr_format::bsor::Frame) -> FramePoses {
    FramePoses { head: pose(f.head), left: pose(f.left), right: pose(f.right) }
}

/// The replay's song speed: info.speed when set, else the song speed modifier.
pub fn replay_time_scale(replay: &Replay) -> f32 {
    if replay.info.speed > 0.0001 {
        return replay.info.speed;
    }
    let mods: Vec<&str> = replay.info.modifiers.split(',').map(|m| m.trim()).collect();
    if mods.contains(&"SF") {
        1.5
    } else if mods.contains(&"FS") {
        1.2
    } else if mods.contains(&"SS") {
        0.85
    } else {
        1.0
    }
}

impl ReplayTrack {
    pub fn new(replay: &Replay) -> ReplayTrack {
        Self::build(replay, true)
    }

    /// The track of a replay whose frames are still arriving: the rest come through [`ReplayTrack::append_frames`] and
    /// [`ReplayTrack::finish_frames`].
    pub fn streaming(replay: &Replay) -> ReplayTrack {
        Self::build(replay, false)
    }

    fn build(replay: &Replay, frames_complete: bool) -> ReplayTrack {
        // a stable sort of the (already ordered) frames keeps the binary searches valid for any input
        let mut idx: Vec<usize> = (0..replay.frames.len()).collect();
        idx.sort_by(|&a, &b| replay.frames[a].time.total_cmp(&replay.frames[b].time));
        let times: Vec<f32> = idx.iter().map(|&i| replay.frames[i].time).collect();
        let frames: Vec<FramePoses> = idx.iter().map(|&i| frame_poses(&replay.frames[i])).collect();
        let heights: Vec<(f32, f32)> = replay.heights.iter().map(|h| (h.time, h.height)).collect();
        let game_minor_version = {
            let parts: Vec<&str> = replay.info.game_version.split('.').collect();
            if parts.len() == 3 { parts[1].parse().unwrap_or(0) } else { 0 }
        };
        let mut track = ReplayTrack {
            times,
            frames,
            heights,
            info_height: replay.info.height,
            events: Vec::with_capacity(replay.notes.len()),
            time_scale: replay_time_scale(replay),
            game_minor_version,
            left_handed: replay.info.left_handed,
            frames_complete,
            settled: 0,
            reordered_frames: 0,
        };
        // ReplayBeatmapEventsProcessor's queue: recorded order, keyed by CutTime = spawnTime - timeDeviation (a float
        // property; bombs and misses: spawnTime). Tick stops at the first event not reached: the running maximum.
        let mut run = f32::NEG_INFINITY;
        for (i, n) in replay.notes.iter().enumerate() {
            let cut = n.cut.as_ref().filter(|_| matches!(n.event_type, NoteEventType::Good | NoteEventType::Bad));
            let deviation = cut.map_or(0.0, |c| c.time_deviation);
            let q = if n.spawn_time.is_finite() && deviation.is_finite() { st(d(n.spawn_time) - d(deviation)) } else { n.event_time };
            run = run.max(q);
            // BeatLeader's bomb ids (cut direction 9, or the old -1 / ...99 encodings) to the map's (cut direction Any)
            let mut id = n.note_id;
            let mut is_bomb = n.event_type == NoteEventType::Bomb;
            if id == -1 {
                is_bomb = true;
                id += 39;
            }
            if id > 0 && id < 100_000 {
                if id % 100 == 99 {
                    is_bomb = true;
                    id += 39;
                } else if id % 10 == 9 {
                    is_bomb = true;
                    id -= 1;
                }
            }
            let delivered_at = track.delivery(run);
            track.events.push(ReplayNoteEvent {
                index: i as u32,
                event_type: n.event_type,
                id,
                spawn_time: n.spawn_time,
                event_time: n.event_time,
                queue_time: run,
                delivered_at,
                is_bomb,
                cut_point: cut.map(|c| vec3(c.cut_point)),
                cut_normal: cut.map(|c| vec3(c.cut_normal)),
                saber_type: cut.map_or(-1, |c| c.saber_type),
                time_deviation: deviation,
            });
        }
        track.settled = track.events.iter().position(|e| !track.delivery_final(e.queue_time)).unwrap_or(track.events.len());
        track
    }

    /// Every frame is in (false while a streamed replay's frames still arrive).
    pub fn frames_complete(&self) -> bool {
        self.frames_complete
    }

    pub fn last_frame_time(&self) -> Option<f32> {
        self.times.last().copied()
    }

    /// Adds frames of a streamed replay (the decoder's kept frames, in file order); one out of time order is inserted
    /// where the stable sort of [`ReplayTrack::new`] puts it. Returns the events whose `delivered_at` changed.
    pub fn append_frames(&mut self, frames: &[bsr_format::bsor::Frame]) -> Vec<u32> {
        let mut reopen: Option<f32> = None;
        for f in frames {
            let p = frame_poses(f);
            if self.times.last().is_none_or(|&last| f.time >= last) {
                self.times.push(f.time);
                self.frames.push(p);
            } else {
                let at = self.times.partition_point(|&x| x <= f.time);
                self.times.insert(at, f.time);
                self.frames.insert(at, p);
                self.reordered_frames += 1;
                // deliveries of queue times after the frame two before the insertion can move
                let from = if at >= 2 { self.times[at - 2] } else { f32::NEG_INFINITY };
                reopen = Some(reopen.map_or(from, |r| r.min(from)));
            }
        }
        if let Some(from) = reopen {
            // queue_time is a running maximum: the events after `from` are a suffix
            self.settled = self.settled.min(self.events.partition_point(|e| e.queue_time <= from));
        }
        self.resettle()
    }

    /// The last frame is in: the provisional deliveries become final. Returns the events whose `delivered_at` changed.
    pub fn finish_frames(&mut self) -> Vec<u32> {
        self.frames_complete = true;
        self.resettle()
    }

    /// Whether the delivery of an event leaving the queue at `queue` stays as it is when frames are appended.
    fn delivery_final(&self, queue: f32) -> bool {
        if self.frames_complete {
            return true;
        }
        let k = self.lower_bound(queue);
        (k == 0 && !self.times.is_empty()) || k + 1 < self.times.len()
    }

    /// Recomputes the deliveries not final yet with the frames received so far.
    fn resettle(&mut self) -> Vec<u32> {
        let mut changed = Vec::new();
        let mut settled = self.settled;
        let mut prefix = true;
        for i in self.settled..self.events.len() {
            let q = self.events[i].queue_time;
            let at = self.delivery(q);
            if at.to_bits() != self.events[i].delivered_at.to_bits() {
                self.events[i].delivered_at = at;
                changed.push(i as u32);
            }
            if prefix && self.delivery_final(q) {
                settled = i + 1;
            } else {
                prefix = false;
            }
        }
        self.settled = settled;
        changed
    }

    pub fn has_frames(&self) -> bool {
        self.times.len() >= 2
    }

    /// The last frame at or before `t` (the first frame when `t` precedes it).
    #[inline]
    pub fn frame_index(&self, t: f32) -> usize {
        self.times.partition_point(|&x| x <= t).saturating_sub(1)
    }

    /// The song time of the recorded frame at or before `t` (`t` itself before the first): with "Interpolate replay
    /// frames" off the viewer draws there, each recorded frame held until the next.
    pub fn held_time(&self, t: f32) -> f32 {
        match self.times.first() {
            Some(&first) if t >= first => self.times[self.frame_index(t)],
            _ => t,
        }
    }

    /// First index of a frame at or after `t` (len past the last).
    #[inline]
    pub fn lower_bound(&self, t: f32) -> usize {
        self.times.partition_point(|&x| x < t)
    }

    /// The pose of `which` at song time `t`: BeatLeader VirtualPlayer.PlayFrame between the frame at or before `t` and
    /// the next, f = (SongTime - time) / (nextTime - time) as a float; positions LerpUnclamped, rotations Quaternion.Lerp
    /// (normalized). Past the last frame its pose holds.
    pub fn pose_at(&self, t: f32, which: Tracked) -> Option<Pose> {
        self.pose_at_picked(t, which, |_| None)
    }

    /// [`ReplayTrack::pose_at`] with some frames' poses replaced: `overrides` = (frame song time, pose), in frame order.
    pub fn pose_at_with(&self, t: f32, which: Tracked, overrides: &[(f32, Pose)]) -> Option<Pose> {
        self.pose_at_picked(t, which, |time| overrides.binary_search_by(|o| o.0.total_cmp(&time)).ok().map(|k| overrides[k].1))
    }

    fn pose_at_picked(&self, t: f32, which: Tracked, replaced: impl Fn(f32) -> Option<Pose>) -> Option<Pose> {
        if self.frames.is_empty() {
            return None;
        }
        let i = self.frame_index(t);
        let n = (i + 1).min(self.frames.len() - 1);
        let pick = |k: usize| {
            replaced(self.times[k]).unwrap_or_else(|| {
                let f = &self.frames[k];
                match which {
                    Tracked::Head => f.head,
                    Tracked::Left => f.left,
                    Tracked::Right => f.right,
                }
            })
        };
        let a = pick(i);
        if n == i {
            return Some(a);
        }
        let b = pick(n);
        let (ta, tb) = (self.times[i], self.times[n]);
        let k = st((d(t) - d(ta)) / d((tb - ta).max(1e-6)));
        Some(Pose { position: crate::umath::lerp3_unclamped(a.position, b.position, k), rotation: nlerp(a.rotation, b.rotation, k) })
    }

    /// PlayerTransforms.headPseudoLocalPos at `t`.
    #[inline]
    pub fn head_position(&self, t: f32) -> Vec3 {
        self.pose_at(t, Tracked::Head).map_or(Vec3::new(0.0, 1.75, 0.0), |p| p.position)
    }

    #[inline]
    pub fn frame_head_position(&self, k: usize) -> Vec3 {
        self.frames[k].head.position
    }

    pub fn saber_pose(&self, t: f32, left: bool) -> Option<Pose> {
        self.pose_at(t, if left { Tracked::Left } else { Tracked::Right })
    }

    /// PlayerHeightDetector.playerHeight at `t`: the automatic height track (the last change at or before `t`, the first
    /// before it starts), else info.height.
    pub fn player_height_at(&self, t: f32) -> f32 {
        if self.heights.is_empty() {
            return self.info_height;
        }
        let i = self.heights.partition_point(|h| h.0 <= t);
        self.heights[i.saturating_sub(1)].1
    }

    /// JumpOffsetYProvider.jumpOffsetY at `t` (read when an object spawns).
    #[inline]
    pub fn jump_offset_y_at(&self, t: f32) -> f32 {
        jump_offset_y_for_height(self.player_height_at(t))
    }

    /// The first recorded frame at or past `t` (BeatmapCallbacksController delivers an event in the first frame whose
    /// song time reaches it); `t` itself before the first frame or past the last.
    pub fn delivery_time(&self, t: f32) -> f32 {
        let k = self.lower_bound(t);
        if k > 0 && k < self.times.len() {
            self.times[k]
        } else {
            t
        }
    }

    /// The recorded frame before [`ReplayTrack::delivery_time`] (the song time an Update sees in the delivering frame);
    /// `t` where that returns `t`.
    pub fn frame_before(&self, t: f32) -> f32 {
        let k = self.lower_bound(t);
        if k > 0 && k < self.times.len() {
            self.times[k - 1]
        } else {
            t
        }
    }

    /// BeatLeader's replayer delivery of an event leaving its queue at song time `queue`: ReplayBeatmapEventsProcessor
    /// ticks (SceneKernel, order -9997) BEFORE AudioTimeSyncController (-5000) updates songTime, so it compares the
    /// PREVIOUS frame's song time: the event is handled in the frame after the first frame at or past it. Returns that
    /// frame's song time (`queue` itself before the first frame or past the last).
    pub fn delivery(&self, queue: f32) -> f32 {
        let f = &self.times;
        let k = self.lower_bound(queue);
        if k >= f.len() || k == 0 {
            return queue;
        }
        f[(k + 1).min(f.len() - 1)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bsr_format::bsor::{Frame, NoteCutInfo, NoteEvent, Pose as BPose, Vec3 as BVec3};

    fn frame(t: f32, hx: f32) -> Frame {
        let mut f = Frame { time: t, fps: 90, ..Default::default() };
        f.head = BPose { position: BVec3 { x: hx, y: 1.7, z: 0.0 }, rotation: Default::default() };
        f.head.rotation.w = 1.0;
        f.left.rotation.w = 1.0;
        f.right.rotation.w = 1.0;
        f
    }

    #[test]
    fn delivery_is_the_frame_after() {
        let mut r = Replay::default();
        r.frames = vec![frame(1.0, 0.0), frame(1.01, 0.1), frame(1.02, 0.2), frame(1.03, 0.3)];
        r.notes = vec![NoteEvent {
            note_id: 31301,
            event_time: 1.02,
            spawn_time: 1.015,
            event_type: NoteEventType::Good,
            cut: Some(NoteCutInfo { time_deviation: 0.0, ..Default::default() }),
        }];
        let t = ReplayTrack::new(&r);
        // Cut time 1.015: the first frame at or past it is 1.02, the replayer hands it over in the next one, 1.03.
        assert_eq!(t.events[0].queue_time, 1.015);
        assert_eq!(t.events[0].delivered_at, 1.03);
        // Pose interpolation between frames.
        let p = t.head_position(1.005);
        assert!((p.x - 0.05).abs() < 1e-5);
        assert_eq!(t.head_position(5.0).x, 0.3);
    }

    #[test]
    fn streamed_frames_settle_to_the_whole_track() {
        let mut r = Replay::default();
        r.frames = (0..40).map(|i| frame(1.0 + i as f32 * 0.01, i as f32 * 0.01)).collect();
        r.notes = [1.004f32, 1.0995, 1.2, 1.3851, 1.39]
            .iter()
            .map(|&s| NoteEvent {
                note_id: 31301,
                event_time: s,
                spawn_time: s,
                event_type: NoteEventType::Good,
                cut: Some(NoteCutInfo { time_deviation: 0.0, ..Default::default() }),
            })
            .collect();
        let whole = ReplayTrack::new(&r);
        let mut head = r.clone();
        head.frames.truncate(12);
        let mut t = ReplayTrack::streaming(&head);
        // Events past the frames received deliver provisionally at their queue time; the last frame holds.
        assert_eq!(t.events[2].delivered_at, 1.2);
        assert_eq!(t.head_position(1.3).x, 0.11);
        let mut changed = Vec::new();
        for chunk in r.frames[12..].chunks(5) {
            changed.extend(t.append_frames(chunk));
        }
        changed.extend(t.finish_frames());
        assert!(changed.contains(&2) && !changed.contains(&0));
        assert_eq!(t.times, whole.times);
        for (a, b) in t.events.iter().zip(&whole.events) {
            assert_eq!(a.delivered_at, b.delivered_at);
        }
        assert_eq!(t.head_position(1.205), whole.head_position(1.205));
        // An out-of-order frame is inserted where the whole track's sort puts it.
        let mut late = ReplayTrack::streaming(&head);
        let mut rest: Vec<Frame> = r.frames[12..].to_vec();
        rest.swap(3, 4);
        late.append_frames(&rest);
        late.finish_frames();
        assert_eq!(late.reordered_frames, 1);
        assert_eq!(late.times, whole.times);
        for (a, b) in late.events.iter().zip(&whole.events) {
            assert_eq!(a.delivered_at, b.delivered_at);
        }
    }

    #[test]
    fn held_time_shows_each_recorded_frame() {
        // uneven frame times, positions and rotations that are not unit quaternions (as recorded floats are)
        let mut r = Replay::default();
        r.frames = (0..30)
            .map(|i| {
                let t = 2.0 + i as f32 * 0.0111 + (i % 3) as f32 * 0.0013;
                let mut f = frame(t, 0.1 * i as f32 + 0.013);
                let s = i as f32 * 0.37;
                f.left.position = BVec3 { x: s.sin() * 0.3, y: 1.1 + s.cos() * 0.2, z: 0.05 * i as f32 };
                f.left.rotation = bsr_format::bsor::Quat { x: 0.1 * s.sin(), y: 0.2 * s.cos(), z: 0.05, w: 0.97 + 0.001 * i as f32 };
                f.head.rotation = bsr_format::bsor::Quat { x: 0.01 * i as f32, y: 0.3, z: -0.02, w: 0.95 };
                f
            })
            .collect();
        let t = ReplayTrack::new(&r);
        // before the first frame: the time itself
        assert_eq!(t.held_time(1.5), 1.5);
        for k in 0..t.times.len() {
            let (a, b) = (t.times[k], t.times.get(k + 1).copied().unwrap_or(t.times[k] + 0.02));
            for step in 0..8 {
                let s = a + (b - a) * step as f32 / 8.0;
                if s >= b {
                    continue;
                }
                assert_eq!(t.held_time(s), a, "frame {k} at {s}");
                let f = &r.frames[k];
                for (which, p) in [(Tracked::Head, f.head), (Tracked::Left, f.left)] {
                    let pose = t.pose_at(t.held_time(s), which).unwrap();
                    // the position exactly as recorded, the rotation the recorded one normalized (the last frame, which
                    // holds: as it is)
                    assert_eq!(pose.position.to_array().map(f32::to_bits), [p.position.x, p.position.y, p.position.z].map(f32::to_bits));
                    let raw = Quat::from_xyzw(p.rotation.x, p.rotation.y, p.rotation.z, p.rotation.w);
                    let q = if k + 1 < t.times.len() { raw.normalize() } else { raw };
                    assert_eq!(pose.rotation.to_array(), q.to_array());
                }
            }
        }
        // the interpolated path is untouched: between frames the poses still move
        let mid = (t.times[4] + t.times[5]) / 2.0;
        assert_ne!(t.pose_at(mid, Tracked::Left).unwrap().position, t.pose_at(t.times[4], Tracked::Left).unwrap().position);
    }
}
