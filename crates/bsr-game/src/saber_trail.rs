//! SaberTrail / TrailElementCollection / SaberTrailRenderer: the saber's swing trail mesh (BasicSaberModel's prefab).
//!
//! - Saber.ManualUpdate adds the blade's bottom and top world positions (local z 0 and 1) every frame. Noodle's player
//!   track (SaberPlayerMovementFix) keeps the trail on the world positions.
//! - SaberTrail.LateUpdate: snapshots on a 1 / _samplingFrequency grid, each LerpUnclamped between the last two frames'
//!   data, are the collection's elements 1.. (newest first); element 0 is the last frame's data. TrailElement: position =
//!   the blade midpoint, normal = top - bottom, distance = the running sum of the distances to the next newer element.
//! - SaberTrailRenderer.UpdateVertices: rows at Interpolate(i / granularity) (by distance: Catmull-Rom between
//!   neighbours, the normal normalized, the time lerped), three vertices each (uv x 0 / 0.5 / 1, uv y = age / duration);
//!   within _whiteSectionMaxDuration of the head the color lerps toward white by (1 - age / white) · motion blur.
//!
//! Seek-pure: the trail is built from the recorded frames up to the song time (the evaluated time as the last frame) on
//! the snapshot grid k / 120 · timeScale (the game's phase, set at SaberTrail.Init, is unknowable). The frames' saber
//! poses follow the FrameState convention ([`crate::FrameState::left_saber`]).

use glam::{Mat4, Vec2, Vec3, Vec4};

use crate::level::Level;
use crate::replay::{Pose, Tracked};

/// SaberTrail (BasicSaberModel): _trailDuration, _samplingFrequency, _granularity, _whiteSectionMaxDuration.
pub const TRAIL_DURATION: f32 = 0.4;
pub const SAMPLING_FREQUENCY: f32 = 120.0;
pub const GRANULARITY: usize = 45;
pub const WHITE_SECTION_MAX_DURATION: f32 = 0.03;
/// TrailElementCollection capacity: CeilToInt(_samplingFrequency · _trailDuration) + kSnapshotCapacityMargin 3.
pub const CAPACITY: usize = 51;
/// The viewer's longest trail ([`SaberTrails::frame_styled`]).
pub const MAX_DURATION: f32 = 2.0;
/// The collection's capacity for MAX_DURATION.
const MAX_CAPACITY: usize = 243;
/// SaberTrailRenderer kMinMotionBlurSpeed / kMotionBlurStrength.
const MIN_MOTION_BLUR_SPEED: f32 = 2.5;
const MOTION_BLUR_STRENGTH: f32 = 0.8;
pub const VERTICES: usize = GRANULARITY * 3;

/// One trail mesh vertex (world space).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TrailVertex {
    pub position: Vec3,
    pub uv: Vec2,
    pub color: Vec4,
}

/// SaberTrailRenderer.UpdateIndices of the saber's own trail.
pub fn trail_indices() -> Vec<u16> {
    trail_indices_for(GRANULARITY).into_iter().map(|i| i as u16).collect()
}

/// SaberTrailRenderer.UpdateIndices for `granularity` rows: per segment between rows i and i + 1, four triangles.
pub fn trail_indices_for(granularity: usize) -> Vec<u32> {
    let mut out = Vec::with_capacity(granularity.saturating_sub(1) * 12);
    for i in 0..granularity.saturating_sub(1) {
        let num = (i * 3) as u32;
        let num2 = ((i + 1) * 3) as u32;
        out.extend_from_slice(&[num2, num2 + 1, num, num2 + 1, num + 1, num, num2 + 1, num2 + 2, num + 1, num2 + 2, num + 2, num + 1]);
    }
    out
}

