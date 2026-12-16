use super::lanes::{burst_factor, cos_sin, cube_root, unit_vector_with_angle, Lanes};
use super::Vec3f;

const DEG_TO_RAD: f32 = f32::from_bits(0x3c8e_fa35);
/// StartCone's disc: ρ² = lerp(1, max(0.001, 1 − radius thickness), u), the inner fraction neither
/// squared (as StartCircle's) nor ever 0.
const CONE_INNER_FRACTION: f32 = 0.001;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EmitShape {
    /// Circle with arc mode BurstSpread (spread 0): particle i of n at i / (n − 1) of the arc.
    BurstArc {
        radius: f32,
        radius_thickness: f32,
        arc_degrees: f32,
    },
    Sphere {
        radius: f32,
        radius_thickness: f32,
    },
    /// Cone from its base, radius thickness 1 and a random full arc: the direction leans out by
    /// the angle at the base's rim.
    Cone {
        radius: f32,
        angle_degrees: f32,
    },
}

impl EmitShape {
    /// The shape's own draws per group of four.
    pub(super) fn draws(self) -> usize {
        match self {
            EmitShape::BurstArc { .. } => 1,
            EmitShape::Sphere { .. } => 3,
            EmitShape::Cone { .. } => 2,
        }
    }

    /// Group `g` of an emit of `n`: positions and directions.
    pub(super) fn group(self, lanes: &mut Lanes, g: usize, n: u32) -> ([Vec3f; 4], [Vec3f; 4]) {
        let mut positions = [[0.0; 3]; 4];
        let mut directions = [[0.0; 3]; 4];
        match self {
            EmitShape::BurstArc {
                radius,
                radius_thickness,
                arc_degrees,
            } => {
                let arc = arc_degrees * DEG_TO_RAD;
                let factor = burst_factor(arc_degrees, n);
                let inner = (1.0 - radius_thickness) * (1.0 - radius_thickness);
                let u = lanes.uniform();
                for l in 0..4 {
                    let angle = ((4 * g + l) as f32 * factor) * arc;
                    let r = radius * ((1.0 - inner) * u[l] + inner).sqrt();
                    let (c, s) = cos_sin(angle);
                    positions[l] = [r * c, r * s, 0.0];
                    directions[l] = [c, s, 0.0];
                }
            }
            EmitShape::Cone {
                radius,
                angle_degrees,
            } => {
                let arc = 360.0 * DEG_TO_RAD;
                let (cos_angle, sin_angle) = cos_sin(angle_degrees * DEG_TO_RAD);
                let angle = lanes.uniform();
                let disc = lanes.uniform();
                for l in 0..4 {
                    let (c, s) = cos_sin(angle[l] * arc);
                    let rho = (CONE_INNER_FRACTION * disc[l] + (1.0 - disc[l])).sqrt();
                    let (x, y) = (c * rho, s * rho);
                    positions[l] = [x * radius, y * radius, 0.0];
                    directions[l] = [sin_angle * x, sin_angle * y, cos_angle];
                }
            }
            EmitShape::Sphere {
                radius,
                radius_thickness,
            } => {
                let arc = 360.0 * DEG_TO_RAD;
                let inner = (3.0 * (1.0 - radius_thickness).ln()).exp();
                let angle = lanes.uniform();
                let z = lanes.uniform();
                let shell = lanes.uniform();
                for l in 0..4 {
                    let d = unit_vector_with_angle(angle[l] * arc, z[l]);
                    let r = cube_root(inner * shell[l] + (1.0 - shell[l]) * 1.0) * radius;
                    positions[l] = d.map(|x| r * x);
                    directions[l] = d;
                }
            }
        }
        (positions, directions)
    }
}
