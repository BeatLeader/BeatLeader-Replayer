//! Noodle's ParentObject (AssignTrackParent) and PlayerTrack (AssignPlayerToTrack) transforms: v2 through their own
//! Update math, v3 through Heck's TransformController. v2 positions are in Noodle units (× 0.6).

use glam::{Mat4, Quat, Vec3};

use super::{PValue, Prop, StartTransform};

/// StaticBeatmapObjectSpawnMovementData.kNoteLinesDistance.
pub const NOTE_LINES_DISTANCE: f32 = 0.6;

/// A track's current value of a property; None when unset or nulled.
pub type Getter<'a> = &'a dyn Fn(Prop) -> Option<PValue>;

/// MirrorExtensions.Mirror (left-handed).
pub fn mirror_vec(v: Vec3) -> Vec3 {
    Vec3::new(-v.x, v.y, v.z)
}

pub fn mirror_quat(q: Quat) -> Quat {
    Quat::from_xyzw(q.x, -q.y, -q.z, q.w)
}

/// ParentObject.Update (v2). _startLocalRot = _startRot · eventLocalRotation, so the start world rotation enters twice
/// (the mod's own math).
pub fn parent_v2_local(start: &StartTransform, get: Getter, mirror: bool) -> (Vec3, Quat, Vec3) {
    let start_pos = start.position.unwrap_or(Vec3::ZERO);
    let start_rot = start.rotation.unwrap_or(Quat::IDENTITY);
    let mut start_local = if start.rotation.is_some() { start_rot } else { Quat::IDENTITY };
    if let Some(l) = start.local_rotation {
        start_local = start_rot * l;
    }
    let start_scale = start.scale.unwrap_or(Vec3::ONE);
    let m = |q: Quat| if mirror { mirror_quat(q) } else { q };
    let rotation = get(Prop::OffsetWorldRotation).map(|v| m(v.q()));
    let position = get(Prop::OffsetPosition).map(|v| if mirror { mirror_vec(v.v3()) } else { v.v3() });
    let mut world = start_rot;
    let mut pos = world * (start_pos * NOTE_LINES_DISTANCE);
    if rotation.is_some() || position.is_some() {
        world *= rotation.unwrap_or(Quat::IDENTITY);
        pos = world * ((position.unwrap_or(Vec3::ZERO) + start_pos) * NOTE_LINES_DISTANCE);
    }
    world *= start_local;
    if let Some(l) = get(Prop::LocalRotation) {
        world *= m(l.q());
    }
    let mut scale = start_scale;
    if let Some(s) = get(Prop::Scale) {
        scale *= s.v3();
    }
    (pos, world, scale)
}

/// TransformData.Apply of an event's start values, overridden by a TransformController (v3): per component the
/// track's value (local ?? world), else the start value (local ?? world), else identity. World values become local
/// through `parent_world` (None: a scene root).
pub fn transform_controller_local(start: &StartTransform, get: Getter, parent_world: Option<Mat4>) -> (Vec3, Quat, Vec3) {
    transform_controller_local_with(start, get, parent_world.map(ParentInverse::of))
}

/// Precomputed once for a parent that does not move.
#[derive(Clone, Copy, Debug)]
pub struct ParentInverse {
    pub inverse: Mat4,
    pub inverse_rotation: Quat,
}

impl ParentInverse {
    pub fn of(parent_world: Mat4) -> ParentInverse {
        ParentInverse { inverse: parent_world.inverse(), inverse_rotation: crate::noodle::matrix_rotation(&parent_world).inverse() }
    }
}

pub fn transform_controller_local_with(start: &StartTransform, get: Getter, parent: Option<ParentInverse>) -> (Vec3, Quat, Vec3) {
    let scale = get(Prop::Scale).map(|v| v.v3()).or(start.scale).unwrap_or(Vec3::ONE);
    let inv = parent.map(|p| p.inverse);
    let to_local_rot = |q: Quat| match parent {
        Some(p) => p.inverse_rotation * q,
        None => q,
    };
    let to_local_pos = |p: Vec3| match inv {
        Some(i) => i.transform_point3(p),
        None => p,
    };
    let rot = if let Some(l) = get(Prop::LocalRotation) {
        l.q()
    } else if let Some(w) = get(Prop::Rotation) {
        to_local_rot(w.q())
    } else if let Some(l) = start.local_rotation {
        l
    } else if let Some(w) = start.rotation {
        to_local_rot(w)
    } else {
        Quat::IDENTITY
    };
    let pos = if let Some(l) = get(Prop::LocalPosition) {
        l.v3()
    } else if let Some(w) = get(Prop::Position) {
        to_local_pos(w.v3())
    } else if let Some(l) = start.local_position {
        l
    } else if let Some(w) = start.position {
        to_local_pos(w)
    } else {
        Vec3::ZERO
    };
    (pos, rot, scale)
}

/// The player rig's local matrix: v2 PlayerTrack.Update from the identity pose (no scale), v3 a TransformController.
pub fn player_local(v2: bool, get: Getter, parent: Option<Mat4>) -> Mat4 {
    if v2 {
        let rotation = get(Prop::OffsetWorldRotation).map(|v| v.q());
        let position = get(Prop::OffsetPosition).map(|v| v.v3());
        let mut world = Quat::IDENTITY;
        let mut pos = Vec3::ZERO;
        if rotation.is_some() || position.is_some() {
            world *= rotation.unwrap_or(Quat::IDENTITY);
            pos = world * (position.unwrap_or(Vec3::ZERO) * NOTE_LINES_DISTANCE);
        }
        if let Some(l) = get(Prop::LocalRotation) {
            world *= l.q();
        }
        Mat4::from_rotation_translation(world, pos)
    } else {
        let (p, r, s) = transform_controller_local(&StartTransform::default(), get, parent);
        trs(p, r, s)
    }
}

#[inline]
pub fn trs(p: Vec3, r: Quat, s: Vec3) -> Mat4 {
    Mat4::from_scale_rotation_translation(s, r, p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::umath::euler_deg;

    #[test]
    fn v2_parent_math() {
        let start = StartTransform { position: Some(Vec3::X), rotation: Some(euler_deg(0.0, 90.0, 0.0)), ..Default::default() };
        let get = |p: Prop| if p == Prop::OffsetPosition { Some(PValue::V3(Vec3::Z)) } else { None };
        let (pos, rot, scale) = parent_v2_local(&start, &get, false);
        let want = euler_deg(0.0, 90.0, 0.0) * (Vec3::new(1.0, 0.0, 1.0) * 0.6);
        assert!((pos - want).length() < 1e-6, "{pos} {want}");
        // the start rotation enters twice
        assert!(rot.dot(euler_deg(0.0, 180.0, 0.0)).abs() > 0.999_999);
        assert_eq!(scale, Vec3::ONE);
    }

    #[test]
    fn controller_world_values_go_local() {
        let parent = Mat4::from_translation(Vec3::new(0.0, 10.0, 0.0));
        let get = |p: Prop| if p == Prop::Position { Some(PValue::V3(Vec3::new(0.0, 12.0, 0.0))) } else { None };
        let (pos, _, _) = transform_controller_local(&StartTransform::default(), &get, Some(parent));
        assert!((pos - Vec3::new(0.0, 2.0, 0.0)).length() < 1e-6);
    }
}
