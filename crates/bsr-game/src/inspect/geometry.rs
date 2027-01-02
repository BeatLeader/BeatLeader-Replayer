use glam::Vec3;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OrientedBox {
    pub center: Vec3,
    pub axes: [Vec3; 3],
    /// Half extents along the axes.
    pub half: [f32; 3],
}

/// The blade at one frame: the saber's origin and the point one metre along it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Blade {
    pub hilt: Vec3,
    pub tip: Vec3,
}

impl Blade {
    pub fn middle(&self) -> Vec3 {
        (self.hilt + self.tip) * 0.5
    }

    /// The larger distance of its ends from a plane.
    pub fn plane_distance(&self, normal: Vec3, point: Vec3) -> f32 {
        let distance = |p: Vec3| normal.dot(p - point).abs();
        distance(self.hilt).max(distance(self.tip))
    }
}

impl OrientedBox {
    /// GeometryTools.ThreePointsToBox: the flat box NoteCutter overlaps with the notes, from the
    /// blade back to the middle of the blade before it, in the plane of the swing.
    pub fn of_cut(blade: Blade, previous_middle: Vec3) -> Option<OrientedBox> {
        let normal = (blade.hilt - previous_middle).cross(blade.tip - previous_middle);
        let along = blade.tip - blade.hilt;
        let length = along.length();
        if normal.length_squared() < 1e-12 || length < 1e-6 {
            return None;
        }
        let normal = normal.normalize();
        let along = along / length;
        let back = along.cross(normal);
        let depth = back.dot(previous_middle - blade.tip).abs();
        Some(OrientedBox {
            center: blade.middle() - back * (0.5 * depth),
            axes: [back, normal, along],
            half: [0.5 * depth, 0.0, 0.5 * length],
        })
    }

    pub fn corners(&self) -> [Vec3; 8] {
        std::array::from_fn(|i| {
            let side = |bit: usize| if i >> bit & 1 == 1 { 1.0 } else { -1.0 };
            self.center
                + self.axes[0] * (self.half[0] * side(0))
                + self.axes[1] * (self.half[1] * side(1))
                + self.axes[2] * (self.half[2] * side(2))
        })
    }

    pub fn closest_point(&self, point: Vec3) -> Vec3 {
        let local = point - self.center;
        (0..3).fold(self.center, |at, i| {
            at + self.axes[i] * local.dot(self.axes[i]).clamp(-self.half[i], self.half[i])
        })
    }

    /// Alternating projections: the boxes are convex, so the points close in on the nearest pair.
    pub fn closest_points(&self, other: &OrientedBox) -> (Vec3, Vec3) {
        let mut on_self = self.closest_point(other.center);
        let mut on_other = other.closest_point(on_self);
        for _ in 0..48 {
            on_self = self.closest_point(on_other);
            let next = other.closest_point(on_self);
            if (next - on_other).length_squared() < 1e-14 {
                break;
            }
            on_other = next;
        }
        (on_self, on_other)
    }

    /// How far apart the boxes are along the axis that separates them most (metres); 0 or less when
    /// they overlap. `other` would have to reach that much further on that side to be touched.
    pub fn gap(&self, other: &OrientedBox) -> f32 {
        let between = other.center - self.center;
        self.separating_axes(other)
            .map(|axis| between.dot(axis).abs() - self.reach(axis) - other.reach(axis))
            .fold(f32::NEG_INFINITY, f32::max)
    }

    /// The factor `other` has to grow by, about its centre, to be touched; 1 or less when it is.
    pub fn scale_needed(&self, other: &OrientedBox) -> f32 {
        let between = other.center - self.center;
        self.separating_axes(other)
            .map(|axis| {
                let gap = between.dot(axis).abs() - self.reach(axis);
                let reach = other.reach(axis);
                match gap {
                    gap if gap <= 0.0 => 0.0,
                    gap if reach > 1e-9 => gap / reach,
                    _ => f32::INFINITY,
                }
            })
            .fold(0.0, f32::max)
    }

    fn reach(&self, axis: Vec3) -> f32 {
        (0..3)
            .map(|i| self.half[i] * self.axes[i].dot(axis).abs())
            .sum()
    }

    fn separating_axes<'a>(&'a self, other: &'a OrientedBox) -> impl Iterator<Item = Vec3> + 'a {
        let crossed = (0..9).map(|k| self.axes[k / 3].cross(other.axes[k % 3]));
        self.axes
            .iter()
            .chain(&other.axes)
            .copied()
            .chain(crossed)
            .filter(|axis| axis.length() > 1e-6)
            .map(Vec3::normalize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(center: Vec3, half: f32) -> OrientedBox {
        OrientedBox {
            center,
            axes: [Vec3::X, Vec3::Y, Vec3::Z],
            half: [half; 3],
        }
    }

    #[test]
    fn gap_and_scale_measure_the_missing_reach() {
        let blade = Blade {
            hilt: Vec3::new(0.7, 0.0, -0.5),
            tip: Vec3::new(0.7, 0.0, 0.5),
        };
        let sweep = OrientedBox::of_cut(blade, Vec3::new(0.7, 0.3, 0.0)).unwrap();
        let note = cube(Vec3::ZERO, 0.5);
        assert!((sweep.gap(&note) - 0.2).abs() < 1e-5);
        assert!((sweep.scale_needed(&note) - 1.4).abs() < 1e-5);
        let (on_sweep, on_note) = sweep.closest_points(&note);
        assert!((on_sweep.distance(on_note) - 0.2).abs() < 1e-5);
        assert!(sweep.gap(&cube(Vec3::ZERO, 0.8)) < 0.0);
        assert!(sweep.scale_needed(&cube(Vec3::ZERO, 0.8)) < 1.0);
    }

    #[test]
    fn the_cut_box_reaches_back_to_the_middle_before() {
        let blade = Blade {
            hilt: Vec3::ZERO,
            tip: Vec3::Z,
        };
        let sweep = OrientedBox::of_cut(blade, Vec3::new(0.0, 0.4, 0.5)).unwrap();
        assert!((sweep.half[0] - 0.2).abs() < 1e-6 && sweep.half[1] == 0.0);
        assert!((sweep.center - Vec3::new(0.0, 0.2, 0.5)).length() < 1e-6);
        assert!(OrientedBox::of_cut(blade, Vec3::new(0.0, 0.0, 0.5)).is_none());
    }
}
