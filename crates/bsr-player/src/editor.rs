use crate::Player;
use bsr_engine::env::EnvBox;
use bsr_game::lights::environment::{self, EnvObject};
use bsr_game::lights::GEOMETRY_INSTANCE;
use bsr_game::NodeRef;
use glam::{Mat4, Quat, Vec3};
use serde_json::{json, Value};
use std::collections::HashMap;

/// Chroma's ids.
pub(crate) struct EnvIds {
    /// (env epoch, light epoch, from the show)
    key: (u64, u64, bool),
    objects: Vec<EnvObject>,
    index: HashMap<NodeRef, usize>,
}

#[derive(Clone, Copy)]
pub(crate) enum EditorGhost {
    Note(u8, u8, u8, i32, f32),
    Wall {
        b0: f32,
        x0: f32,
        y0: f32,
        w: f32,
        h: f32,
        dur: f32,
    },
}

#[derive(Default)]
pub(crate) struct EditorView {
    /// True while the song is actively playing in the editor.
    pub(crate) playing: bool,
    /// Position, rotation, vertical fov (degrees).
    pub(crate) camera: Option<(Vec3, Quat, f32)>,
    pub(crate) objects: Option<EnvIds>,
    /// (node, what it was, what it shows) during a drag; a new session drops them.
    pub(crate) held: Vec<(NodeRef, Mat4, Mat4)>,
    pub(crate) track: Option<bsr_game::editor::TrackLayout>,
    /// Placement preview: note/bomb or wireframe wall.
    pub(crate) ghost: Option<EditorGhost>,
    /// Depth-tested 3D placement grid at the cut plane: 0 = hidden, 1 = notes (4x3), 2 = walls (4x5+).
    pub(crate) grid_mode: u8,
    /// Horizontal column range [min_col, max_col] for the placement grid (default 0..=3).
    pub(crate) grid_cols: [i32; 2],
    /// Previous frame song_time for detecting when the cursor grid passes a note.
    pub(crate) last_song_time: Option<f32>,
    /// Wall-clock timestamp (ms) of the last cursor-grid note-pass pulse.
    pub(crate) pulse_start_ms: Option<f64>,
    /// Pulse level at the moment the latest pulse started (prevents snapping to 0 on re-trigger).
    pub(crate) pulse_from: f32,
}

/// Before the light frame is applied.
pub(crate) fn hold_geometry(view: &EditorView, lf: &mut bsr_game::LightFrame) {
    for (node, _, now) in view
        .held
        .iter()
        .filter(|h| h.0.instance == GEOMETRY_INSTANCE)
    {
        if let Some(t) = lf.geometry.get_mut(node.node as usize) {
            let (scale, rotation, translation) = now.to_scale_rotation_translation();
            *t = bsr_game::Trs {
                translation,
                rotation,
                scale,
            };
        }
    }
}

fn mat(m: &Mat4) -> Vec<f32> {
    m.to_cols_array().to_vec()
}

/// [a, b, world x 16, min x 3, max x 3]
pub(crate) fn box_row(ids: [i64; 2], world: &Mat4, min: Vec3, max: Vec3) -> Value {
    let mut v = vec![json!(ids[0]), json!(ids[1])];
    v.extend(
        mat(world)
            .into_iter()
            .chain(min.to_array())
            .chain(max.to_array())
            .map(|x| json!(x)),
    );
    Value::Array(v)
}

/// A Unity primitive's local bounds.
fn shape_bounds(shape: &str) -> (Vec3, Vec3) {
    match shape {
        "Plane" => (Vec3::new(-5.0, 0.0, -5.0), Vec3::new(5.0, 0.0, 5.0)),
        "Quad" | "Triangle" => (Vec3::new(-0.5, -0.5, 0.0), Vec3::new(0.5, 0.5, 0.0)),
        "Capsule" | "Cylinder" => (Vec3::new(-0.5, -1.0, -0.5), Vec3::new(0.5, 1.0, 0.5)),
        _ => (Vec3::splat(-0.5), Vec3::splat(0.5)),
    }
}