/// Another SaberTrail following the saber: Vivify's FollowedSaberTrail (TrailProperties defaults 0.4 / 50 / 60, the
/// class default _whiteSectionMaxDuration 0.1, offsets along the blade) or a custom saber's. `bottom` and `top` are
/// points in the saber's space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrailParams {
    pub duration: f32,
    pub sampling_frequency: f32,
    pub granularity: usize,
    pub white_section: f32,
    pub bottom: Vec3,
    pub top: Vec3,
}

/// SaberFactory's SFTrail: a snapshot per frame, `length` of them, `granularity` rows at uv y i / granularity, colors
/// below `white_step` of it lerped from white. `bottom` and `top` (PointStart, PointEnd) are in the saber's space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameTrailParams {
    pub length: usize,
    pub granularity: usize,
    pub white_step: f32,
    pub bottom: Vec3,
    pub top: Vec3,
}

/// TrailElement.
#[derive(Clone, Copy, Debug, Default)]
struct Element {
    position: Vec3,
    normal: Vec3,
    distance: f32,
    local_distance: f32,
    time: f32,
}

impl Element {
    /// TrailElement.SetData.
    fn new(bottom: Vec3, top: Vec3, time: f32) -> Element {
        Element { position: (bottom + top) * 0.5, normal: top - bottom, distance: 0.0, local_distance: 0.0, time }
    }
}

/// SplineUtils.Interpolate (Catmull-Rom).
fn spline(t0: Vec3, p0: Vec3, p1: Vec3, t1: Vec3, f: f32) -> Vec3 {
    let c = |t0: f32, p0: f32, p1: f32, t1: f32| {
        let a = -0.5 * t0 + 1.5 * p0 + -1.5 * p1 + 0.5 * t1;
        let b = t0 + -2.5 * p0 + 2.0 * p1 + -0.5 * t1;
        let c = -0.5 * t0 + 0.5 * p1;
        ((a * f + b) * f + c) * f + p0
    };
    Vec3::new(c(t0.x, p0.x, p1.x, t1.x), c(t0.y, p0.y, p1.y, t1.y), c(t0.z, p0.z, p1.z, t1.z))
}

/// TrailElementCollection.InterpolationState.
#[derive(Clone, Copy, Default)]
struct LerpState {
    segment: usize,
    lerp: f32,
}

/// TrailElementCollection: element 0 the head; `cap` of them (the capacity for the trail's duration).
struct Collection {
    e: [Element; MAX_CAPACITY],
    cap: usize,
    total: f32,
}

impl Collection {
    fn update_distances(&mut self) {
        let mut num = 0.0f32;
        for el in self.e[..self.cap].iter_mut() {
            num += el.local_distance;
            el.distance = num;
        }
        self.total = num;
    }

    fn update_lerp_state(&self, t: f32, s: &mut LerpState) {
        let mut num = t * self.total;
        if num < f32::EPSILON {
            s.segment = 0;
            s.lerp = 0.0;
            return;
        }
        if num > self.total {
            num = self.total;
        }
        let mut i = s.segment + 1;
        let (mut num2, mut num3) = (0.0f32, 0.0f32);
        while i < self.cap {
            let el = &self.e[i];
            if el.distance >= num {
                num2 = el.distance;
                num3 = el.local_distance;
                break;
            }
            i += 1;
        }
        s.segment = i - 1;
        s.lerp = (num - num2 + num3) / num3;
    }

    /// Interpolate: position, normal (normalized) and time at `t` of the length.
    fn interpolate(&self, t: f32, s: &mut LerpState) -> (Vec3, Vec3, f32) {
        self.update_lerp_state(t, s);
        let k = s.segment;
        let a = &self.e[if k > 0 { k - 1 } else { 0 }];
        let b = &self.e[k];
        let last = self.cap - 1;
        let c = &self.e[if k < last { k + 1 } else { last }];
        let d = &self.e[if k + 2 < self.cap { k + 2 } else { last }];
        let position = spline(a.position, b.position, c.position, d.position, s.lerp);
        let normal = crate::umath::normalized(spline(a.normal, b.normal, c.normal, d.normal, s.lerp));
        let time = b.time + (c.time - b.time) * s.lerp.clamp(0.0, 1.0);
        (position, normal, time)
    }
}

