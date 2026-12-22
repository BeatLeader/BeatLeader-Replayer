use crate::session::Session;
use crate::Player;
use bsr_engine::env::EnvBox;
use bsr_engine::objects::EditorGhost;
use bsr_engine::overlay::TriVertex;
use bsr_engine::side_views::EditorOverrides;
use bsr_format::beatmap::ColorType;
use bsr_game::editor::Grid;
use bsr_game::level::time_rows::cut_direction_angle;
use bsr_game::lights::environment::{self, EnvObject};
use bsr_game::lights::GEOMETRY_INSTANCE;
use bsr_game::{GameplayType, NodeRef};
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
pub(crate) enum Ghost {
    Note {
        color: ColorType,
        cell: usize,
        direction: i32,
        angle_offset: f32,
    },
    Bomb {
        cell: usize,
    },
    Wall {
        beat: f32,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        duration: f32,
    },
    Arc {
        color: ColorType,
        b0: f32,
        x0: i32,
        y0: i32,
        d0: i32,
        mu0: f32,
        b1: f32,
        x1: i32,
        y1: i32,
        d1: i32,
        mu1: f32,
        mid_mode: i32,
    },
    Chain {
        color: ColorType,
        b0: f32,
        x0: i32,
        y0: i32,
        d0: i32,
        b1: f32,
        x1: i32,
        y1: i32,
        sc: i32,
        squish: f32,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlacementGrid {
    Notes,
    Walls,
}

const LINE: f32 = 0.6;
const LAYER_Y: [f32; 3] = [0.85, 1.4, 1.9];
const WALL_BOTTOM_Y: f32 = 0.1;
const WALL_TOP_Y: f32 = 3.1;
const PULSE_IN_MS: f64 = 30.0;
const PULSE_OUT_MS: f64 = 550.0;
const PULSE_GROW: f32 = 0.10;

#[derive(Default)]
pub(crate) struct EditorView {
    pub(crate) playing: bool,
    /// Position, rotation, vertical fov (degrees).
    pub(crate) camera: Option<(Vec3, Quat, f32)>,
    pub(crate) objects: Option<EnvIds>,
    /// (node, what it was, what it shows) during a drag; a new session drops them.
    pub(crate) held: Vec<(NodeRef, Mat4, Mat4)>,
    pub(crate) track: Option<bsr_game::editor::TrackLayout>,
    pub(crate) ghost: Option<Ghost>,
    pub(crate) grid: Option<PlacementGrid>,
    pub(crate) grid_cols: [i32; 2],
    pub(crate) grid_z_offset: f32,
    pub(crate) last_song_time: Option<f32>,
    pub(crate) pulse_start_ms: Option<f64>,
    pub(crate) pulse_from: f32,
    pub(crate) hide_dot_angle_tick: bool,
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

fn cut_plane(grid: &Grid) -> (f32, f32) {
    let c = grid.cells[0];
    (c.dot(grid.rotation * Vec3::Z), c.y - LAYER_Y[0])
}

fn pulse_at(start: Option<f64>, from: f32, now: f64) -> Option<f32> {
    let elapsed = (now - start?).max(0.0);
    if elapsed < PULSE_IN_MS {
        let u = 1.0 - (elapsed / PULSE_IN_MS) as f32;
        Some(from + (1.0 - from) * (1.0 - u * u * u))
    } else if elapsed < PULSE_IN_MS + PULSE_OUT_MS {
        let dt = (elapsed - PULSE_IN_MS) as f32;
        let tail = 1.0 - dt / PULSE_OUT_MS as f32;
        let fast = (-dt / 35.0).exp() * tail;
        Some(0.25 * fast + 0.75 * tail * tail)
    } else {
        None
    }
}

fn passes_a_note(level: &bsr_game::Level, from: f32, to: f32) -> bool {
    let step = to - from;
    let (lo, hi) = match step.abs() {
        a if a > 0.5 => (to - 1e-3, to + 1e-3),
        a if a > 1e-5 && step > 0.0 => (from + 1e-4, to + 1e-4),
        a if a > 1e-5 => (to - 1e-4, from - 1e-4),
        _ => return false,
    };
    let notes = &level.notes;
    notes[notes.partition_point(|n| n.time < lo)..]
        .iter()
        .take_while(|n| n.time <= hi)
        .any(|n| !n.fake && n.gameplay != GameplayType::BurstSliderElement)
}

impl Player {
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
        let is_on = self.editor.camera.is_some();
        self.renderer.objects.editor.dot_angle_tick = is_on && !self.editor.hide_dot_angle_tick;
        if self.view.no_arc_miss_fade != is_on {
            self.view.no_arc_miss_fade = is_on;
            if let Some(session) = &mut self.session {
                session.game.set_view(self.view);
            }
        }
        if was_on != is_on {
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
            let view = &mut self.renderer.side_views.editor[0];
            *view = EditorOverrides {
                hide_spawn_glow: view.hide_spawn_glow,
                ..EditorOverrides::default()
            };
        }
    }

    pub fn set_editor_grid(&mut self, mode: u8, min_col: i32, max_col: i32, z_offset: f32) {
        self.editor.grid = match mode {
            0 => None,
            2 => Some(PlacementGrid::Walls),
            _ => Some(PlacementGrid::Notes),
        };
        self.editor.grid_cols = [min_col.clamp(-12, 0), max_col.clamp(3, 15)];
        self.editor.grid_z_offset = if z_offset.is_finite() { z_offset } else { 0.0 };
    }

    pub fn set_editor_wireframe_walls(&mut self, on: bool) {
        self.renderer.objects.editor.wireframe_walls = on;
    }

    pub fn set_editor_transparent_passed_notes(&mut self, on: bool) {
        self.renderer.objects.editor.transparent_passed_notes = on;
    }

    pub fn set_editor_dot_angle_tick(&mut self, on: bool) {
        self.editor.hide_dot_angle_tick = !on;
        self.renderer.objects.editor.dot_angle_tick = self.editor.camera.is_some() && on;
    }

    pub(crate) fn draw_editor_grid(&mut self, session: &Session) {
        self.renderer.overlay.editor_grid.clear();
        let Some(kind) = self.editor.grid else {
            self.renderer.side_views.editor[0] = EditorOverrides::default();
            return;
        };
        let level = session.game.level();
        let song_time = session.frame.song_time;
        let grid = bsr_game::editor::grid(level, song_time);
        let (cut_z, jump_y) = cut_plane(&grid);
        let right = grid.rotation * Vec3::X;
        let forward = grid.rotation * Vec3::Z;
        let line_x = |x: i32| (x as f32 - 1.5) * LINE;
        let walls = kind == PlacementGrid::Walls;
        let [col_lo, col_hi] = if walls { self.editor.grid_cols } else { [0, 3] };
        let (x0, x1) = (line_x(col_lo) - 0.3, line_x(col_hi) + 0.3);
        let (y0, y1) = if walls {
            ((WALL_BOTTOM_Y + jump_y).max(WALL_BOTTOM_Y), WALL_TOP_Y)
        } else {
            (LAYER_Y[0] - 0.3 + jump_y, LAYER_Y[2] + 0.3 + jump_y)
        };
        let grow = self.grid_pulse(session) * PULSE_GROW;
        let [span_l, span_r] = if self.song_view.last_span[0] < self.song_view.last_span[1] {
            self.song_view.last_span
        } else {
            [-1.2, 1.2]
        };
        let track = self.editor.track;

        const PANE: [f32; 4] = [0.71, 0.78, 1.0, 0.10];
        const INNER: [f32; 4] = [1.0, 1.0, 1.0, 0.42];
        const OUTER: [f32; 4] = [1.0, 1.0, 1.0, 0.68];
        const CURSOR: [f32; 4] = [0.25, 0.82, 1.0, 0.92];
        const NJD: [f32; 4] = [1.0, 0.25, 0.30, 0.92];
        const HALF_LINE: f32 = 0.008;
        const HALF_FLOOR_LINE: f32 = 0.025;
        let grid_z = cut_z + self.editor.grid_z_offset;
        let on_grid = |x0: f32, y0: f32, x1: f32, y1: f32| {
            let pt = |x: f32, y: f32| (right * x + Vec3::Y * y + forward * grid_z).to_array();
            [pt(x0, y0), pt(x1, y0), pt(x1, y1), pt(x0, y1)]
        };
        let floor_y = LAYER_Y[0] - 0.3 + jump_y + 0.015;
        let on_floor = |z0: f32, z1: f32| {
            let pt =
                |x: f32, z: f32| (right * x + Vec3::Y * floor_y + forward * (cut_z + z)).to_array();
            [
                pt(span_l, z0),
                pt(span_r, z0),
                pt(span_r, z1),
                pt(span_l, z1),
            ]
        };
        let tris = &mut self.renderer.overlay.editor_grid;
        let mut quad = |[a, b, c, d]: [[f32; 3]; 4], color: [f32; 4], normal: Vec3| {
            let v = |position| TriVertex {
                position,
                normal: normal.to_array(),
                color,
            };
            tris.extend_from_slice(&[v(a), v(b), v(c), v(a), v(c), v(d)]);
        };
        quad(
            on_grid(x0 - grow, y0 - grow, x1 + grow, y1 + grow),
            PANE,
            -forward,
        );
        // WebGPU lines are 1 px wide: the grid's are quads
        for c in col_lo..col_hi {
            let x = line_x(c) + LINE * 0.5;
            let color = if walls && (c == -1 || c == 3) {
                OUTER
            } else {
                INNER
            };
            quad(
                on_grid(x - HALF_LINE, y0, x + HALF_LINE, y1),
                color,
                -forward,
            );
        }
        let row = |y: f32| on_grid(x0, y - HALF_LINE, x1, y + HALF_LINE);
        if walls {
            for r in 1..5 {
                let y = (WALL_BOTTOM_Y + r as f32 * LINE + jump_y).clamp(y0, y1);
                quad(row(y), INNER, -forward);
            }
        } else {
            for r in 1..3 {
                quad(row(y0 + (y1 - y0) / 3.0 * r as f32), INNER, -forward);
            }
        }
        let h = HALF_LINE;
        for border in [
            on_grid(x0 - h, y0 - h, x1 + h, y0 + h),
            on_grid(x0 - h, y1 - h, x1 + h, y1 + h),
            on_grid(x0 - h, y0, x0 + h, y1),
            on_grid(x1 - h, y0, x1 + h, y1),
        ] {
            quad(border, OUTER, -forward);
        }
        quad(on_floor(-HALF_FLOOR_LINE, HALF_FLOOR_LINE), CURSOR, Vec3::Y);
        let near = (cut_z + 3.74).max(0.01);
        let mut view = EditorOverrides {
            near: Some(near),
            hide_spawn_glow: track.is_none(),
            ..EditorOverrides::default()
        };
        if grid.half_jump_duration > 0.0 {
            let njd_z = match track {
                Some(track) => {
                    let njd_beat = level
                        .timeline
                        .time_to_beat(song_time + grid.half_jump_duration);
                    let z = (njd_beat - grid.beat) * track.beat_length;
                    let far = (cut_z + z + 4.25).max(near + 0.5);
                    view.far = Some(far);
                    view.fade = Some([(cut_z + 4.0 + (z * 0.15).max(0.5)).min(far - 0.1), far]);
                    z
                }
                None => grid.njs * grid.half_jump_duration,
            };
            if njd_z > 0.05 {
                let [a, b, c, d] = on_floor(njd_z - HALF_FLOOR_LINE, njd_z + HALF_FLOOR_LINE);
                let v = |position| TriVertex {
                    position,
                    normal: Vec3::Y.to_array(),
                    color: NJD,
                };
                self.renderer
                    .overlay
                    .tris
                    .extend_from_slice(&[v(a), v(b), v(c), v(a), v(c), v(d)]);
            }
        }
        self.renderer.side_views.editor[0] = view;
    }

    fn grid_pulse(&mut self, session: &Session) -> f32 {
        let now = self.frame_now();
        let song_time = session.frame.song_time;
        let e = &mut self.editor;
        let current = pulse_at(e.pulse_start_ms, e.pulse_from, now);
        if current.is_none() {
            e.pulse_start_ms = None;
            e.pulse_from = 0.0;
        }
        if e.playing
            && e.last_song_time
                .is_some_and(|from| passes_a_note(session.game.level(), from, song_time))
        {
            e.pulse_from = current.unwrap_or(0.0);
            e.pulse_start_ms = Some(now);
        }
        e.last_song_time = Some(song_time);
        pulse_at(e.pulse_start_ms, e.pulse_from, now).unwrap_or(0.0)
    }

    pub fn set_editor_ghost(&mut self, ghost: &[f32]) {
        self.editor.ghost = match ghost {
            [kind, x, y, direction, angle_offset] => {
                let cell =
                    x.round().clamp(0.0, 3.0) as usize + 4 * y.round().clamp(0.0, 2.0) as usize;
                Some(match kind.round().clamp(0.0, 2.0) as u8 {
                    2 => Ghost::Bomb { cell },
                    k => Ghost::Note {
                        color: if k == 0 { ColorType::A } else { ColorType::B },
                        cell,
                        direction: direction.round() as i32,
                        angle_offset: *angle_offset,
                    },
                })
            }
            [kind, beat, x, y, width, height, duration] if kind.round() as i32 == 3 => {
                Some(Ghost::Wall {
                    beat: *beat,
                    x: *x,
                    y: *y,
                    width: width.max(1.0),
                    height: height.max(1.0),
                    duration: duration.max(0.01),
                })
            }
            [kind, c, b0, x0, y0, d0, mu0, b1, x1, y1, d1, mu1, m]
                if kind.round() as i32 == 4 =>
            {
                Some(Ghost::Arc {
                    color: if c.round() as i32 == 1 {
                        ColorType::B
                    } else {
                        ColorType::A
                    },
                    b0: *b0,
                    x0: x0.round() as i32,
                    y0: y0.round() as i32,
                    d0: d0.round() as i32,
                    mu0: *mu0,
                    b1: *b1,
                    x1: x1.round() as i32,
                    y1: y1.round() as i32,
                    d1: d1.round() as i32,
                    mu1: *mu1,
                    mid_mode: m.round() as i32,
                })
            }
            [kind, c, b0, x0, y0, d0, b1, x1, y1, sc, squish] if kind.round() as i32 == 5 => {
                Some(Ghost::Chain {
                    color: if c.round() as i32 == 1 {
                        ColorType::B
                    } else {
                        ColorType::A
                    },
                    b0: *b0,
                    x0: x0.round() as i32,
                    y0: y0.round() as i32,
                    d0: d0.round() as i32,
                    b1: *b1,
                    x1: x1.round() as i32,
                    y1: y1.round() as i32,
                    sc: (sc.round() as i32).clamp(2, 64),
                    squish: squish.clamp(0.1, 2.0),
                })
            }
            _ => None,
        };
    }

    pub(crate) fn editor_ghost(&self, session: &Session) -> Option<EditorGhost> {
        let ghost = self.editor.ghost?;
        let grid = bsr_game::editor::grid(session.game.level(), session.frame.song_time);
        let note = |cell: usize, rotation: Quat| {
            Mat4::from_scale_rotation_translation(Vec3::splat(1.02), rotation, grid.cells[cell])
        };
        Some(match ghost {
            Ghost::Note {
                color,
                cell,
                direction,
                angle_offset,
            } => {
                let degrees = cut_direction_angle(direction) + angle_offset;
                EditorGhost::Note {
                    world: note(
                        cell,
                        grid.rotation * Quat::from_rotation_z(degrees.to_radians()),
                    ),
                    color,
                    dot: direction == 8,
                }
            }
            Ghost::Bomb { cell } => EditorGhost::Bomb {
                world: note(cell, grid.rotation),
            },
            Ghost::Wall {
                beat,
                x,
                y,
                width,
                height,
                duration,
            } => {
                let per_beat = self.metres_per_beat(&grid);
                let (cut_z, jump_y) = cut_plane(&grid);
                let bottom = (WALL_BOTTOM_Y + y * LINE + jump_y).max(WALL_BOTTOM_Y);
                // NoteMovement._zOffset: a wall's front face is 0.25 m ahead of its beat's notes
                let z = cut_z - 0.25 + (beat - grid.beat) * per_beat;
                let position = grid.rotation * Vec3::new((x - 2.0 + width * 0.5) * LINE, bottom, z);
                EditorGhost::Wall {
                    world: Mat4::from_scale_rotation_translation(
                        Vec3::ONE,
                        grid.rotation,
                        position,
                    ),
                    width: width * LINE,
                    height: (height * LINE).min(WALL_TOP_Y - bottom).max(0.05),
                    length: (duration * per_beat).max(0.05),
                }
            }
            Ghost::Arc {
                color,
                b0,
                x0,
                y0,
                d0,
                mu0,
                b1,
                x1,
                y1,
                d1,
                mu1,
                mid_mode,
            } => {
                let per_beat = self.metres_per_beat(&grid);
                let (cut_z, jump_y) = cut_plane(&grid);
                let shift = (b0 - grid.beat) * per_beat;
                let z_length = ((b1 - b0) * per_beat).max(0.05);
                let z = cut_z - 0.25 + shift;
                let position = grid.rotation * Vec3::new(0.0, 0.0, z);
                let h = 4.0 * z_length + 4.0;
                let state = bsr_game::ArcState {
                    arc: u32::MAX,
                    color,
                    position,
                    rotation: grid.rotation,
                    time_since_head_jump: 0.75 * h,
                    njs: 1.0,
                    half_jump_duration: h,
                    jump_distance: 2.0 * h,
                    z_length,
                    intensity: 0.85,
                    attraction: 0.0,
                    attraction_point: position + grid.rotation * Vec3::new(0.0, 0.0, 1000.0),
                    random: 0.5,
                    world: Mat4::from_rotation_translation(grid.rotation, position),
                    dissolve: 1.0,
                    ..Default::default()
                };
                let path = bsr_game::preview_arc_path(
                    x0, y0, d0, mu0, x1, y1, d1, mu1, mid_mode, z_length, jump_y,
                );
                EditorGhost::Arc { state, path }
            }
            Ghost::Chain {
                color,
                b0,
                x0,
                y0,
                d0,
                b1,
                x1,
                y1,
                sc,
                squish,
            } => {
                let per_beat = self.metres_per_beat(&grid);
                let (cut_z, jump_y) = cut_plane(&grid);
                let lx = |x: i32| (x as f32 - 1.5) * LINE;
                let ly = |y: i32| LAYER_Y[y.clamp(0, 2) as usize] + jump_y;
                let head_v = glam::Vec2::new(lx(x0), ly(y0));
                let tail_v = glam::Vec2::new(lx(x1), ly(y1));
                let head_z = cut_z + (b0 - grid.beat) * per_beat;
                let head_deg = cut_direction_angle(d0);
                let head_pos = grid.rotation * Vec3::new(head_v.x, head_v.y, head_z);
                let head = Mat4::from_scale_rotation_translation(
                    Vec3::splat(1.02),
                    grid.rotation * Quat::from_rotation_z(head_deg.to_radians()),
                    head_pos,
                );
                let p = tail_v - head_v;
                let f = (head_deg - 90.0).to_radians();
                let k = 0.5 * p.length();
                let p2 = glam::Vec2::new(k * f.cos(), k * f.sin());
                let mut links = Vec::with_capacity((sc - 1).max(0) as usize);
                for i in 1..sc {
                    let t = i as f32 / (sc - 1).max(1) as f32;
                    let u = t * squish;
                    let inv = 1.0 - u;
                    let pos = 2.0 * inv * u * p2 + u * u * p;
                    let tan = 2.0 * inv * p2 + 2.0 * u * (p - p2);
                    let angle = if tan.length_squared() > 1e-8 {
                        tan.x.atan2(-tan.y)
                    } else {
                        head_deg.to_radians()
                    };
                    let z = cut_z + (b0 + (b1 - b0) * t - grid.beat) * per_beat;
                    let wpos = grid.rotation * Vec3::new(head_v.x + pos.x, head_v.y + pos.y, z);
                    links.push(Mat4::from_rotation_translation(
                        grid.rotation * Quat::from_rotation_z(angle),
                        wpos,
                    ));
                }
                EditorGhost::Chain {
                    color,
                    head,
                    dot: d0 == 8,
                    links,
                }
            }
        })
    }

    fn metres_per_beat(&self, grid: &Grid) -> f32 {
        self.editor
            .track
            .map_or(grid.njs * grid.seconds_per_beat, |t| t.beat_length)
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
                "perBeat": self.metres_per_beat(&grid),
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
