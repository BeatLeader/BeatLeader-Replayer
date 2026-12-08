use super::DebugViews;
use bsr_engine::overlay::{LineVertex, Overlay};
use bsr_format::bsor::EyeTracking;
use bsr_game::replay::{ReplayTrack, Tracked};
use bsr_game::{FrameState, GameplayType, Level};
use glam::{Mat4, Quat, Vec3};

pub fn headset_pose(
    views: &DebugViews,
    frame: &FrameState,
    head_camera: bool,
) -> Option<(Mat4, f32)> {
    (views.headset > 0.0 && !head_camera).then(|| {
        let player = frame.player.unwrap_or(Mat4::IDENTITY);
        (
            player * Mat4::from_rotation_translation(frame.head.rotation, frame.head.position),
            views.headset.min(1.0),
        )
    })
}

/// An OBJ in three.js space: z negated.
pub struct HeadsetMesh {
    pub(super) tris: Vec<[Vec3; 4]>,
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
                    let idx: Vec<usize> = it
                        .filter_map(|x| x.split('/').next()?.parse::<i64>().ok())
                        .map(|i| {
                            if i < 0 {
                                (v.len() as i64 + i) as usize
                            } else {
                                (i - 1) as usize
                            }
                        })
                        .collect();
                    for k in 1..idx.len().saturating_sub(1) {
                        let (Some(&a), Some(&b), Some(&c)) =
                            (v.get(idx[0]), v.get(idx[k]), v.get(idx[k + 1]))
                        else {
                            continue;
                        };
                        let n = (b - a).cross(c - a).normalize_or_zero();
                        tris.push([a, b, c, n]);
                    }
                }
                _ => {}
            }
        }
        HeadsetMesh { tris }
    }

    pub fn vertices(&self) -> Vec<[f32; 8]> {
        self.tris
            .iter()
            .flat_map(|t| {
                t[..3]
                    .iter()
                    .map(move |p| [p.x, p.y, p.z, 1.0, t[3].x, t[3].y, t[3].z, 0.0])
            })
            .collect()
    }
}

#[allow(clippy::too_many_arguments)]
pub fn debug_overlay(
    overlay: &mut Overlay,
    views: &DebugViews,
    frame: &FrameState,
    level: &Level,
    gaze: Option<&EyeTracking>,
    modifiers: &str,
    old_dots: bool,
    hidden: u32,
) {
    use bsr_engine::objects::hidden as kinds;
    overlay.lines.clear();
    overlay.tris.clear();
    if !views.any() {
        return;
    }
    let player = frame.player.unwrap_or(Mat4::IDENTITY);
    if views.hitboxes {
        hitboxes(
            &mut overlay.lines,
            frame,
            level,
            player,
            modifiers,
            old_dots,
            hidden,
        );
    }
    if views.axes {
        for pose in [frame.left_saber, frame.right_saber]
            .into_iter()
            .filter(|_| hidden & kinds::SABERS == 0)
        {
            axes(
                &mut overlay.lines,
                player,
                pose.position,
                pose.rotation,
                &[(Vec3::X, [1.0, 0.0, 0.0]), (Vec3::Y, [0.0, 1.0, 0.0])],
            );
        }
        let h = frame.head;
        if hidden & kinds::HEADSET == 0 {
            axes(
                &mut overlay.lines,
                player,
                h.position,
                h.rotation,
                &[
                    (Vec3::X, [1.0, 0.0, 0.0]),
                    (Vec3::Y, [0.0, 1.0, 0.0]),
                    (Vec3::Z, [0.0, 0.0, 1.0]),
                ],
            );
        }
    }
    if let (true, Some(g)) = (views.gaze, gaze) {
        gaze_marker(
            &mut overlay.lines,
            g,
            &level.replay,
            frame.song_time,
            views.gaze_smoothing,
            player,
        );
    }
}

pub(super) fn line(out: &mut Vec<LineVertex>, a: Vec3, b: Vec3, color: [f32; 4]) {
    out.push(LineVertex {
        position: a.to_array(),
        color,
    });
    out.push(LineVertex {
        position: b.to_array(),
        color,
    });
}

/// As three.js wires a box: the edges and one diagonal per face.
pub(super) fn wire_box(
    out: &mut Vec<LineVertex>,
    m: Mat4,
    center: Vec3,
    size: Vec3,
    color: [f32; 4],
) {
    let h = size * 0.5;
    let c =
        |x: f32, y: f32, z: f32| m.transform_point3(center + Vec3::new(x * h.x, y * h.y, z * h.z));
    let p = [
        c(-1., -1., -1.),
        c(1., -1., -1.),
        c(1., 1., -1.),
        c(-1., 1., -1.),
        c(-1., -1., 1.),
        c(1., -1., 1.),
        c(1., 1., 1.),
        c(-1., 1., 1.),
    ];
    for (a, b) in [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
        (0, 2),
        (4, 6),
        (0, 5),
        (3, 6),
        (0, 7),
        (1, 6),
    ] {
        line(out, p[a], p[b], color);
    }
}

