//! Arcs: the path the mesh is built from and the per-frame values the arc shader reads (matches the game's mesh to
//! 0.5 mm).
//!
//! SliderMeshController builds a cubic bezier from the head and tail notes (an optional mid anchor when both ends lie on
//! one cut plane in one column); VertexPath spaces N + 1 vertices evenly with rotation-minimizing normals and an untwist;
//! the crossed-strips mesh flattens z into uv (the vertex shader rebuilds it from the current z length and applies the
//! jump, the lane clamps, the saber attraction and the fades). Each end turns by its own note's angle offset.
//!
//! Space: arc-local Unity space, +z from the head (z 0.225) toward the tail (z distance + 0.225).

use glam::{Quat, Vec3};

use crate::level::{ArcDef, Level};
use crate::mapping_extensions::{self as mx, Me};
use crate::movement::{highest_jump_y, line_x};
use crate::replay::Tracked;
use crate::umath::{angle3, d, lerp_unclamped, normalized, st, wrap360};

/// SliderMeshController._controlPointDistancePerSqrtNotesDistance.
const CONTROL_POINT_DISTANCE: f32 = 2.5;
/// SliderMeshController._middleAnchorPointOffsetAmount.
const MID_ANCHOR_OFFSET: f32 = 2.5;
const MID_CONTROL_Z_MODIFIER: f32 = 0.15;
const MID_CONTROL_Y_MODIFIER: f32 = 0.25;
const MID_CONTROL_X_MODIFIER: f32 = 0.25;
/// kDefaultGameNoteSize (0.45) · noteUniformScale · 0.5.
const NOTE_HALF_SIZE: f32 = 0.45 * 0.5;

/// SliderIntensityEffect serialized values.
const LONG_HEAD_INTENSITY: f32 = 0.5;
const SHORT_HEAD_INTENSITY: f32 = 1.0;
const TAIL_INTENSITY: f32 = 1.5;
pub(crate) const FADE_OUT_DURATION: f32 = 0.3;
pub(crate) const STAY_OFF_DURATION: f32 = 1.0;

/// SliderController._closeInteractionSaberPosSmoothParam on the slider prefabs (the class default is 2).
const ATTRACTION_SMOOTH: f32 = 4.0;
/// Time.fixedDeltaTime.
const FIXED_DELTA: f32 = 0.02;
/// Steps of the smoothing history replayed per evaluation (0.75^48 ≈ 1e-6 of the older history remains).
const ATTRACTION_HISTORY: usize = 48;
/// Saber.GetSaberInteractionPoint: 0.7 along the blade (local +z 0..1).
const INTERACTION_POINT: f32 = 0.7;

/// The bezier of one arc: one or two cubic segments [start, control 1, control 2, end].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArcPath {
    pub segments: Vec<[Vec3; 4]>,
    /// (tail − head) · NJS at the spawn.
    pub z_distance: f32,
    /// 50 / 150 / 300 by length.
    pub vertex_segments: u32,
    /// 0.4 with a note on that end, else 1.
    pub head_fade_length: f32,
    pub tail_fade_length: f32,
}

/// One vertex-path point; the crossed strips put four vertices here, along `normal` and `binormal`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ArcPoint {
    /// Arc-local, z kept (the game mesh stores 0 and `z_normalized` in uv).
    pub position: Vec3,
    pub tangent: Vec3,
    pub normal: Vec3,
    /// cross(normal, tangent).
    pub binormal: Vec3,
    /// Path length fraction (uv y).
    pub path_t: f32,
    /// uv z.
    pub z_normalized: f32,
}

#[derive(Clone, Debug, Default)]
pub struct ArcMesh {
    pub points: Vec<ArcPoint>,
    /// _SliderLength.
    pub length: f32,
    pub z_distance: f32,
}

/// A stand-in for the MistNoise streak shift's `_random.GetRange(0, 1)`: any draw is a valid session, and a hash keeps
/// it when a seek re-spawns the arc.
pub fn arc_random(a: &ArcDef) -> f32 {
    let x = ((a.time as f64) * 12.9898 + (a.tail_time as f64) * 4.1414 + a.head_line_index as f64 * 78.233 + a.head_line_layer as f64 * 39.425).sin() * 43758.5453;
    (x - x.floor()) as f32
}

/// The angle for the cut-direction plane test (0..360; Any = down).
fn plane_angle(dir: i32, me: Me) -> f32 {
    wrap360(mx::rotation_angle(me, dir))
}

