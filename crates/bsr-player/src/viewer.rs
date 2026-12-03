//! The viewer's settings the player applies (the web player's): the color override, the trail styles, and the debug
//! views drawn into the engine's overlay (hitboxes, axis gizmos, headset, gaze marker). None of it reaches the game
//! logic, and the defaults draw nothing extra.

use bsr_engine::objects::colors::ObjectColors;
use bsr_engine::overlay::{LineVertex, Overlay};
use bsr_format::bsor::EyeTracking;
use bsr_game::lights::scheme::SchemeOverride;
use bsr_game::replay::{ReplayTrack, Tracked};
use bsr_game::{FrameState, GameplayType, Level};
use glam::{Mat4, Quat, Vec3};
use serde_json::Value;

/// The viewer's colors: each one set replaces the map's / environment's (Chroma's per-object and per-event colors still
/// win, as over any scheme).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ViewerColors {
    /// The notes, arcs, chains and sabers of each color type (over the environment, beatmap and SongCore colors).
    pub saber_a: Option<[f32; 4]>,
    pub saber_b: Option<[f32; 4]>,
    pub obstacle: Option<[f32; 4]>,
    /// A Chroma bomb color still wins.
    pub bomb: Option<[f32; 3]>,
    pub lights: SchemeOverride,
}

/// A CSS hex color (`#rrggbb`) as a C# Color in gamma space, opaque.
fn hex(v: &Value) -> Option<[f32; 4]> {
    let s = v.as_str()?.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let c = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok().map(|x| x as f32 / 255.0);
    Some([c(0)?, c(2)?, c(4)?, 1.0])
}

impl ViewerColors {
    /// From the page's JSON {saberA, saberB, light0, light1, light0Boost, light1Boost, back0, back1, back0Boost,
    /// back1Boost, lightW, lightWBoost, walls, bombs}: `#rrggbb` or null (the map's; a missing boost: the slot's color).
    pub fn parse(json: &str) -> Result<ViewerColors, String> {
        let v: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
        Ok(ViewerColors {
            saber_a: hex(&v["saberA"]),
            saber_b: hex(&v["saberB"]),
            obstacle: hex(&v["walls"]),
            bomb: hex(&v["bombs"]).map(|c| [c[0], c[1], c[2]]),
            lights: SchemeOverride {
                lights: [hex(&v["light0"]), hex(&v["light1"])],
                back: [hex(&v["back0"]), hex(&v["back1"])],
                lights_boost: [hex(&v["light0Boost"]), hex(&v["light1Boost"])],
                back_boost: [hex(&v["back0Boost"]), hex(&v["back1Boost"])],
                white: hex(&v["lightW"]),
                white_boost: hex(&v["lightWBoost"]),
            },
        })
    }

    pub fn objects(&self, mut c: ObjectColors) -> ObjectColors {
        c.saber_a = self.saber_a.unwrap_or(c.saber_a);
        c.saber_b = self.saber_b.unwrap_or(c.saber_b);
        c.obstacle = self.obstacle.unwrap_or(c.obstacle);
        c
    }

    /// The light show's override (None when the viewer replaces no light color).
    pub fn scheme(&self) -> Option<SchemeOverride> {
        (!self.lights.is_empty()).then_some(self.lights)
    }
}

/// trailType's overlay styles (1 dim, 2 time dependence, 3 slim; 0 none of them) with trailLength (frames at 60 FPS) and
/// the time-dependence colors (gamma rgb). `cover`: the part of the blade a style spans from the tip; `tip`: a thin
/// ribbon along the tip's path, also with the game's trail or none (then the strips are built for it alone).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TrailStyle {
    pub kind: u32,
    pub length: f32,
    pub good: [f32; 3],
    pub bad: [f32; 3],
    pub cover: f32,
    pub tip: bool,
}

/// The styled trail's mesh: 120 rows of 2 quads.
const TRAIL_ROWS: usize = 120;
const TRAIL_COLUMNS: usize = 2;

#[derive(Clone, Copy)]
struct TrailNode {
    position: Vec3,
    forward: Vec3,
    td: f32,
}

