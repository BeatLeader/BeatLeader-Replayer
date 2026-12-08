use super::*;

// CurvedSurface's
pub(super) const MIN_CURVATURE: f32 = 0.0001;

pub(super) const SUBSURFACE_COUNT_DEFAULT: u32 = 32;

pub(super) const SUBSURFACE_COUNT_MAX: u32 = 512;

/// CreateScreenBody's offset (SetPlacement moves only the first screen's).
pub(super) const NEW_BODY_Z: f32 = 0.4;

/// CurvedSurface.Update regenerates the mesh when the distance from the origin moves this much.
pub(super) const DISTANCE_STEP: f32 = 0.01;

#[derive(Clone, Copy, Debug)]
pub(super) struct Placed {
    pub(super) model: Mat4,
    pub(super) body: Mat4,
    pub(super) dist: f32,
    pub(super) body_dist: f32,
    pub(super) active: bool,
}

pub(super) struct Surface {
    pub(super) vertices: Vec<[f32; 5]>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) arc: f32,
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) radius: f32,
}

/// CurvedSurface.Initialize + UpdateRadius + CreateSurface.
pub(super) fn surface(
    width: f32,
    height: f32,
    distance: f32,
    curvature: Option<f32>,
    subsurfaces: Option<u32>,
    curve_y: bool,
) -> Surface {
    let fixed = curvature.map(|c| c.clamp(MIN_CURVATURE, 360.0));
    let n = subsurfaces
        .unwrap_or(SUBSURFACE_COUNT_DEFAULT)
        .clamp(1, SUBSURFACE_COUNT_MAX) as usize;
    let length = if curve_y { height } else { width };
    let (radius, degrees) = match fixed {
        Some(c) => ((360.0 / c) / (2.0 * std::f32::consts::PI) * length, c),
        None => (
            distance,
            360.0 / (2.0 * std::f32::consts::PI * distance / length),
        ),
    };
    let arc = degrees.to_radians();
    let pair = |i: usize| -> ([f32; 5], [f32; 5]) {
        let seg = i as f32 / n as f32;
        let theta = -0.5 + seg;
        let z = (theta * arc).cos() * radius - radius;
        if curve_y {
            let x = width / 2.0;
            let y = (theta * arc).sin() * radius;
            ([-x, y, z, 0.0, seg], [x, y, z, 1.0, seg])
        } else {
            let x = (theta * arc).sin() * radius;
            let y = height / 2.0;
            ([x, y, z, seg, 1.0], [x, -y, z, seg, 0.0])
        }
    };
    let mut vertices = Vec::with_capacity(n * 6);
    for i in 0..n {
        let (a0, b0) = pair(i);
        let (a1, b1) = pair(i + 1);
        // CurvedSurface.ConnectVertices
        vertices.extend_from_slice(&[a0, a1, b0, a1, b1, b0]);
    }
    Surface {
        vertices,
        arc,
        radius,
    }
}

pub(super) fn screen_model(position: Vec3, rotation: Vec3) -> Mat4 {
    Mat4::from_rotation_translation(
        bsr_game::unity_math::euler_deg(rotation.x, rotation.y, rotation.z),
        position,
    )
}

/// ScreenManager.SetPlacement's body.
pub(super) fn body_model(screen: &Screen) -> (Mat4, f32) {
    let d = (screen.position.length() / 250.0).max(0.05);
    let rot: Quat =
        bsr_game::unity_math::euler_deg(screen.rotation.x, screen.rotation.y, screen.rotation.z);
    let pos = screen.position + rot * Vec3::new(0.0, 0.0, d);
    (
        Mat4::from_scale_rotation_translation(Vec3::splat(1.01), rot, pos),
        pos.length(),
    )
}

impl Cinema {
    /// In ScreenManager.ScreenGroups' order: the mod's screen, the config's additionalScreens,
    /// Chroma's other copies.
    pub(super) fn placed(&self) -> Vec<Placed> {
        let Some(s) = self.screen.as_ref() else {
            return Vec::new();
        };
        let at = |model: Mat4, body_z: f32, active: bool| {
            let body = model
                * Mat4::from_scale_rotation_translation(
                    Vec3::splat(1.01),
                    Quat::IDENTITY,
                    Vec3::new(0.0, 0.0, body_z),
                );
            Placed {
                model,
                body,
                dist: model.w_axis.truncate().length(),
                body_dist: body.w_axis.truncate().length(),
                active,
            }
        };
        let d = (s.position.length() / 250.0).max(0.05);
        let mut out =
            Vec::with_capacity(1 + s.additional.len() + self.copies.len().saturating_sub(1));
        match self.copies.first() {
            None => {
                let (body, body_dist) = body_model(s);
                out.push(Placed {
                    model: screen_model(s.position, s.rotation),
                    body,
                    dist: s.position.length(),
                    body_dist,
                    active: true,
                });
            }
            Some(c) => out.push(at(c.model, d, c.active)),
        }
        for [position, rotation, scale] in &s.additional {
            let model = Mat4::from_scale_rotation_translation(
                *scale,
                bsr_game::unity_math::euler_deg(rotation.x, rotation.y, rotation.z),
                *position,
            );
            out.push(at(model, NEW_BODY_Z, model.is_finite()));
        }
        out.extend(self.copies.iter().skip(1).map(|c| at(c.model, d, c.active)));
        out.truncate(MAX_SCREENS);
        out
    }
}
