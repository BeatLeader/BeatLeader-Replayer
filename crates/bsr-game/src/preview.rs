//! Map preview: a difficulty played without a replay. The level runs on the replay path unchanged, fed a stand-in replay
//! of a player standing still ([`replay`]) whose note events are made from the level's own notes ([`cut_events`],
//! [`crate::Level::rematch`]):
//!
//! - Auto-cut (the default): every color note, chain head and chain link is cut perfectly at its own time, as the game
//!   cuts it: the saber's tip moves along the note's arrow (local -Y: directionOK at cutDirAngle -90°), its blade points
//!   down the lane, so the cut plane's normal (ThreePointsToBox) is Cross(move, blade); the cut point is the note's
//!   centre, both ratings 1. Bombs and walls are never hit; arcs draw without the saber attraction.
//! - Pass-through: every scoring note is missed at its missed mark, as the game misses a note nobody swings at.
//! - Zen Mode ([`ZenMode`]): BeatmapDataZenModeTransform keeps everything but BeatmapObjectData (and keeps waypoints):
//!   every note, bomb, arc, chain and wall goes, Noodle fakes too; events and custom events stay. Chroma's Force Zen Mode
//!   Walls keeps ObstacleData too (no head-wall interaction). The game's v4 loader drops every object under zenMode, so
//!   the forced walls vanish on v4 maps: a mod bug, here the walls stay on v4 maps too. The frames stay Auto-cut's; what
//!   objects drive (lane rotation, beat lines, cut effects and sounds) has nothing to follow. The game also shows no HUD
//!   and no flying scores in Zen.
//!
//! The stand-in player (the game's defaults): the head at FirstPersonFlyingController's (0, 1.7, 0), identity rotation;
//! player height 1.8 (head + headPosToPlayerHeightOffset, automaticPlayerHeight on), so the jump offset is 0; the hands
//! at VRController's untracked defaults, identity rotation. No modifiers, speed 1, the map's dynamic jump, never failing.
//!
//! Frames: a regular [`FRAME_RATE`] grid. A cut is delivered in the first frame at or after the note time (BeatLeader's
//! replayer hands an event over the frame after the first one past its cut time: the cut time sits between the two
//! frames before it).

use bsr_format::bsor::{Frame, NoteCutInfo, NoteEvent, NoteEventType, Pose as BPose, Quat as BQuat, Replay, ReplayInfo, Vec3 as BVec3};
use bsr_format::beatmap::ColorType;
use bsr_format::{BpmTimeline, LoadedMap};
use glam::{Quat, Vec3};

use crate::debris::drawn_note;
use crate::level::Level;
use crate::movement::MISSED_TIME_OFFSET;
use crate::notes::{LookState, NoteState};
use crate::timerow::GameplayType;

pub const FRAME_RATE: f32 = 90.0;
/// FirstPersonFlyingController.OnEnable position.
pub const HEAD: Vec3 = Vec3::new(0.0, 1.7, 0.0);
/// PlayerHeightDetector: headPseudoLocalPos.y + headPosToPlayerHeightOffset (0.1f).
pub const PLAYER_HEIGHT: f32 = 1.8;
/// VRController.kLeftControllerDefaultPosition / kRightControllerDefaultPosition.
pub const LEFT_HAND: Vec3 = Vec3::new(-0.2, 0.05, 0.0);
pub const RIGHT_HAND: Vec3 = Vec3::new(0.2, 0.05, 0.0);
/// The cuts' saber speed (m/s): the median bladeSpeed of 9666 good cuts in 12 BeatLeader replays (p10 22.5, p90 45.2).
pub const SABER_SPEED: f32 = 32.75;
/// The game version the stand-in replay names.
pub const GAME_VERSION: &str = "1.44.1";
/// Seconds of frames past the map's end (the song's tail plays on).
const TAIL: f32 = 10.0;

/// The map preview's Zen Mode ([`crate::Options::zen`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ZenMode {
    pub walls: ZenWalls,
}

/// The walls a Zen preview keeps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ZenWalls {
    /// The game's Zen Mode.
    #[default]
    None,
    /// Decorative walls only: fake, permanently uninteractable, and walls outside the four lanes.
    Decorative,
    /// Chroma's Force Zen Mode Walls (the mod's setting or a map's `_settings._chroma._forceZenModeWalls`), on every map
    /// version.
    All,
    /// Strictly non-interactable walls only: fake or permanently uninteractable Noodle walls (matches ChroViewer).
    NonInteractable,
}