/// CutDirectionToControlPointPosition: zero for Any / None, else the cut direction with a tiny −z lean.
fn control_point(dir: i32, angle_offset: f32, me: Me) -> Vec3 {
    if let Some(p) = mx::control_point(me, dir) {
        return p;
    }
    if dir == 8 || dir == 9 {
        return Vec3::ZERO;
    }
    let a = (mx::rotation_angle(me, dir) + angle_offset).to_radians();
    Vec3::new(a.sin(), -a.cos(), -1e-5)
}

/// SliderMeshController.CreateBezierPathAndMesh's bezier; `njs` at the arc's spawn.
pub fn build_arc_path(a: &ArcDef, njs: f32, me: Me) -> ArcPath {
    // the ends at the jump apex (Noodle: the custom coordinates and its linear fit)
    let end = |line: i32, layer: i32| {
        if me.active {
            (mx::line_x(me, line), mx::highest_jump_y(me, layer, a.jump_offset_y))
        } else {
            (line_x(line), highest_jump_y(layer) + a.jump_offset_y)
        }
    };
    let (head_x, head_y) = match a.ne_head {
        Some(p) => (p.x, p.y + a.jump_offset_y),
        None => end(a.head_line_index, a.head_line_layer),
    };
    let (tail_x, tail_y) = match a.ne_tail {
        Some(p) => (p.x, p.y + a.jump_offset_y),
        None => end(a.tail_line_index, a.tail_line_layer),
    };
    let z_distance = (a.tail_time - a.time) * njs;

    let head_angle = (mx::rotation_angle(me, a.head_cut_direction) + a.head_angle_offset).to_radians();
    let tail_angle = (mx::rotation_angle(me, a.tail_cut_direction) + a.tail_angle_offset).to_radians();
    let head_dir = glam::Vec2::new(head_angle.sin(), -head_angle.cos());
    let tail_dir = glam::Vec2::new(tail_angle.sin(), -tail_angle.cos());
    let mut head_offset = head_dir * NOTE_HALF_SIZE;
    let mut tail_offset = tail_dir * -NOTE_HALF_SIZE;
    if !a.has_head_note {
        head_offset *= 0.1;
    }
    if !a.has_tail_note {
        tail_offset *= 0.1;
    }
    let head = Vec3::new(head_x + head_offset.x, head_y + head_offset.y, NOTE_HALF_SIZE);
    let tail = Vec3::new(tail_x + tail_offset.x, tail_y + tail_offset.y, z_distance + NOTE_HALF_SIZE);
    let mut mid = (head + tail) * 0.5;

    // a mid anchor only when both ends lie on the same cut plane in the same column and the map asks for a direction
    let delta = (plane_angle(a.head_cut_direction, me) - plane_angle(a.tail_cut_direction, me)).abs();
    let same_plane = delta < 0.01 || (delta - 180.0).abs() < 0.01;
    let mut use_mid = same_plane && a.head_line_index == a.tail_line_index;
    let mut rads = 0.0f32;
    if use_mid {
        match a.mid_anchor_mode {
            1 => rads = -std::f32::consts::FRAC_PI_2,
            2 => rads = std::f32::consts::FRAC_PI_2,
            _ => use_mid = false,
        }
    }
    if use_mid {
        let (s, c) = rads.sin_cos();
        let rot = glam::Vec2::new(head_dir.x * c - head_dir.y * s, head_dir.x * s + head_dir.y * c);
        mid += Vec3::new(rot.x * MID_ANCHOR_OFFSET, rot.y * MID_ANCHOR_OFFSET, 0.0);
    }

    let c1 = head + control_point(a.head_cut_direction, a.head_angle_offset, me) * (CONTROL_POINT_DISTANCE * a.head_control_point_length_multiplier);
    let c2 = tail + control_point(a.tail_cut_direction, a.tail_angle_offset, me) * (-CONTROL_POINT_DISTANCE * a.tail_control_point_length_multiplier);
    let segments = if use_mid {
        let v14 = c1 - mid;
        let v15 = c2 - mid;
        let dz = (v14.z.abs() + v15.z.abs()) * MID_CONTROL_Z_MODIFIER;
        let dy = (v14.y.abs() + v15.y.abs()) * MID_CONTROL_Y_MODIFIER;
        let dx = (v14.x.abs() + v15.x.abs()) * MID_CONTROL_X_MODIFIER;
        let (mut y1, mut y2) = (dy, -dy);
        if c1.y < c2.y {
            y1 = -y1;
            y2 = -y2;
        }
        if (c1.y - c2.y).abs() < 1e-6 {
            y1 = 0.0;
            y2 = 0.0;
        }
        let (mut x1, mut x2) = (dx, -dx);
        if c1.x < c2.x {
            x1 = -x1;
            x2 = -x2;
        }
        if (c1.x - c2.x).abs() < 1e-6 {
            x1 = 0.0;
            x2 = 0.0;
        }
        let m1 = mid + Vec3::new(x1, y1, -dz);
        let m2 = mid + Vec3::new(x2, y2, dz);
        vec![[head, c1, m1, mid], [mid, m2, c2, tail]]
    } else {
        vec![[head, c1, c2, tail]]
    };
    let zd = z_distance.max(1e-4);
    ArcPath {
        segments,
        z_distance,
        // SliderController.Pool: short < 5 m < medium < 15 m < long
        vertex_segments: if zd >= 15.0 {
            300
        } else if zd >= 5.0 {
            150
        } else {
            50
        },
        head_fade_length: if a.has_head_note { 0.4 } else { 1.0 },
        tail_fade_length: if a.has_tail_note { 0.4 } else { 1.0 },
    }
}

