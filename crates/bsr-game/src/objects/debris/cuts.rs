use bsr_format::beatmap::ColorType;
use bsr_format::bsor::NoteEventType;
use glam::Vec3;

use super::physics::spawn;
use super::{Candidate, CutRecord, NoteDebrisSpawner, Resolved, LATE_CUT};
use crate::level::time_rows::GameplayType;
use crate::level::Level;
use crate::objects::notes::{LookState, NoteState};

/// NoteData.timeToNextColorNote: per 1 ms time slice of color notes
pub(super) fn time_to_next_color_note(level: &Level) -> Vec<f32> {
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

/// [`crate::replay::ReplayTrack::delivery`] on a pcref run's frames
pub(super) fn run_delivery(times: &[f32], freezes: &[f32], queue: f32) -> (f32, f32) {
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
pub(super) fn run_shift(times: &[f32], dts: &[f32], time_scale: f32) -> Vec<f32> {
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
    pub(super) fn place(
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

    pub(super) fn resolve(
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
}