/// Both sabers' trails at any song time.
#[derive(Clone, Debug, Default)]
pub struct SaberTrails {
    /// The recorded frames' song times and per saber the world points of its local origin, +z and +x.
    times: Vec<f32>,
    frames: Vec<[[Vec3; 3]; 2]>,
    time_scale: f32,
    /// Noodle's player track: the frames' blades need the track's matrix at their time.
    heck: Option<std::sync::Arc<crate::heck::Heck>>,
    /// The replay's reordered-frame count at the last placement.
    reordered: u32,
    /// The drawn sabers' movement smoothing window, saber offset and trick pose counts the blades were placed with.
    smoothing: f32,
    drawn: (f32, usize, usize),
}

/// What a trail's collection and rows are built with.
struct Shape {
    duration: f32,
    capacity: usize,
    sampling_frequency: f32,
    granularity: usize,
    white_section: f32,
    /// The part of the blade the rows span from the tip (1: the whole blade).
    cover: f32,
}

/// The world points of a saber pose's local origin, +z and +x: the blade is the first two.
fn axes(p: Pose, player: Option<Mat4>) -> [Vec3; 3] {
    let points = [p.position, p.position + p.rotation * Vec3::Z, p.position + p.rotation * Vec3::X];
    match player {
        Some(m) => points.map(|v| m.transform_point3(v)),
        None => points,
    }
}

fn blade(f: &[Vec3; 3]) -> [Vec3; 2] {
    [f[0], f[1]]
}

/// A point of the saber's space at the frame `f` ([`axes`]).
fn saber_point(f: &[Vec3; 3], local: Vec3) -> Vec3 {
    let z = f[1] - f[0];
    let x = f[2] - f[0];
    let y = z.cross(x).normalize_or_zero() * x.length();
    f[0] + x * local.x + y * local.y + z * local.z
}

impl SaberTrails {
    pub fn new(level: &Level) -> SaberTrails {
        let mut t = SaberTrails { time_scale: level.replay.time_scale.max(1e-3), ..Default::default() };
        // the player track moves the sabers' world positions; without base providers a direct sample of its track equals
        // the frame table
        t.heck = level.heck.clone().filter(|h| !h.player[crate::heck::PLAYER_ROOT].is_empty() && h.providers.is_empty());
        t.append_frames(level);
        t
    }

    /// A streamed replay's level got frames: the new frames' blades (all of them after a frame inserted out of order or
    /// a change of the drawn sabers' smoothing, offset or trick poses).
    pub fn append_frames(&mut self, level: &Level) {
        let track = &level.replay;
        let view = &level.view;
        let kernel = &view.kernel;
        let tricks = view.tricks.as_deref().filter(|_| view.options.tricks).map_or((0, 0), |t| (t.left.len(), t.right.len()));
        let drawn = (view.options.saber_offset, tricks.0, tricks.1);
        if track.reordered_frames != self.reordered || kernel.window != self.smoothing || drawn != self.drawn {
            self.reordered = track.reordered_frames;
            self.smoothing = kernel.window;
            self.drawn = drawn;
            self.times.clear();
            self.frames.clear();
        }
        let no_providers = crate::heck::ProviderFrame::default();
        for k in self.times.len()..track.times.len() {
            let t = track.times[k];
            let player = self.heck.as_deref().and_then(|h| crate::noodle::player_matrix(&crate::noodle::AtTime { heck: h, t, providers: &no_providers }, crate::heck::PLAYER_ROOT));
            // the drawn sabers' poses (smoothing, offset, trick poses)
            let l = view.saber_pose(track, t, Tracked::Left).unwrap_or_default();
            let r = view.saber_pose(track, t, Tracked::Right).unwrap_or_default();
            self.times.push(t);
            self.frames.push([axes(l, player), axes(r, player)]);
        }
    }