impl ZenWalls {
    /// The page's code: 0 None, 1 Decorative, 2 All, 3 NonInteractable (anything else: None).
    pub fn from_code(code: u32) -> ZenWalls {
        match code {
            1 => ZenWalls::Decorative,
            2 => ZenWalls::All,
            3 => ZenWalls::NonInteractable,
            _ => ZenWalls::None,
        }
    }

    pub fn code(self) -> u32 {
        match self {
            ZenWalls::None => 0,
            ZenWalls::Decorative => 1,
            ZenWalls::All => 2,
            ZenWalls::NonInteractable => 3,
        }
    }
}

fn bvec(v: Vec3) -> BVec3 {
    BVec3 { x: v.x, y: v.y, z: v.z }
}

fn pose(position: Vec3) -> BPose {
    BPose { position: bvec(position), rotation: BQuat { x: 0.0, y: 0.0, z: 0.0, w: 1.0 } }
}

/// The song time the map's objects and events end (seconds).
pub fn map_end(map: &LoadedMap) -> f32 {
    let b = &map.beatmap;
    let mut beat = 0f32;
    let mut at = |x: f32| {
        if x.is_finite() {
            beat = beat.max(x);
        }
    };
    b.notes.iter().for_each(|n| at(n.beat));
    b.obstacles.iter().for_each(|o| at(o.beat + o.duration.max(0.0)));
    b.arcs.iter().for_each(|a| at(a.tail_beat.max(a.beat)));
    b.chains.iter().for_each(|c| at(c.tail_beat.max(c.beat)));
    b.basic_events.iter().for_each(|e| at(e.beat));
    b.custom_events.iter().for_each(|e| at(e.beat));
    let timeline = BpmTimeline::new(b, map.info.beats_per_minute);
    timeline.beat_to_time(beat).max(map.info.song_duration).max(0.0)
}

/// The stand-in replay of `map` played as characteristic `mode`: frames from 1 / [`FRAME_RATE`] to the map's end + 10 s,
/// no note events ([`cut_events`] makes them from the level).
pub fn replay(map: &LoadedMap, mode: &str) -> Replay {
    let end = map_end(map) + TAIL;
    let count = (end * FRAME_RATE).ceil().max(2.0) as usize;
    let frame = |k: usize| Frame {
        // in double: no accumulated rounding; from frame 1 (the decoder drops time-0 frames)
        time: (k as f64 / FRAME_RATE as f64) as f32,
        fps: FRAME_RATE as i32,
        head: pose(HEAD),
        left: pose(LEFT_HAND),
        right: pose(RIGHT_HAND),
    };
    let info = ReplayInfo {
        version: "preview".into(),
        game_version: GAME_VERSION.into(),
        song_name: map.info.song_name.clone(),
        mapper: map.info.level_author_name.clone(),
        difficulty: map.difficulty.difficulty.clone(),
        mode: mode.to_owned(),
        height: PLAYER_HEIGHT,
        ..ReplayInfo::default()
    };
    Replay { info, frames: (1..=count).map(frame).collect(), ..Replay::default() }
}

/// The perfect cut of a note posed at (`position`, `rotation`, lane rotation `root`): (cut point, cut normal, the saber
/// tip's direction).
pub(crate) fn cut_geometry(position: Vec3, rotation: Quat, root: Quat) -> (Vec3, Vec3, Vec3) {
    let dir = (rotation * Vec3::NEG_Y).normalize_or(Vec3::NEG_Y);
    let blade = root * Vec3::Z;
    let normal = dir.cross(blade).try_normalize().unwrap_or_else(|| (rotation * Vec3::X).normalize_or(Vec3::X));
    (position, normal, dir)
}

