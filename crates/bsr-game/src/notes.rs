//! Notes, bombs and chain parts: NoteMovement.ManualUpdate (NoteWaiting, NoteFloorMovement, NoteJump) at any song
//! time.
//!
//! Path math runs in the unrotated lane space; the root is `worldRotation · localPosition` with the world rotation, and
//! the rotated child (the cube) carries the jump's start → middle → end rotation and the turn toward the player.
//!
//! NoteJump's look is a per-frame recursion: LookRotation(direction, the rotated object's up of the PREVIOUS frame). It
//! is replayed over the replay's recorded frames from the jump start, so a seek lands on the rotation continuous play
//! gives; a [`LookState`] per live note caches the stepped frames.

use glam::{Mat4, Quat, Vec3, Vec4};

use crate::level::{Level, NoteDef, NoteResult, VisualModifier};
use crate::movement::{END_DISTANCE_OFFSET, MISSED_TIME_OFFSET, MOVE_DURATION};
use crate::noodle::{AtTime, NoodleObject, ObjectOffset, TrackView};
use crate::timerow::GameplayType;
use crate::umath::{add3, d, in_out_quad, lerp, lerp3_unclamped, lerp_unclamped, look_rotation, nlerp, normalized, slerp, st, PI_F};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NotePhase {
    /// NoteWaiting (spawned early: slower NJS events, chain links spawned with their chain); renderers hide it.
    #[default]
    Waiting,
    /// NoteFloorMovement: from 100 m beyond the jump start to the jump start in 0.5 s.
    Floor,
    Jump,
}

/// What the renderer needs of one live note (Unity space, metres).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteState {
    pub note: u32,
    pub gameplay: GameplayType,
    pub color: bsr_format::beatmap::ColorType,
    /// 0 up .. 7 down-right, 8 any, 9 none; Mapping Extensions 1000..=1360 as the map gives it, its dots as 8.
    pub cut_direction: i32,
    pub phase: NotePhase,
    pub visible: bool,
    /// NoteJump num2: 0 at the jump start, 0.5 at the note time, 1 at the despawn; negative before the jump.
    pub jump_progress: f32,
    /// The note root's.
    pub position: Vec3,
    /// The cube's world rotation.
    pub rotation: Quat,
    /// The root's (lane) rotation; `root_rotation⁻¹ · rotation` is the rotated object's local one.
    pub root_rotation: Quat,
    /// NoteController uniform scale (SC 0.5).
    pub scale: f32,
    /// ColorNoteVisuals switches the arrow / circle decals off at 3/4 of the jump.
    pub show_decals: bool,
    /// DisappearingArrowController transparency (1 = opaque); DA / GN only.
    pub arrow_alpha: f32,
    /// GN: decals only.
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
    pub highlight: crate::view::NoteHighlight,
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
            highlight: crate::view::NoteHighlight::None,
        }
    }
}

/// The look recursion's cached steps for one live note.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LookState {
    started: bool,
    /// The next replay frame to step.
    next: usize,
    /// The last evaluated time (a seek back restarts).
    last: f32,
    /// A stepped frame in the jump's first half exists: its rotated-object rotation and up.
    has: bool,
    j: Quat,
    up: Vec3,
}

impl Default for LookState {
    fn default() -> LookState {
        LookState { started: false, next: 0, last: f32::NEG_INFINITY, has: false, j: Quat::IDENTITY, up: Vec3::Y }
    }
}

struct Pose {
    phase: NotePhase,
    num2: f32,
    /// NoteJump._localPosition (lane space, after the 3/4 pull).
    drawn: Vec3,
    /// The rotated object's local rotation; None past half the jump (it keeps the last one).
    rotated: Option<Quat>,
}

/// ColorNoteVisuals draws Mapping Extensions' 2000..=2360 directions as dots (Any).
pub fn drawn_cut_direction(level: &Level, n: &NoteDef) -> i32 {
    if crate::mapping_extensions::is_dot(level.mods.me, n.cut_direction) {
        crate::timerow::CUT_ANY
    } else {
        n.cut_direction
    }
}

/// The viewer's disableJumps: the jump's height at the note time.
fn arrival_y(start_y: f32, gravity: f32, hjd: f32) -> f32 {
    let v = st(d(gravity) * d(hjd));
    st(d(start_y) + d(v) * d(hjd) - d(gravity) * d(hjd) * d(hjd) * 0.5)
}