    /// Saber `hand` (0 = left) at song time `now` with the frame's own saber pose and player track (the FrameState of
    /// `now`): the 45 rows' vertices into `out`; `color` = the trail color (linear). False before the trail has data.
    pub fn frame(&self, hand: usize, now: f32, pose: Pose, player: Option<Mat4>, color: Vec4, out: &mut Vec<TrailVertex>) -> bool {
        self.frame_styled(hand, now, pose, player, color, TRAIL_DURATION, 1.0, out)
    }

    /// [`SaberTrails::frame`] with the viewer's trail options: `duration` = the trail's _trailDuration (1 / 60 ..
    /// [`MAX_DURATION`]), `cover` = the part of the blade the rows span from the tip (1 = the whole blade; the tip side
    /// stays). (TRAIL_DURATION, 1) is `frame` exactly.
    #[allow(clippy::too_many_arguments)]
    pub fn frame_styled(&self, hand: usize, now: f32, pose: Pose, player: Option<Mat4>, color: Vec4, duration: f32, cover: f32, out: &mut Vec<TrailVertex>) -> bool {
        out.clear();
        if self.times.is_empty() {
            return false;
        }
        let duration = if duration.is_finite() { duration.clamp(1.0 / 60.0, MAX_DURATION) } else { TRAIL_DURATION };
        let cover = if cover.is_finite() { cover.clamp(0.01, 1.0) } else { 1.0 };
        let capacity = if duration == TRAIL_DURATION { CAPACITY } else { ((SAMPLING_FREQUENCY * duration).ceil() as usize + 3).min(MAX_CAPACITY) };
        let shape = Shape { duration, capacity, sampling_frequency: SAMPLING_FREQUENCY, granularity: GRANULARITY, white_section: WHITE_SECTION_MAX_DURATION, cover };
        self.build(hand, now, blade(&axes(pose, player)), color, &shape, blade, out);
        true
    }