fn bezier(s: &[Vec3; 4], t: f32) -> Vec3 {
    let u = 1.0 - t;
    s[0] * (u * u * u) + s[1] * (3.0 * u * u * t) + s[2] * (3.0 * u * t * t) + s[3] * (t * t * t)
}

fn bezier_derivative(s: &[Vec3; 4], t: f32) -> Vec3 {
    let u = 1.0 - t;
    (s[1] - s[0]) * (3.0 * u * u) + (s[2] - s[1]) * (6.0 * u * t) + (s[3] - s[2]) * (3.0 * t * t)
}

/// BezierPath's segment length estimate: chord + half the control net.
fn estimate_length(s: &[Vec3; 4]) -> f32 {
    let chord = s[0].distance(s[3]);
    let net = s[0].distance(s[1]) + s[1].distance(s[2]) + s[2].distance(s[3]);
    chord + net / 2.0
}

/// VertexPath: evenly spaced vertices with rotation-minimizing-frame normals (double reflection) and the untwist toward
/// cross(back, last tangent).
pub fn build_arc_mesh(path: &ArcPath, out: &mut ArcMesh) {
    out.points.clear();
    out.length = 0.0;
    out.z_distance = path.z_distance;
    let segments = &path.segments;
    if segments.is_empty() {
        return;
    }
    let count = path.vertex_segments as usize + 1;
    let back = Vec3::new(0.0, 0.0, -1.0);
    let mut last_axis = back;

    let total: f32 = segments.iter().map(estimate_length).sum();
    let per_vertex = total / path.vertex_segments as f32;

    let t0 = normalized(bezier_derivative(&segments[0], 0.0));
    out.points.push(ArcPoint { position: segments[0][0], tangent: t0, normal: normalized(back.cross(t0)), ..Default::default() });
    let mut cumulative: Vec<f32> = Vec::with_capacity(count);
    cumulative.push(0.0);
    let mut path_length = 0.0f32;

    let mut add = |seg: &[Vec3; 4], t: f32, points: &mut Vec<ArcPoint>, cumulative: &mut Vec<f32>| {
        let pos = bezier(seg, t);
        let tangent = normalized(bezier_derivative(seg, t));
        let prev = *points.last().unwrap();
        let offset = prev.position - pos;
        let sqr = offset.length_squared();
        let r1 = last_axis + offset * ((-2.0 / sqr) * offset.dot(last_axis));
        let r2 = prev.tangent + offset * ((-2.0 / sqr) * offset.dot(prev.tangent));
        let v2 = tangent - r2;
        let c2 = v2.dot(v2);
        last_axis = r1 + v2 * ((-2.0 / c2) * v2.dot(r1));
        let mut normal = normalized(last_axis.cross(tangent));
        if normal.length_squared() < 1e-5 * 1e-5 {
            // Unity's `normal == Vector3.zero` (squared difference below 1e-5²) gives Vector3.up
            normal = Vec3::Y;
        }
        path_length += sqr.sqrt();
        points.push(ArcPoint { position: pos, tangent, normal, ..Default::default() });
        cumulative.push(path_length);
    };

    let mut remaining = 0.0f32;
    for seg in segments {
        let seg_len = estimate_length(seg);
        remaining += seg_len;
        while remaining > per_vertex && out.points.len() < count {
            remaining -= per_vertex;
            add(seg, 1.0 - remaining / seg_len, &mut out.points, &mut cumulative);
        }
    }
    if out.points.len() == count - 1 {
        add(segments.last().unwrap(), 1.0, &mut out.points, &mut cumulative);
    }
    // float drift (the game logs an error here): pad with the last vertex
    while out.points.len() < count {
        let last = *out.points.last().unwrap();
        out.points.push(last);
        cumulative.push(*cumulative.last().unwrap());
    }

    // untwist so the last frame matches cross(back, tangent), interpolated along the path; a zero end tangent (dot
    // end) gives a zero target and no untwist
    let last = out.points[count - 1];
    let target = normalized(back.cross(last.tangent));
    let mut angle = angle3(last.normal, target);
    if out.points[0].position.x < last.position.x {
        angle = -angle;
    }
    if angle.abs() > 1e-6 {
        for (j, p) in out.points.iter_mut().enumerate() {
            if p.tangent.length_squared() == 0.0 {
                continue; // Quaternion.AngleAxis about a zero axis = identity
            }
            let f = if count == 1 { 1.0 } else { j as f32 / (count - 1) as f32 };
            p.normal = Quat::from_axis_angle(p.tangent.normalize(), angle * f) * p.normal;
        }
    }

    let zd = path.z_distance.max(1e-4);
    for (i, p) in out.points.iter_mut().enumerate() {
        p.binormal = p.normal.cross(p.tangent);
        p.path_t = if path_length > 0.0 { cumulative[i] / path_length } else { 0.0 };
        p.z_normalized = p.position.z / zd;
    }
    out.length = path_length;
}

