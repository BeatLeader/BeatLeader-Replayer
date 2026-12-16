use bsr_particles::emitted::{EmitShape, LimitVelocity, Noise, SystemSettings};
use bsr_particles::{Curve, CurveKey};

use super::SparkSystem;

impl SparkSystem {
    pub(super) fn settings(self) -> SystemSettings {
        let sparkle_noise = |strength| Noise {
            strength,
            position_amount: 1.0,
            scroll_speed: 0.1,
            frequency: 1.0,
            octaves: 1,
            octave_multiplier: 0.5,
            octave_scale: 2.0,
            quality: 1,
        };
        let stretch = self.stretch();
        match self {
            SparkSystem::Direction => SystemSettings {
                max_particles: 500,
                start_lifetime: [0.4, 1.2],
                start_speed: [5.0, 15.0],
                start_size: [stretch.size; 2],
                gravity: 0.0,
                size_over_lifetime: None,
                rotation_over_lifetime: None,
                start_color: [128, 192, 255, 255],
                shape: EmitShape::BurstArc {
                    radius: 0.5,
                    radius_thickness: 1.0,
                    arc_degrees: 130.0,
                },
                align_to_direction: true,
                random_direction: 0.05,
                color_over_lifetime: vec![(0, 0.0), (1966, 1.0), (65535, 0.0)],
                color_by_speed: None,
                limit_velocity: Some(LimitVelocity {
                    magnitude: 1.0,
                    dampen: 0.3,
                    drag: 0.0,
                }),
                noise: Some(sparkle_noise(1.0)),
                seed: 0,
            },
            SparkSystem::Explosion => SystemSettings {
                max_particles: 500,
                start_lifetime: [0.3, 0.6],
                start_speed: [8.0, 10.0],
                start_size: [stretch.size; 2],
                gravity: 0.0,
                size_over_lifetime: None,
                rotation_over_lifetime: None,
                start_color: [128, 192, 255, 255],
                shape: EmitShape::Sphere {
                    radius: 0.25,
                    radius_thickness: 1.0,
                },
                align_to_direction: true,
                random_direction: 0.0,
                color_over_lifetime: vec![(2699, 0.0), (4433, 1.0), (65535, 0.0)],
                color_by_speed: None,
                limit_velocity: Some(LimitVelocity {
                    magnitude: 1.0,
                    dampen: 0.5,
                    drag: 1.0,
                }),
                noise: None,
                seed: 0,
            },
            SparkSystem::Bomb => SystemSettings {
                max_particles: 200,
                start_lifetime: [0.5, 0.7],
                start_speed: [5.0, 7.0],
                start_size: [stretch.size; 2],
                gravity: 0.0,
                size_over_lifetime: None,
                rotation_over_lifetime: None,
                start_color: [255; 4],
                shape: EmitShape::Sphere {
                    radius: 0.5,
                    radius_thickness: 1.0,
                },
                align_to_direction: true,
                random_direction: 0.0,
                color_over_lifetime: vec![(0, 0.0), (2699, 1.0), (65535, 0.0)],
                color_by_speed: Some((vec![(0, 0.0), (65535, 1.0)], [0.0, 10.0])),
                limit_velocity: Some(LimitVelocity {
                    magnitude: 0.0,
                    dampen: 0.12,
                    drag: 0.0,
                }),
                noise: Some(sparkle_noise(0.7)),
                seed: 0,
            },
        }
    }
}

/// BombExplosionEffect._debrisPS (world space): BombDebris meshes with the BombNoteHD material.
pub(super) fn bomb_debris_settings(seed: u32) -> SystemSettings {
    let falling = |time: f64, value: f64| CurveKey {
        time,
        value,
        in_slope: Some(-1.0),
        out_slope: Some(-1.0),
    };
    SystemSettings {
        max_particles: 100,
        start_lifetime: [1.0, 2.0],
        start_speed: [6.0, 12.0],
        start_size: [0.3, 1.0],
        // Physics.gravity.y (DynamicsManager m_Gravity) · gravityModifier 1
        gravity: -9.81,
        size_over_lifetime: Some(Curve {
            keys: vec![falling(0.0, 1.0), falling(1.0, 0.0)],
        }),
        // RotationModule, separate axes: x between π and π/2 rad/s
        rotation_over_lifetime: Some([
            [std::f32::consts::PI, std::f32::consts::FRAC_PI_2],
            [0.0; 2],
            [0.0; 2],
        ]),
        start_color: [255; 4],
        shape: EmitShape::Cone {
            radius: 0.02,
            angle_degrees: 70.0,
        },
        align_to_direction: true,
        random_direction: 0.0,
        color_over_lifetime: vec![(0, 1.0), (65535, 1.0)],
        color_by_speed: None,
        limit_velocity: None,
        noise: None,
        seed,
    }
}
