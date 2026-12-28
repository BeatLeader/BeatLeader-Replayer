use super::{
    arrival_y, avoided_y, drawn_cut_direction, evaluate_uncut_note, jump_x, pulled_z, uncut,
    LookState, NoteLooks, NotePhase, NoteState,
};
use crate::heck::noodle::{AtTime, MemoAt, NoodleObject, ObjectOffset, TrackView};
use crate::heck::{Heck, ProviderFrame};
use crate::level::movement::{MISSED_TIME_OFFSET, MOVE_DURATION};
use crate::level::{Level, NoteDef, VisualModifier};
use crate::unity_math::{
    add3, d, lerp, lerp3_unclamped, lerp_unclamped, look_rotation, nlerp, normalized, slerp, st,
    PI_F,
};
use glam::{Mat4, Quat, Vec3, Vec4};

/// A Noodle note's movement values at one time
pub(super) struct NeCtx {
    pub(super) half_jump_duration: f32,
    pub(super) jump_duration: f32,
    pub(super) move_start_z: f32,
    pub(super) move_end_z: f32,
    pub(super) jump_end_z: f32,
}

pub(super) struct NePose {
    pub(super) phase: NotePhase,
    pub(super) num2: f32,
    pub(super) root: Mat4,
    pub(super) root_rot: Quat,
    pub(super) position: Vec3,
    pub(super) scale: Vec3,
    pub(super) cube: Option<Quat>,
    pub(super) despawned: bool,
    pub(super) dissolve: Option<f32>,
    pub(super) dissolve_arrow: Option<f32>,
    pub(super) cuttable: Option<f32>,
    pub(super) normal_time: f32,
}

pub(super) fn ne_ctx(level: &Level, n: &NoteDef, noodle: &NoodleObject, song_time: f32) -> NeCtx {
    match noodle.movement {
        Some(m) => {
            // NoodleMovementDataProvider overrides: center ± half jump distance, no head z
            let c = crate::level::movement::CENTER_Z;
            NeCtx {
                half_jump_duration: m.half_jump_duration,
                jump_duration: m.jump_duration,
                move_start_z: st(d(c)
                    + d(st(
                        d(crate::level::movement::MOVE_DISTANCE) + d(m.half_jump_distance)
                    ))),
                move_end_z: st(d(c) + d(m.half_jump_distance)),
                jump_end_z: st(d(c) - d(m.half_jump_distance)),
            }
        }
        None => {
            let mv = level
                .movement
                .at(song_time.min(st(d(n.time) + d(MISSED_TIME_OFFSET))));
            let hz = level.head_z(song_time);
            NeCtx {
                half_jump_duration: mv.half_jump_duration,
                jump_duration: mv.jump_duration,
                move_start_z: st(d(hz) + d(mv.move_start_z())),
                move_end_z: st(d(hz) + d(mv.move_end_z())),
                jump_end_z: st(d(hz) + d(mv.jump_end_z())),
            }
        }
    }
}

