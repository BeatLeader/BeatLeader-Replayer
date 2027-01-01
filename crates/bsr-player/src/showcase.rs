//! A custom saber on its own, for a preview image: both sabers upright in front of a fixed camera over an empty map,
//! each turning about its own length, so the hilt and every side of the blade show without a trail.

use bsr_engine::viewer::HandTrail;
use bsr_game::replay::Pose;
use glam::{Quat, Vec3};

use crate::Player;

/// The empty map a showcase session plays: one Standard Expert+ difficulty without notes, walls or events.
pub const SHOWCASE_INFO: &str = r#"{"_version":"2.0.0","_songName":"Saber","_songSubName":"","_songAuthorName":"","_levelAuthorName":"","_beatsPerMinute":120,"_songTimeOffset":0,"_shuffle":0,"_shufflePeriod":0.5,"_previewStartTime":0,"_previewDuration":10,"_songFilename":"song.ogg","_coverImageFilename":"","_environmentName":"DefaultEnvironment","_difficultyBeatmapSets":[{"_beatmapCharacteristicName":"Standard","_difficultyBeatmaps":[{"_difficulty":"ExpertPlus","_difficultyRank":9,"_beatmapFilename":"ExpertPlus.dat","_noteJumpMovementSpeed":16,"_noteJumpStartBeatOffset":0}]}]}"#;
pub const SHOWCASE_DIFFICULTY: &str =
    r#"{"_version":"2.2.0","_notes":[],"_obstacles":[],"_events":[],"_waypoints":[]}"#;
pub const SHOWCASE_MODE: &str = "Standard";
pub const SHOWCASE_DIFFICULTY_NAME: &str = "ExpertPlus";

/// The camera's vertical field of view, degrees.
pub const SHOWCASE_FOV: f32 = 46.0;

/// Where the sabers' grips sit, left and right of the camera's line of sight.
const GRIP: Vec3 = Vec3::new(0.22, 0.8, 1.75);
/// How far each blade leans away from the other, so the two never cover each other.
const LEAN_DEGREES: f32 = 9.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SaberShowcase {
    /// Seconds per whole turn; a loop of that length repeats seamlessly.
    pub turn_seconds: f32,
    /// The flat backdrop, sRGB 0 to 255.
    pub background: [u8; 3],
    /// Where the camera looks at the sabers from: its height and its distance to them, metres.
    pub camera_height: f32,
    pub camera_distance: f32,
}

impl Default for SaberShowcase {
    fn default() -> SaberShowcase {
        SaberShowcase {
            turn_seconds: 4.0,
            background: [16, 18, 24],
            camera_height: 1.22,
            camera_distance: GRIP.z,
        }
    }
}

fn linear(srgb: u8) -> f64 {
    let c = srgb as f64 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

impl SaberShowcase {
    /// A saber's blade runs along its local +Z: upright, it points +Y, turned `time / turn_seconds` of a turn about
    /// itself (the right saber half a turn on, so the two show different sides).
    pub fn pose(&self, time: f32, left: bool) -> Pose {
        let side = if left { -1.0 } else { 1.0 };
        let turns = time / self.turn_seconds.max(0.1) + if left { 0.0 } else { 0.5 };
        let spin = Quat::from_rotation_z(turns * std::f32::consts::TAU);
        let upright = Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
        let lean = Quat::from_rotation_z(-side * LEAN_DEGREES.to_radians());
        Pose {
            position: Vec3::new(side * GRIP.x, GRIP.y, GRIP.z),
            rotation: lean * upright * spin,
        }
    }
}

impl Player {
    /// The showcase's poses replace the session's sabers from the next frame; None gives them back to the replay.
    /// Objects draw only with an environment loaded (its frame bindings and reflection probes), so the loaded one stays
    /// and every part of it is hidden. Trails sample the replay's tracked hands rather than the frame's sabers, so they
    /// are turned off, and None leaves them off for the caller's own trail settings to restore.
    pub fn set_saber_showcase(&mut self, showcase: Option<SaberShowcase>) {
        self.saber_showcase = showcase;
        self.renderer
            .set_flat_backdrop(showcase.map(|s| s.background.map(linear)));
        if let Some(s) = showcase {
            self.set_camera_mode(0);
            self.set_free_camera(
                0.0,
                s.camera_height,
                GRIP.z - s.camera_distance,
                0.0,
                0.0,
                SHOWCASE_FOV,
            );
            self.renderer.objects.viewer.trails = [HandTrail::None; 2];
        }
        if let Some(name) = self.renderer.env_name().map(str::to_string) {
            let parts = match showcase {
                Some(_) => {
                    serde_json::from_str::<Vec<serde_json::Value>>(&self.renderer.env_parts_json())
                        .unwrap_or_default()
                        .iter()
                        .filter_map(|part| part["key"].as_str().map(str::to_string))
                        .collect()
                }
                None => Vec::new(),
            };
            self.renderer.hidden_env_parts.insert(name, parts);
            self.relight_session();
        }
        self.apply_hidden();
    }

    pub(crate) fn showcase_frame(&self, frame: &mut bsr_game::FrameState) {
        let Some(showcase) = &self.saber_showcase else {
            return;
        };
        frame.left_saber = showcase.pose(frame.song_time, true);
        frame.right_saber = showcase.pose(frame.song_time, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upright_blades_lean_apart_and_loop() {
        let showcase = SaberShowcase::default();
        let left = showcase.pose(0.0, true);
        let right = showcase.pose(0.0, false);
        let tip = |pose: &Pose| pose.position + pose.rotation * Vec3::Z;
        assert!(tip(&left).y > left.position.y + 0.95);
        assert!(tip(&left).x < left.position.x && tip(&right).x > right.position.x);
        let later = showcase.pose(showcase.turn_seconds, true);
        assert!(later.rotation.angle_between(left.rotation) < 1e-3);
        assert!((tip(&later) - tip(&left)).length() < 1e-4);
    }
}