/// The ray's entry and exit distances through a local box (None: missed, or the origin inside).
pub(crate) fn ray_box(
    world: &Mat4,
    min: Vec3,
    max: Vec3,
    origin: Vec3,
    dir: Vec3,
) -> Option<(f32, f32)> {
    if world.determinant().abs() < 1e-12 {
        return None;
    }
    let inv = world.inverse();
    let o = inv.transform_point3(origin);
    let d = inv.transform_vector3(dir);
    // flat boxes (planes, quads) still take a hit
    let pad = (max - min).max_element() * 1e-3 + 1e-4;
    let (min, max) = (min - Vec3::splat(pad), max + Vec3::splat(pad));
    let (mut near, mut far) = (f32::NEG_INFINITY, f32::INFINITY);
    for k in 0..3 {
        if d[k].abs() < 1e-12 {
            if o[k] < min[k] || o[k] > max[k] {
                return None;
            }
            continue;
        }
        let (a, b) = ((min[k] - o[k]) / d[k], (max[k] - o[k]) / d[k]);
        near = near.max(a.min(b));
        far = far.min(a.max(b));
    }
    (near <= far && near > 0.0).then_some((near, far))
}

impl Player {
    /// Updates whether the editor is actively playing (gates the note-pass grid pulse).
    pub fn set_editor_playing(&mut self, playing: bool) {
        self.editor.playing = playing;
    }

    /// [x, y, z, qx, qy, qz, qw, fov] (Unity space): the editor's camera replaces every other; empty gives it back.
    pub fn set_editor_camera(&mut self, pose: &[f32]) {
        let was_on = self.editor.camera.is_some();
        self.editor.camera = match pose {
            [x, y, z, qx, qy, qz, qw, fov] => Some((
                Vec3::new(*x, *y, *z),
                Quat::from_xyzw(*qx, *qy, *qz, *qw).normalize(),
                fov.clamp(5.0, 150.0),
            )),
            _ => None,
        };
        if was_on != self.editor.camera.is_some() {
            self.apply_hidden();
        }
        self.apply_editor();
    }

    /// After the frame's light show: the camera, and the held locals over what the show set.
    pub(crate) fn apply_editor(&mut self) {
        if let Some((position, rotation, fov)) = self.editor.camera {
            let camera = &mut self.renderer.camera;
            camera.position = position;
            camera.rotation = rotation;
            camera.fov_y = fov;
        }
        let mut changed = false;
        for (node, _, now) in &self.editor.held {
            if node.instance == GEOMETRY_INSTANCE {
                continue;
            }
            if self.renderer.editor_env_local(node.instance, node.node) != Some(*now) {
                changed |= self
                    .renderer
                    .editor_env_set_local(node.instance, node.node, *now);
            }
        }
        if changed {
            self.renderer.editor_env_flush(&self.gpu.queue);
        }
    }

    /// [beat length, ahead, behind] (metres, beats); empty gives the game's jumps back.
    pub fn set_editor_track(&mut self, layout: &[f32]) {
        self.editor.track = match layout {
            [length, ahead, behind] => Some(bsr_game::editor::TrackLayout {
                beat_length: length.max(0.01),
                ahead: ahead.max(0.0),
                behind: behind.max(0.0),
            }),
            _ => None,
        };
        if let Some(session) = &mut self.session {
            session.game.set_editor_track(self.editor.track);
        }
        if self.editor.track.is_none() {
            self.renderer.side_views.near_override[0] = None;
            self.renderer.side_views.far_override[0] = None;
            self.renderer.side_views.fade_range[0] = None;
        }
    }

    /// Show or hide the depth-tested 3D placement grid at the cut plane (0 = off, 1 = notes, 2 = walls).
    pub fn set_editor_grid(&mut self, mode: u8, min_col: i32, max_col: i32) {
        self.editor.grid_mode = mode;
        let lo = min_col.min(0).max(-12);
        let hi = max_col.max(3).min(15);
        self.editor.grid_cols = [lo, hi];
    }

    /// Render walls as wireframe outlines with a transparent wall-color fill.
    pub fn set_editor_wireframe_walls(&mut self, on: bool) {
        self.renderer.objects.set_wireframe_walls(&self.gpu.device, on);
    }

    /// Render notes that have passed the cursor beat transparently.
    pub fn set_editor_transparent_passed_notes(&mut self, on: bool) {
        self.renderer.objects.transparent_passed_notes = on;
    }