/// What the arc shader reads this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArcState {
    pub arc: u32,
    pub color: bsr_format::beatmap::ColorType,
    /// SliderMovement's position and the head's lane rotation.
    pub position: Vec3,
    pub rotation: Quat,
    /// _TimeSinceHeadNoteJump.
    pub time_since_head_jump: f32,
    /// _JumpSpeed (the current NJS).
    pub njs: f32,
    pub half_jump_duration: f32,
    pub jump_distance: f32,
    /// _SliderZLength: (tail − head) · current NJS.
    pub z_length: f32,
    /// _HeadNoteJumpData / _TailNoteJumpData: (g, g · hjd, g · hjd² / 2).
    pub head_jump: Vec3,
    pub tail_jump: Vec3,
    /// _TailHeadNoteJumpOffsetDifference: the jump offset at the spawn minus the current one (kept once the head has
    /// jumped past the arc's length).
    pub tail_head_jump_offset_difference: f32,
    /// SliderIntensityEffect: the game multiplies the whole colour (alpha included) by it.
    pub intensity: f32,
    /// _SaberAttractionMultiplier (0 or 1).
    pub attraction: f32,
    /// World space (the shader takes it in arc-local space).
    pub attraction_point: Vec3,
    pub random: f32,
    /// The arc transform's full world matrix (Noodle parent and localScale included).
    pub world: glam::Mat4,
    /// Noodle dissolve: the visible fraction.
    pub dissolve: f32,
    /// Chroma's color, HDR kept; None = the scheme's.
    pub chroma_color: Option<glam::Vec4>,
}

impl Default for ArcState {
    fn default() -> ArcState {
        ArcState {
            arc: 0,
            color: bsr_format::beatmap::ColorType::None,
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            time_since_head_jump: 0.0,
            njs: 0.0,
            half_jump_duration: 0.0,
            jump_distance: 0.0,
            z_length: 0.0,
            head_jump: Vec3::ZERO,
            tail_jump: Vec3::ZERO,
            tail_head_jump_offset_difference: 0.0,
            intensity: 0.0,
            attraction: 0.0,
            attraction_point: Vec3::ZERO,
            random: 0.0,
            world: glam::Mat4::IDENTITY,
            dissolve: 1.0,
            chroma_color: None,
        }
    }
}