impl TrailNode {
    fn add(self, o: TrailNode) -> TrailNode {
        TrailNode { position: self.position + o.position, forward: self.forward + o.forward, td: self.td + o.td }
    }
    fn sub(self, o: TrailNode) -> TrailNode {
        TrailNode { position: self.position - o.position, forward: self.forward - o.forward, td: self.td - o.td }
    }
    fn mul(self, k: f32) -> TrailNode {
        TrailNode { position: self.position * k, forward: self.forward * k, td: self.td * k }
    }
}

/// The web player's styled trail of saber `which` at song time `now`, seek-pure: the replay's frames as the ticks (a
/// node per tick whose tip moved over 1e-4 m, L1; node = hilt, tip - hilt, |cut plane normal.z| of (previous tip, tip,
/// hilt)), the current drawn pose as the last tick; the curved segments (quadratic, between the midpoints of the last
/// three nodes, timed by the middle node) younger than the trail's length (in song time: the length divided by the song
/// speed), the linear segment from the last two nodes' midpoint; 121 rows (the linear part weighted 0.5 against one per
/// curved segment), every vertex of a row at its node (the shader spreads them along the blade by uv.x). Empty before
/// three nodes.
pub fn styled_trail(out: &mut Vec<bsr_engine::overlay::TrailVertex>, level: &Level, which: Tracked, now: f32, current: bsr_game::replay::Pose, player: Option<Mat4>, length_frames: f32) {
    let duration = (length_frames / 60.0).clamp(1.0 / 60.0, 200.0 / 60.0);
    let track = &level.replay;
    let view = &level.view;
    let world = |p: bsr_game::replay::Pose| {
        let (h, t) = (p.position, p.position + p.rotation * Vec3::Z);
        match player {
            Some(m) => (m.transform_point3(h), m.transform_point3(t)),
            None => (h, t),
        }
    };
    // the ticks: frames from a little before the window (the oldest kept segment's handles) to now
    let first = track.lower_bound(now - duration - 0.05);
    let last = track.lower_bound(now);
    let mut ticks: Vec<(f32, Vec3, Vec3)> = Vec::with_capacity(last.saturating_sub(first) + 1);
    for k in first..last {
        let t = track.times[k];
        if let Some(p) = view.saber_pose(track, t, which) {
            let (h, tip) = world(p);
            ticks.push((t, h, tip));
        }
    }
    let (h, tip) = world(current);
    ticks.push((now, h, tip));
    let mut nodes: Vec<(f32, TrailNode)> = Vec::with_capacity(ticks.len());
    // the tick before the window: the first node's previous tip
    let mut prev_tip: Option<Vec3> = first.checked_sub(1).and_then(|k| view.saber_pose(track, track.times[k], which)).map(|p| world(p).1);
    for (t, hilt, tip) in ticks {
        let base = prev_tip.unwrap_or(Vec3::ZERO);
        let moved = (base - tip).abs();
        if moved.x + moved.y + moved.z < 0.0001 {
            continue;
        }
        // the plane of (previous tip, tip, hilt) as three.js makes it: (hilt - tip) x (previous tip - tip)
        let normal = (hilt - tip).cross(base - tip).normalize_or_zero();
        prev_tip = Some(tip);
        nodes.push((t, TrailNode { position: hilt, forward: tip - hilt, td: normal.z.abs() }));
    }
    if nodes.len() < 3 {
        return;
    }
    let half = |a: TrailNode, b: TrailNode| a.add(b).mul(0.5);
    // curved segments of the last three handles at each node, timed by the middle handle
    let mut curved: Vec<(TrailNode, TrailNode, TrailNode, TrailNode)> = Vec::new();
    for w in nodes.windows(3) {
        let (a, b, c) = (w[0].1, w[1].1, w[2].1);
        if w[1].0 < now - duration {
            continue;
        }
        let p00 = half(a, b);
        let p01 = b;
        let p02 = half(b, c);
        curved.push((p00, p01, p01.sub(p00), p02.sub(p01)));
    }
    if curved.is_empty() {
        return;
    }
    let (la, lb) = (nodes[nodes.len() - 2].1, nodes[nodes.len() - 1].1);
    let linear_from = half(la, lb);
    let linear_amp = lb.sub(linear_from);
    let normalized = |mut n: TrailNode| {
        n.forward = n.forward.normalize_or_zero();
        n
    };
    let linear_share = 0.5 / (0.5 + curved.len() as f32);
    let splines_share = curved.len() as f32 / (0.5 + curved.len() as f32);
    let mut rows = Vec::with_capacity(TRAIL_ROWS + 1);
    for i in 0..=TRAIL_ROWS {
        let t = i as f32 / TRAIL_ROWS as f32;
        if t <= linear_share {
            let local = 1.0 - t / linear_share;
            rows.push(normalized(linear_from.add(linear_amp.mul(local))));
        } else {
            let local = 1.0 - (t - linear_share) / splines_share;
            let per = 1.0 / curved.len() as f32;
            let k = ((local / per).floor().max(0.0) as usize).min(curved.len() - 1);
            let st = (local - per * k as f32) / per;
            let (p00, p01, v00, v01) = curved[k];
            let p10 = p00.add(v00.mul(st));
            let p11 = p01.add(v01.mul(st));
            rows.push(normalized(p10.add(p11.sub(p10).mul(st))));
        }
    }
    let vertex = |n: TrailNode, u: f32, v: f32| bsr_engine::overlay::TrailVertex { position: n.position.to_array(), data: [n.forward.x, n.forward.y, n.forward.z, n.td], uv: [u, v] };
    for r in 0..TRAIL_ROWS {
        let (cur, next) = (rows[r], rows[r + 1]);
        let v = 1.0 - r as f32 / TRAIL_ROWS as f32;
        let nv = v - 1.0 / TRAIL_ROWS as f32;
        for c in 0..TRAIL_COLUMNS {
            let h = c as f32 / TRAIL_COLUMNS as f32;
            let nh = h + 1.0 / TRAIL_COLUMNS as f32;
            out.extend_from_slice(&[vertex(cur, nh, v), vertex(next, h, nv), vertex(cur, h, v), vertex(cur, nh, v), vertex(next, nh, nv), vertex(next, h, nv)]);
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DebugViews {
    /// The notes' cut boxes (red: the big one, magenta: the small one), bombs' spheres, the sabers' swept blades.
    pub hitboxes: bool,
    /// The sabers' and the head's local axes.
    pub axes: bool,
    /// The headset model's opacity (not drawn from the head cameras); 0 = off.
    pub headset: f32,
    /// The gaze beam and ring (with the replay's EyeTracking data); the smoothing window (s).
    pub gaze: bool,
    pub gaze_smoothing: f32,
}

impl DebugViews {
    /// Whether the overlay draws anything (the headset is one of the objects: [`headset_pose`]).
    pub fn any(&self) -> bool {
        self.hitboxes || self.axes || self.gaze
    }
}

/// The headset this frame: the head pose (under the player transform) and the opacity; None when off or the camera is
/// the head.
pub fn headset_pose(views: &DebugViews, frame: &FrameState, head_camera: bool) -> Option<(Mat4, f32)> {
    (views.headset > 0.0 && !head_camera).then(|| {
        let player = frame.player.unwrap_or(Mat4::IDENTITY);
        (player * Mat4::from_rotation_translation(frame.head.rotation, frame.head.position), views.headset.min(1.0))
    })
}

/// The headset model (an OBJ in three.js space: its z negated here): its triangles' local positions and face normals
/// (the file has none).
pub struct HeadsetMesh {
    tris: Vec<[Vec3; 4]>,
}

impl HeadsetMesh {
    pub fn parse(obj: &str) -> HeadsetMesh {
        let mut v: Vec<Vec3> = Vec::new();
        let mut tris = Vec::new();
        for line in obj.lines() {
            let mut it = line.split_whitespace();
            match it.next() {
                Some("v") => {
                    let c: Vec<f32> = it.take(3).filter_map(|x| x.parse().ok()).collect();
                    if c.len() == 3 {
                        v.push(Vec3::new(c[0], c[1], -c[2]));
                    }
                }
                Some("f") => {
                    let idx: Vec<usize> = it.filter_map(|x| x.split('/').next()?.parse::<i64>().ok()).map(|i| if i < 0 { (v.len() as i64 + i) as usize } else { (i - 1) as usize }).collect();
                    for k in 1..idx.len().saturating_sub(1) {
                        let (Some(&a), Some(&b), Some(&c)) = (v.get(idx[0]), v.get(idx[k]), v.get(idx[k + 1])) else { continue };
                        let n = (b - a).cross(c - a).normalize_or_zero();
                        tris.push([a, b, c, n]);
                    }
                }
                _ => {}
            }
        }
        HeadsetMesh { tris }
    }

    /// The triangles' vertices: position xyz 1, face normal xyz 0.
    pub fn vertices(&self) -> Vec<[f32; 8]> {
        self.tris.iter().flat_map(|t| t[..3].iter().map(move |p| [p.x, p.y, p.z, 1.0, t[3].x, t[3].y, t[3].z, 0.0])).collect()
    }
}

/// The overlay's per-frame debug lines and triangles. `hidden`: the viewer's hidden object kinds (their hitboxes and axes
/// are left out too).
#[allow(clippy::too_many_arguments)]
pub fn debug_overlay(overlay: &mut Overlay, views: &DebugViews, frame: &FrameState, level: &Level, gaze: Option<&EyeTracking>, modifiers: &str, old_dots: bool, hidden: u32) {
    use bsr_engine::objects::hidden as kinds;
    overlay.lines.clear();
    overlay.tris.clear();
    if !views.any() {
        return;
    }
    let player = frame.player.unwrap_or(Mat4::IDENTITY);
    if views.hitboxes {
        hitboxes(&mut overlay.lines, frame, level, player, modifiers, old_dots, hidden);
    }
    if views.axes {
        // the sabers' x (red) and y (green), the head's x, y and z (blue)
        for pose in [frame.left_saber, frame.right_saber].into_iter().filter(|_| hidden & kinds::SABERS == 0) {
            axes(&mut overlay.lines, player, pose.position, pose.rotation, &[(Vec3::X, [1.0, 0.0, 0.0]), (Vec3::Y, [0.0, 1.0, 0.0])]);
        }
        let h = frame.head;
        if hidden & kinds::HEADSET == 0 {
            axes(&mut overlay.lines, player, h.position, h.rotation, &[(Vec3::X, [1.0, 0.0, 0.0]), (Vec3::Y, [0.0, 1.0, 0.0]), (Vec3::Z, [0.0, 0.0, 1.0])]);
        }
    }
    if let (true, Some(g)) = (views.gaze, gaze) {
        gaze_marker(&mut overlay.lines, g, &level.replay, frame.song_time, views.gaze_smoothing, player);
    }
}

fn line(out: &mut Vec<LineVertex>, a: Vec3, b: Vec3, color: [f32; 4]) {
    out.push(LineVertex { position: a.to_array(), color });
    out.push(LineVertex { position: b.to_array(), color });
}

/// A box's edges and one diagonal per face (as three.js wires a box) in `m`'s space.
fn wire_box(out: &mut Vec<LineVertex>, m: Mat4, center: Vec3, size: Vec3, color: [f32; 4]) {
    let h = size * 0.5;
    let c = |x: f32, y: f32, z: f32| m.transform_point3(center + Vec3::new(x * h.x, y * h.y, z * h.z));
    let p = [c(-1., -1., -1.), c(1., -1., -1.), c(1., 1., -1.), c(-1., 1., -1.), c(-1., -1., 1.), c(1., -1., 1.), c(1., 1., 1.), c(-1., 1., 1.)];
    for (a, b) in [(0, 1), (1, 2), (2, 3), (3, 0), (4, 5), (5, 6), (6, 7), (7, 4), (0, 4), (1, 5), (2, 6), (3, 7), (0, 2), (4, 6), (0, 5), (3, 6), (0, 7), (1, 6)] {
        line(out, p[a], p[b], color);
    }
}

/// The web player's hitboxes: the big box (0.8 x h x 1.0, h = 0.5, 0.8 for dots unless old dots, 0.2 for chain links;
/// 0.25 · scale toward the player unless Pro Mode), the small one (0.4³, chain links 0.35 x 0.1 x 0.35), Pro Mode's 0.5³
/// boxes, the bombs' 0.18 m spheres, in the note's transform (its scale is Small Cubes'); the blade's swept quad between
/// the replay frame before and the frame (the smoothing does not move it).
fn hitboxes(out: &mut Vec<LineVertex>, frame: &FrameState, level: &Level, player: Mat4, modifiers: &str, old_dots: bool, hidden: u32) {
    use bsr_engine::objects::hidden as kinds;
    let pro = modifiers.split(',').any(|m| m.trim() == "PM");
    const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
    const MAGENTA: [f32; 4] = [1.0, 0.0, 1.0, 1.0];
    for n in &frame.notes {
        if !n.visible || hidden & kinds::note_bit(n.gameplay) != 0 {
            continue;
        }
        let m = n.world;
        if n.gameplay == GameplayType::Bomb {
            let r = 0.18;
            let ring = |out: &mut Vec<LineVertex>, f: &dyn Fn(f32) -> Vec3| {
                for k in 0..16 {
                    let a = k as f32 / 16.0 * std::f32::consts::TAU;
                    let b = (k + 1) as f32 / 16.0 * std::f32::consts::TAU;
                    line(out, m.transform_point3(f(a)), m.transform_point3(f(b)), RED);
                }
            };
            for j in 1..8 {
                let phi = j as f32 / 8.0 * std::f32::consts::PI;
                ring(out, &|a| Vec3::new(r * phi.sin() * a.cos(), r * phi.cos(), r * phi.sin() * a.sin()));
            }
            for k in 0..8 {
                let a = k as f32 / 16.0 * std::f32::consts::TAU;
                ring(out, &|b| Vec3::new(r * b.sin() * a.cos(), r * b.cos(), r * b.sin() * a.sin()));
            }
            continue;
        }
        let chain = n.gameplay == GameplayType::BurstSliderElement;
        let dot = n.cut_direction == 8;
        let (big, small) = if pro && !chain {
            (Vec3::splat(0.5), Vec3::splat(0.5))
        } else {
            let h = if chain {
                0.2
            } else if dot && !old_dots {
                0.8
            } else {
                0.5
            };
            (Vec3::new(0.8, h, 1.0), if chain { Vec3::new(0.35, 0.1, 0.35) } else { Vec3::splat(0.4) })
        };
        // the box centre 0.25 toward the player: the note's local -z (Unity; three.js +z)
        let offset = if pro { Vec3::ZERO } else { Vec3::new(0.0, 0.0, -0.25) };
        wire_box(out, m, offset, big, RED);
        wire_box(out, m, Vec3::ZERO, small, MAGENTA);
    }
    let track = &level.replay;
    let k = track.frame_index(frame.song_time);
    if k >= 1 && k < track.times.len() && hidden & kinds::SABERS == 0 {
        for which in [Tracked::Left, Tracked::Right] {
            let (Some(a), Some(b)) = (track.pose_at(track.times[k - 1], which), track.pose_at(track.times[k], which)) else { continue };
            let blade = |p: bsr_game::replay::Pose| (player.transform_point3(p.position), player.transform_point3(p.position + p.rotation * Vec3::Z));
            let (a0, a1) = blade(a);
            let (b0, b1) = blade(b);
            line(out, b0, b1, MAGENTA);
            line(out, a1, b1, MAGENTA);
            line(out, a0, b0, MAGENTA);
            line(out, a0, a1, MAGENTA);
        }
    }
}

/// An axis gizmo: each axis 0.2 m from the origin with a 0.03 m cone tip of radius 0.01, as lines.
fn axes(out: &mut Vec<LineVertex>, player: Mat4, position: Vec3, rotation: Quat, list: &[(Vec3, [f32; 3])]) {
    let m = player * Mat4::from_rotation_translation(rotation, position);
    for &(axis, c) in list {
        let color = [c[0], c[1], c[2], 1.0];
        let tip = axis * 0.23;
        line(out, m.transform_point3(Vec3::ZERO), m.transform_point3(axis * 0.2), color);
        let (u, v) = axis.any_orthonormal_pair();
        for k in 0..8 {
            let a = k as f32 / 8.0 * std::f32::consts::TAU;
            let rim = axis * 0.2 + (u * a.cos() + v * a.sin()) * 0.01;
            line(out, m.transform_point3(rim), m.transform_point3(tip), color);
        }
    }
}

/// The web player's gaze marker: each sample's head-space direction (0.06 s latency) interpolated where neighbouring
/// samples are under 0.1 s apart, rotated by the replay head at the same time, averaged over the smoothing taps; blinks
/// (the eyelids' closed amount past 0.6 .. 0.95) dim it; drawn from the head: a 6 m beam from 0.08 m (#ffd966,
/// intensity (1 - d)²) and a ring of radius 0.04-0.055 at 3 m, as lines.
fn gaze_marker(out: &mut Vec<LineVertex>, g: &EyeTracking, track: &ReplayTrack, t: f32, smoothing: f32, player: Mat4) {
    const LATENCY: f32 = 0.06;
    const COLOR: [f32; 3] = [1.0, 0.851, 0.4];
    let sample = |time: f32| -> Option<Vec3> {
        let s = &g.gaze;
        let i = s.partition_point(|x| x.time - LATENCY <= time);
        if i == 0 || i >= s.len() {
            return None;
        }
        let (a, b) = (&s[i - 1], &s[i]);
        if b.time - a.time > 0.1 {
            return None;
        }
        let k = (time - (a.time - LATENCY)) / (b.time - a.time).max(1e-6);
        let va = Vec3::new(a.direction.x, a.direction.y, a.direction.z);
        let vb = Vec3::new(b.direction.x, b.direction.y, b.direction.z);
        Some(va.lerp(vb, k).normalize_or_zero())
    };
    let blink = |time: f32| -> f32 {
        let s = &g.eyelids;
        let i = s.partition_point(|x| x.time - LATENCY <= time);
        if i == 0 || i >= s.len() {
            return 0.0;
        }
        let (a, b) = (&s[i - 1], &s[i]);
        if b.time - a.time > 0.25 {
            return 0.0;
        }
        let k = (time - (a.time - LATENCY)) / (b.time - a.time).max(1e-6);
        let closed = (a.left + (b.left - a.left) * k).min(a.right + (b.right - a.right) * k);
        ((closed - 0.6) / (0.95 - 0.6)).clamp(0.0, 1.0)
    };
    if sample(t).is_none() {
        return;
    }
    let kernel = bsr_game::view::SmoothingKernel::new(smoothing);
    let mut world = Vec3::ZERO;
    let (mut closed, mut weights) = (0.0f64, 0.0f64);
    for &(offset, w) in &kernel.taps {
        let tap = (t as f64 + offset) as f32;
        let (Some(local), Some(head)) = (sample(tap), track.pose_at(tap, Tracked::Head)) else { continue };
        world += head.rotation * local * w as f32;
        closed += blink(tap) as f64 * w;
        weights += w;
    }
    if !(weights > 0.0) || world.length_squared() < 1e-8 {
        return;
    }
    let open = (1.0 - closed / weights) as f32;
    if open <= 0.02 {
        return;
    }
    let Some(head) = track.pose_at(t, Tracked::Head) else { return };
    let origin = player.transform_point3(head.position);
    let dir = player.transform_vector3(world.normalize()).normalize_or_zero();
    // the beam in 16 pieces, fading as (1 - d)²
    for k in 0..16 {
        let (d0, d1) = (k as f32 / 16.0, (k + 1) as f32 / 16.0);
        let i = (1.0 - d0).powi(2) * open;
        line(out, origin + dir * (0.08 + 6.0 * d0), origin + dir * (0.08 + 6.0 * d1), [COLOR[0], COLOR[1], COLOR[2], i]);
    }
    let (u, v) = dir.any_orthonormal_pair();
    let centre = origin + dir * 3.0;
    for r in [0.04, 0.055] {
        for k in 0..32 {
            let a = k as f32 / 32.0 * std::f32::consts::TAU;
            let b = (k + 1) as f32 / 32.0 * std::f32::consts::TAU;
            line(out, centre + (u * a.cos() + v * a.sin()) * r, centre + (u * b.cos() + v * b.sin()) * r, [COLOR[0], COLOR[1], COLOR[2], open]);
        }
    }
}