    /// Appends the depth-tested 3D placement grid (semi-transparent pane + grid lines) to the overlay.
    pub(crate) fn draw_editor_grid(&mut self, session: &crate::session::Session) {
        self.renderer.overlay.editor_tris.clear();
        self.renderer.overlay.editor_lines.clear();
        if self.editor.grid_mode == 0 {
            self.renderer.side_views.near_override[0] = None;
            self.renderer.side_views.far_override[0] = None;
            self.renderer.side_views.fade_range[0] = None;
            self.renderer.side_views.hide_spawn_glow[0] = false;
            return;
        }
        use bsr_engine::overlay::TriVertex;
        let grid = bsr_game::editor::grid(session.game.level(), session.frame.song_time);
        let right = grid.rotation * Vec3::X;
        let up = Vec3::Y;
        let forward = grid.rotation * Vec3::Z;
        let c0 = grid.cells[0];
        let cut_z = c0.dot(forward);
        const LAYER_Y: [f32; 3] = [0.85, 1.4, 1.9];
        const LINE: f32 = 0.6;
        const WALL_BOTTOM_Y: f32 = 0.1;
        const WALL_TOP_Y: f32 = 3.1;
        let jump_y = c0.y - LAYER_Y[0];
        let line_x = |x: i32| (x as f32 - 1.5) * LINE;
        let pt = |x: f32, y: f32| (right * x + up * y + forward * cut_z).to_array();
        let wall_mode = self.editor.grid_mode == 2;
        let [col_lo, col_hi] = if wall_mode {
            let [a, b] = self.editor.grid_cols;
            if a == 0 && b == 0 {
                [0, 3]
            } else {
                [a.min(0), b.max(3)]
            }
        } else {
            [0, 3]
        };
        let x0 = line_x(col_lo) - 0.3;
        let x1 = line_x(col_hi) + 0.3;
        let y0 = if wall_mode {
            (WALL_BOTTOM_Y + jump_y).max(WALL_BOTTOM_Y)
        } else {
            LAYER_Y[0] - 0.3 + jump_y
        };
        let y1 = if wall_mode {
            WALL_TOP_Y
        } else {
            LAYER_Y[2] + 0.3 + jump_y
        };

        let p00 = pt(x0, y0);
        let p10 = pt(x1, y0);
        let p11 = pt(x1, y1);
        let p01 = pt(x0, y1);
        let _ = (p00, p10, p11, p01);
        let normal = (-forward).to_array();

        // Tactile pulse when the cursor grid passes a note: fast pop out (~10 cm), crisp initial drop, long slow hang.
        const PULSE_IN_MS: f64 = 30.0;
        const PULSE_OUT_MS: f64 = 550.0;
        const PULSE_MAX_EXPAND: f32 = 0.10;
        let eval_pulse = |start: Option<f64>, from: f32, now: f64| -> (f32, bool) {
            let Some(start) = start else {
                return (0.0, false);
            };
            let elapsed = (now - start).max(0.0);
            if elapsed < PULSE_IN_MS {
                let u = (elapsed / PULSE_IN_MS) as f32;
                let k = 1.0 - (1.0 - u) * (1.0 - u) * (1.0 - u);
                (from + (1.0 - from) * k, true)
            } else if elapsed < PULSE_IN_MS + PULSE_OUT_MS {
                let dt = (elapsed - PULSE_IN_MS) as f32;
                let u = dt / PULSE_OUT_MS as f32;
                let tail = 1.0 - u;
                let fast = (-dt / 35.0).exp() * tail;
                let slow = tail * tail;
                (0.25 * fast + 0.75 * slow, true)
            } else {
                (0.0, false)
            }
        };

        let now_ms = self.frame_now();
        let (cur_pulse, active) = eval_pulse(self.editor.pulse_start_ms, self.editor.pulse_from, now_ms);
        if !active {
            self.editor.pulse_start_ms = None;
            self.editor.pulse_from = 0.0;
        }
        let song_time = session.frame.song_time;
        if self.editor.playing {
            if let Some(prev_t) = self.editor.last_song_time {
                let dt_song = song_time - prev_t;
                if dt_song.abs() > 1e-5 {
                    let notes = &session.game.level().notes;
                    let (lo, hi) = if dt_song.abs() <= 0.5 {
                        if dt_song > 0.0 {
                            (prev_t + 1e-4, song_time + 1e-4)
                        } else {
                            (song_time - 1e-4, prev_t - 1e-4)
                        }
                    } else {
                        (song_time - 1e-3, song_time + 1e-3)
                    };
                    let idx = notes.partition_point(|n| n.time < lo);
                    let passed = notes[idx..]
                        .iter()
                        .take_while(|n| n.time <= hi)
                        .any(|n| !n.fake && n.gameplay != bsr_game::GameplayType::BurstSliderElement);
                    if passed {
                        self.editor.pulse_from = cur_pulse;
                        self.editor.pulse_start_ms = Some(now_ms);
                    }
                }
            }
        }
        self.editor.last_song_time = Some(song_time);

        let (pulse, _) = eval_pulse(self.editor.pulse_start_ms, self.editor.pulse_from, now_ms);
        let exp = pulse * PULSE_MAX_EXPAND;
        let pane_color = [0.71, 0.78, 1.0, 0.10];
        let mut quad = |a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3], color: [f32; 4], n: [f32; 3]| {
            let v = |position: [f32; 3]| TriVertex { position, normal: n, color };
            self.renderer
                .overlay
                .editor_tris
                .extend_from_slice(&[v(a), v(b), v(c), v(a), v(c), v(d)]);
        };
        quad(
            pt(x0 - exp, y0 - exp),
            pt(x1 + exp, y0 - exp),
            pt(x1 + exp, y1 + exp),
            pt(x0 - exp, y1 + exp),
            pane_color,
            normal,
        );

