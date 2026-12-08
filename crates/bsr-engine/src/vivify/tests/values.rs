use super::*;

/// unity_WorldToCamera / unity_CameraToWorld are in Unity's camera space (+z forward); a Blit keeps
/// them.
#[test]
fn camera_own_matrices() {
    let rot = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    let pos = Vec3::new(1.0, 2.0, 3.0);
    let forward = rot * Vec3::Z;
    let view = Mat4::from_rotation_translation(rot, pos).inverse();
    let (fy, aspect, n, f) = (1.0 / 30f32.to_radians().tan(), 16.0 / 9.0, 0.3f32, 100.0f32);
    let proj_gl = Mat4::from_cols(
        Vec4::new(fy / aspect, 0.0, 0.0, 0.0),
        Vec4::new(0.0, fy, 0.0, 0.0),
        Vec4::new(0.0, 0.0, -(f + n) / (f - n), -1.0),
        Vec4::new(0.0, 0.0, -2.0 * f * n / (f - n), 0.0),
    );
    let inp = FrameInputs {
        view_rh: Mat4::from_scale(Vec3::new(1.0, 1.0, -1.0)) * view,
        proj_gl,
        eye: pos,
        shader_time: 0.0,
        dt: 0.0,
        near: 0.3,
        far: 100.0,
        ortho: [0.0; 4],
    };
    let fv = FrameValues::new(&inp);
    assert!(fv
        .cam_view_inv
        .transform_vector3(Vec3::Z)
        .abs_diff_eq(forward, 1e-5));
    assert!(fv
        .cam_view_inv
        .transform_point3(Vec3::ZERO)
        .abs_diff_eq(pos, 1e-5));
    assert!(fv
        .cam_view
        .transform_point3(pos + forward)
        .abs_diff_eq(Vec3::Z, 1e-5));
    assert!(fv
        .view_inv
        .transform_vector3(-Vec3::Z)
        .abs_diff_eq(forward, 1e-5));
    let ortho = Mat4::from_cols(
        Vec4::new(2.0, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 2.0, 0.0, 0.0),
        Vec4::new(0.0, 0.0, 0.0, 0.0),
        Vec4::new(-1.0, -1.0, 0.0, 1.0),
    );
    let blit = FrameValues::new(&FrameInputs {
        view_rh: Mat4::IDENTITY,
        proj_gl: ortho,
        ..inp
    })
    .with_camera(&inp);
    assert_eq!(blit.view, Mat4::IDENTITY);
    assert!(
        blit.cam_proj.abs_diff_eq(proj_gl, 1e-6)
            && blit.cam_proj_inv.abs_diff_eq(proj_gl.inverse(), 1e-5)
    );
    assert!(
        blit.cam_view_inv.abs_diff_eq(fv.cam_view_inv, 1e-6)
            && blit.cam_view.abs_diff_eq(fv.cam_view, 1e-6)
    );
    let v = blit.cam_proj_inv * Vec4::new(0.0, 0.0, 0.0, 1.0);
    let ray = blit
        .cam_view_inv
        .transform_vector3(Vec3::new(v.x, v.y, -v.z));
    assert!(ray.is_finite() && ray.normalize().abs_diff_eq(forward, 1e-5));
}

#[test]
fn device_errors_on_one_line() {
    let fxc = "Validation Error\n\nCaused by:\n  In Device::create_render_pipeline, label = 'vivify X #1'\n    Internal error in ShaderStages(FRAGMENT) shader: FXC D3DCompile error (Unspecified error (0x80004005)): C:\\a\\X(174,24-46): warning X3570: gradient instruction used in a loop\nC:\\a\\X(169,17-28): error X3511: unable to unroll loop, loop does not appear to terminate in a timely manner (289 iterations)\n";
    assert_eq!(one_line(fxc), "Internal error in ShaderStages(FRAGMENT) shader: error X3511: unable to unroll loop, loop does not appear to terminate in a timely manner (289 iterations)");
    assert_eq!(one_line("Validation Error\n\nCaused by:\n  In Device::create_shader_module\n    Shader 'x' parsing error"), "Shader 'x' parsing error");
}

#[test]
fn euler_round_trip() {
    for e in [
        [10.0f32, 20.0, 30.0],
        [-45.0, 90.0 - 1.0, 5.0],
        [0.0, -170.0, 60.0],
    ] {
        let back = euler_of(euler(e));
        let q1 = euler(e);
        let q2 = euler(back);
        assert!(q1.dot(q2).abs() > 0.9999, "{e:?} -> {back:?}");
    }
}
