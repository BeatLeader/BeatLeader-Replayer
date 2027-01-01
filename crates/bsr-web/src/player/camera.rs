use wasm_bindgen::prelude::*;

use super::Player;

#[wasm_bindgen]
impl Player {
    /// 0 the free camera, 1 first person, 2 the recorded head pose as it is.
    pub fn set_camera_mode(&mut self, mode: u32) {
        self.core.set_camera_mode(mode)
    }

    /// Lock the free camera behind the rotating lane on 360°/90° maps.
    pub fn set_follow_360(&mut self, on: bool) {
        self.core.set_follow_360(on)
    }

    /// True when the loaded map uses 360°/90° spawn rotation.
    pub fn is_rotation_mode(&self) -> bool {
        self.core.is_rotation_mode()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_fpv(
        &mut self,
        x_offset: f32,
        y_offset: f32,
        z_offset: f32,
        x_rotation: f32,
        y_rotation: f32,
        z_rotation: f32,
        position_smoothing: f32,
        rotation_smoothing: f32,
        force_upright: bool,
        fov: f32,
        upright_tilt: f32,
    ) {
        self.core.set_fpv(
            x_offset,
            y_offset,
            z_offset,
            x_rotation,
            y_rotation,
            z_rotation,
            position_smoothing,
            rotation_smoothing,
            force_upright,
            fov,
            upright_tilt,
        )
    }

    /// The map preview's Player camera: fov (degrees), z position offset (m), x rotation (degrees),
    /// player height (m).
    pub fn set_preview_player(&mut self, fov: f32, z_offset: f32, x_rotation: f32, height: f32) {
        self.core
            .set_preview_player(fov, z_offset, x_rotation, height)
    }

    pub fn snap_camera(&mut self) {
        self.core.snap_camera()
    }

    /// A render's clock (ms) for the camera's smoothing and the mods' frame rate; none: the page's own.
    pub fn set_frame_clock(&mut self, ms: Option<f64>) {
        self.core.set_frame_clock(ms)
    }

    /// [x, y, z, qx, qy, qz, qw, vertical fov °] (Unity space), then the HUD's yaw (EnvironmentSpawnRotation, °).
    pub fn camera_state(&self) -> Vec<f32> {
        self.core.camera_state()
    }

    /// Unity space; Euler (pitch, yaw, 0) in degrees: positive pitch looks down.
    pub fn set_free_camera(&mut self, x: f32, y: f32, z: f32, yaw: f32, pitch: f32, fov: f32) {
        self.core.set_free_camera(x, y, z, yaw, pitch, fov)
    }

    /// [x, y, z, yaw, pitch, fov] (degrees).
    pub fn camera_pose(&self) -> Vec<f32> {
        self.core.camera_pose()
    }
}
