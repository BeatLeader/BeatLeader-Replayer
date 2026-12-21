//! Arcs: SliderMeshController's path and the per-frame values the arc shader reads
mod attraction;
mod path;
use attraction::attraction_point;
pub(crate) use attraction::AttractionCache;
pub use attraction::RunClock;
pub(crate) use path::{arc_random, build_arc_path};
pub use path::{build_arc_mesh, ArcMesh, ArcPath, ArcPoint};

use glam::{Quat, Vec3};

use crate::level::Level;
use crate::unity_math::{d, lerp_unclamped, st};

const NOTE_HALF_SIZE: f32 = 0.45 * 0.5;

/// SliderIntensityEffect serialized values.
const LONG_HEAD_INTENSITY: f32 = 0.5;
const SHORT_HEAD_INTENSITY: f32 = 1.0;
const TAIL_INTENSITY: f32 = 1.5;
pub(crate) const FADE_OUT_DURATION: f32 = 0.3;
pub(crate) const STAY_OFF_DURATION: f32 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArcState {
    pub arc: u32,
    pub color: bsr_format::beatmap::ColorType,
    /// SliderMovement's position and the head's lane rotation.
    pub position: Vec3,
    pub rotation: Quat,
    pub time_since_head_jump: f32,
    pub njs: f32,
    pub half_jump_duration: f32,
    pub jump_distance: f32,
    pub z_length: f32,
    pub head_jump: Vec3,
    pub tail_jump: Vec3,
    pub tail_head_jump_offset_difference: f32,
    /// SliderIntensityEffect: the game multiplies the whole colour (alpha included) by it.
    pub intensity: f32,
    pub attraction: f32,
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

pub(crate) fn evaluate_arc(
    level: &Level,
    index: u32,
    song_time: f32,
    cache: &mut AttractionCache,
    out: &mut ArcState,
) -> bool {
    let a = &level.arcs[index as usize];
    let mv = level.movement.at(song_time);
    let hjd = mv.half_jump_duration;
    // SliderMovement.ManualUpdate
    let tsh = st(d(song_time) - (d(a.time) - d(hjd)));
    let num = st(d(song_time) - (d(a.tail_time) - d(hjd)));
    let num2 = st(d(tsh) / d(mv.jump_duration));
    let num3 = st(d(num) / d(mv.jump_duration));
    if num3 > 0.75 {
        return false;
    }
    let hz = level.head_z(song_time);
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
    let length = a.tail_time - a.time;
    let height_time = if tsh < length {
        song_time
    } else {
        song_time - (tsh - length)
    };
    out.tail_head_jump_offset_difference =
        a.jump_offset_y - level.replay.jump_offset_y_at(height_time);

    // SliderIntensityEffect: head -> tail ramp; headless arcs fade in
    let slider_duration = length.max(1e-4);
    let head_intensity = if slider_duration < hjd {
        SHORT_HEAD_INTENSITY
    } else {
        LONG_HEAD_INTENSITY
    };
    let core = ((tsh - hjd) / slider_duration).clamp(0.0, 1.0);
    let core = head_intensity + (TAIL_INTENSITY - head_intensity) * core;
    let ramp = (slider_duration - FADE_OUT_DURATION - STAY_OFF_DURATION).max(0.1);
    let mut effect = 1.0;
    if !a.has_head_note {
        effect = ((song_time - a.time) / ramp).clamp(0.0, 1.0);
    } else if !level.view.options.no_arc_miss_fade {
        if let Some((t, true)) = a.head_result {
            if song_time >= t {
                let e = song_time - t;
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
    }
    out.intensity = core * effect;

    let left = a.color == bsr_format::beatmap::ColorType::A;
    match attraction_point(
        level,
        cache,
        left,
        song_time,
        a.time - level.movement.spawn_ahead_time,
    ) {
        Some(p) => {
            out.attraction = if song_time >= a.attract_from && song_time < a.tail_time {
                1.0
            } else {
                0.0
            };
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

/// `samples` + 1 world points, head to tail, as the arc shader bends it (no saber attraction).
pub fn drawn_curve(a: &ArcState, path: &ArcPath, samples: usize) -> Vec<Vec3> {
    const WIDTH: f32 = 0.15;
    // the shader's soft clamp into [lo, lo + span]
    let soft = |v: f32, lo: f32, span: f32| {
        let s = ((v - lo) * (2.0 / 3.0) / span + 1.0 / 6.0).clamp(0.0, 1.0);
        s * s * (3.0 - 2.0 * s) * span + lo
    };
    let zd = path.z_distance.max(1e-4);
    let n = path.segments.len();
    if n == 0 || samples == 0 {
        return Vec::new();
    }
    (0..=samples)
        .map(|i| {
            let u = i as f32 / samples as f32 * n as f32;
            let k = (u.floor() as usize).min(n - 1);
            let p = path::bezier(&path.segments[k], u - k as f32);
            let z_norm = p.z / zd;
            let z = z_norm * a.z_length;
            let t = (a.time_since_head_jump - z / a.njs.max(1e-6)).max(0.0);
            let jd = a.head_jump.lerp(a.tail_jump, z_norm);
            let y = a.tail_head_jump_offset_difference * z_norm + p.y
                - (jd.z - (jd.y * t - jd.x * t * t * 0.5));
            let local = Vec3::new(soft(p.x, -2.5, 5.0), soft(y, WIDTH, 3.0 - WIDTH), z);
            a.world.transform_point3(local)
        })
        .collect()
}

/// Builds an arc's Bezier path for the editor's 3D placement preview.
#[allow(clippy::too_many_arguments)]
pub fn preview_arc_path(
    head_x: i32,
    head_y: i32,
    head_dir: i32,
    head_mu: f32,
    tail_x: i32,
    tail_y: i32,
    tail_dir: i32,
    tail_mu: f32,
    mid_mode: i32,
    z_distance: f32,
    jump_offset_y: f32,
) -> ArcPath {
    let def = crate::level::ArcDef {
        beat: 0.0,
        time: 0.0,
        tail_beat: z_distance,
        tail_time: z_distance.max(1e-4),
        color: bsr_format::beatmap::ColorType::A,
        head_line_index: head_x,
        head_line_layer: head_y,
        head_cut_direction: head_dir,
        head_angle_offset: 0.0,
        head_control_point_length_multiplier: head_mu,
        tail_line_index: tail_x,
        tail_line_layer: tail_y,
        tail_cut_direction: tail_dir,
        tail_angle_offset: 0.0,
        tail_control_point_length_multiplier: tail_mu,
        mid_anchor_mode: mid_mode,
        rotation: 0,
        tail_rotation: 0,
        has_head_note: true,
        has_tail_note: true,
        head_before_jump_layer: 0,
        tail_before_jump_layer: 0,
        head_note: None,
        tail_note: None,
        fake: false,
        spawn_time: 0.0,
        jump_offset_y,
        ne_head: None,
        ne_tail: None,
        head_gravity_base: 0.0,
        tail_gravity_base: 0.0,
        world_rotation: Quat::IDENTITY,
        path: ArcPath::default(),
        random: 0.5,
        attract_from: 0.0,
        head_result: None,
        end_bound: z_distance.max(1e-4),
        overrides: Default::default(),
    };
    build_arc_path(&def, 1.0, crate::level::mapping_extensions::Me::default())
}

/// The map editor's track: the head `shift` metres along the lane from the cut plane, no jump.
pub(crate) fn evaluate_track_arc(
    level: &Level,
    index: u32,
    song_time: f32,
    shift: f32,
    z_length: f32,
    out: &mut ArcState,
) {
    let a = &level.arcs[index as usize];
    let z_length = z_length.max(1e-4);
    let z = level.head_z(song_time) + crate::level::movement::CENTER_Z + shift;
    // the shader's jump zeroed; its time t = tsh - z / njs stays in [hjd / 2, hjd - 0.25 / njs] along the arc, so the
    // strip keeps its full width and alpha
    let h = 4.0 * z_length + 4.0;
    out.arc = index;
    out.color = a.color;
    out.position = a.world_rotation * Vec3::new(0.0, 0.0, z);
    out.rotation = a.world_rotation;
    out.time_since_head_jump = 0.75 * h;
    out.njs = 1.0;
    out.half_jump_duration = h;
    out.jump_distance = 2.0 * h;
    out.z_length = z_length;
    out.head_jump = Vec3::ZERO;
    out.tail_jump = Vec3::ZERO;
    out.tail_head_jump_offset_difference = 0.0;
    out.intensity = 1.0;
    out.attraction = 0.0;
    out.attraction_point = out.position + out.rotation * Vec3::new(0.0, 0.0, 1000.0);
    out.random = a.random;
    out.world = glam::Mat4::from_rotation_translation(out.rotation, out.position);
    out.dissolve = 1.0;
    out.chroma_color = a.overrides.color().filter(|_| level.mods.chroma);
}

pub(crate) fn highlight(level: &Level, index: u32, out: &mut ArcState) {
    if level.view.marks.is_some() {
        let note_color = usize::from(out.color == bsr_format::beatmap::ColorType::B);
        let base = out
            .chroma_color
            .unwrap_or_else(|| glam::Vec4::from_array(level.provider_inputs.colors[note_color]));
        if let Some(c) = level.view.arc_highlight(index, base) {
            out.chroma_color = Some(c);
        }
    }
}

/// [`evaluate_arc`] through SliderUpdateNoodlifier and Chroma's color.
pub(crate) fn evaluate_noodle_arc(
    level: &Level,
    index: u32,
    song_time: f32,
    cache: &mut AttractionCache,
    frame: &crate::heck::TrackFrame,
    out: &mut ArcState,
) -> bool {
    let a = &level.arcs[index as usize];
    let (Some(o), Some(heck)) = (a.overrides.noodle.as_deref(), level.heck.as_deref()) else {
        return evaluate_arc(level, index, song_time, cache, out);
    };
    let view = crate::heck::noodle::FrameView { heck, frame };
    if !level.mods.noodle {
        if !evaluate_arc(level, index, song_time, cache, out) {
            return false;
        }
        if level.mods.chroma && o.animated() {
            let mv = level.movement.at(song_time);
            let duration = mv.jump_duration * 0.75 + (a.tail_time - a.time);
            let tsh = song_time - (a.time - mv.half_jump_duration);
            // SliderUpdateColorize: normalTime = timeSinceHeadNoteJump / (jumpDuration + duration)
            out.chroma_color = crate::heck::noodle::color_offset(
                o,
                &view,
                (tsh / (mv.jump_duration + duration)).max(0.0),
            )
            .or(out.chroma_color);
        }
        return true;
    }
    let mirror = level.mirrored;
    let (hjd, jd, njs, half_dist, follows_head) = match o.movement {
        Some(m) => (
            m.half_jump_duration,
            m.jump_duration,
            m.njs,
            m.half_jump_distance,
            false,
        ),
        None => {
            let mv = level.movement.at(song_time);
            (
                mv.half_jump_duration,
                mv.jump_duration,
                mv.njs,
                mv.half_jump_distance,
                true,
            )
        }
    };
    let duration = st(d(jd) * 0.75 + (d(a.tail_time) - d(a.time)));
    let t_prop = crate::heck::noodle::time_property(o, &view);
    let (tsh, normal_time, tst) = match t_prop {
        Some(t) => {
            let tsh = st(d(t) * d(duration));
            (
                tsh,
                t,
                st((d(tsh) + (d(a.time) - d(hjd))) - (d(a.tail_time) - d(hjd))),
            )
        }
        None => {
            let tsh = st(d(song_time) - (d(a.time) - d(hjd)));
            (
                tsh,
                st(d(tsh) / d(duration)),
                st(d(song_time) - (d(a.tail_time) - d(hjd))),
            )
        }
    };
    let head_t = st(d(tsh) / d(jd));
    let tail_t = st(d(tst) / d(jd));
    if tail_t > 0.75 {
        return false;
    }
    if !evaluate_arc(level, index, song_time, cache, out)
        && o.movement.is_none()
        && t_prop.is_none()
    {
        return false;
    }
    let off = crate::heck::noodle::object_offset(o, &view, normal_time.max(0.0), mirror);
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
    let local_pos =
        match crate::heck::noodle::definite_position(o, &view, normal_time.max(0.0), mirror) {
            Some(def) => def,
            None => {
                let mut lp = off.position.unwrap_or(Vec3::ZERO);
                let hz = if follows_head {
                    level.head_z(song_time)
                } else {
                    0.0
                };
                let c = crate::level::movement::CENTER_Z;
                let za = st(d(hz) + d(st(d(c) + d(half_dist))));
                let zb = st(d(hz) + d(st(d(c) - d(half_dist))));
                lp.z = st(d(lp.z) + d(lerp_unclamped(za, zb, head_t)));
                world * lp
            }
        };
    let local_m = glam::Mat4::from_scale_rotation_translation(scale, rot, local_pos);
    let parent = crate::heck::noodle::object_parent(heck, &o.tracks, a.spawn_time, song_time)
        .map(|p| crate::heck::noodle::parent_world(&view, p, mirror, 0));
    let m = parent.map_or(local_m, |p| p * local_m);
    let (wr, wp) = (
        crate::heck::noodle::matrix_rotation(&m),
        m.w_axis.truncate(),
    );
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
        // ObjectColorize.SliderUpdateColorize: timeSinceHeadNoteJump / (jumpDuration + duration)
        let color_time = st(d(tsh) / (d(jd) + d(duration)));
        out.chroma_color = crate::heck::noodle::color_offset(o, &view, color_time.max(0.0))
            .or_else(|| a.overrides.color());
    }
    true
}

#[cfg(test)]
mod tests {
    use super::path::control_point;
    use super::*;
    use crate::level::mapping_extensions::Me;

    #[test]
    fn straight_arc_mesh() {
        let path = ArcPath {
            segments: vec![[
                Vec3::new(0.0, 1.0, 0.225),
                Vec3::new(0.0, -1.5, 0.225),
                Vec3::new(0.0, 3.5, 10.225),
                Vec3::new(0.0, 1.0, 10.225),
            ]],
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
        // VertexPath steps by the ESTIMATED length, so the spacing follows the parameterization
        let dists: Vec<f32> = mesh
            .points
            .windows(2)
            .map(|w| w[0].position.distance(w[1].position))
            .collect();
        assert!((dists.iter().sum::<f32>() - mesh.length).abs() < 1e-3);
        assert!(mesh
            .points
            .windows(2)
            .all(|w| w[1].position.z >= w[0].position.z));
        assert!(mesh
            .points
            .iter()
            .all(|p| p.normal.dot(p.tangent).abs() < 1e-3));
    }

    #[test]
    fn control_points() {
        let off = Me::default();
        assert_eq!(control_point(8, 0.0, off), Vec3::ZERO);
        let c = control_point(1, 0.0, off);
        assert!(c.x.abs() < 1e-6 && (c.y + 1.0).abs() < 1e-6);
        assert!((control_point(0, 0.0, off).y - 1.0).abs() < 1e-6);
        // Mapping Extensions: no angle offset, no z lean
        let on = Me {
            installed: true,
            active: true,
        };
        let c = control_point(1090, 30.0, on);
        assert!((c - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-6, "{c:?}");
        assert_eq!(control_point(1090, 0.0, off), Vec3::new(0.0, -1.0, -1e-5));
    }
}