/// NoteMovement at song time `s`. `head`: headPseudoLocalPos (the look target); `up`: the rotated object's up of the
/// previous frame in lane space.
fn pose(level: &Level, n: &NoteDef, s: f32, head: Vec3, up: Vec3) -> Pose {
    let sp = &n.spawn;
    let mv = level.movement.at(s);
    // NoteWaiting.ShouldWait
    if d(s) - (d(n.time) - d(level.movement.spawn_ahead_time)) < d(mv.waiting_duration) {
        let hz = level.head_z(n.spawn_time);
        let start = level.movement.at(n.spawn_time);
        let local = add3(Vec3::new(0.0, 0.0, st(d(hz) + d(start.move_start_z()))), sp.move_offset);
        return Pose { phase: NotePhase::Waiting, num2: -1.0, drawn: local, rotated: Some(Quat::IDENTITY) };
    }
    // NoteFloorMovement.ShouldMove
    let num = st(d(s) - (d(n.time) - d(MOVE_DURATION) - d(mv.half_jump_duration)));
    let no_jumps = level.view.options.no_jumps;
    if num <= MOVE_DURATION {
        let hz = level.head_z(s);
        let a = add3(Vec3::new(0.0, 0.0, st(d(hz) + d(mv.move_start_z()))), sp.move_offset);
        let b = add3(Vec3::new(0.0, 0.0, st(d(hz) + d(mv.move_end_z()))), sp.move_offset);
        let mut local = lerp3_unclamped(a, b, st(d(num) / d(MOVE_DURATION)));
        let num2 = st((d(s) - (d(n.time) - d(mv.half_jump_duration))) / d(mv.jump_duration));
        if no_jumps {
            // disableJumps: already at the end lane x and the height of the note time, in the end rotation
            local.x = sp.jump_end_offset.x;
            local.y = arrival_y(a.y, mv.gravity(sp.gravity_base), mv.half_jump_duration);
            return Pose { phase: NotePhase::Floor, num2, drawn: local, rotated: Some(sp.end_rotation) };
        }
        return Pose { phase: NotePhase::Floor, num2, drawn: local, rotated: Some(Quat::IDENTITY) };
    }

    // NoteJump refreshes the movement values until the missed mark, then keeps them (taken at the mark itself here;
    // the game takes the first frame at or past it)
    let missed = st(d(n.time) + d(MISSED_TIME_OFFSET));
    let sm = if s < missed { s } else { missed };
    let mvm = if sm == s { mv } else { level.movement.at(sm) };
    let hz = level.head_z(sm);
    let hjd = mvm.half_jump_duration;
    let gravity = mvm.gravity(sp.gravity_base);
    let start = add3(Vec3::new(0.0, 0.0, st(d(hz) + d(mvm.move_end_z()))), sp.move_offset);
    let end = add3(Vec3::new(0.0, 0.0, st(d(hz) + d(mvm.jump_end_z()))), sp.jump_end_offset);
    let num = st(d(s) - (d(n.time) - d(hjd)));
    let num2 = st(d(num) / d(mvm.jump_duration));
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
            slerp(Quat::IDENTITY, sp.middle_rotation, st(d(num2) * d(PI_F) * 4.0).sin())
        } else {
            slerp(sp.middle_rotation, sp.end_rotation, st((d(num2) - 0.125) * d(PI_F) * 2.0).sin())
        };
        rotated = Some(if sp.rotate_towards_player {
            // the head's height blended 0.8 toward the note's, into the lane frame
            let mut h = head;
            h.y = lerp(h.y, local.y, 0.8);
            let h = sp.inverse_world_rotation * h;
            let dir = normalized(local - h);
            let b = look_rotation(dir, up);
            nlerp(q, b, st(d(num2) * 2.0))
        } else {
            q
        });
    }
    let mut drawn = local;
    if num2 >= 0.75 {
        drawn.z = pulled_z(drawn.z, num2);
    }
    Pose { phase: NotePhase::Jump, num2, drawn, rotated }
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

