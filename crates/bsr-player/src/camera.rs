use crate::Player;
use glam::{EulerRot, Quat, Vec3};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CameraMode {
    Free,
    FirstPerson,
    Head,
}

#[derive(Clone, Copy)]
pub(crate) struct Fpv {
    pub(crate) x_offset: f32,
    pub(crate) y_offset: f32,
    pub(crate) z_offset: f32,
    pub(crate) x_rotation: f32,
    pub(crate) y_rotation: f32,
    pub(crate) z_rotation: f32,
    pub(crate) position_smoothing: f32,
    pub(crate) rotation_smoothing: f32,
    pub(crate) force_upright: bool,
    pub(crate) fov: f32,
    pub(crate) upright_tilt: f32,
}

impl Default for Fpv {
    fn default() -> Fpv {
        Fpv {
            x_offset: 0.0,
            y_offset: 0.0,
            z_offset: 1.0,
            x_rotation: 0.0,
            y_rotation: 0.0,
            z_rotation: 0.0,
            position_smoothing: 10.0,
            rotation_smoothing: 4.0,
            force_upright: false,
            fov: 60.0,
            upright_tilt: 0.0,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct PreviewPlayer {
    pub(crate) fov: f32,
    pub(crate) z_offset: f32,
    pub(crate) x_rotation: f32,
    pub(crate) height: f32,
}

impl Default for PreviewPlayer {
    fn default() -> PreviewPlayer {
        PreviewPlayer {
            fov: 75.0,
            z_offset: 1.0,
            x_rotation: 0.0,
            height: 1.8,
        }
    }
}

/// Smoothed in three.js space, as the web player does.
pub(crate) struct FpvState {
    pub(crate) position: Vec3,
    pub(crate) rotation: Quat,
    /// Its +Z axis is the 360 levels' back direction.
    pub(crate) rig: Quat,
    pub(crate) snap: bool,
    pub(crate) last: f64,
}

impl Default for FpvState {
    fn default() -> FpvState {
        FpvState {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            rig: Quat::IDENTITY,
            snap: true,
            last: 0.0,
        }
    }
}

/// three.js r95 Euler.setFromQuaternion(q, 'XYZ'): through the rotation matrix, gimbal threshold
/// 0.99999.
pub(crate) fn three_euler_xyz(q: Quat) -> Vec3 {
    let m = glam::Mat3::from_quat(q);
    let (m11, m12, m13) = (m.x_axis.x, m.y_axis.x, m.z_axis.x);
    let (m22, m23) = (m.y_axis.y, m.z_axis.y);
    let (m32, m33) = (m.y_axis.z, m.z_axis.z);
    let y = m13.clamp(-1.0, 1.0).asin();
    if m13.abs() < 0.99999 {
        Vec3::new((-m23).atan2(m33), y, (-m12).atan2(m11))
    } else {
        Vec3::new(m32.atan2(m22), y, 0.0)
    }
}

/// three.js Quaternion.setFromEuler(Euler(x, y, z, 'XYZ')).
pub(crate) fn three_quat_xyz(e: Vec3) -> Quat {
    Quat::from_rotation_x(e.x) * Quat::from_rotation_y(e.y) * Quat::from_rotation_z(e.z)
}

impl Player {
    pub fn set_camera_mode(&mut self, mode: u32) {
        let mode = match mode {
            0 => CameraMode::Free,
            1 => CameraMode::FirstPerson,
            _ => CameraMode::Head,
        };
        if mode != self.camera_mode {
            self.fpv_state.snap = true;
            self.follow_360_state = None;
        }
        self.camera_mode = mode;
    }

    pub fn set_follow_360(&mut self, on: bool) {
        if on != self.follow_360 {
            self.follow_360_state = None;
        }
        self.follow_360 = on;
    }

    pub fn is_rotation_mode(&self) -> bool {
        self.session.as_ref().is_some_and(|s| {
            let level = s.game.level();
            level.rotation_mode || level.notes.iter().any(|n| n.rotation != 0)
        })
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
        let degrees = |angle: f32| {
            if angle.is_finite() {
                angle.clamp(-180.0, 180.0)
            } else {
                0.0
            }
        };
        self.fpv = Fpv {
            x_offset,
            y_offset,
            z_offset,
            x_rotation,
            y_rotation: degrees(y_rotation),
            z_rotation: degrees(z_rotation),
            position_smoothing,
            rotation_smoothing,
            force_upright,
            fov: fov.clamp(10.0, 150.0),
            upright_tilt: degrees(upright_tilt),
        };
    }

    pub fn set_preview_player(&mut self, fov: f32, z_offset: f32, x_rotation: f32, height: f32) {
        let default = PreviewPlayer::default();
        let degrees = |angle: f32| {
            if angle.is_finite() {
                angle.clamp(-180.0, 180.0)
            } else {
                default.x_rotation
            }
        };
        let height = if height.is_finite() {
            height.clamp(1.2, 2.4)
        } else {
            default.height
        };
        let changed = self.preview_player.height != height;
        self.preview_player = PreviewPlayer {
            fov: fov.clamp(10.0, 150.0),
            z_offset,
            x_rotation: degrees(x_rotation),
            height,
        };
        if changed {
            self.apply_preview_height();
        }
    }

    pub fn snap_camera(&mut self) {
        self.fpv_state.snap = true;
        self.follow_360_state = None;
    }

    /// A render's clock (ms) for camera smoothing and the mods' frame rate; None: the wall clock.
    pub fn set_frame_clock(&mut self, ms: Option<f64>) {
        self.frame_clock = ms.filter(|ms| ms.is_finite());
    }

    pub(crate) fn frame_now(&self) -> f64 {
        self.frame_clock.unwrap_or_else(crate::hooks::now_ms)
    }

    pub fn camera_state(&self) -> Vec<f32> {
        let camera = &self.renderer.camera;
        let hud = self.session.as_ref().map_or(0.0, |s| s.spawn_rotation);
        vec![
            camera.position.x,
            camera.position.y,
            camera.position.z,
            camera.rotation.x,
            camera.rotation.y,
            camera.rotation.z,
            camera.rotation.w,
            camera.fov_y,
            hud,
        ]
    }

    pub fn set_free_camera(&mut self, x: f32, y: f32, z: f32, yaw: f32, pitch: f32, fov: f32) {
        let camera = &mut self.renderer.camera;
        camera.position = Vec3::new(x, y, z);
        camera.rotation =
            Quat::from_euler(EulerRot::YXZ, yaw.to_radians(), pitch.to_radians(), 0.0);
        camera.fov_y = fov.clamp(10.0, 150.0);
    }

    pub fn recorded_camera(&self) -> Option<bsr_engine::Camera> {
        let session = self.session.as_ref()?;
        let mut camera = self.renderer.camera;
        let head = session.frame.head;
        (camera.position, camera.rotation) = match session.frame.player {
            Some(p) => (
                p.transform_point3(head.position),
                bsr_game::heck::noodle::matrix_rotation(&p) * head.rotation,
            ),
            None => (head.position, head.rotation),
        };
        Some(camera)
    }

    pub fn camera_pose(&self) -> Vec<f32> {
        let camera = &self.renderer.camera;
        let f = camera.rotation * Vec3::Z;
        let yaw = f.x.atan2(f.z).to_degrees();
        let pitch = (-f.y).clamp(-1.0, 1.0).asin().to_degrees();
        vec![
            camera.position.x,
            camera.position.y,
            camera.position.z,
            yaw,
            pitch,
            camera.fov_y,
        ]
    }
}

/// The web player's first-person camera, computed in three.js space: Camera2's smoothing (lerp /
/// slerp by min(dt · smoothing, 1)), the rig at Euler(x, y + π, -z + π), the camera in it at
/// rotation "0 0 -1".
#[allow(clippy::too_many_arguments)]
pub(crate) fn first_person(
    state: &mut FpvState,
    fpv: &Fpv,
    camera: &mut bsr_engine::Camera,
    position: Vec3,
    rotation: Quat,
    rotation_mode: bool,
    upright: Option<(f32, f32)>,
    now: f64,
) {
    use std::f32::consts::PI;
    let mut target = Vec3::new(position.x, position.y, -position.z);
    let head = Quat::from_xyzw(rotation.w, rotation.z, rotation.y, rotation.x);
    if rotation_mode {
        let back = (state.rig * Vec3::Z).normalize_or_zero();
        let right = Vec3::new(back.z, 0.0, -back.x);
        target.x += back.x * fpv.z_offset + right.x * fpv.x_offset;
        target.z += back.z * fpv.z_offset + right.z * fpv.x_offset;
    } else {
        target.x += fpv.x_offset;
        target.z += fpv.z_offset;
    }
    target.y += fpv.y_offset;
    if state.snap {
        state.position = target;
        state.rotation = head;
        state.snap = false;
    } else {
        let dt = ((now - state.last) / 1000.0).max(0.0) as f32;
        state.position = state
            .position
            .lerp(target, (dt * fpv.position_smoothing).min(1.0));
        state.rotation = state
            .rotation
            .slerp(head, (dt * fpv.rotation_smoothing).min(1.0));
    }
    state.last = now;
    let mut e = three_euler_xyz(state.rotation);
    let mut tilt = 0.0;
    match upright {
        Some((x, z)) if fpv.force_upright => {
            e.x += x;
            e.z += z;
            tilt = fpv.upright_tilt;
        }
        _ => e.x += fpv.x_rotation * 0.017453,
    }
    state.rig = three_quat_xyz(Vec3::new(e.x, e.y + PI, -e.z + PI));
    if tilt != 0.0 {
        state.rig *= Quat::from_rotation_x(tilt * 0.017453);
    }
    let turn_right = Quat::from_rotation_y(-fpv.y_rotation.to_radians());
    let tilt_right = Quat::from_rotation_z(-fpv.z_rotation.to_radians());
    let q = turn_right * state.rig * tilt_right * Quat::from_rotation_z(-1f32.to_radians());
    camera.position = Vec3::new(state.position.x, state.position.y, -state.position.z);
    camera.rotation = Quat::from_xyzw(-q.x, -q.y, q.z, q.w).normalize();
    camera.fov_y = fpv.fov;
}

/// As BeatLeader's replayer: the player track applies after the smoothing.
#[allow(clippy::too_many_arguments)]
pub(crate) fn first_person_on_track(
    state: &mut FpvState,
    fpv: &Fpv,
    camera: &mut bsr_engine::Camera,
    head: bsr_game::Pose,
    player: Option<glam::Mat4>,
    rotation_mode: bool,
    upright: Option<(f32, f32)>,
    now: f64,
) {
    first_person(
        state,
        fpv,
        camera,
        head.position,
        head.rotation,
        rotation_mode,
        upright,
        now,
    );
    if let Some(p) = player {
        camera.position = p.transform_point3(camera.position);
        camera.rotation =
            (bsr_game::heck::noodle::matrix_rotation(&p) * camera.rotation).normalize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A settings default as f32, from defaults.rs (the single source of truth).
    fn setting_default(key: &str) -> f32 {
        let defaults =
            bsr_shell_core::settings::defaults(bsr_shell_core::settings::Device::DESKTOP);
        bsr_shell_core::json::obj_get(&defaults, key)
            .and_then(bsr_shell_core::json::Json::as_f64)
            .unwrap_or_else(|| panic!("defaults.rs has no {key}")) as f32
    }

    #[test]
    fn first_person_follows_a_track_jump_at_once() {
        let fpv = Fpv::default();
        let mut state = FpvState::default();
        let mut camera = bsr_engine::Camera::default();
        let head = bsr_game::Pose {
            position: Vec3::new(0.1, 1.7, -0.2),
            rotation: Quat::from_rotation_y(0.3),
        };
        let far = glam::Mat4::from_translation(Vec3::new(4_165_241.5, 0.0, 0.0));
        first_person_on_track(
            &mut state,
            &fpv,
            &mut camera,
            head,
            Some(glam::Mat4::IDENTITY),
            false,
            None,
            1000.0,
        );
        first_person_on_track(
            &mut state,
            &fpv,
            &mut camera,
            head,
            Some(glam::Mat4::IDENTITY),
            false,
            None,
            1016.7,
        );
        let room = camera;
        first_person_on_track(
            &mut state,
            &fpv,
            &mut camera,
            head,
            Some(far),
            false,
            None,
            1033.3,
        );
        assert!(
            (camera.position.x - (4_165_241.5 + room.position.x)).abs() <= 0.25,
            "x {}",
            camera.position.x
        );
        assert_eq!(
            (camera.position.y, camera.position.z),
            (room.position.y, room.position.z)
        );
        assert!(camera.rotation.dot(room.rotation).abs() > 0.999_999);
        first_person_on_track(
            &mut state,
            &fpv,
            &mut camera,
            head,
            Some(glam::Mat4::IDENTITY),
            false,
            None,
            1050.0,
        );
        assert!((camera.position - room.position).length() < 1e-5);
        let track = glam::Mat4::from_scale_rotation_translation(
            Vec3::splat(2.0),
            Quat::from_rotation_y(1.0),
            Vec3::new(10.0, 0.0, 5.0),
        );
        first_person_on_track(
            &mut state,
            &fpv,
            &mut camera,
            head,
            Some(track),
            false,
            None,
            1066.7,
        );
        assert!((camera.position - track.transform_point3(room.position)).length() < 1e-4);
        assert!(
            camera
                .rotation
                .dot(Quat::from_rotation_y(1.0) * room.rotation)
                .abs()
                > 0.999_999
        );
        let mut st2 = FpvState::default();
        let mut plain = bsr_engine::Camera::default();
        first_person(
            &mut st2,
            &fpv,
            &mut plain,
            head.position,
            head.rotation,
            false,
            None,
            1000.0,
        );
        let mut st3 = FpvState::default();
        let mut on = bsr_engine::Camera::default();
        first_person_on_track(&mut st3, &fpv, &mut on, head, None, false, None, 1000.0);
        assert_eq!((plain.position, plain.rotation), (on.position, on.rotation));
    }

    #[test]
    fn rotation_offsets_turn_and_tilt_to_the_right() {
        let view = |head: Quat, y_rotation: f32, z_rotation: f32, force_upright: bool| {
            let fpv = Fpv {
                y_rotation,
                z_rotation,
                force_upright,
                ..Fpv::default()
            };
            let mut camera = bsr_engine::Camera::default();
            first_person(
                &mut FpvState::default(),
                &fpv,
                &mut camera,
                Vec3::new(0.0, 1.7, 0.0),
                head,
                false,
                Some((0.0, 0.0)),
                0.0,
            );
            (
                camera.rotation * Vec3::Z,
                camera.rotation * Vec3::Y,
                camera.position,
            )
        };
        let near = |a: Vec3, b: Vec3| (a - b).length() < 1e-5;
        for force_upright in [false, true] {
            let (forward, up, position) = view(Quat::IDENTITY, 0.0, 0.0, force_upright);
            assert!(near(forward, Vec3::Z), "{forward}");
            let (right, _, turned_position) = view(Quat::IDENTITY, 90.0, 0.0, force_upright);
            assert!(near(right, Vec3::X), "{right}");
            assert_eq!(turned_position, position);
            let (left, ..) = view(Quat::IDENTITY, -90.0, 0.0, force_upright);
            assert!(near(left, -Vec3::X), "{left}");
            let (tilted_forward, tilted_up, _) = view(Quat::IDENTITY, 0.0, 30.0, force_upright);
            assert!(near(tilted_forward, forward), "{tilted_forward}");
            let (sin, cos) = (30f32 + 1.0).to_radians().sin_cos();
            assert!(
                near(tilted_up, Vec3::new(sin, cos, 0.0)),
                "{tilted_up} {up}"
            );
        }
        let down = Quat::from_rotation_x(30f32.to_radians());
        let (forward, up, _) = view(down, 0.0, 0.0, false);
        let (turned_forward, turned_up, _) = view(down, 60.0, 0.0, false);
        assert!((turned_forward.y - forward.y).abs() < 1e-5);
        assert!((turned_up.y - up.y).abs() < 1e-5);
        assert!(turned_forward.x > 0.5, "{turned_forward}");
    }

    #[test]
    fn position_offsets_move_the_camera_right_up_and_back() {
        let place = |rig: Quat, rotation_mode: bool| {
            let fpv = Fpv {
                x_offset: 0.3,
                y_offset: 0.2,
                z_offset: 1.0,
                ..Fpv::default()
            };
            let mut state = FpvState {
                rig,
                ..FpvState::default()
            };
            let mut camera = bsr_engine::Camera::default();
            first_person(
                &mut state,
                &fpv,
                &mut camera,
                Vec3::new(0.0, 1.7, 0.0),
                Quat::IDENTITY,
                rotation_mode,
                None,
                0.0,
            );
            camera.position
        };
        let near = |a: Vec3, b: Vec3| (a - b).length() < 1e-5;
        for rotation_mode in [false, true] {
            let position = place(Quat::IDENTITY, rotation_mode);
            assert!(near(position, Vec3::new(0.3, 1.9, -1.0)), "{position}");
        }
        let facing_left = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let position = place(facing_left, false);
        assert!(near(position, Vec3::new(0.3, 1.9, -1.0)), "{position}");
        let position = place(facing_left, true);
        assert!(near(position, Vec3::new(1.0, 1.9, 0.3)), "{position}");
    }

    /// The preview's Player camera offsets, as place_head_camera applies them: behind the head
    /// along its facing, and x rotation tilting up (the FPV convention).
    #[test]
    fn preview_player_offsets_move_behind_and_tilt_up() {
        let head = Vec3::new(0.0, 1.7, 0.0);
        let facing = Quat::from_rotation_y(1.0);
        let player = PreviewPlayer {
            z_offset: 2.0,
            x_rotation: 30.0,
            ..PreviewPlayer::default()
        };
        let mut position = head;
        let mut rotation = facing;
        position -= rotation * Vec3::Z * player.z_offset;
        rotation *= Quat::from_rotation_x(-player.x_rotation.to_radians());
        let near = |a: Vec3, b: Vec3| (a - b).length() < 1e-5;
        let expected = head - facing * Vec3::Z * 2.0;
        assert!(near(position, expected), "{position} {expected}");
        let forward = rotation * Vec3::Z;
        let back = facing * Vec3::Z;
        let (sin, cos) = 30f32.to_radians().sin_cos();
        assert!(near(forward, back * cos + Vec3::Y * sin), "{forward}");
        assert!(
            forward.y > 0.0,
            "positive x rotation should look up: {forward}"
        );
    }

    #[test]
    fn preview_player_defaults_match_the_settings_defaults() {
        let player = PreviewPlayer::default();
        assert_eq!(player.fov, setting_default("playerFov"));
        assert_eq!(player.z_offset, setting_default("playerZPosition"));
        assert_eq!(player.x_rotation, setting_default("playerXRotation"));
        assert_eq!(player.height, setting_default("playerHeight"));
    }

    #[test]
    fn fpv_defaults_match_the_settings_defaults() {
        let fpv = Fpv::default();
        assert_eq!(fpv.x_offset, setting_default("cameraXPosition"));
        assert_eq!(fpv.y_offset, setting_default("cameraYPosition"));
        assert_eq!(fpv.z_offset, setting_default("cameraZPosition"));
        assert_eq!(fpv.x_rotation, setting_default("cameraXRotation"));
        assert_eq!(fpv.y_rotation, setting_default("cameraYRotation"));
        assert_eq!(fpv.z_rotation, setting_default("cameraZRotation"));
        assert_eq!(fpv.position_smoothing, setting_default("cameraPositionSmoothing"));
        assert_eq!(fpv.rotation_smoothing, setting_default("cameraRotationSmoothing"));
        assert_eq!(
            fpv.force_upright,
            bsr_shell_core::json::obj_get(
                &bsr_shell_core::settings::defaults(bsr_shell_core::settings::Device::DESKTOP),
                "forceForwardLookDirection",
            )
            .is_some_and(bsr_shell_core::json::Json::truthy)
        );
        assert_eq!(fpv.fov, setting_default("fov"));
        assert_eq!(fpv.upright_tilt, setting_default("cameraUprightTilt"));
    }
}