    /// The trail of saber `hand` at song time `now` with the blade `modify` maps from a frame's [`axes`]; `head` = the
    /// blade of `now` (as mapped). SaberTrail.LateUpdate's snapshots, then SaberTrailRenderer.UpdateVertices.
    #[allow(clippy::too_many_arguments)]
    fn build(&self, hand: usize, now: f32, head: [Vec3; 2], color: Vec4, s: &Shape, modify: impl Fn(&[Vec3; 3]) -> [Vec3; 2], out: &mut Vec<TrailVertex>) {
        let cap = s.capacity;
        let ts = self.time_scale;
        let step = ts / s.sampling_frequency;
        // the frames before `now`; `now` itself is the last frame
        let end = self.times.partition_point(|&x| x < now);
        let frame_at = |k: usize| -> (f32, [Vec3; 2]) {
            if k == end {
                (now, head)
            } else {
                (self.times[k], modify(&self.frames[k][hand]))
            }
        };
        let mut c = Collection { e: [Element::default(); MAX_CAPACITY], cap, total: 0.0 };
        c.e[0] = Element::new(head[0], head[1], now / ts);
        // grid snapshots newest first, each lerped between the first frame at or past it and the one before
        let mut j = (now / step).floor();
        let mut k = end;
        let mut filled = 1;
        let init = modify(&self.frames[0][hand]);
        while filled < cap {
            let g = j * step;
            if g < self.times[0] {
                break;
            }
            while k > 0 && self.times[k - 1] >= g {
                k -= 1;
            }
            let (s1, b1) = frame_at(k);
            let (s0, b0) = if k > 0 { (self.times[k - 1], modify(&self.frames[k - 1][hand])) } else { (s1, b1) };
            let t = if s1 > s0 { ((s1 - g) / ts) / ((s1 - s0) / ts) } else { 0.0 };
            c.e[filled] = Element::new(b1[0] + (b0[0] - b1[0]) * t, b1[1] + (b0[1] - b1[1]) * t, g / ts);
            filled += 1;
            j -= 1.0;
        }
        // the collection's initial snapshots behind the recorded ones: the data at Init (the replay's first frame)
        for el in c.e[filled..cap].iter_mut() {
            *el = Element::new(init[0], init[1], self.times[0] / ts);
        }
        for i in 1..cap {
            c.e[i].local_distance = (c.e[i].position - c.e[i - 1].position).length();
        }
        c.update_distances();
        // SaberTrail.GetTrailWidth: |bottom - top| of the last data
        let width = (head[0] - head[1]).length();
        let (white, cover) = (s.white_section, s.cover);
        let inv_duration = 1.0 / s.duration;
        let inv_segment = s.granularity as f32 / s.duration;
        let inv_granularity = 1.0 / s.granularity as f32;
        let time_now = now / ts;
        let mut ls = LerpState::default();
        let (mut position, mut normal, mut time) = c.interpolate(0.0, &mut ls);
        for i in 0..s.granularity {
            let age = time_now - time;
            let y = age * inv_duration;
            // the tip side (normal = top - bottom) and the other side
            let a = position + normal * (width * 0.5);
            let (middle, b) = if cover == 1.0 { (position, position - normal * (width * 0.5)) } else { (a - normal * (width * cover * 0.5), a - normal * (width * cover)) };
            let (position2, n2, t2) = c.interpolate((i as f32 + 1.0) * inv_granularity, &mut ls);
            normal = n2;
            time = t2;
            let col = if age < white {
                let num3 = 1.0 - age / white;
                let num4 = ((position2 - position).length() * inv_segment).max(MIN_MOTION_BLUR_SPEED);
                let num5 = MIN_MOTION_BLUR_SPEED / num4;
                let num5 = num5 * MOTION_BLUR_STRENGTH + 1.0 - MOTION_BLUR_STRENGTH;
                color + (Vec4::ONE - color) * (num3 * num5)
            } else {
                color
            };
            out.push(TrailVertex { position: a, uv: Vec2::new(0.0, y), color: col });
            out.push(TrailVertex { position: middle, uv: Vec2::new(0.5, y), color: col });
            out.push(TrailVertex { position: b, uv: Vec2::new(1.0, y), color: col });
            position = position2;
        }
    }

    /// Another trail following saber `hand` ([`TrailParams`]) at song time `now`, built as the saber's own. False before
    /// the trail has data, and for a trail without a duration (nothing is drawn).
    #[allow(clippy::too_many_arguments)]
    pub fn frame_params(&self, hand: usize, now: f32, pose: Pose, player: Option<Mat4>, color: Vec4, p: &TrailParams, out: &mut Vec<TrailVertex>) -> bool {
        out.clear();
        if self.times.is_empty() || !(p.duration > 0.0) || p.granularity < 2 || !(p.sampling_frequency > 0.0) {
            return false;
        }
        let duration = p.duration.min(MAX_DURATION);
        let capacity = (((p.sampling_frequency * duration).ceil() as usize) + 3).min(MAX_CAPACITY);
        // SaberTrail.Init: _whiteSectionMaxDuration = min(it, _trailDuration)
        let shape = Shape { duration, capacity, sampling_frequency: p.sampling_frequency, granularity: p.granularity, white_section: p.white_section.min(duration), cover: 1.0 };
        let modify = |f: &[Vec3; 3]| [saber_point(f, p.bottom), saber_point(f, p.top)];
        self.build(hand, now, modify(&axes(pose, player)), color, &shape, modify, out);
        true
    }