/// NoteFloorMovement / NoteJump with the Noodlifier patches, through the tracks of `view`.
#[allow(clippy::too_many_arguments)]
pub(super) fn ne_pose<V: TrackView>(
    level: &Level,
    n: &NoteDef,
    noodle: &NoodleObject,
    view: &V,
    song_time: f32,
    head: Vec3,
    up: Vec3,
    full: bool,
) -> NePose {
    let sp = &n.spawn;
    let c = ne_ctx(level, n, noodle, song_time);
    let mirror = level.mirrored;
    let t_prop = crate::heck::noodle::time_property(noodle, view);
    let normal_time = t_prop.unwrap_or_else(|| {
        st((d(song_time) - (d(n.time) - d(c.jump_duration) * 0.5)) / d(c.jump_duration))
    });
    let off = if !noodle.animated() {
        ObjectOffset::default()
    } else if full {
        crate::heck::noodle::object_offset(noodle, view, normal_time, mirror)
    } else {
        crate::heck::noodle::object_transform(noodle, view, normal_time, mirror)
    };
    let offset = off.position.unwrap_or(Vec3::ZERO);
    let world = match off.rotation {
        Some(r) => noodle.init_world_rotation * r,
        None => noodle.init_world_rotation,
    };
    let local_rot = noodle.local_rotation.unwrap_or(Quat::IDENTITY);
    let root_rot_local = match (off.rotation, off.local_rotation) {
        (None, None) => noodle.init_world_rotation * local_rot,
        (_, lo) => world * local_rot * lo.unwrap_or(Quat::IDENTITY),
    };
    let scale = match off.scale {
        Some(sc) => noodle.scale * sc,
        None => noodle.scale,
    };
    let num_floor = st(d(song_time) - (d(n.time) - d(MOVE_DURATION) - d(c.half_jump_duration)));
    let mut cube: Option<Quat> = None;
    let mut despawned = false;
    let no_jumps = level.view.options.no_jumps;
    let (phase, num2, local) = if num_floor <= MOVE_DURATION && t_prop.is_none() {
        let a = add3(Vec3::new(0.0, 0.0, c.move_start_z), sp.move_offset + offset);
        let b = add3(Vec3::new(0.0, 0.0, c.move_end_z), sp.move_offset + offset);
        let mut local = lerp3_unclamped(a, b, st(d(num_floor) / d(MOVE_DURATION)));
        if let Some(def) = crate::heck::noodle::definite_position(noodle, view, 0.0, mirror) {
            local += (def + noodle.note_offset) - b;
        } else if no_jumps {
            local.x = (sp.jump_end_offset + offset).x;
            local.y = arrival_y(
                a.y,
                st(2.0 * d(sp.gravity_base) / (d(c.half_jump_duration) * d(c.half_jump_duration))),
                c.half_jump_duration,
            );
        }
        let num2 = st((d(song_time) - (d(n.time) - d(c.half_jump_duration))) / d(c.jump_duration));
        (NotePhase::Floor, num2, local)
    } else {
        let num = match t_prop {
            Some(t) => st(d(t) * d(c.jump_duration)),
            None => st(d(song_time) - (d(n.time) - d(c.half_jump_duration))),
        };
        let num2 = st(d(num) / d(c.jump_duration));
        let start = add3(Vec3::new(0.0, 0.0, c.move_end_z), sp.move_offset + offset);
        let end = add3(
            Vec3::new(0.0, 0.0, c.jump_end_z),
            sp.jump_end_offset + offset,
        );
        let gravity =
            st(2.0 * d(sp.gravity_base) / (d(c.half_jump_duration) * d(c.half_jump_duration)));
        let mut local = Vec3::ZERO;
        local.x = jump_x(start.x, end.x, num2);
        local.z = lerp_unclamped(start.z, end.z, num2);
        let num3 = st(d(gravity) * d(c.half_jump_duration));
        local.y = st(d(start.y) + d(num3) * d(num) - d(gravity) * d(num) * d(num) * 0.5);
        if no_jumps {
            local.x = end.x;
            local.y = arrival_y(start.y, gravity, c.half_jump_duration);
        } else if sp.y_avoidance != 0.0 && num2 < 0.25 {
            local.y = avoided_y(local.y, num2, sp.y_avoidance);
        }
        let definite = crate::heck::noodle::definite_position(noodle, view, num2, mirror);
        if let Some(def) = definite {
            local = def + noodle.note_offset;
        } else if num2 >= 0.75 {
            local.z = pulled_z(local.z, num2);
        }
        if num2 >= 1.0 {
            despawned = true;
        }
        (NotePhase::Jump, num2, local)
    };
    let parent =
        crate::heck::noodle::object_parent(view.heck(), &noodle.tracks, n.spawn_time, song_time)
            .map(|a| crate::heck::noodle::parent_world(view, a, mirror, 0));
    let local_pos = world * local;
    let local_m = Mat4::from_scale_rotation_translation(scale, root_rot_local, local_pos);
    let root = match parent {
        Some(p) => p * local_m,
        None => local_m,
    };
    let parent_rot = parent.map(|p| crate::heck::noodle::matrix_rotation(&p));
    let root_rot = parent_rot.map_or(root_rot_local, |p| p * root_rot_local);
    let position = root.transform_point3(Vec3::ZERO);
    if phase == NotePhase::Jump && num2 < 0.5 {
        cube = Some(if noodle.disable_look {
            root_rot * sp.end_rotation
        } else {
            // NoteJumpNoodlifier.DoNoteLook: the jump rotation in world space
            let a = if no_jumps {
                root_rot * sp.end_rotation
            } else if num2 < 0.125 {
                slerp(
                    root_rot,
                    root_rot * sp.middle_rotation,
                    st(d(num2) * d(PI_F) * 4.0).sin(),
                )
            } else {
                slerp(
                    root_rot * sp.middle_rotation,
                    root_rot * sp.end_rotation,
                    st((d(num2) - 0.125) * d(PI_F) * 2.0).sin(),
                )
            };
            if sp.rotate_towards_player && !level.view.options.no_note_look {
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
        cube = Some(if noodle.disable_look || no_jumps {
            root_rot * sp.end_rotation
        } else {
            root_rot
        });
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

fn noodle_looks(level: &Level, n: &NoteDef, noodle: &NoodleObject) -> bool {
    n.spawn.rotate_towards_player && !noodle.disable_look && !level.view.options.no_note_look
}

impl LookState {
    fn noodle_frames(
        level: &Level,
        n: &NoteDef,
        noodle: &NoodleObject,
        heck: &Heck,
        now: f32,
    ) -> (usize, usize) {
        let track = &level.replay;
        let retimed = noodle
            .tracks
            .iter()
            .any(|&t| heck.has_prop(t, crate::heck::Prop::Time));
        let half_jump_duration = noodle
            .movement
            .map_or(level.movement.max_half_jump_duration, |m| {
                m.half_jump_duration
            });
        let first = track.lower_bound(if retimed {
            n.spawn_time
        } else {
            n.time - half_jump_duration - 0.01
        });
        let end = track.lower_bound(if retimed { now } else { now.min(n.time) });
        (first, end)
    }

    fn noodle_step<V: TrackView>(
        &mut self,
        level: &Level,
        n: &NoteDef,
        noodle: &NoodleObject,
        view: &V,
        head: Vec3,
        k: usize,
    ) {
        let up = if self.has { self.up } else { Vec3::Y };
        let p = ne_pose(level, n, noodle, view, view.time(), head, up, false);
        match p.cube {
            Some(c) if p.phase == NotePhase::Jump => {
                self.j = p.root_rot.inverse() * c;
                self.up = c * Vec3::Y;
                self.has = true;
            }
            Some(_) => self.has = false,
            None => {}
        }
        self.stepped(k);
    }

    /// [`LookState::advance`] for a Noodle note through the tracks at each recorded frame; `j`
    pub(super) fn advance_noodle(
        &mut self,
        level: &Level,
        n: &NoteDef,
        noodle: &NoodleObject,
        heck: &Heck,
        pf: &ProviderFrame,
        now: f32,
    ) {
        if self.ready == now {
            return;
        }
        let track = &level.replay;
        let (first, end) = LookState::noodle_frames(level, n, noodle, heck, now);
        self.seek(first, end, now);
        for k in self.next..end {
            let view = AtTime {
                heck,
                t: track.times[k],
                providers: pf,
            };
            let head = world_head(level, &view, track.frame_head_position(k));
            self.noodle_step(level, n, noodle, &view, head, k);
        }
        self.next = self.next.max(end);
    }
}

impl NoteLooks {
    pub(crate) fn catch_up(
        &mut self,
        level: &Level,
        notes: impl Iterator<Item = u32>,
        now: f32,
        heck: &Heck,
        pf: &ProviderFrame,
    ) {
        if self.frames != level.replay.times.len() {
            self.frames = level.replay.times.len();
            self.states
                .iter_mut()
                .for_each(|look| look.ready = f32::NAN);
        }
        let mut jobs = std::mem::take(&mut self.jobs);
        jobs.clear();
        for index in notes {
            if self
                .states
                .get(index as usize)
                .is_some_and(|look| look.ready == now)
            {
                continue;
            }
            let n = &level.notes[index as usize];
            let Some(o) = n.overrides.noodle.as_deref() else {
                continue;
            };
            if !noodle_looks(level, n, o) || !uncut(level, index, now) {
                continue;
            }
            let (first, end) = LookState::noodle_frames(level, n, o, heck, now);
            let look = self.get(index);
            look.seek(first, end, now);
            look.ready = now;
            if look.next < end {
                jobs.push((index, look.next, end));
            }
        }
        jobs.sort_unstable_by_key(|j| j.1);
        let track = &level.replay;
        let mut active = std::mem::take(&mut self.active);
        active.clear();
        let mut added = 0;
        let mut k = jobs.first().map_or(0, |j| j.1);
        while added < jobs.len() || !active.is_empty() {
            while added < jobs.len() && jobs[added].1 <= k {
                active.push(added);
                added += 1;
            }
            if active.is_empty() {
                k = jobs[added].1;
                continue;
            }
            self.memo.begin(heck);
            let view = MemoAt {
                at: AtTime {
                    heck,
                    t: track.times[k],
                    providers: pf,
                },
                memo: &self.memo,
            };
            let head = world_head(level, &view, track.frame_head_position(k));
            for &j in &active {
                let index = jobs[j].0 as usize;
                let n = &level.notes[index];
                if let Some(o) = n.overrides.noodle.as_deref() {
                    self.states[index].noodle_step(level, n, o, &view, head, k);
                }
            }
            k += 1;
            active.retain(|&j| jobs[j].2 > k);
        }
        for &(index, _, end) in &jobs {
            let look = &mut self.states[index as usize];
            look.next = look.next.max(end);
        }
        self.jobs = jobs;
        self.active = active;
    }
}

/// The replay's (room) head under the AssignPlayerToTrack rig.
pub(super) fn world_head<V: TrackView>(level: &Level, view: &V, room: Vec3) -> Vec3 {
    if level
        .heck
        .as_ref()
        .is_some_and(|h| !h.player[crate::heck::PLAYER_ROOT].is_empty())
    {
        if let Some(m) = crate::heck::noodle::player_matrix(view, crate::heck::PLAYER_ROOT) {
            return m.transform_point3(room);
        }
    }
    room
}

/// A Noodle note's `noteController.transform` world position and rotation (the look left out)
pub(crate) fn noodle_root_pose<V: TrackView>(
    level: &Level,
    index: u32,
    song_time: f32,
    view: &V,
) -> Option<(Vec3, Quat)> {
    let n = &level.notes[index as usize];
    let o = n.overrides.noodle.as_deref()?;
    level.heck.as_ref()?;
    let head = world_head(level, view, level.replay.head_position(song_time));
    let p = ne_pose(level, n, o, view, song_time, head, Vec3::Y, false);
    Some((p.position, p.root_rot))
}

/// [`evaluate_note`] on a Noodle map, through the tracks of `view` at `s`.
pub(crate) fn evaluate_noodle_note<V: TrackView>(
    level: &Level,
    index: u32,
    song_time: f32,
    look: &mut LookState,
    view: &V,
    out: &mut NoteState,
) -> bool {
    uncut(level, index, song_time)
        && evaluate_uncut_noodle_note(level, index, song_time, look, view, out)
}

pub(crate) fn evaluate_uncut_noodle_note<V: TrackView>(
    level: &Level,
    index: u32,
    song_time: f32,
    look: &mut LookState,
    view: &V,
    out: &mut NoteState,
) -> bool {
    let n = &level.notes[index as usize];
    let Some(o) = n.overrides.noodle.as_deref() else {
        return evaluate_uncut_note(level, index, song_time, look, out);
    };
    let heck = view.heck();
    let head = world_head(level, view, level.replay.head_position(song_time));
    let looks = noodle_looks(level, n, o);
    if looks {
        look.advance_noodle(level, n, o, heck, view.providers(), song_time);
    }
    let up = if looks && look.has { look.up } else { Vec3::Y };
    let p = ne_pose(level, n, o, view, song_time, head, up, true);
    if p.despawned {
        return false;
    }
    let cube = match p.cube {
        Some(c) => c,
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
    out.jump_progress = if p.phase == NotePhase::Jump {
        p.num2
    } else {
        p.num2.min(0.0)
    };
    out.position = p.position;
    out.root_rotation = p.root_rot;
    out.rotation = cube;
    let visuals = level.view.options.modifier_visuals;
    let uniform = if visuals { sp.uniform_scale } else { 1.0 };
    out.scale = uniform * p.scale.max_element();
    out.world = p.root
        * Mat4::from_quat(p.root_rot.inverse() * cube)
        * Mat4::from_scale(Vec3::splat(uniform));
    out.show_decals = !(p.phase == NotePhase::Jump && p.num2 >= 0.75);
    out.hide_cube = sp.visual == VisualModifier::Ghost && visuals;
    out.arrow_alpha = 1.0;
    if sp.visual != VisualModifier::Normal && p.phase == NotePhase::Jump && visuals {
        let lane = sp.inverse_world_rotation * (p.position - head);
        let dist = lane.z.abs();
        out.arrow_alpha =
            ((dist - sp.disappear_min) / (sp.disappear_max - sp.disappear_min)).clamp(0.0, 1.0);
    }
    // CutoutManager: dissolveArrow sets the arrow transparency (color notes)
    out.dissolve = p.dissolve.unwrap_or(1.0);
    if let Some(a) = p.dissolve_arrow.filter(|_| {
        n.color != bsr_format::beatmap::ColorType::None
            && (sp.visual == VisualModifier::Normal || !visuals)
    }) {
        out.arrow_alpha = a;
    }
    out.result = n.result;
    out.cut_at = n.cut_at;
    out.fake = n.fake;
    out.cuttable = !o.uninteractable && p.cuttable.is_none_or(|c| c >= 1.0);
    out.chroma_color = None;
    if level.mods.chroma {
        let (init, animated) = chroma_color_sources(level, n);
        out.chroma_color = animated
            .then(|| crate::heck::noodle::color_offset(o, view, p.normal_time))
            .flatten()
            .or_else(|| n.overrides.color().filter(|_| init));
    }
    true
}

/// Chroma note colors a note takes: (static, animated track / path).
pub(crate) fn chroma_color_sources(level: &Level, n: &NoteDef) -> (bool, bool) {
    if level.mods.no_note_colors {
        (
            n.gameplay == crate::level::time_rows::GameplayType::Bomb,
            false,
        )
    } else {
        (true, true)
    }
}

/// Chroma's note color on a map without Noodle.
pub(crate) fn chroma_note_color<V: TrackView>(
    level: &Level,
    n: &NoteDef,
    song_time: f32,
    view: &V,
) -> Option<Vec4> {
    let (init, animated) = chroma_color_sources(level, n);
    let o = n.overrides.noodle.as_deref();
    if let Some(o) = o.filter(|o| animated && o.animated()) {
        let mv = level.movement.at(song_time);
        let t = st((d(song_time) - (d(n.time) - d(mv.half_jump_duration))) / d(mv.jump_duration));
        if let Some(c) = crate::heck::noodle::color_offset(o, view, t) {
            return Some(c);
        }
    }
    n.overrides.color().filter(|_| init)
}
