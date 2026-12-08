use super::NOTE_HALF_SIZE;
use crate::level::mapping_extensions::{self as mx, Me};
use crate::level::movement::{highest_jump_y, line_x};
use crate::level::ArcDef;
use crate::unity_math::{angle3, normalized, wrap360};
use glam::{Quat, Vec3};

/// SliderMeshController._controlPointDistancePerSqrtNotesDistance.
pub(super) const CONTROL_POINT_DISTANCE: f32 = 2.5;

/// SliderMeshController._middleAnchorPointOffsetAmount.
pub(super) const MID_ANCHOR_OFFSET: f32 = 2.5;

pub(super) const MID_CONTROL_Z_MODIFIER: f32 = 0.15;

pub(super) const MID_CONTROL_Y_MODIFIER: f32 = 0.25;

pub(super) const MID_CONTROL_X_MODIFIER: f32 = 0.25;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArcPath {
    pub segments: Vec<[Vec3; 4]>,
    pub z_distance: f32,
    pub vertex_segments: u32,
    pub head_fade_length: f32,
    pub tail_fade_length: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ArcPoint {
    /// Arc-local, z kept (the game mesh stores 0 and `z_normalized` in uv).
    pub position: Vec3,
    pub tangent: Vec3,
    pub normal: Vec3,
    pub binormal: Vec3,
    pub path_t: f32,
    pub z_normalized: f32,
}

#[derive(Clone, Debug, Default)]
pub struct ArcMesh {
    pub points: Vec<ArcPoint>,
    pub length: f32,
    pub z_distance: f32,
}

/// A stand-in for the MistNoise streak's `_random.GetRange(0, 1)`, hashed so a seek keeps it.
pub(crate) fn arc_random(a: &ArcDef) -> f32 {
    let x = ((a.time as f64) * 12.9898
        + (a.tail_time as f64) * 4.1414
        + a.head_line_index as f64 * 78.233
        + a.head_line_layer as f64 * 39.425)
        .sin()
        * 43758.5453;
    (x - x.floor()) as f32
}

pub(super) fn plane_angle(dir: i32, me: Me) -> f32 {
    wrap360(mx::rotation_angle(me, dir))
}

/// CutDirectionToControlPointPosition: zero for Any / None
pub(super) fn control_point(dir: i32, angle_offset: f32, me: Me) -> Vec3 {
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
pub(crate) fn build_arc_path(a: &ArcDef, njs: f32, me: Me) -> ArcPath {
    // the ends at the jump apex (Noodle: the custom coordinates and its linear fit)
    let end = |line: i32, layer: i32| {
        if me.active {
            (
                mx::line_x(me, line),
                mx::highest_jump_y(me, layer, a.jump_offset_y),
            )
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

    let head_angle =
        (mx::rotation_angle(me, a.head_cut_direction) + a.head_angle_offset).to_radians();
    let tail_angle =
        (mx::rotation_angle(me, a.tail_cut_direction) + a.tail_angle_offset).to_radians();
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
    let head = Vec3::new(
        head_x + head_offset.x,
        head_y + head_offset.y,
        NOTE_HALF_SIZE,
    );
    let tail = Vec3::new(
        tail_x + tail_offset.x,
        tail_y + tail_offset.y,
        z_distance + NOTE_HALF_SIZE,
    );
    let mut mid = (head + tail) * 0.5;

    let delta =
        (plane_angle(a.head_cut_direction, me) - plane_angle(a.tail_cut_direction, me)).abs();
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
        let rot = glam::Vec2::new(
            head_dir.x * c - head_dir.y * s,
            head_dir.x * s + head_dir.y * c,
        );
        mid += Vec3::new(rot.x * MID_ANCHOR_OFFSET, rot.y * MID_ANCHOR_OFFSET, 0.0);
    }

    let c1 = head
        + control_point(a.head_cut_direction, a.head_angle_offset, me)
            * (CONTROL_POINT_DISTANCE * a.head_control_point_length_multiplier);
    let c2 = tail
        + control_point(a.tail_cut_direction, a.tail_angle_offset, me)
            * (-CONTROL_POINT_DISTANCE * a.tail_control_point_length_multiplier);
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

pub(super) fn bezier(s: &[Vec3; 4], t: f32) -> Vec3 {
    let u = 1.0 - t;
    s[0] * (u * u * u) + s[1] * (3.0 * u * u * t) + s[2] * (3.0 * u * t * t) + s[3] * (t * t * t)
}

pub(super) fn bezier_derivative(s: &[Vec3; 4], t: f32) -> Vec3 {
    let u = 1.0 - t;
    (s[1] - s[0]) * (3.0 * u * u) + (s[2] - s[1]) * (6.0 * u * t) + (s[3] - s[2]) * (3.0 * t * t)
}

/// BezierPath's segment length estimate: chord + half the control net.
pub(super) fn estimate_length(s: &[Vec3; 4]) -> f32 {
    let chord = s[0].distance(s[3]);
    let net = s[0].distance(s[1]) + s[1].distance(s[2]) + s[2].distance(s[3]);
    chord + net / 2.0
}

/// VertexPath: evenly spaced vertices with rotation-minimizing-frame normals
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
    out.points.push(ArcPoint {
        position: segments[0][0],
        tangent: t0,
        normal: normalized(back.cross(t0)),
        ..Default::default()
    });
    let mut cumulative: Vec<f32> = Vec::with_capacity(count);
    cumulative.push(0.0);
    let mut path_length = 0.0f32;

    let mut add =
        |seg: &[Vec3; 4], t: f32, points: &mut Vec<ArcPoint>, cumulative: &mut Vec<f32>| {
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
                // Unity's `normal == Vector3.zero`
                normal = Vec3::Y;
            }
            path_length += sqr.sqrt();
            points.push(ArcPoint {
                position: pos,
                tangent,
                normal,
                ..Default::default()
            });
            cumulative.push(path_length);
        };

    let mut remaining = 0.0f32;
    for seg in segments {
        let seg_len = estimate_length(seg);
        remaining += seg_len;
        while remaining > per_vertex && out.points.len() < count {
            remaining -= per_vertex;
            add(
                seg,
                1.0 - remaining / seg_len,
                &mut out.points,
                &mut cumulative,
            );
        }
    }
    if out.points.len() == count - 1 {
        add(
            segments.last().unwrap(),
            1.0,
            &mut out.points,
            &mut cumulative,
        );
    }
    // float drift (the game logs an error here): pad with the last vertex
    while out.points.len() < count {
        let last = *out.points.last().unwrap();
        out.points.push(last);
        cumulative.push(*cumulative.last().unwrap());
    }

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
            let f = if count == 1 {
                1.0
            } else {
                j as f32 / (count - 1) as f32
            };
            p.normal = Quat::from_axis_angle(p.tangent.normalize(), angle * f) * p.normal;
        }
    }

    let zd = path.z_distance.max(1e-4);
    for (i, p) in out.points.iter_mut().enumerate() {
        p.binormal = p.normal.cross(p.tangent);
        p.path_t = if path_length > 0.0 {
            cumulative[i] / path_length
        } else {
            0.0
        };
        p.z_normalized = p.position.z / zd;
    }
    out.length = path_length;
}