        // Placement grid lines as 3D strips so they have consistent thickness (WebGPU LineList is 1px).
        let inner = [1.0, 1.0, 1.0, 0.42];
        let outer = [1.0, 1.0, 1.0, 0.68];
        let ih = 0.008;
        let oh = 0.008;
        for c in col_lo..col_hi {
            let gx = line_x(c) + LINE * 0.5;
            let col_color = if wall_mode && (c == -1 || c == 3) {
                outer
            } else {
                inner
            };
            quad(pt(gx - ih, y0), pt(gx + ih, y0), pt(gx + ih, y1), pt(gx - ih, y1), col_color, normal);
        }
        if wall_mode {
            for r in 1..5 {
                let gy = (WALL_BOTTOM_Y + r as f32 * LINE + jump_y).clamp(y0, y1);
                quad(pt(x0, gy - ih), pt(x1, gy - ih), pt(x1, gy + ih), pt(x0, gy + ih), inner, normal);
            }
        } else {
            let row_h = (y1 - y0) / 3.0;
            for r in 1..3 {
                let gy = y0 + row_h * r as f32;
                quad(pt(x0, gy - ih), pt(x1, gy - ih), pt(x1, gy + ih), pt(x0, gy + ih), inner, normal);
            }
        }
        quad(pt(x0 - oh, y0 - oh), pt(x1 + oh, y0 - oh), pt(x1 + oh, y0 + oh), pt(x0 - oh, y0 + oh), outer, normal);
        quad(pt(x0 - oh, y1 - oh), pt(x1 + oh, y1 - oh), pt(x1 + oh, y1 + oh), pt(x0 - oh, y1 + oh), outer, normal);
        quad(pt(x0 - oh, y0), pt(x0 + oh, y0), pt(x0 + oh, y1), pt(x0 - oh, y1), outer, normal);
        quad(pt(x1 - oh, y0), pt(x1 + oh, y0), pt(x1 + oh, y1), pt(x1 - oh, y1), outer, normal);