/// NoteJump's yAvoidance bump over the first quarter of the jump (Noodle's transpiler keeps the game's num4 local).
fn avoided_y(y: f32, num2: f32, y_avoidance: f32) -> f32 {
    let c = st(d(num2) * 8.0 * d(PI_F)).cos();
    let num4 = st(0.5 - d(c) * 0.5);
    st(d(y) + d(num4) * d(y_avoidance))
}

/// Past the 3/4 mark the note is pulled away behind the player.
fn pulled_z(z: f32, num2: f32) -> f32 {
    let u = st((d(num2) - 0.75) / 0.25);
    let u = st(d(u) * d(u) * d(u));
    st(d(z) - d(lerp_unclamped(0.0, END_DISTANCE_OFFSET, u)))
}

impl LookState {
    /// Steps the recursion over the replay frames before min(now, note time) (later frames are past half the jump).
    fn advance(&mut self, level: &Level, n: &NoteDef, now: f32) {
        let track = &level.replay;
        if !self.started || now < self.last {
            *self = LookState::default();
            self.started = true;
            // from the earliest possible jump start (frames before the jump reset the state below)
            self.next = track.lower_bound(n.time - level.movement.max_half_jump_duration - 0.01);
        }
        self.last = now;
        let end = track.lower_bound(now.min(n.time));
        for k in self.next..end {
            let t = track.times[k];
            let p = pose(level, n, t, track.frame_head_position(k), if self.has { self.up } else { Vec3::Y });
            if p.phase != NotePhase::Jump {
                // identity until the jump starts (NoteFloorMovement.SetToStart)
                self.has = false;
            } else if let Some(j) = p.rotated {
                self.j = j;
                self.up = j * Vec3::Y;
                self.has = true;
            }
        }
        self.next = self.next.max(end);
    }
}

/// False when the note is not drawn (cut, or past the end of its jump).
pub(crate) fn evaluate_note(level: &Level, index: u32, s: f32, look: &mut LookState, out: &mut NoteState) -> bool {
    s < level.notes[index as usize].cut_at && evaluate_uncut_note(level, index, s, look, out)
}

