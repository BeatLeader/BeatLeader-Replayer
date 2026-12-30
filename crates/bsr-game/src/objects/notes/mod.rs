//! NoteMovement.ManualUpdate (NoteWaiting, NoteFloorMovement, NoteJump) at any song time.
mod noodle;
pub(crate) use noodle::{
    chroma_color_sources, chroma_note_color, evaluate_noodle_note, evaluate_uncut_noodle_note,
    noodle_root_pose,
};

use glam::{Mat4, Quat, Vec3, Vec4};

use crate::level::movement::{CENTER_Z, END_DISTANCE_OFFSET, MISSED_TIME_OFFSET, MOVE_DURATION};
use crate::level::time_rows::GameplayType;
use crate::level::{Level, NoteDef, NoteResult, VisualModifier};
use crate::unity_math::{
    add3, d, in_out_quad, lerp, lerp3_unclamped, lerp_unclamped, look_rotation, nlerp, normalized,
    slerp, st, PI_F,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NotePhase {
    /// NoteWaiting (spawned early: slower NJS events, chain links spawned with their chain)
    #[default]
    Waiting,
    /// NoteFloorMovement: from 100 m beyond the jump start to the jump start in 0.5 s.
    Floor,
    Jump,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteState {
    pub note: u32,
    pub gameplay: GameplayType,
    pub color: bsr_format::beatmap::ColorType,
    /// 0 up .. 7 down-right, 8 any, 9 none; Mapping Extensions 1000..=1360 as the map gives it
    pub cut_direction: i32,
    pub phase: NotePhase,
    pub visible: bool,
    /// NoteJump num2: 0 at the jump start, 0.5 at the note time, 1 at the despawn
    pub jump_progress: f32,
    pub position: Vec3,
    pub rotation: Quat,
    pub root_rotation: Quat,
    /// NoteController uniform scale (SC 0.5).
    pub scale: f32,
    /// ColorNoteVisuals switches the arrow / circle decals off at 3/4 of the jump.
    pub show_decals: bool,
    /// DisappearingArrowController transparency (1 = opaque); DA / GN only.
    pub arrow_alpha: f32,
    pub hide_cube: bool,
    pub result: NoteResult,
    /// When BeatLeader cuts it (infinity: never).
    pub cut_at: f32,
    /// The cube's full world matrix (Noodle parent, non-uniform scale and shear included).
    pub world: Mat4,
    /// Noodle dissolve: the visible fraction (1 = whole).
    pub dissolve: f32,
    /// Chroma's color, HDR kept; None = the scheme's.
    pub chroma_color: Option<Vec4>,
    pub cuttable: bool,
    /// A Noodle fake (scores nothing).
    pub fake: bool,
    /// The viewer's highlightErrors / highlight115s mark; None in the game's view.
    pub highlight: crate::replay::view::NoteHighlight,
}

impl Default for NoteState {
    fn default() -> NoteState {
        NoteState {
            note: 0,
            gameplay: GameplayType::Normal,
            color: bsr_format::beatmap::ColorType::None,
            cut_direction: 0,
            phase: NotePhase::Waiting,
            visible: false,
            jump_progress: 0.0,
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            root_rotation: Quat::IDENTITY,
            scale: 1.0,
            show_decals: true,
            arrow_alpha: 1.0,
            hide_cube: false,
            result: NoteResult::None,
            cut_at: f32::INFINITY,
            world: Mat4::IDENTITY,
            dissolve: 1.0,
            chroma_color: None,
            cuttable: true,
            fake: false,
            highlight: crate::replay::view::NoteHighlight::None,
        }
    }
}

const LOOK_CHECKPOINT_FRAMES: usize = 16;

#[derive(Clone, Copy, Debug)]
struct LookSnapshot {
    has: bool,
    j: Quat,
    up: Vec3,
}

#[derive(Clone, Debug)]
pub(crate) struct LookState {
    started: bool,
    first: usize,
    next: usize,
    last: f32,
    ready: f32,
    has: bool,
    j: Quat,
    up: Vec3,
    checkpoints: Option<Vec<LookSnapshot>>,
}

impl Default for LookState {
    fn default() -> LookState {
        LookState {
            started: false,
            first: 0,
            next: 0,
            last: f32::NEG_INFINITY,
            ready: f32::NAN,
            has: false,
            j: Quat::IDENTITY,
            up: Vec3::Y,
            checkpoints: None,
        }
    }
}

impl LookState {
    pub(crate) fn with_checkpoints() -> LookState {
        LookState {
            checkpoints: Some(Vec::new()),
            ..LookState::default()
        }
    }

    fn snapshot(&self) -> LookSnapshot {
        LookSnapshot {
            has: self.has,
            j: self.j,
            up: self.up,
        }
    }

    fn seek(&mut self, first: usize, end: usize, now: f32) {
        match &self.checkpoints {
            None => {
                if !self.started || now < self.last {
                    *self = LookState::default();
                    self.started = true;
                    self.next = first;
                }
            }
            Some(_) if !self.started || first != self.first => {
                *self = LookState::with_checkpoints();
                self.started = true;
                self.first = first;
                self.next = first;
                let start = self.snapshot();
                self.checkpoints = Some(vec![start]);
            }
            Some(kept) => {
                let i = (end.saturating_sub(first) / LOOK_CHECKPOINT_FRAMES).min(kept.len() - 1);
                let at = first + i * LOOK_CHECKPOINT_FRAMES;
                if end < self.next || at > self.next {
                    let s = kept[i];
                    (self.has, self.j, self.up) = (s.has, s.j, s.up);
                    self.next = at;
                }
            }
        }
        self.last = now;
    }

    fn stepped(&mut self, k: usize) {
        let snapshot = self.snapshot();
        if let Some(kept) = &mut self.checkpoints {
            let done = k + 1 - self.first;
            if done % LOOK_CHECKPOINT_FRAMES == 0 && done / LOOK_CHECKPOINT_FRAMES == kept.len() {
                kept.push(snapshot);
            }
        }
    }
}

/// Heck providers give the past frames the current frame's values: with providers the states
/// restart with the live window.
#[derive(Clone, Debug)]
pub(crate) struct NoteLooks {
    states: Vec<LookState>,
    kept: bool,
    frames: usize,
    jobs: Vec<(u32, usize, usize)>,
    active: Vec<usize>,
    memo: crate::heck::noodle::FrameMemo,
}

impl NoteLooks {
    pub(crate) fn new(level: &Level) -> NoteLooks {
        NoteLooks {
            states: Vec::new(),
            kept: level.heck.as_deref().is_none_or(|h| h.providers.is_empty()),
            frames: 0,
            jobs: Vec::new(),
            active: Vec::new(),
            memo: Default::default(),
        }
    }

    pub(crate) fn clear(&mut self) {
        self.states.clear();
    }

    pub(crate) fn window_rebuilt(&mut self) {
        if !self.kept {
            self.states.clear();
        }
    }

    pub(crate) fn get(&mut self, note: u32) -> &mut LookState {
        let i = note as usize;
        if i >= self.states.len() {
            let fresh = if self.kept {
                LookState::with_checkpoints()
            } else {
                LookState::default()
            };
            self.states.resize(i + 1, fresh);
        }
        &mut self.states[i]
    }
}

struct Pose {
    phase: NotePhase,
    num2: f32,
    /// NoteJump._localPosition (lane space, after the 3/4 pull).
    drawn: Vec3,
    rotated: Option<Quat>,
}

/// ColorNoteVisuals draws Mapping Extensions' 2000..=2360 directions as dots (Any).
pub fn drawn_cut_direction(level: &Level, n: &NoteDef) -> i32 {
    if crate::level::mapping_extensions::is_dot(level.mods.me, n.cut_direction) {
        crate::level::time_rows::CUT_ANY
    } else {
        n.cut_direction
    }
}

fn arrival_y(start_y: f32, gravity: f32, hjd: f32) -> f32 {
    let v = st(d(gravity) * d(hjd));
    st(d(start_y) + d(v) * d(hjd) - d(gravity) * d(hjd) * d(hjd) * 0.5)
}

/// NoteMovement at song time `s`.
fn pose(level: &Level, n: &NoteDef, song_time: f32, head: Vec3, up: Vec3) -> Pose {
    let sp = &n.spawn;
    let mv = level.movement.at(song_time);
    // NoteWaiting.ShouldWait
    if d(song_time) - (d(n.time) - d(level.movement.spawn_ahead_time)) < d(mv.waiting_duration) {
        let hz = level.head_z(n.spawn_time);
        let start = level.movement.at(n.spawn_time);
        let local = add3(
            Vec3::new(0.0, 0.0, st(d(hz) + d(start.move_start_z()))),
            sp.move_offset,
        );
        return Pose {
            phase: NotePhase::Waiting,
            num2: -1.0,
            drawn: local,
            rotated: Some(Quat::IDENTITY),
        };
    }
    // NoteFloorMovement.ShouldMove
    let num = st(d(song_time) - (d(n.time) - d(MOVE_DURATION) - d(mv.half_jump_duration)));
    let no_jumps = level.view.options.no_jumps;
    if num <= MOVE_DURATION {
        let hz = level.head_z(song_time);
        let a = add3(
            Vec3::new(0.0, 0.0, st(d(hz) + d(mv.move_start_z()))),
            sp.move_offset,
        );
        let b = add3(
            Vec3::new(0.0, 0.0, st(d(hz) + d(mv.move_end_z()))),
            sp.move_offset,
        );
        let mut local = lerp3_unclamped(a, b, st(d(num) / d(MOVE_DURATION)));
        let num2 =
            st((d(song_time) - (d(n.time) - d(mv.half_jump_duration))) / d(mv.jump_duration));
        if no_jumps {
            local.x = sp.jump_end_offset.x;
            local.y = arrival_y(a.y, mv.gravity(sp.gravity_base), mv.half_jump_duration);
            return Pose {
                phase: NotePhase::Floor,
                num2,
                drawn: local,
                rotated: Some(sp.end_rotation),
            };
        }
        return Pose {
            phase: NotePhase::Floor,
            num2,
            drawn: local,
            rotated: Some(Quat::IDENTITY),
        };
    }

    // NoteJump refreshes the movement values until the missed mark, then keeps them
    let missed = st(d(n.time) + d(MISSED_TIME_OFFSET));
    let sm = if song_time < missed {
        song_time
    } else {
        missed
    };
    let mvm = if sm == song_time {
        mv
    } else {
        level.movement.at(sm)
    };
    let hz = level.head_z(sm);
    let hjd = mvm.half_jump_duration;
    let gravity = mvm.gravity(sp.gravity_base);
    let num = st(d(song_time) - (d(n.time) - d(hjd)));
    let num2 = st(d(num) / d(mvm.jump_duration));
    let start_hz = if sp.ramped_head {
        hz * (2.0 * num2).clamp(0.0, 1.0)
    } else {
        hz
    };
    let start = add3(
        Vec3::new(0.0, 0.0, st(d(start_hz) + d(mvm.move_end_z()))),
        sp.move_offset,
    );
    let end = add3(
        Vec3::new(0.0, 0.0, st(d(hz) + d(mvm.jump_end_z()))),
        sp.jump_end_offset,
    );
    let mut local = Vec3::ZERO;
    local.x = jump_x(start.x, end.x, num2);
    local.z = lerp_unclamped(start.z, end.z, num2);
    let num3 = st(d(gravity) * d(hjd));
    local.y = st(d(start.y) + d(num3) * d(num) - d(gravity) * d(num) * d(num) * 0.5);
    if no_jumps {
        local.x = end.x;
        local.y = arrival_y(start.y, gravity, hjd);
    } else if sp.y_avoidance != 0.0 && num2 < 0.25 {
        local.y = avoided_y(local.y, num2, sp.y_avoidance);
    }
    let mut rotated = None;
    if num2 < 0.5 {
        let q = if no_jumps {
            sp.end_rotation
        } else if num2 < 0.125 {
            slerp(
                Quat::IDENTITY,
                sp.middle_rotation,
                st(d(num2) * d(PI_F) * 4.0).sin(),
            )
        } else {
            slerp(
                sp.middle_rotation,
                sp.end_rotation,
                st((d(num2) - 0.125) * d(PI_F) * 2.0).sin(),
            )
        };
        rotated = Some(
            if sp.rotate_towards_player && !level.view.options.no_note_look {
                let mut h = head;
                h.y = lerp(h.y, local.y, 0.8);
                let h = sp.inverse_world_rotation * h;
                let dir = normalized(local - h);
                let b = look_rotation(dir, up);
                nlerp(q, b, st(d(num2) * 2.0))
            } else {
                q
            },
        );
    }
    let mut drawn = local;
    if num2 >= 0.75 {
        drawn.z = pulled_z(drawn.z, num2);
    }
    Pose {
        phase: NotePhase::Jump,
        num2,
        drawn,
        rotated,
    }
}

/// NoteJump's lane change eases in over the first quarter of the jump.
fn jump_x(start: f32, end: f32, num2: f32) -> f32 {
    if start == end {
        start
    } else if num2 < 0.25 {
        st(d(start) + (d(end) - d(start)) * d(in_out_quad(st(d(num2) * 4.0))))
    } else {
        end
    }
}

/// NoteJump's yAvoidance bump over the first quarter of the jump
fn avoided_y(y: f32, num2: f32, y_avoidance: f32) -> f32 {
    let c = st(d(num2) * 8.0 * d(PI_F)).cos();
    let num4 = st(0.5 - d(c) * 0.5);
    st(d(y) + d(num4) * d(y_avoidance))
}

fn pulled_z(z: f32, num2: f32) -> f32 {
    let u = st((d(num2) - 0.75) / 0.25);
    let u = st(d(u) * d(u) * d(u));
    st(d(z) - d(lerp_unclamped(0.0, END_DISTANCE_OFFSET, u)))
}

impl LookState {
    fn advance(&mut self, level: &Level, n: &NoteDef, now: f32) {
        let track = &level.replay;
        let first = track.lower_bound(n.time - level.movement.max_half_jump_duration - 0.01);
        let end = track.lower_bound(now.min(n.time));
        self.seek(first, end, now);
        for k in self.next..end {
            let t = track.times[k];
            let p = pose(
                level,
                n,
                t,
                track.frame_head_position(k),
                if self.has { self.up } else { Vec3::Y },
            );
            if p.phase != NotePhase::Jump {
                // identity until the jump starts (NoteFloorMovement.SetToStart)
                self.has = false;
            } else if let Some(j) = p.rotated {
                self.j = j;
                self.up = j * Vec3::Y;
                self.has = true;
            }
            self.stepped(k);
        }
        self.next = self.next.max(end);
    }
}

pub(crate) fn evaluate_note(
    level: &Level,
    index: u32,
    song_time: f32,
    look: &mut LookState,
    out: &mut NoteState,
) -> bool {
    uncut(level, index, song_time) && evaluate_uncut_note(level, index, song_time, look, out)
}

fn uncut(level: &Level, index: u32, song_time: f32) -> bool {
    let cut_at = level.notes[index as usize].cut_at;
    if level.view.options.no_note_look || level.options.preview {
        song_time <= cut_at + 1e-4
    } else {
        song_time < cut_at
    }
}

pub(crate) fn evaluate_uncut_note(
    level: &Level,
    index: u32,
    song_time: f32,
    look: &mut LookState,
    out: &mut NoteState,
) -> bool {
    let n = &level.notes[index as usize];
    evaluate_spawned_note(level, n, index, song_time, look, out)
}

/// `n` in place of the level's own note `index`: the same note spawned another way.
pub(crate) fn evaluate_spawned_note(
    level: &Level,
    n: &NoteDef,
    index: u32,
    song_time: f32,
    look: &mut LookState,
    out: &mut NoteState,
) -> bool {
    let sp = &n.spawn;
    let head = level.replay.head_position(song_time);
    let looks = sp.rotate_towards_player && !level.view.options.no_note_look;
    if looks {
        look.advance(level, n, song_time);
    }
    let up = if looks && look.has { look.up } else { Vec3::Y };
    let p = pose(level, n, song_time, head, up);
    if p.phase == NotePhase::Jump && p.num2 >= 1.0 {
        return false;
    }
    let mut rotated = match p.rotated {
        Some(j) => j,
        None if looks && look.has => look.j,
        None => sp.end_rotation,
    };
    if let (Some(_), true, Some(fz)) = (p.rotated, looks, level.options.harness_freeze) {
        if (song_time - fz.time).abs() < 5e-4 {
            let (mut j, count) = if fz.rewound {
                (Quat::IDENTITY, fz.frames)
            } else {
                (rotated, fz.frames.saturating_sub(1))
            };
            for _ in 0..count {
                if let Some(next) = pose(level, n, song_time, head, j * Vec3::Y).rotated {
                    j = next;
                }
            }
            rotated = j;
        }
    }
    out.note = index;
    out.gameplay = n.gameplay;
    out.color = n.color;
    out.cut_direction = drawn_cut_direction(level, n);
    out.phase = p.phase;
    out.visible = p.phase != NotePhase::Waiting;
    out.jump_progress = if p.phase == NotePhase::Jump {
        p.num2
    } else {
        p.num2.min(0.0)
    };
    out.position = sp.world_rotation * p.drawn;
    out.root_rotation = sp.world_rotation;
    out.rotation = sp.world_rotation * rotated;
    let visuals = level.view.options.modifier_visuals;
    out.scale = if visuals { sp.uniform_scale } else { 1.0 };
    out.show_decals = !(p.phase == NotePhase::Jump && p.num2 >= 0.75);
    out.hide_cube = sp.visual == VisualModifier::Ghost && visuals;
    out.arrow_alpha = 1.0;
    if sp.visual != VisualModifier::Normal && p.phase == NotePhase::Jump && visuals {
        // DisappearingArrowController: the lane-space z distance of the pulled position to the head
        let dist = (p.drawn.z - (sp.inverse_world_rotation * head).z).abs();
        out.arrow_alpha =
            ((dist - sp.disappear_min) / (sp.disappear_max - sp.disappear_min)).clamp(0.0, 1.0);
    }
    out.result = n.result;
    out.cut_at = n.cut_at;
    out.world =
        Mat4::from_scale_rotation_translation(Vec3::splat(out.scale), out.rotation, out.position);
    out.dissolve = 1.0;
    out.chroma_color = None;
    out.cuttable = !n.fake;
    out.fake = n.fake;
    true
}

/// The editor's track: the note at its own time, `shift` metres along the lane from the cut plane.
pub(crate) fn evaluate_track_note(
    level: &Level,
    index: u32,
    song_time: f32,
    shift: f32,
    out: &mut NoteState,
) {
    let n = &level.notes[index as usize];
    let sp = &n.spawn;
    let mv = level.movement.at(n.time);
    let local = Vec3::new(
        sp.jump_end_offset.x,
        arrival_y(
            sp.move_offset.y,
            mv.gravity(sp.gravity_base),
            mv.half_jump_duration,
        ),
        level.head_z(song_time)
            + CENTER_Z
            + (sp.move_offset.z + sp.jump_end_offset.z) * 0.5
            + shift,
    );
    out.note = index;
    out.gameplay = n.gameplay;
    out.color = n.color;
    out.cut_direction = drawn_cut_direction(level, n);
    out.phase = NotePhase::Jump;
    out.visible = true;
    out.jump_progress = 0.5;
    out.position = sp.world_rotation * local;
    out.root_rotation = sp.world_rotation;
    out.rotation = sp.world_rotation * sp.end_rotation;
    let visuals = level.view.options.modifier_visuals;
    out.scale = if visuals { sp.uniform_scale } else { 1.0 };
    out.show_decals = true;
    out.hide_cube = sp.visual == VisualModifier::Ghost && visuals;
    out.arrow_alpha = 1.0;
    out.result = n.result;
    out.cut_at = n.cut_at;
    out.world =
        Mat4::from_scale_rotation_translation(Vec3::splat(out.scale), out.rotation, out.position);
    out.dissolve = 1.0;
    out.chroma_color = None;
    out.cuttable = !n.fake;
    out.fake = n.fake;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn look_state_default_is_identity() {
        let l = LookState::default();
        assert_eq!(l.up, Vec3::Y);
        assert!(!l.has);
    }
}