        // Cursor beat line & Note Jump Distance red line on the floor plane spanning spectrogram, lanes, and stem lanes.
        let [span_l, span_r] = if self.song_view.last_span[0] < self.song_view.last_span[1] {
            self.song_view.last_span
        } else {
            [-1.2, 1.2]
        };
        let cursor_y = LAYER_Y[0] - 0.3 + jump_y + 0.015;
        let half_w = 0.025;
        let fpt = |x: f32, dz: f32| (right * x + up * cursor_y + forward * (cut_z + dz)).to_array();
        quad(
            fpt(span_l, -half_w),
            fpt(span_r, -half_w),
            fpt(span_r, half_w),
            fpt(span_l, half_w),
            [0.25, 0.82, 1.0, 0.92],
            [0.0, 1.0, 0.0],
        );
        let near_dist = (cut_z + 3.74).max(0.01);
        self.renderer.side_views.near_override[0] = Some(near_dist);
        self.renderer.side_views.hide_spawn_glow[0] = self.editor.track.is_none();
        if grid.half_jump_duration > 0.0 {
            let njd_dz = if let Some(track) = self.editor.track {
                let njd_beat = session
                    .game
                    .level()
                    .timeline
                    .time_to_beat(session.frame.song_time + grid.half_jump_duration);
                let dz = (njd_beat - grid.beat) * track.beat_length;
                // Clip and distance-fade the Back orthographic view (camera at z = -4.0) to notes between cursor beat and NJD when static lane is active.
                let far_dist = (cut_z + dz + 4.25).max(near_dist + 0.5);
                let fade_near = (cut_z + 4.0 + (dz * 0.15).max(0.5)).min(far_dist - 0.1);
                self.renderer.side_views.far_override[0] = Some(far_dist);
                self.renderer.side_views.fade_range[0] = Some([fade_near, far_dist]);
                dz
            } else {
                self.renderer.side_views.far_override[0] = None;
                self.renderer.side_views.fade_range[0] = None;
                grid.njs * grid.half_jump_duration
            };
            if njd_dz > 0.05 {
                quad(
                    fpt(span_l, njd_dz - half_w),
                    fpt(span_r, njd_dz - half_w),
                    fpt(span_r, njd_dz + half_w),
                    fpt(span_l, njd_dz + half_w),
                    [1.0, 0.25, 0.30, 0.92],
                    [0.0, 1.0, 0.0],
                );
            }
        } else {
            self.renderer.side_views.far_override[0] = None;
            self.renderer.side_views.fade_range[0] = None;
        }
    }

    /// Note/bomb: [kind (0 red, 1 blue, 2 bomb), x, y, direction, angle_offset];
    /// Wall: [3, b0, x0, y0, w, h, dur]; empty hides the ghost.
    pub fn set_editor_ghost(&mut self, ghost: &[f32]) {
        self.editor.ghost = match ghost {
            [kind, x, y, dir, angle] => Some(EditorGhost::Note(
                kind.round().clamp(0.0, 2.0) as u8,
                x.round().clamp(0.0, 3.0) as u8,
                y.round().clamp(0.0, 2.0) as u8,
                dir.round() as i32,
                *angle,
            )),
            [kind, b0, x0, y0, w, h, dur] if kind.round() as i32 == 3 => Some(EditorGhost::Wall {
                b0: *b0,
                x0: *x0,
                y0: *y0,
                w: w.max(1.0),
                h: h.max(1.0),
                dur: dur.max(0.01),
            }),
            _ => None,
        };
    }

    /// Temporarily appends the 3D ghost note/bomb or wireframe wall for the current frame's object update.
    pub(crate) fn push_editor_ghost(&self, session: &mut crate::session::Session) -> (bool, bool) {
        let Some(ghost) = self.editor.ghost else {
            return (false, false);
        };
        let level = session.game.level();
        let grid = bsr_game::editor::grid(level, session.frame.song_time);
        match ghost {
            EditorGhost::Note(kind, x, y, dir, angle_offset) => {
                let idx = (x as usize).min(3) + 4 * (y as usize).min(2);
                let position = grid.cells[idx];
                let is_bomb = kind == 2;
                let end_rot = if is_bomb {
                    Quat::IDENTITY
                } else {
                    let deg = bsr_game::level::time_rows::cut_direction_angle(dir) + angle_offset;
                    Quat::from_rotation_z(deg.to_radians())
                };
                let rotation = grid.rotation * end_rot;
                let mut note = bsr_game::NoteState::default();
                note.note = u32::MAX;
                note.gameplay = if is_bomb {
                    bsr_game::GameplayType::Bomb
                } else {
                    bsr_game::GameplayType::Normal
                };
                note.color = match kind {
                    0 => bsr_format::beatmap::ColorType::A,
                    1 => bsr_format::beatmap::ColorType::B,
                    _ => bsr_format::beatmap::ColorType::None,
                };
                note.cut_direction = if is_bomb { 8 } else { dir };
                note.visible = true;
                note.jump_progress = 0.5;
                note.position = position;
                note.rotation = rotation;
                note.root_rotation = grid.rotation;
                note.scale = 1.02;
                note.show_decals = true;
                note.arrow_alpha = 1.0;
                note.world =
                    Mat4::from_scale_rotation_translation(Vec3::splat(1.02), rotation, position);
                note.dissolve = 1.0;
                note.cuttable = false;
                note.fake = true;
                session.frame.notes.push(note);
                (true, false)
            }
            EditorGhost::Wall {
                b0,
                x0,
                y0,
                w,
                h,
                dur,
            } => {
                const LINE: f32 = 0.6;
                let per_beat = self
                    .editor
                    .track
                    .map_or(grid.njs * grid.seconds_per_beat, |t| t.beat_length);
                let cut_z = grid.cells[0].dot(grid.rotation * Vec3::Z);
                let jump_y = grid.cells[0].y - 0.85;
                let width = w * LINE;
                let bottom = (0.1 + y0 * LINE + jump_y).max(0.1);
                let height = (h * LINE).min(3.1 - bottom).max(0.05);
                let length = (dur * per_beat).max(0.05);
                let cx = (x0 - 2.0 + w * 0.5) * LINE;
                let z = cut_z - 0.25 + (b0 - grid.beat) * per_beat;
                let position = grid.rotation * Vec3::new(cx, bottom, z);
                let world =
                    Mat4::from_scale_rotation_translation(Vec3::ONE, grid.rotation, position);
                let mut obs = bsr_game::ObstacleState::default();
                obs.obstacle = u32::MAX;
                obs.position = position;
                obs.rotation = grid.rotation;
                obs.width = width;
                obs.render_width = width;
                obs.height = height;
                obs.length = length;
                obs.world = world;
                obs.dissolve = 1.0;
                session.frame.obstacles.push(obs);
                (false, true)
            }
        }
    }

    /// {time, grid: {beat, cells: [x, y, z] x 12 (x + 4 y), rotation, njs, hjd, spb, perBeat}, objects: [[kind, beat, x, y, a,
    /// tail beat, world x 16, center x 3, half x 3, points...]]} for the last frame; kinds as `set_editor_marks`.
    pub fn editor_scene(&self) -> String {
        let Some(session) = &self.session else {
            return "null".into();
        };
        let level = session.game.level();
        let frame = &session.frame;
        let grid = bsr_game::editor::grid(level, frame.song_time);
        let objects: Vec<Value> = bsr_game::editor::scene_objects(level, frame)
            .iter()
            .map(|o| {
                let mut v: Vec<f32> = vec![
                    o.kind.code() as f32,
                    o.beat,
                    o.x as f32,
                    o.y as f32,
                    o.a,
                    o.tail_beat,
                ];
                v.extend(mat(&o.world));
                v.extend(o.center.to_array());
                v.extend(o.half.to_array());
                for p in &o.points {
                    v.extend(p.to_array());
                }
                json!(v)
            })
            .collect();
        json!({
            "time": frame.song_time,
            "grid": {
                "beat": grid.beat,
                "cells": grid.cells.iter().flat_map(|c| c.to_array()).collect::<Vec<f32>>(),
                "rotation": grid.rotation.to_array(),
                "njs": grid.njs,
                "hjd": grid.half_jump_duration,
                "spb": grid.seconds_per_beat,
                "perBeat": self.editor.track.map_or(grid.njs * grid.seconds_per_beat, |t| t.beat_length),
            },
            "objects": objects,
        })
        .to_string()
    }

    fn env_ids(&mut self) -> Option<(&[EnvObject], &HashMap<NodeRef, usize>)> {
        let session = self.session.as_ref()?;
        let show = session.lights.as_ref().map(|(s, _)| s);
        let from_show = show.is_some_and(|s| !s.env_objects().0.is_empty());
        let key = (self.env_epoch, self.light_epoch, from_show);
        if self.editor.objects.as_ref().is_none_or(|o| o.key != key) {
            let objects = match show.filter(|_| from_show) {
                Some(s) => s.env_objects().0.to_vec(),
                None => {
                    let tables = self.renderer.env_tables()?;
                    let chroma = session.game.level().mods.chroma;
                    environment::base_objects(&tables, &self.quality, chroma)
                }
            };
            let index = objects
                .iter()
                .enumerate()
                .map(|(i, o)| (o.node, i))
                .rev()
                .collect();
            self.editor.objects = Some(EnvIds {
                key,
                objects,
                index,
            });
        }
        self.editor
            .objects
            .as_ref()
            .map(|o| (&o.objects[..], &o.index))
    }

    /// [[id, instance, node]] in Chroma's order.
    pub fn editor_env_objects(&mut self) -> String {
        let Some((objects, _)) = self.env_ids() else {
            return "[]".into();
        };
        Value::Array(
            objects
                .iter()
                .map(|o| json!([o.id, o.node.instance, o.node.node]))
                .collect(),
        )
        .to_string()
    }

    /// The object indices (Chroma's order) an entry's id finds; null for an unknown method or a bad regex.
    pub fn editor_env_match(&mut self, id: &str, method: &str) -> String {
        let Some((objects, _)) = self.env_ids() else {
            return "[]".into();
        };
        environment::matching(objects, id, method)
            .map_or("null".into(), |found| json!(found).to_string())
    }

    fn geometry_boxes(&self) -> Vec<EnvBox> {
        let Some((show, lf)) = self.session.as_ref().and_then(|s| s.lights.as_ref()) else {
            return Vec::new();
        };
        show.geometry()
            .iter()
            .zip(&lf.geometry)
            .enumerate()
            .filter(|(_, (g, _))| g.active)
            .map(|(k, (g, t))| {
                let (min, max) = shape_bounds(&g.shape);
                EnvBox {
                    instance: GEOMETRY_INSTANCE,
                    node: k as u32,
                    world: Mat4::from_scale_rotation_translation(
                        t.scale,
                        t.rotation,
                        t.translation,
                    ),
                    min,
                    max,
                }
            })
            .collect()
    }

    /// `ray`: origin and direction (Unity space). [[object index, id, instance, node, distance]] nearest first, the
    /// renderers with an id only.
    pub fn editor_env_pick(&mut self, ray: &[f32], max: u32) -> String {
        let [ox, oy, oz, dx, dy, dz] = ray else {
            return "[]".into();
        };
        let (origin, dir) = (Vec3::new(*ox, *oy, *oz), Vec3::new(*dx, *dy, *dz));
        let mut hits: Vec<(f32, NodeRef)> = self
            .renderer
            .editor_env_boxes()
            .into_iter()
            .chain(self.geometry_boxes())
            .filter_map(|b| {
                ray_box(&b.world, b.min, b.max, origin, dir).map(|(near, _)| {
                    (
                        near,
                        NodeRef {
                            instance: b.instance,
                            node: b.node,
                        },
                    )
                })
            })
            .collect();
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        let Some((objects, index)) = self.env_ids() else {
            return "[]".into();
        };
        let mut out = Vec::new();
        for (t, r) in hits {
            if out.len() >= max as usize {
                break;
            }
            if let Some(&i) = index.get(&r) {
                out.push(json!([i, objects[i].id, r.instance, r.node, t]));
            }
        }
        Value::Array(out).to_string()
    }

    /// `refs`: [instance, node] pairs. [[instance, node, world x 16, min x 3, max x 3]] of the renderers in each one's
    /// subtree.
    pub fn editor_env_boxes(&self, refs: &[u32]) -> String {
        let row = |b: &EnvBox| box_row([b.instance.into(), b.node.into()], &b.world, b.min, b.max);
        let mut out = Vec::new();
        let geometry = self.geometry_boxes();
        for &[instance, node] in refs.as_chunks::<2>().0 {
            if instance == GEOMETRY_INSTANCE {
                out.extend(geometry.iter().filter(|g| g.node == node).map(row));
                continue;
            }
            let boxes = self.renderer.editor_env_subtree_boxes(instance, node);
            out.extend(boxes.iter().map(row));
        }
        Value::Array(out).to_string()
    }

    /// World x 16, parent world x 16, local x 16; empty when there is no such node.
    pub fn editor_env_node(&self, instance: u32, node: u32) -> Vec<f32> {
        if instance == GEOMETRY_INSTANCE {
            return self
                .geometry_boxes()
                .iter()
                .find(|g| g.node == node)
                .map_or_else(Vec::new, |g| {
                    let mut v = mat(&g.world);
                    v.extend(mat(&Mat4::IDENTITY));
                    v.extend(mat(&g.world));
                    v
                });
        }
        let (Some((world, parent)), Some(local)) = (
            self.renderer.editor_env_node(instance, node),
            self.renderer.editor_env_local(instance, node),
        ) else {
            return Vec::new();
        };
        let mut v = mat(&world);
        v.extend(mat(&parent));
        v.extend(mat(&local));
        v
    }

    /// Per entry of the loaded enhancement: [[instance, node]] of what it moves.
    pub fn editor_env_entries(&self) -> String {
        let Some((show, _)) = self.session.as_ref().and_then(|s| s.lights.as_ref()) else {
            return "[]".into();
        };
        Value::Array(
            show.env_entry_targets()
                .iter()
                .map(|t| json!(t.iter().map(|r| [r.instance, r.node]).collect::<Vec<_>>()))
                .collect(),
        )
        .to_string()
    }

    /// `items`: per node [instance, node, local x 16]: shown in place of its local until `editor_env_release`.
    pub fn editor_env_hold(&mut self, items: &[f32]) {
        for r in items.as_chunks::<18>().0 {
            let node = NodeRef {
                instance: r[0] as u32,
                node: r[1] as u32,
            };
            let before = if node.instance == GEOMETRY_INSTANCE {
                self.geometry_boxes()
                    .iter()
                    .find(|g| g.node == node.node)
                    .map(|g| g.world)
            } else {
                self.renderer.editor_env_local(node.instance, node.node)
            };
            let Some(before) = before else {
                continue;
            };
            let local = Mat4::from_cols_slice(&r[2..18]);
            match self.editor.held.iter_mut().find(|h| h.0 == node) {
                Some(h) => h.2 = local,
                None => self.editor.held.push((node, before, local)),
            }
        }
        self.apply_editor();
    }

    pub fn editor_env_release(&mut self) {
        for (node, local, _) in std::mem::take(&mut self.editor.held) {
            if node.instance == GEOMETRY_INSTANCE {
                continue;
            }
            self.renderer
                .editor_env_set_local(node.instance, node.node, local);
        }
        self.renderer.editor_env_flush(&self.gpu.queue);
    }

    /// [{node, name, world, parent, rest: [t x 3, r x 4, s x 3], now, axes: [[group, element, axis, translation, mirror,
    /// value, limits x 4]]}] of the v3 groups' moving nodes.
    pub fn editor_light_elements(&self) -> String {
        let (Some(session), Some(tables)) = (self.session.as_ref(), self.renderer.env_tables())
        else {
            return "[]".into();
        };
        let Some((show, lf)) = session.lights.as_ref() else {
            return "[]".into();
        };
        let trs = |t: &bsr_game::Trs| {
            let mut v = t.translation.to_array().to_vec();
            v.extend(t.rotation.to_array());
            v.extend(t.scale.to_array());
            v
        };
        let elements = show.light_elements(&tables, &lf.transforms, session.frame.song_time);
        Value::Array(
            elements
                .iter()
                .map(|e| {
                    let (world, parent) = self
                        .renderer
                        .editor_env_node(e.node.instance, e.node.node)
                        .unwrap_or((Mat4::IDENTITY, Mat4::IDENTITY));
                    json!({
                        "node": e.node.node,
                        "name": tables.nodes.get(e.node.node as usize).map_or("", |n| n.name.as_str()),
                        "world": mat(&world),
                        "parent": mat(&parent),
                        "rest": trs(&e.rest),
                        "now": trs(&e.now),
                        "axes": e.axes.iter().map(|a| json!([
                            a.group, a.element, a.axis, a.translation, a.mirror, a.value,
                            a.limits[0][0], a.limits[0][1], a.limits[1][0], a.limits[1][1],
                        ])).collect::<Vec<_>>(),
                    })
                })
                .collect(),
        )
        .to_string()
    }
}