    /// SaberFactory's SFTrail of saber `hand` at song time `now`, the recorded frames as the game's frames (the trail
    /// starts at the first). `color` is the vertex color. False before the trail has data, and for fewer than two
    /// snapshots (SFTrail then throws before writing its mesh).
    #[allow(clippy::too_many_arguments)]
    pub fn frame_counted(&self, hand: usize, now: f32, pose: Pose, player: Option<Mat4>, color: Vec4, p: &FrameTrailParams, out: &mut Vec<TrailVertex>) -> bool {
        out.clear();
        if self.times.is_empty() || p.length < 2 || p.granularity == 0 {
            return false;
        }
        let points = |f: &[Vec3; 3]| [saber_point(f, p.bottom), saber_point(f, p.top)];
        let element = |b: [Vec3; 2]| ((b[0] + b[1]) * 0.5, b[1] - b[0]);
        let head = points(&axes(pose, player));
        let init = points(&self.frames[0][hand]);
        // the snapshot list, newest first: the head twice (UpdateHeadElem, RecordCurElem), the earlier frames, the
        // data at Init; the frame `now` shows is the head's
        let current = self.times.partition_point(|&t| t <= now).saturating_sub(1);
        let count = (current + 3).min(p.length);
        let mut cps: Vec<(Vec3, Vec3)> = Vec::with_capacity(p.length);
        cps.extend([element(head), element(head)]);
        cps.extend((0..current).rev().take(count - 2).map(|k| element(points(&self.frames[k][hand]))));
        if cps.len() < count {
            cps.push(element(init));
        }
        // control points not written since Init keep the head there, with the normal PointStart - PointEnd
        cps.resize(p.length, ((init[0] + init[1]) * 0.5, init[0] - init[1]));
        // Spline.RefreshSpline: every control point but the last is a segment, Dist runs along them
        let segments = cps.len() - 1;
        let mut dist = vec![0.0f32; segments];
        for i in 1..segments {
            dist[i] = dist[i - 1] + (cps[i].0 - cps[i - 1].0).length();
        }
        let total = dist[segments - 1];
        let last = cps.len() - 1;
        let around = |i: usize| [cps[i.saturating_sub(1)], cps[i], cps[(i + 1).min(last)], cps[(i + 2).min(last)]];
        // SFTrail.TrailWidth: |PointStart - PointEnd| now
        let half = (head[0] - head[1]).length() * 0.5;
        for i in 0..p.granularity {
            let u = i as f32 / p.granularity as f32;
            // Spline.LenToSegment
            let len = u * total;
            let index = dist.iter().position(|&d| d >= len).unwrap_or(segments - 1);
            let (segment, f) = if index == 0 { (0, 0.0) } else { (index - 1, ((len - dist[index - 1]) / (dist[index] - dist[index - 1])).clamp(0.0, 1.0)) };
            let [a, b, c, d] = around(segment);
            let position = spline(a.0, b.0, c.0, d.0, f);
            let up = crate::umath::normalized(spline(a.1, b.1, c.1, d.1, f));
            let col = if u < p.white_step { Vec4::ONE + (color - Vec4::ONE) * (u / p.white_step) } else { color };
            out.push(TrailVertex { position: position + up * half, uv: Vec2::new(0.0, u), color: col });
            out.push(TrailVertex { position, uv: Vec2::new(0.5, u), color: col });
            out.push(TrailVertex { position: position - up * half, uv: Vec2::new(1.0, u), color: col });
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indices_cover_every_segment() {
        let i = trail_indices();
        assert_eq!(i.len(), (GRANULARITY - 1) * 12);
        assert_eq!(*i.iter().max().unwrap() as usize, VERTICES - 1);
    }

    /// A blade moving along +x at 1 m/s (bottom at y 1, the tip 1 m ahead in z), 90 frames a second for 2 s.
    fn sweep() -> SaberTrails {
        let times: Vec<f32> = (0..180).map(|k| k as f32 / 90.0).collect();
        let frames = times.iter().map(|&t| [[Vec3::new(t, 1.0, 0.0), Vec3::new(t, 1.0, 1.0), Vec3::new(t + 1.0, 1.0, 0.0)]; 2]).collect();
        SaberTrails { times, frames, time_scale: 1.0, ..Default::default() }
    }

    #[test]
    fn viewer_length_and_cover() {
        let t = sweep();
        let now = 1.5;
        let pose = crate::replay::Pose { position: Vec3::new(now, 1.0, 0.0), rotation: glam::Quat::IDENTITY };
        let (mut a, mut b) = (Vec::new(), Vec::new());
        // the game's options are `frame` exactly
        assert!(t.frame(0, now, pose, None, Vec4::ONE, &mut a));
        assert!(t.frame_styled(0, now, pose, None, Vec4::ONE, TRAIL_DURATION, 1.0, &mut b));
        assert_eq!(a, b);
        // its extent along x: the trail duration at 1 m/s
        let extent = |v: &[TrailVertex]| v.iter().map(|p| p.position.x).fold(f32::MIN, f32::max) - v.iter().map(|p| p.position.x).fold(f32::MAX, f32::min);
        // (the collection holds ceil(120 · duration) + 3 snapshots: 50 / 120 s behind the head at 0.4 s, 98 / 120 at 0.8;
        // the 45 rows sit at 0, 1 / 45 .. 44 / 45 of that length)
        let rows = (GRANULARITY - 1) as f32 / GRANULARITY as f32;
        assert!((extent(&a) - 50.0 / 120.0 * rows).abs() < 0.002, "{}", extent(&a));
        t.frame_styled(0, now, pose, None, Vec4::ONE, 0.8, 1.0, &mut b);
        assert!((extent(&b) - 98.0 / 120.0 * rows).abs() < 0.002, "{}", extent(&b));
        // the rows' uv y still runs to about 1 at the tail
        assert!((b.last().unwrap().uv.y - 1.0).abs() < 0.05);
        // a quarter of the blade from the tip: the tip side (uv x 0) stays, the rows span 0.25 m
        t.frame_styled(0, now, pose, None, Vec4::ONE, TRAIL_DURATION, 0.25, &mut b);
        for (ra, rb) in a.chunks(3).zip(b.chunks(3)) {
            assert!((ra[0].position - rb[0].position).length() < 1e-6);
            assert!(((rb[0].position - rb[2].position).length() - 0.25).abs() < 1e-4);
        }
    }

    #[test]
    fn followed_trail_params() {
        let t = sweep();
        let now = 1.5;
        let pose = crate::replay::Pose { position: Vec3::new(now, 1.0, 0.0), rotation: glam::Quat::IDENTITY };
        let (mut a, mut b) = (Vec::new(), Vec::new());
        // the saber's own trail's parameters (120 Hz, 45 rows, 0.03 s white, the whole blade) give its rows exactly
        let own = TrailParams { duration: TRAIL_DURATION, sampling_frequency: SAMPLING_FREQUENCY, granularity: GRANULARITY, white_section: WHITE_SECTION_MAX_DURATION, bottom: Vec3::ZERO, top: Vec3::Z };
        assert!(t.frame(0, now, pose, None, Vec4::ONE, &mut a));
        assert!(t.frame_params(0, now, pose, None, Vec4::ONE, &own, &mut b));
        assert_eq!(a, b);
        // Vivify's defaults: 60 rows over 50 Hz snapshots; offsets along the blade (0.1 .. 1.1)
        let p = TrailParams { duration: 0.2, sampling_frequency: 100.0, granularity: 60, white_section: 0.1, bottom: Vec3::new(0.0, 0.0, 0.1), top: Vec3::new(0.0, 0.0, 1.1) };
        assert!(t.frame_params(0, now, pose, None, Vec4::ONE, &p, &mut b));
        assert_eq!(b.len(), 180);
        // the head row spans z 0.1 .. 1.1 (tip side first)
        assert!((b[0].position.z - 1.1).abs() < 1e-5 && (b[2].position.z - 0.1).abs() < 1e-5, "{:?} {:?}", b[0].position, b[2].position);
        assert_eq!(trail_indices_for(60).len(), 59 * 12);
        // no duration: nothing drawn
        assert!(!t.frame_params(0, now, pose, None, Vec4::ONE, &TrailParams { duration: 0.0, ..p }, &mut b));
        // points off the blade follow the saber's rotation: local +y is world +y here
        let side = TrailParams { bottom: Vec3::new(0.0, 0.2, 0.5), top: Vec3::new(0.0, 0.2, 1.0), ..p };
        assert!(t.frame_params(0, now, pose, None, Vec4::ONE, &side, &mut b));
        assert!((b[0].position - Vec3::new(now, 1.2, 1.0)).length() < 1e-5 && (b[2].position - Vec3::new(now, 1.2, 0.5)).length() < 1e-5, "{:?} {:?}", b[0].position, b[2].position);
    }

    #[test]
    fn counted_trail_spans_its_frames() {
        let t = sweep();
        // the frame at 1.5 s is frame 135; 16 snapshots: the head twice, then frames 134 .. 121
        let now = 135.0 / 90.0;
        let pose = crate::replay::Pose { position: Vec3::new(now, 1.0, 0.0), rotation: glam::Quat::IDENTITY };
        let p = FrameTrailParams { length: 16, granularity: 70, white_step: 0.0, bottom: Vec3::ZERO, top: Vec3::Z };
        let mut v = Vec::new();
        assert!(t.frame_counted(0, now, pose, None, Vec4::new(0.5, 0.25, 1.0, 1.0), &p, &mut v));
        assert_eq!(v.len(), 210);
        // the head row: PointEnd side (uv x 0) at the tip, the center, PointStart side (uv x 1) at the base
        assert!((v[0].position - Vec3::new(now, 1.0, 1.0)).length() < 1e-5 && (v[2].position - Vec3::new(now, 1.0, 0.0)).length() < 1e-5);
        assert_eq!((v[0].uv, v[3].uv.y), (Vec2::new(0.0, 0.0), 1.0 / 70.0));
        // the last control point (frame 121) only shapes the spline: the segments end at frame 122, 13 frames behind
        // the head, and the rows a row short of that
        let tail = v[v.len() - 2].position.x;
        let span = 13.0 / 90.0;
        assert!((now - tail - span * 69.0 / 70.0).abs() < 2e-3, "{}", now - tail);
        assert!(v.iter().all(|x| x.color == Vec4::new(0.5, 0.25, 1.0, 1.0)));
        // the white step lerps the head rows from white
        let white = FrameTrailParams { white_step: 0.02, ..p };
        assert!(t.frame_counted(0, now, pose, None, Vec4::new(0.5, 0.25, 1.0, 1.0), &white, &mut v));
        assert_eq!(v[0].color, Vec4::ONE);
        assert!(v[3].color.x > 0.5 && v[3].color.x < 1.0 && v[6].color == Vec4::new(0.5, 0.25, 1.0, 1.0));
        // shortly after the first frame the snapshots behind it are the data at Init
        let early = crate::replay::Pose { position: Vec3::new(2.0 / 90.0, 1.0, 0.0), rotation: glam::Quat::IDENTITY };
        assert!(t.frame_counted(0, 2.0 / 90.0, early, None, Vec4::ONE, &p, &mut v));
        assert!(v.iter().all(|x| x.position.x >= -1e-6 && x.position.x <= 2.0 / 90.0 + 1e-6));
        // a single snapshot: nothing
        assert!(!t.frame_counted(0, now, pose, None, Vec4::ONE, &FrameTrailParams { length: 1, ..p }, &mut v));
    }

    #[test]
    fn spline_passes_through_its_points() {
        let (a, b, c, d) = (Vec3::ZERO, Vec3::X, Vec3::new(2.0, 1.0, 0.0), Vec3::new(3.0, 1.0, 0.0));
        assert!((spline(a, b, c, d, 0.0) - b).length() < 1e-6);
        assert!((spline(a, b, c, d, 1.0) - c).length() < 1e-6);
    }
}
