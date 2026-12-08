//! Unity space (left-handed, +Z forward); reversed Z like the game's D3D11 target (near 1, far 0,
//! compare Greater).

use glam::{Mat3, Mat4, Quat, Vec3, Vec4};

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub position: Vec3,
    pub rotation: Quat,
    /// Vertical, in degrees.
    pub fov_y: f32,
    pub near: f32,
    pub far: f32,
}

impl Default for Camera {
    fn default() -> Camera {
        Camera {
            position: Vec3::new(0.0, 1.75, -2.0),
            rotation: Quat::IDENTITY,
            fov_y: 80.0,
            near: 0.01,
            far: 20000.0,
        }
    }
}

impl Camera {
    /// Unity's Matrix4x4f.SetTRInverse: a general inverse loses the translation far from the origin
    /// (Noodle player tracks at x 4e6 m).
    pub fn view(&self) -> Mat4 {
        let rt = Mat3::from_quat(self.rotation).transpose();
        let t = -(rt * self.position);
        Mat4::from_cols(
            rt.x_axis.extend(0.0),
            rt.y_axis.extend(0.0),
            rt.z_axis.extend(0.0),
            t.extend(1.0),
        )
    }

    pub fn projection(&self, aspect: f32) -> Mat4 {
        let f = 1.0 / (self.fov_y.to_radians() * 0.5).tan();
        let (n, fa) = (self.near, self.far);
        let a = -n / (fa - n);
        let b = n * fa / (fa - n);
        Mat4::from_cols(
            Vec4::new(f / aspect, 0.0, 0.0, 0.0),
            Vec4::new(0.0, f, 0.0, 0.0),
            Vec4::new(0.0, 0.0, a, 1.0),
            Vec4::new(0.0, 0.0, b, 0.0),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reversed_depth_range() {
        let c = Camera::default();
        let vp = c.projection(16.0 / 9.0) * c.view();
        let near = vp * (c.position + Vec3::Z * c.near).extend(1.0);
        let far = vp * (c.position + Vec3::Z * c.far).extend(1.0);
        assert!((near.z / near.w - 1.0).abs() < 1e-5);
        assert!((far.z / far.w).abs() < 1e-5);
        let right = vp * (c.position + Vec3::new(1.0, 0.0, 5.0)).extend(1.0);
        assert!(right.x / right.w > 0.0);
    }

    #[test]
    fn view_is_the_tr_inverse_far_from_the_origin() {
        let q =
            (Quat::from_rotation_y(0.4) * Quat::from_rotation_x(-0.2) * Quat::from_rotation_z(0.1))
                .normalize();
        let c = Camera {
            position: Vec3::new(0.3, 1.7, -0.4),
            rotation: q,
            ..Camera::default()
        };
        assert!(c.view().abs_diff_eq(
            Mat4::from_rotation_translation(q, c.position).inverse(),
            1e-6
        ));
        assert!((c.view() * c.position.extend(1.0)).truncate().length() < 1e-6);
        // within one rounding per term (0.25 m ulps)
        let c = Camera {
            position: Vec3::new(4165241.5, 1.7, 0.1),
            rotation: q,
            ..Camera::default()
        };
        let v = c.view();
        let rt = Mat3::from_quat(q).transpose();
        for i in 0..3 {
            let row = rt.row(i);
            let exact = -(row.x as f64 * c.position.x as f64
                + row.y as f64 * c.position.y as f64
                + row.z as f64 * c.position.z as f64);
            assert!(
                (v.w_axis[i] as f64 - exact).abs() <= 0.5,
                "{i}: {} vs {exact}",
                v.w_axis[i]
            );
            assert_eq!(Vec3::new(v.x_axis[i], v.y_axis[i], v.z_axis[i]), row);
        }
    }

    /// `FARCAM=<map zip>;<bsor>;<characteristic>;<difficulty>`
    #[test]
    #[ignore]
    fn far_replay_camera_error() {
        let Ok(spec) = std::env::var("FARCAM") else {
            return;
        };
        let p: Vec<&str> = spec.split(';').collect();
        let files = bsr_format::MapFiles::from_entries(
            bsr_format::zip::read_zip(&std::fs::read(p[0]).unwrap()).unwrap(),
        );
        let map = files.load(p[2], p[3]).unwrap().unwrap();
        let replay = bsr_format::bsor::decode(&std::fs::read(p[1]).unwrap()).unwrap();
        let mut game = bsr_game::Game::new(bsr_game::Level::new(
            &map,
            &replay,
            &bsr_game::Options::default(),
        ));
        let mut fs = bsr_game::FrameState::default();
        let end = replay.frames.last().map_or(0.0, |f| f.time) as f64;
        let mut bands: std::collections::BTreeMap<i32, (usize, f64, f64, f64, f64)> =
            Default::default();
        let mut t = 0.0;
        while t < end {
            game.frame(t, &mut fs);
            t += 1.0 / 30.0;
            let (position, rotation) = match fs.player {
                Some(p) => (
                    p.transform_point3(fs.head.position),
                    bsr_game::heck::noodle::matrix_rotation(&p) * fs.head.rotation,
                ),
                None => (fs.head.position, fs.head.rotation),
            };
            let c = Camera {
                position,
                rotation,
                ..Camera::default()
            };
            let rt = Mat3::from_quat(c.rotation).transpose();
            let err = |w: Vec4| {
                (0..3)
                    .map(|i| {
                        (w[i] as f64
                            + (0..3)
                                .map(|j| rt.row(i)[j] as f64 * c.position[j] as f64)
                                .sum::<f64>())
                        .abs()
                    })
                    .fold(0.0, f64::max)
            };
            let old = err(Mat4::from_rotation_translation(c.rotation, c.position)
                .inverse()
                .w_axis);
            let new = err(c.view().w_axis);
            let b = bands
                .entry(c.position.x.abs().max(1.0).log2().floor() as i32)
                .or_default();
            *b = (b.0 + 1, b.1.max(old), b.2 + old, b.3.max(new), b.4 + new);
        }
        for (band, (n, wo, so, wn, sn)) in &bands {
            println!("|x| in [2^{band}, 2^{}): {n} frames; general inverse worst {wo:.4} mean {:.4} m; Unity form worst {wn:.4} mean {:.4} m", band + 1, so / *n as f64, sn / *n as f64);
        }
    }
}