/// [`evaluate_note`] as if the note weren't cut yet.
pub(crate) fn evaluate_uncut_note(level: &Level, index: u32, s: f32, look: &mut LookState, out: &mut NoteState) -> bool {
    let n = &level.notes[index as usize];
    let sp = &n.spawn;
    let head = level.replay.head_position(s);
    let looks = sp.rotate_towards_player;
    if looks {
        look.advance(level, n, s);
    }
    let up = if looks && look.has { look.up } else { Vec3::Y };
    let p = pose(level, n, s, head, up);
    if p.phase == NotePhase::Jump && p.num2 >= 1.0 {
        return false;
    }
    // past half the jump the rotated object keeps its last first-half rotation (chain parts: the end rotation)
    let mut rotated = match p.rotated {
        Some(j) => j,
        None if looks && look.has => look.j,
        None => sp.end_rotation,
    };
    if let (Some(_), true, Some(fz)) = (p.rotated, looks, level.options.harness_freeze) {
        // pcref harness: the capture pauses the song and keeps rendering, each frame one more NoteJump update at the
        // frozen time (the recursion's fixed point); a rewound capture re-created the note, starting from identity
        if (s - fz.time).abs() < 5e-4 {
            let (mut j, count) = if fz.rewound { (Quat::IDENTITY, fz.frames) } else { (rotated, fz.frames.saturating_sub(1)) };
            for _ in 0..count {
                if let Some(next) = pose(level, n, s, head, j * Vec3::Y).rotated {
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
    out.jump_progress = if p.phase == NotePhase::Jump { p.num2 } else { p.num2.min(0.0) };
    out.position = sp.world_rotation * p.drawn;
    out.root_rotation = sp.world_rotation;
    out.rotation = sp.world_rotation * rotated;
    // showNoteModifierVisuals off: SC notes at scale 1, GN cubes shown, DA / GN arrows opaque
    let visuals = level.view.options.modifier_visuals;
    out.scale = if visuals { sp.uniform_scale } else { 1.0 };
    out.show_decals = !(p.phase == NotePhase::Jump && p.num2 >= 0.75);
    out.hide_cube = sp.visual == VisualModifier::Ghost && visuals;
    out.arrow_alpha = 1.0;
    if sp.visual != VisualModifier::Normal && p.phase == NotePhase::Jump && visuals {
        // DisappearingArrowController: the lane-space z distance of the pulled position to the head
        let dist = (p.drawn.z - (sp.inverse_world_rotation * head).z).abs();
        out.arrow_alpha = ((dist - sp.disappear_min) / (sp.disappear_max - sp.disappear_min)).clamp(0.0, 1.0);
    }
    out.result = n.result;
    out.cut_at = n.cut_at;
    out.world = Mat4::from_scale_rotation_translation(Vec3::splat(out.scale), out.rotation, out.position);
    out.dissolve = 1.0;
    out.chroma_color = None;
    out.cuttable = !n.fake;
    out.fake = n.fake;
    true
}

/// The values a Noodle note's movement reads at one time; the z positions include the head z unless the object has
/// its own movement.
struct NeCtx {
    hjd: f32,
    jd: f32,
    move_start_z: f32,
    move_end_z: f32,
    jump_end_z: f32,
}

struct NePose {
    phase: NotePhase,
    num2: f32,
    /// The note root's world matrix (parent × local).
    root: Mat4,
    root_rot: Quat,
    position: Vec3,
    scale: Vec3,
    /// The rotated object's world rotation; None past the first half of the jump.
    cube: Option<Quat>,
    despawned: bool,
    dissolve: Option<f32>,
    dissolve_arrow: Option<f32>,
    cuttable: Option<f32>,
    /// The normalized time the offsets were sampled at.
    normal_time: f32,
}

fn ne_ctx(level: &Level, n: &NoteDef, o: &NoodleObject, s: f32) -> NeCtx {
    match o.movement {
        Some(m) => {
            // NoodleMovementDataProvider overrides: center ± half jump distance, no head z
            let c = crate::movement::CENTER_Z;
            NeCtx {
                hjd: m.half_jump_duration,
                jd: m.jump_duration,
                move_start_z: st(d(c) + d(st(d(crate::movement::MOVE_DISTANCE) + d(m.half_jump_distance)))),
                move_end_z: st(d(c) + d(m.half_jump_distance)),
                jump_end_z: st(d(c) - d(m.half_jump_distance)),
            }
        }
        None => {
            let mv = level.movement.at(s.min(st(d(n.time) + d(MISSED_TIME_OFFSET))));
            let hz = level.head_z(s);
            NeCtx {
                hjd: mv.half_jump_duration,
                jd: mv.jump_duration,
                move_start_z: st(d(hz) + d(mv.move_start_z())),
                move_end_z: st(d(hz) + d(mv.move_end_z())),
                jump_end_z: st(d(hz) + d(mv.jump_end_z())),
            }
        }
    }
}

/// NoteFloorMovement / NoteJump as the Noodlifier patches change them, through the tracks of `view` at `s`. `head`:
/// the head's world position (player rig applied); `up`: the rotated object's world up of the previous frame.
fn ne_pose<V: TrackView>(level: &Level, n: &NoteDef, o: &NoodleObject, view: &V, s: f32, head: Vec3, up: Vec3) -> NePose {
    let sp = &n.spawn;
    let c = ne_ctx(level, n, o, s);
    let mirror = level.mirrored;
    let t_prop = crate::noodle::time_property(o, view);
    let normal_time = t_prop.unwrap_or_else(|| st((d(s) - (d(n.time) - d(c.jd) * 0.5)) / d(c.jd)));
    let off = if o.animated() { crate::noodle::object_offset(o, view, normal_time, mirror) } else { ObjectOffset::default() };
    let offset = off.position.unwrap_or(Vec3::ZERO);
    let world = match off.rotation {
        Some(r) => o.init_world_rotation * r,
        None => o.init_world_rotation,
    };
    let local_rot = o.local_rotation.unwrap_or(Quat::IDENTITY);
    let root_rot_local = match (off.rotation, off.local_rotation) {
        (None, None) => o.init_world_rotation * local_rot,
        (_, lo) => world * local_rot * lo.unwrap_or(Quat::IDENTITY),
    };
    let scale = match off.scale {
        Some(sc) => o.scale * sc,
        None => o.scale,
    };
    let num_floor = st(d(s) - (d(n.time) - d(MOVE_DURATION) - d(c.hjd)));
    let mut cube: Option<Quat> = None;
    let mut despawned = false;
    let no_jumps = level.view.options.no_jumps;
    let (phase, num2, local) = if num_floor <= MOVE_DURATION && t_prop.is_none() {
        // a definite position slides in from the lead-in
        let a = add3(Vec3::new(0.0, 0.0, c.move_start_z), sp.move_offset + offset);
        let b = add3(Vec3::new(0.0, 0.0, c.move_end_z), sp.move_offset + offset);
        let mut local = lerp3_unclamped(a, b, st(d(num_floor) / d(MOVE_DURATION)));
        if let Some(def) = crate::noodle::definite_position(o, view, 0.0, mirror) {
            local += (def + o.note_offset) - b;
        } else if no_jumps {
            local.x = (sp.jump_end_offset + offset).x;
            local.y = arrival_y(a.y, st(2.0 * d(sp.gravity_base) / (d(c.hjd) * d(c.hjd))), c.hjd);
        }
        let num2 = st((d(s) - (d(n.time) - d(c.hjd))) / d(c.jd));
        (NotePhase::Floor, num2, local)
    } else {
        let num = match t_prop {
            Some(t) => st(d(t) * d(c.jd)),
            None => st(d(s) - (d(n.time) - d(c.hjd))),
        };
        let num2 = st(d(num) / d(c.jd));
        let start = add3(Vec3::new(0.0, 0.0, c.move_end_z), sp.move_offset + offset);
        let end = add3(Vec3::new(0.0, 0.0, c.jump_end_z), sp.jump_end_offset + offset);
        let gravity = st(2.0 * d(sp.gravity_base) / (d(c.hjd) * d(c.hjd)));
        let mut local = Vec3::ZERO;
        local.x = jump_x(start.x, end.x, num2);
        local.z = lerp_unclamped(start.z, end.z, num2);
        let num3 = st(d(gravity) * d(c.hjd));
        local.y = st(d(start.y) + d(num3) * d(num) - d(gravity) * d(num) * d(num) * 0.5);
        if no_jumps {
            local.x = end.x;
            local.y = arrival_y(start.y, gravity, c.hjd);
        } else if sp.y_avoidance != 0.0 && num2 < 0.25 {
            local.y = avoided_y(local.y, num2, sp.y_avoidance);
        }
        let definite = crate::noodle::definite_position(o, view, num2, mirror);
        if let Some(def) = definite {
            local = def + o.note_offset;
        } else if num2 >= 0.75 {
            local.z = pulled_z(local.z, num2);
        }
        if num2 >= 1.0 {
            despawned = true;
        }
        (NotePhase::Jump, num2, local)
    };
    let parent = crate::noodle::object_parent(view.heck(), &o.tracks, n.spawn_time, s).map(|a| crate::noodle::parent_world(view, a, mirror, 0));
    let local_pos = world * local;
    let local_m = Mat4::from_scale_rotation_translation(scale, root_rot_local, local_pos);
    let root = match parent {
        Some(p) => p * local_m,
        None => local_m,
    };
    let parent_rot = parent.map(|p| crate::noodle::matrix_rotation(&p));
    let root_rot = parent_rot.map_or(root_rot_local, |p| p * root_rot_local);
    let position = root.transform_point3(Vec3::ZERO);
    if phase == NotePhase::Jump && num2 < 0.5 {
        cube = Some(if o.disable_look {
            root_rot * sp.end_rotation
        } else {
            // NoteJumpNoodlifier.DoNoteLook: the jump rotation in world space, the look target through the world
            // rotation (and the parent's) so "up" is the lane's
            let a = if no_jumps {
                root_rot * sp.end_rotation
            } else if num2 < 0.125 {
                slerp(root_rot, root_rot * sp.middle_rotation, st(d(num2) * d(PI_F) * 4.0).sin())
            } else {
                slerp(root_rot * sp.middle_rotation, root_rot * sp.end_rotation, st((d(num2) - 0.125) * d(PI_F) * 2.0).sin())
            };
            if sp.rotate_towards_player {
                let mut world_rot = world.inverse();
                if let Some(pr) = parent_rot {
                    world_rot *= pr.inverse();
                }
                let inverse = world_rot.inverse();
                let up_vector = inverse * Vec3::Y;
                let base_up = (world_rot * position).dot(Vec3::Y);
                let head_up = (world_rot * head).dot(Vec3::Y);
                let mult = lerp(head_up, base_up, 0.8) - head_up;
                let vector = head + up_vector * mult;
                let dir = root_rot * (world_rot * normalized(position - vector));
                let b = look_rotation(dir, up);
                nlerp(a, b, st(d(num2) * 2.0))
            } else {
                a
            }
        });
    } else if phase == NotePhase::Floor {
        // NoteFloorMovement.SetToStart: identity (disableNoteLook: the end rotation)
        cube = Some(if o.disable_look || no_jumps { root_rot * sp.end_rotation } else { root_rot });
    }
    NePose {
        phase,
        num2,
        root,
        root_rot,
        position,
        scale,
        cube,
        despawned,
        dissolve: off.dissolve,
        dissolve_arrow: off.dissolve_arrow,
        cuttable: off.cuttable,
        normal_time,
    }
}

impl LookState {
    /// [`LookState::advance`] for a Noodle note, through the tracks at each recorded frame (the slow path); `j` holds
    /// the rotated object's root-relative rotation, `up` its world up.
    fn advance_noodle(&mut self, level: &Level, n: &NoteDef, o: &NoodleObject, heck: &crate::heck::Heck, pf: &crate::heck::ProviderFrame, now: f32) {
        let track = &level.replay;
        // a `time` property re-times the jump: every frame since the spawn can be in its first half
        let retimed = o.tracks.iter().any(|&t| heck.has_prop(t, crate::heck::Prop::Time));
        let hjd = o.movement.map_or(level.movement.max_half_jump_duration, |m| m.half_jump_duration);
        if !self.started || now < self.last {
            *self = LookState::default();
            self.started = true;
            self.next = track.lower_bound(if retimed { n.spawn_time } else { n.time - hjd - 0.01 });
        }
        self.last = now;
        let end = track.lower_bound(if retimed { now } else { now.min(n.time) });
        for k in self.next..end {
            let t = track.times[k];
            let view = AtTime { heck, t, providers: pf };
            let head = world_head(level, &view, track.frame_head_position(k));
            let p = ne_pose(level, n, o, &view, t, head, if self.has { self.up } else { Vec3::Y });
            match p.cube {
                Some(c) if p.phase == NotePhase::Jump => {
                    self.j = p.root_rot.inverse() * c;
                    self.up = c * Vec3::Y;
                    self.has = true;
                }
                Some(_) => self.has = false,
                None => {}
            }
        }
        self.next = self.next.max(end);
    }
}

/// The replay's (room) head under the AssignPlayerToTrack rig.
fn world_head<V: TrackView>(level: &Level, view: &V, room: Vec3) -> Vec3 {
    if level.heck.as_ref().is_some_and(|h| !h.player[crate::heck::PLAYER_ROOT].is_empty()) {
        if let Some(m) = crate::noodle::player_matrix(view, crate::heck::PLAYER_ROOT) {
            return m.transform_point3(room);
        }
    }
    room
}

/// A Noodle note's `noteController.transform` world position and rotation (the look left out); None without Noodle
/// data.
pub(crate) fn noodle_root_pose<V: TrackView>(level: &Level, index: u32, s: f32, view: &V) -> Option<(Vec3, Quat)> {
    let n = &level.notes[index as usize];
    let o = n.overrides.noodle.as_deref()?;
    level.heck.as_ref()?;
    let head = world_head(level, view, level.replay.head_position(s));
    let p = ne_pose(level, n, o, view, s, head, Vec3::Y);
    Some((p.position, p.root_rot))
}

/// [`evaluate_note`] on a Noodle map, through the tracks of `view` at `s`.
pub(crate) fn evaluate_noodle_note<V: TrackView>(level: &Level, index: u32, s: f32, look: &mut LookState, view: &V, out: &mut NoteState) -> bool {
    s < level.notes[index as usize].cut_at && evaluate_uncut_noodle_note(level, index, s, look, view, out)
}

/// [`evaluate_noodle_note`] as if the note weren't cut yet.
pub(crate) fn evaluate_uncut_noodle_note<V: TrackView>(level: &Level, index: u32, s: f32, look: &mut LookState, view: &V, out: &mut NoteState) -> bool {
    let n = &level.notes[index as usize];
    let Some(o) = n.overrides.noodle.as_deref() else {
        return evaluate_uncut_note(level, index, s, look, out);
    };
    let heck = view.heck();
    let head = world_head(level, view, level.replay.head_position(s));
    let looks = n.spawn.rotate_towards_player && !o.disable_look;
    if looks {
        look.advance_noodle(level, n, o, heck, view.providers(), s);
    }
    let up = if looks && look.has { look.up } else { Vec3::Y };
    let p = ne_pose(level, n, o, view, s, head, up);
    if p.despawned {
        return false;
    }
    let cube = match p.cube {
        Some(c) => c,
        // past half the jump: the last first-half rotation, relative to the root as it moves on
        None if looks && look.has => p.root_rot * look.j,
        None => p.root_rot * n.spawn.end_rotation,
    };
    let sp = &n.spawn;
    out.note = index;
    out.gameplay = n.gameplay;
    out.color = n.color;
    out.cut_direction = drawn_cut_direction(level, n);
    out.phase = p.phase;
    out.visible = true;
    out.jump_progress = if p.phase == NotePhase::Jump { p.num2 } else { p.num2.min(0.0) };
    out.position = p.position;
    out.root_rotation = p.root_rot;
    out.rotation = cube;
    // showNoteModifierVisuals off: SC notes at scale 1, GN cubes shown, DA / GN arrows opaque
    let visuals = level.view.options.modifier_visuals;
    let uniform = if visuals { sp.uniform_scale } else { 1.0 };
    out.scale = uniform * p.scale.max_element();
    out.world = p.root * Mat4::from_quat(p.root_rot.inverse() * cube) * Mat4::from_scale(Vec3::splat(uniform));
    out.show_decals = !(p.phase == NotePhase::Jump && p.num2 >= 0.75);
    out.hide_cube = sp.visual == VisualModifier::Ghost && visuals;
    out.arrow_alpha = 1.0;
    if sp.visual != VisualModifier::Normal && p.phase == NotePhase::Jump && visuals {
        let lane = sp.inverse_world_rotation * (p.position - head);
        let dist = lane.z.abs();
        out.arrow_alpha = ((dist - sp.disappear_min) / (sp.disappear_max - sp.disappear_min)).clamp(0.0, 1.0);
    }
    // CutoutManager: dissolveArrow sets the arrow transparency (color notes)
    out.dissolve = p.dissolve.unwrap_or(1.0);
    if let Some(a) = p.dissolve_arrow.filter(|_| n.color != bsr_format::beatmap::ColorType::None && (sp.visual == VisualModifier::Normal || !visuals)) {
        out.arrow_alpha = a;
    }
    out.result = n.result;
    out.cut_at = n.cut_at;
    out.fake = n.fake;
    // uninteractable notes never collide; interactable < 1 disables the colliders
    out.cuttable = !o.uninteractable && p.cuttable.is_none_or(|c| c >= 1.0);
    out.chroma_color = None;
    if level.mods.chroma {
        let (init, animated) = chroma_color_sources(level, n);
        out.chroma_color = animated.then(|| crate::noodle::color_offset(o, view, p.normal_time)).flatten().or_else(|| n.overrides.color().filter(|_| init));
    }
    true
}

/// Which Chroma note colors a note takes: (the static color, the animated track / path color). Disable Note Coloring
/// gates NoteColorize but not BombColorize, and no note or bomb is animated then.
pub(crate) fn chroma_color_sources(level: &Level, n: &NoteDef) -> (bool, bool) {
    if level.mods.no_note_colors {
        (n.gameplay == crate::timerow::GameplayType::Bomb, false)
    } else {
        (true, true)
    }
}

/// Chroma's note color on a map without Noodle.
pub(crate) fn chroma_note_color<V: TrackView>(level: &Level, n: &NoteDef, s: f32, view: &V) -> Option<Vec4> {
    let (init, animated) = chroma_color_sources(level, n);
    let o = n.overrides.noodle.as_deref();
    if let Some(o) = o.filter(|o| animated && o.animated()) {
        let mv = level.movement.at(s);
        let t = st((d(s) - (d(n.time) - d(mv.half_jump_duration))) / d(mv.jump_duration));
        if let Some(c) = crate::noodle::color_offset(o, view, t) {
            return Some(c);
        }
    }
    n.overrides.color().filter(|_| init)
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