/// A pcref game run's own clock for the attraction smoothing: the run's FixedUpdates and frames replace the song-time
/// grid and the replay's recorded frames.
#[derive(Clone, Debug, Default)]
pub struct RunClock {
    /// Per FixedUpdate in order, the beatmap callbacks' song time it saw (NEG_INFINITY before the song).
    pub cuts: Vec<f32>,
    /// The song times the callbacks ran at, one per frame, ascending.
    pub frames: Vec<f32>,
    /// (capture song time, fixed steps run before its freeze).
    pub steps: Vec<(f32, usize)>,
    /// (capture song time, TimeHelper.InterpolationFactor).
    pub interp: Vec<(f32, f32)>,
}

impl RunClock {
    /// The first run frame at or past `t` (`t` past the last).
    fn delivery_time(&self, t: f32) -> f32 {
        let k = self.frames.partition_point(|&x| x < t);
        self.frames.get(k).copied().unwrap_or(t)
    }

    /// The run frame before [`RunClock::delivery_time`] (`t` before the first frame).
    fn frame_before(&self, t: f32) -> f32 {
        let k = self.frames.partition_point(|&x| x < t);
        if k > 0 {
            self.frames[k - 1]
        } else {
            t
        }
    }
}

/// Per-frame cache of the fixed-step saber samples (both hands share the steps), and the pcref run's clock.
#[derive(Default)]
pub(crate) struct AttractionCache {
    key: Option<(u32, usize)>,
    base: usize,
    samples: [Vec<Option<Vec3>>; 2],
    pub(crate) run_clock: Option<RunClock>,
}

fn interaction_point(level: &Level, left: bool, t: f32) -> Option<Vec3> {
    let p = level.replay.pose_at(t, if left { Tracked::Left } else { Tracked::Right })?;
    Some(p.position + p.rotation * Vec3::new(0.0, 0.0, INTERACTION_POINT))
}

/// SliderController._closeSmoothedSaberInteractionPos at `now`: set at Init to the point, stepped cur =
/// LerpUnclamped(cur, point, 1 / 4) every FixedUpdate and blended LerpUnclamped(prev, cur, InterpolationFactor) in
/// Update. The steps run on the song-time grid k · 0.02 · timeScale; a step reads the saber pose SaberManager cached one
/// frame after the replayer posed it (frameBefore twice). Seek-pure: the last 48 steps since Init are replayed.
/// A pcref run's clock supplies its own steps, frames and InterpolationFactor (which can exceed 1: no clamp).
fn attraction_point(level: &Level, cache: &mut AttractionCache, left: bool, now: f32, spawn_time: f32) -> Option<Vec3> {
    let track = &level.replay;
    if !track.has_frames() {
        return None;
    }
    let clock = cache.run_clock.take();
    let p = attraction_point_with(level, cache, clock.as_ref(), left, now, spawn_time);
    cache.run_clock = clock;
    p
}

fn attraction_point_with(level: &Level, cache: &mut AttractionCache, clock: Option<&RunClock>, left: bool, now: f32, spawn_time: f32) -> Option<Vec3> {
    let track = &level.replay;
    let span = FIXED_DELTA * track.time_scale;
    let (n, interp) = match clock.filter(|c| !c.cuts.is_empty()) {
        Some(c) => {
            let n = c.steps.iter().find(|s| (s.0 - now).abs() < 0.01).map_or_else(|| c.cuts.partition_point(|&x| x < now - 1e-4), |s| s.1.min(c.cuts.len()));
            (n, c.interp.iter().find(|s| (s.0 - now).abs() < 0.01).map_or(1.0, |s| s.1))
        }
        None => {
            let last = (d(now) / d(span) + 1e-9).floor().max(-1.0) as i64;
            ((last + 1).max(0) as usize, (((d(now) - last as f64 * d(span)) / d(span)) as f32).clamp(0.0, 1.0))
        }
    };
    let frame_before = |t: f32| clock.map_or_else(|| track.frame_before(t), |c| c.frame_before(t));
    let cut_of = |k: usize| match clock.filter(|c| !c.cuts.is_empty()) {
        Some(c) => c.cuts[k],
        None => frame_before(st(k as f64 * d(span))),
    };
    let init_frame = clock.map_or_else(|| track.delivery_time(spawn_time), |c| c.delivery_time(spawn_time));

    let hand = if left { 0 } else { 1 };
    let base = n.saturating_sub(ATTRACTION_HISTORY + 1);
    let frame_key = (now.to_bits(), n);
    if cache.key != Some(frame_key) {
        cache.key = Some(frame_key);
        cache.base = base;
        for s in cache.samples.iter_mut() {
            s.clear();
            s.resize(n - base, None);
        }
    }
    let mut sample = |k: usize| -> Option<Vec3> {
        if k >= cache.base && k < n {
            let slot = &mut cache.samples[hand][k - cache.base];
            if slot.is_none() {
                *slot = interaction_point(level, left, frame_before(cut_of(k)));
            }
            return *slot;
        }
        interaction_point(level, left, frame_before(cut_of(k)))
    };

    let mut first = n;
    while first > 0 && n - first < ATTRACTION_HISTORY && cut_of(first - 1) >= init_frame {
        first -= 1;
    }
    let truncated = first > 0 && cut_of(first - 1) >= init_frame;
    let start = if truncated { sample(first - 1)? } else { interaction_point(level, left, frame_before(init_frame))? };
    let mut cur = start;
    let mut prev = start;
    for k in first..n {
        let p = sample(k)?;
        prev = cur;
        cur = cur + (p - cur) * (1.0 / ATTRACTION_SMOOTH);
    }
    Some(prev + (cur - prev) * interp)
}