/// The stand-in replay's note events for `level` (set up on [`replay`]'s frames): a perfect cut of every scoring note
/// (not fakes, bombs, or notes the Noodle spawn filter drops), or with `pass_through` a miss of each, in note time order.
pub fn cut_events(level: &Level, pass_through: bool) -> Vec<NoteEvent> {
    let track = &level.replay;
    let minor = track.game_minor_version;
    let mut scoring: Vec<u32> = (0..level.notes.len() as u32)
        .filter(|&i| {
            let n = &level.notes[i as usize];
            !n.fake && n.gameplay != GameplayType::Bomb && n.color != ColorType::None && n.spawn_time.is_finite()
        })
        .collect();
    scoring.sort_by(|&a, &b| level.notes[a as usize].time.total_cmp(&level.notes[b as usize].time).then(a.cmp(&b)));
    let mut out = Vec::with_capacity(scoring.len());
    let mut tracks = crate::heck::TrackFrame::default();
    for i in scoring {
        let n = &level.notes[i as usize];
        let t = n.time;
        // BeatLeader's plain note id
        let note_id = level.note_ids(i, minor)[0];
        if pass_through {
            out.push(NoteEvent { note_id, event_time: t + MISSED_TIME_OFFSET, spawn_time: t, event_type: NoteEventType::Miss, cut: None });
            continue;
        }
        // delivered in the first frame at or after the note time (k): the cut time halfway between the two frames before
        let k = track.lower_bound(t);
        let (cut_time, before) = if k >= 2 && k < track.times.len() {
            (0.5 * (track.times[k - 2] + track.times[k - 1]), track.times[k - 1])
        } else {
            (t, t)
        };
        // the note as drawn in the previous frame (Noodle animation included): the game's cutPoint is on the drawn note
        let mut look = LookState::default();
        let mut state = NoteState::default();
        let (point, normal, dir) = if drawn_note(level, i, before, &mut look, &mut state, &mut tracks) {
            cut_geometry(state.position, state.rotation, state.root_rotation)
        } else {
            cut_geometry(n.spawn.world_rotation * (n.spawn.jump_end_offset + Vec3::new(0.0, n.spawn.jump_offset_y, 0.0)), n.spawn.world_rotation * n.spawn.end_rotation, n.spawn.world_rotation)
        };
        let cut = NoteCutInfo {
            speed_ok: true,
            direction_ok: true,
            saber_type_ok: true,
            was_cut_too_soon: false,
            saber_speed: SABER_SPEED,
            saber_dir: bvec(dir),
            saber_type: if n.color == ColorType::A { 0 } else { 1 },
            time_deviation: t - cut_time,
            cut_dir_deviation: 0.0,
            cut_point: bvec(point),
            cut_normal: bvec(normal),
            cut_distance_to_center: 0.0,
            cut_angle: -90.0,
            before_cut_rating: 1.0,
            after_cut_rating: 1.0,
        };
        out.push(NoteEvent { note_id, event_time: cut_time, spawn_time: t, event_type: NoteEventType::Good, cut: Some(cut) });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cut_plane_of_a_down_note() {
        // a down note (identity rotation) in a straight lane: the tip moves down, the blade points forward, the plane's
        // normal is -X (Cross(down, forward)); the saber direction lies in the plane
        let (p, n, d) = cut_geometry(Vec3::new(0.3, 1.0, 0.0), Quat::IDENTITY, Quat::IDENTITY);
        assert_eq!(p, Vec3::new(0.3, 1.0, 0.0));
        assert!((n - Vec3::NEG_X).length() < 1e-6, "{n}");
        assert!((d - Vec3::NEG_Y).length() < 1e-6);
        assert!(n.dot(d).abs() < 1e-6);
        // a right-cut note (rotated +90° about Z: the note's -Y points to +X): the tip moves +X
        let r = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let (_, n2, d2) = cut_geometry(Vec3::ZERO, r, Quat::IDENTITY);
        assert!((d2 - Vec3::X).length() < 1e-6, "{d2}");
        assert!(n2.dot(d2).abs() < 1e-6 && n2.dot(Vec3::Z).abs() < 1e-6);
    }

    /// A catalog Noodle map with path-animated notes (passes vacuously without the pcref catalog): the preview's cut
    /// points are on the drawn notes (the debris' cut records agree); prints how far they are from the plain jump's.
    #[test]
    fn noodle_catalog_cut_points() {
        let Ok(zip) = std::fs::read(r"D:\bsq-perf\pcref\webparity\maps\5E48D1D055AA8BCAB92F718804B2D939A4BA5770.zip") else { return };
        let files = bsr_format::package::MapFiles::from_entries(bsr_format::zip::read_zip(&zip).unwrap());
        let map = files.load("Standard", "ExpertPlus").unwrap().unwrap();
        let mut stand_in = replay(&map, "Standard");
        let mut level = Level::new(&map, &stand_in, &crate::Options { preview: true, ..crate::Options::default() });
        assert!(level.mods.noodle && level.heck.is_some());
        stand_in.notes = cut_events(&level, false);
        level.rematch(&stand_in);
        let debris = crate::debris::NoteDebrisSpawner::new(&level, &stand_in.notes, None);
        // the x / z shift; separately for the notes within the player's reach (the map parks some stacked notes far away)
        let (mut shifts, mut near) = (Vec::new(), Vec::new());
        for rec in debris.cuts() {
            let ev = &level.replay.events[rec.event as usize];
            let c = stand_in.notes[ev.index as usize].cut.as_ref().unwrap();
            let p = Vec3::new(c.cut_point.x, c.cut_point.y, c.cut_point.z);
            assert!((p - rec.cut_point).length() < 1e-4, "cut {} at {}: {p} vs the drawn {}", rec.event, rec.song_time, rec.cut_point);
            // the plain jump's centre at the same frame
            let (mut look, mut state) = (LookState::default(), NoteState::default());
            if crate::notes::evaluate_note(&level, rec.note, rec.song_time, &mut look, &mut state) {
                let s = ((p.x - state.position.x).powi(2) + (p.z - state.position.z).powi(2)).sqrt();
                shifts.push(s);
                if p.x.abs() < 2.0 && p.z < 3.0 {
                    near.push(s);
                }
            }
        }
        let stats = |v: &mut Vec<f32>| {
            v.sort_by(f32::total_cmp);
            let n = v.len().max(1);
            (v.len(), v.iter().filter(|&&s| s > 0.01).count(), v.get(n / 2).copied().unwrap_or(0.0), v.get(n * 9 / 10).copied().unwrap_or(0.0), v.last().copied().unwrap_or(0.0))
        };
        let (n, moved, med, p90, max) = stats(&mut shifts);
        let (nn, nmoved, nmed, np90, nmax) = stats(&mut near);
        println!("{} cuts; ring x / z moved > 1 cm: {moved} of {n} (median {med:.3} m, p90 {p90:.3} m, max {max:.3} m); drawn within reach: {nmoved} of {nn} moved (median {nmed:.3} m, p90 {np90:.3} m, max {nmax:.3} m)", debris.cuts().count());
        assert!(moved > 0, "this map's animations move notes");
        // the drawn note is where the game draws it: a recorded replay's cut points on the same map lie on the notes as
        // drawn at their cuts
        let Ok(rb) = std::fs::read(r"D:\bsq-perf\pcref\webparity\replays\35118712.bsor") else { return };
        let rec_replay = bsr_format::bsor::decode(&rb).unwrap();
        let map = files.load(&rec_replay.info.mode, &rec_replay.info.difficulty).unwrap().unwrap();
        let level = Level::new(&map, &rec_replay, &crate::Options::default());
        let debris = crate::debris::NoteDebrisSpawner::new(&level, &rec_replay.notes, None);
        let mut d: Vec<f32> = debris.cuts().map(|r| (r.cut_point - r.note_pos).length()).collect();
        let (dn, _, dmed, dp90, dmax) = stats(&mut d);
        println!("the replay's {dn} recorded cut points vs the drawn note centres: median {dmed:.3} m, p90 {dp90:.3} m, max {dmax:.3} m");
        assert!(dmed < 0.35, "recorded cut points on the drawn notes");
    }

    #[test]
    fn delivery_is_the_first_frame_at_the_note_time() {
        // a cut time halfway between the two frames before the note's first frame is delivered in that frame
        let mut r = Replay::default();
        r.frames = (1..400).map(|k| Frame { time: (k as f64 / 90.0) as f32, fps: 90, head: pose(HEAD), left: pose(LEFT_HAND), right: pose(RIGHT_HAND) }).collect();
        let track = crate::replay::ReplayTrack::new(&r);
        for &t in &[1.0f32, 1.234, 2.5, 3.3333333] {
            let k = track.lower_bound(t);
            let cut = 0.5 * (track.times[k - 2] + track.times[k - 1]);
            assert_eq!(track.delivery(cut), track.times[k], "note at {t}");
            assert!(track.times[k] >= t && track.times[k - 1] < t);
        }
    }
}