/// The web player's hitboxes; the blade's swept quad between the replay frame before and the frame
/// (the smoothing does not move it).
pub(super) fn hitboxes(
    out: &mut Vec<LineVertex>,
    frame: &FrameState,
    level: &Level,
    player: Mat4,
    modifiers: &str,
    old_dots: bool,
    hidden: u32,
) {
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
                ring(out, &|a| {
                    Vec3::new(
                        r * phi.sin() * a.cos(),
                        r * phi.cos(),
                        r * phi.sin() * a.sin(),
                    )
                });
            }
            for k in 0..8 {
                let a = k as f32 / 16.0 * std::f32::consts::TAU;
                ring(out, &|b| {
                    Vec3::new(r * b.sin() * a.cos(), r * b.cos(), r * b.sin() * a.sin())
                });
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
            (
                Vec3::new(0.8, h, 1.0),
                if chain {
                    Vec3::new(0.35, 0.1, 0.35)
                } else {
                    Vec3::splat(0.4)
                },
            )
        };
        // the box centre 0.25 toward the player: the note's local -z (Unity; three.js +z)
        let offset = if pro {
            Vec3::ZERO
        } else {
            Vec3::new(0.0, 0.0, -0.25)
        };
        wire_box(out, m, offset, big, RED);
        wire_box(out, m, Vec3::ZERO, small, MAGENTA);
    }
    let track = &level.replay;
    let k = track.frame_index(frame.song_time);
    if k >= 1 && k < track.times.len() && hidden & kinds::SABERS == 0 {
        for which in [Tracked::Left, Tracked::Right] {
            let (Some(a), Some(b)) = (
                track.pose_at(track.times[k - 1], which),
                track.pose_at(track.times[k], which),
            ) else {
                continue;
            };
            let blade = |p: bsr_game::replay::Pose| {
                (
                    player.transform_point3(p.position),
                    player.transform_point3(p.position + p.rotation * Vec3::Z),
                )
            };
            let (a0, a1) = blade(a);
            let (b0, b1) = blade(b);
            line(out, b0, b1, MAGENTA);
            line(out, a1, b1, MAGENTA);
            line(out, a0, b0, MAGENTA);
            line(out, a0, a1, MAGENTA);
        }
    }
}

pub(super) fn axes(
    out: &mut Vec<LineVertex>,
    player: Mat4,
    position: Vec3,
    rotation: Quat,
    list: &[(Vec3, [f32; 3])],
) {
    let m = player * Mat4::from_rotation_translation(rotation, position);
    for &(axis, c) in list {
        let color = [c[0], c[1], c[2], 1.0];
        let tip = axis * 0.23;
        line(
            out,
            m.transform_point3(Vec3::ZERO),
            m.transform_point3(axis * 0.2),
            color,
        );
        let (u, v) = axis.any_orthonormal_pair();
        for k in 0..8 {
            let a = k as f32 / 8.0 * std::f32::consts::TAU;
            let rim = axis * 0.2 + (u * a.cos() + v * a.sin()) * 0.01;
            line(out, m.transform_point3(rim), m.transform_point3(tip), color);
        }
    }
}

/// The web player's gaze marker: 0.06 s latency, blinks dim it.
pub(super) fn gaze_marker(
    out: &mut Vec<LineVertex>,
    g: &EyeTracking,
    track: &ReplayTrack,
    t: f32,
    smoothing: f32,
    player: Mat4,
) {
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
    let kernel = bsr_game::replay::view::SmoothingKernel::new(smoothing);
    let mut world = Vec3::ZERO;
    let (mut closed, mut weights) = (0.0f64, 0.0f64);
    for &(offset, w) in &kernel.taps {
        let tap = (t as f64 + offset) as f32;
        let (Some(local), Some(head)) = (sample(tap), track.pose_at(tap, Tracked::Head)) else {
            continue;
        };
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
    let Some(head) = track.pose_at(t, Tracked::Head) else {
        return;
    };
    let origin = player.transform_point3(head.position);
    let dir = player
        .transform_vector3(world.normalize())
        .normalize_or_zero();
    for k in 0..16 {
        let (d0, d1) = (k as f32 / 16.0, (k + 1) as f32 / 16.0);
        let i = (1.0 - d0).powi(2) * open;
        line(
            out,
            origin + dir * (0.08 + 6.0 * d0),
            origin + dir * (0.08 + 6.0 * d1),
            [COLOR[0], COLOR[1], COLOR[2], i],
        );
    }
    let (u, v) = dir.any_orthonormal_pair();
    let centre = origin + dir * 3.0;
    for r in [0.04, 0.055] {
        for k in 0..32 {
            let a = k as f32 / 32.0 * std::f32::consts::TAU;
            let b = (k + 1) as f32 / 32.0 * std::f32::consts::TAU;
            line(
                out,
                centre + (u * a.cos() + v * a.sin()) * r,
                centre + (u * b.cos() + v * b.sin()) * r,
                [COLOR[0], COLOR[1], COLOR[2], open],
            );
        }
    }
}