/// False once the arc is despawned (the tail past 3/4 of its jump).
pub(crate) fn evaluate_arc(level: &Level, index: u32, s: f32, cache: &mut AttractionCache, out: &mut ArcState) -> bool {
    let a = &level.arcs[index as usize];
    let mv = level.movement.at(s);
    let hjd = mv.half_jump_duration;
    // SliderMovement.ManualUpdate
    let tsh = st(d(s) - (d(a.time) - d(hjd)));
    let num = st(d(s) - (d(a.tail_time) - d(hjd)));
    let num2 = st(d(tsh) / d(mv.jump_duration));
    let num3 = st(d(num) / d(mv.jump_duration));
    if num3 > 0.75 {
        return false;
    }
    let hz = level.head_z(s);
    let za = st(d(st(d(hz) + d(mv.move_end_z()))) + 0.0);
    let zb = st(d(st(d(hz) + d(mv.jump_end_z()))) + 0.0);
    let z = lerp_unclamped(za, zb, num2);
    out.arc = index;
    out.color = a.color;
    out.position = a.world_rotation * Vec3::new(0.0, 0.0, z);
    out.rotation = a.world_rotation;
    out.time_since_head_jump = tsh;
    out.njs = mv.njs;
    out.half_jump_duration = hjd;
    out.jump_distance = mv.half_jump_distance * 2.0;
    out.z_length = ((a.tail_time - a.time) * mv.njs).max(1e-4);
    let jump = |gb: f32| {
        let g = mv.gravity(gb);
        Vec3::new(g, g * hjd, g * hjd * hjd * 0.5)
    };
    out.head_jump = jump(a.head_gravity_base);
    out.tail_jump = jump(a.tail_gravity_base);
    // the tail follows player-height changes made after the spawn until the head has jumped past the arc's length
    let length = a.tail_time - a.time;
    let height_time = if tsh < length { s } else { s - (tsh - length) };
    out.tail_head_jump_offset_difference = a.jump_offset_y - level.replay.jump_offset_y_at(height_time);

    // SliderIntensityEffect: the head -> tail brightness ramp; headless arcs fade in; a missed or badly cut head note
    // starts the dip (fade out OutQuad, stay off, ramp back linearly)
    let slider_duration = length.max(1e-4);
    let head_intensity = if slider_duration < hjd { SHORT_HEAD_INTENSITY } else { LONG_HEAD_INTENSITY };
    let core = ((tsh - hjd) / slider_duration).clamp(0.0, 1.0);
    let core = head_intensity + (TAIL_INTENSITY - head_intensity) * core;
    let ramp = (slider_duration - FADE_OUT_DURATION - STAY_OFF_DURATION).max(0.1);
    let mut effect = 1.0;
    if !a.has_head_note {
        effect = ((s - a.time) / ramp).clamp(0.0, 1.0);
    } else if let Some((t, true)) = a.head_result {
        if s >= t {
            let e = s - t;
            effect = if e < FADE_OUT_DURATION {
                let x = e / FADE_OUT_DURATION;
                1.0 - x * (2.0 - x)
            } else if e < FADE_OUT_DURATION + STAY_OFF_DURATION {
                0.0
            } else {
                ((e - FADE_OUT_DURATION - STAY_OFF_DURATION) / ramp).min(1.0)
            };
        }
    }
    out.intensity = core * effect;

    // the attraction point is set every frame; the multiplier is on from attract_from until the tail
    let left = a.color == bsr_format::beatmap::ColorType::A;
    match attraction_point(level, cache, left, s, a.time - level.movement.spawn_ahead_time) {
        Some(p) => {
            out.attraction = if s >= a.attract_from && s < a.tail_time { 1.0 } else { 0.0 };
            out.attraction_point = p;
        }
        None => {
            out.attraction = 0.0;
            out.attraction_point = out.position + out.rotation * Vec3::new(0.0, 0.0, 1000.0);
        }
    }
    out.random = a.random;
    out.world = glam::Mat4::from_rotation_translation(out.rotation, out.position);
    out.dissolve = 1.0;
    out.chroma_color = a.overrides.color().filter(|_| level.mods.chroma);
    true
}

/// [`evaluate_arc`] through SliderUpdateNoodlifier and Chroma's color: the vanilla state first, then Noodle re-times and
/// re-places it.
pub(crate) fn evaluate_noodle_arc(level: &Level, index: u32, s: f32, cache: &mut AttractionCache, frame: &crate::heck::TrackFrame, out: &mut ArcState) -> bool {
    let a = &level.arcs[index as usize];
    let (Some(o), Some(heck)) = (a.overrides.noodle.as_deref(), level.heck.as_deref()) else {
        return evaluate_arc(level, index, s, cache, out);
    };
    let view = crate::noodle::FrameView { heck, frame };
    if !level.mods.noodle {
        if !evaluate_arc(level, index, s, cache, out) {
            return false;
        }
        if level.mods.chroma && o.animated() {
            let mv = level.movement.at(s);
            let duration = mv.jump_duration * 0.75 + (a.tail_time - a.time);
            let tsh = s - (a.time - mv.half_jump_duration);
            // ObjectColorize.SliderUpdateColorize: normalTime = timeSinceHeadNoteJump / (jumpDuration + duration)
            out.chroma_color = crate::noodle::color_offset(o, &view, (tsh / (mv.jump_duration + duration)).max(0.0)).or(out.chroma_color);
        }
        return true;
    }
    let mirror = level.mirrored;
    let (hjd, jd, njs, half_dist, follows_head) = match o.movement {
        Some(m) => (m.half_jump_duration, m.jump_duration, m.njs, m.half_jump_distance, false),
        None => {
            let mv = level.movement.at(s);
            (mv.half_jump_duration, mv.jump_duration, mv.njs, mv.half_jump_distance, true)
        }
    };
    let duration = st(d(jd) * 0.75 + (d(a.tail_time) - d(a.time)));
    let t_prop = crate::noodle::time_property(o, &view);
    let (tsh, normal_time, tst) = match t_prop {
        Some(t) => {
            let tsh = st(d(t) * d(duration));
            // timeSinceTailNoteJump = (timeSinceHeadNoteJump + (head - hjd)) - (tail - hjd)
            (tsh, t, st((d(tsh) + (d(a.time) - d(hjd))) - (d(a.tail_time) - d(hjd))))
        }
        None => {
            let tsh = st(d(s) - (d(a.time) - d(hjd)));
            (tsh, st(d(tsh) / d(duration)), st(d(s) - (d(a.tail_time) - d(hjd))))
        }
    };
    let head_t = st(d(tsh) / d(jd));
    let tail_t = st(d(tst) / d(jd));
    if tail_t > 0.75 {
        return false;
    }
    // the vanilla per-frame values (intensity, attraction, jump data)
    if !evaluate_arc(level, index, s, cache, out) && o.movement.is_none() && t_prop.is_none() {
        return false;
    }
    let off = crate::noodle::object_offset(o, &view, normal_time.max(0.0), mirror);
    let mut world = a.world_rotation;
    let local_rot = o.local_rotation.unwrap_or(Quat::IDENTITY);
    let mut rot = o.init_world_rotation * local_rot;
    if off.rotation.is_some() || off.local_rotation.is_some() {
        if let Some(r) = off.rotation {
            world = o.init_world_rotation * r;
        }
        rot = world * local_rot * off.local_rotation.unwrap_or(Quat::IDENTITY);
    }
    let scale = off.scale.map_or(o.scale, |sc| o.scale * sc);
    let local_pos = match crate::noodle::definite_position(o, &view, normal_time.max(0.0), mirror) {
        // a definite position is the transform's localPosition outright
        Some(def) => def,
        None => {
            let mut lp = off.position.unwrap_or(Vec3::ZERO);
            let hz = if follows_head { level.head_z(s) } else { 0.0 };
            let c = crate::movement::CENTER_Z;
            let za = st(d(hz) + d(st(d(c) + d(half_dist))));
            let zb = st(d(hz) + d(st(d(c) - d(half_dist))));
            lp.z = st(d(lp.z) + d(lerp_unclamped(za, zb, head_t)));
            world * lp
        }
    };
    let local_m = glam::Mat4::from_scale_rotation_translation(scale, rot, local_pos);
    let parent = crate::noodle::object_parent(heck, &o.tracks, a.spawn_time, s).map(|p| crate::noodle::parent_world(&view, p, mirror, 0));
    let m = parent.map_or(local_m, |p| p * local_m);
    let (wr, wp) = (crate::noodle::matrix_rotation(&m), m.w_axis.truncate());
    out.arc = index;
    out.color = a.color;
    out.position = wp;
    out.rotation = wr;
    out.time_since_head_jump = tsh;
    out.njs = njs;
    out.half_jump_duration = hjd;
    out.jump_distance = half_dist * 2.0;
    out.z_length = ((a.tail_time - a.time) * njs).max(1e-4);
    let jump = |gb: f32| {
        let g = st(2.0 * d(gb) / (d(hjd) * d(hjd)));
        Vec3::new(g, g * hjd, g * hjd * hjd * 0.5)
    };
    out.head_jump = jump(a.head_gravity_base);
    out.tail_jump = jump(a.tail_gravity_base);
    out.world = m;
    out.dissolve = off.dissolve.unwrap_or(1.0);
    out.chroma_color = None;
    if level.mods.chroma {
        // ObjectColorize.SliderUpdateColorize: timeSinceHeadNoteJump / (jumpDuration + duration), not Noodle's normal time
        let color_time = st(d(tsh) / (d(jd) + d(duration)));
        out.chroma_color = crate::noodle::color_offset(o, &view, color_time.max(0.0)).or_else(|| a.overrides.color());
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn straight_arc_mesh() {
        // a bezier in the plane x = 0
        let path = ArcPath {
            segments: vec![[Vec3::new(0.0, 1.0, 0.225), Vec3::new(0.0, -1.5, 0.225), Vec3::new(0.0, 3.5, 10.225), Vec3::new(0.0, 1.0, 10.225)]],
            z_distance: 10.0,
            vertex_segments: 150,
            head_fade_length: 0.4,
            tail_fade_length: 0.4,
        };
        let mut mesh = ArcMesh::default();
        build_arc_mesh(&path, &mut mesh);
        assert_eq!(mesh.points.len(), 151);
        assert!(mesh.points.iter().all(|p| p.position.x.abs() < 1e-5));
        let last = mesh.points.last().unwrap();
        assert!((last.position - Vec3::new(0.0, 1.0, 10.225)).length() < 1e-3);
        assert!((last.path_t - 1.0).abs() < 1e-5);
        // VertexPath steps by the ESTIMATED length, so the spacing follows the parameterization; the length is the sum
        let dists: Vec<f32> = mesh.points.windows(2).map(|w| w[0].position.distance(w[1].position)).collect();
        assert!((dists.iter().sum::<f32>() - mesh.length).abs() < 1e-3);
        assert!(mesh.points.windows(2).all(|w| w[1].position.z >= w[0].position.z));
        assert!(mesh.points.iter().all(|p| p.normal.dot(p.tangent).abs() < 1e-3));
    }

    #[test]
    fn control_points() {
        let off = Me::default();
        assert_eq!(control_point(8, 0.0, off), Vec3::ZERO);
        let c = control_point(1, 0.0, off);
        assert!(c.x.abs() < 1e-6 && (c.y + 1.0).abs() < 1e-6);
        assert!((control_point(0, 0.0, off).y - 1.0).abs() < 1e-6);
        // Mapping Extensions: no angle offset, no z lean
        let on = Me { installed: true, active: true };
        let c = control_point(1090, 30.0, on);
        assert!((c - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-6, "{c:?}");
        assert_eq!(control_point(1090, 0.0, off), Vec3::new(0.0, -1.0, -1e-5));
    }
}
