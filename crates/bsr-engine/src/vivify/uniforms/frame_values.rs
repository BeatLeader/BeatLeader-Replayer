use super::*;

/// [0] GL: the GLSL path, [1] D3D: the DXBC path.
pub(in crate::vivify) struct FrameValues {
    pub(in crate::vivify) view: Mat4,
    pub(in crate::vivify) view_inv: Mat4,
    pub(in crate::vivify) proj: [Mat4; 2],
    pub(super) proj_inv: [Mat4; 2],
    pub(in crate::vivify) vp: [Mat4; 2],
    pub(super) vp_inv: [Mat4; 2],
    pub(in crate::vivify) cam_proj: Mat4,
    pub(in crate::vivify) cam_proj_inv: Mat4,
    /// unity_WorldToCamera: the view matrix with z negated (+z forward)
    pub(in crate::vivify) cam_view: Mat4,
    pub(in crate::vivify) cam_view_inv: Mat4,
}

/// GL.GetGPUProjectionMatrix(p, true) on D3D11: y flipped, clip z mapped to reversed [0, w].
pub(in crate::vivify) fn d3d_projection(gl: Mat4) -> Mat4 {
    let f = Mat4::from_cols(
        Vec4::new(1.0, 0.0, 0.0, 0.0),
        Vec4::new(0.0, -1.0, 0.0, 0.0),
        Vec4::new(0.0, 0.0, -0.5, 0.0),
        Vec4::new(0.0, 0.0, 0.5, 1.0),
    );
    f * gl
}

pub(in crate::vivify) fn gl_perspective(sx: f32, sy: f32, near: f32, far: f32) -> Mat4 {
    Mat4::from_cols(
        Vec4::new(sx, 0.0, 0.0, 0.0),
        Vec4::new(0.0, sy, 0.0, 0.0),
        Vec4::new(0.0, 0.0, -(far + near) / (far - near), -1.0),
        Vec4::new(0.0, 0.0, -2.0 * far * near / (far - near), 0.0),
    )
}

pub(in crate::vivify) fn gl_ortho(hw: f32, hh: f32, near: f32, far: f32) -> Mat4 {
    Mat4::from_cols(
        Vec4::new(1.0 / hw, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 1.0 / hh, 0.0, 0.0),
        Vec4::new(0.0, 0.0, -2.0 / (far - near), 0.0),
        Vec4::new(0.0, 0.0, -(far + near) / (far - near), 1.0),
    )
}

impl FrameValues {
    pub(in crate::vivify) fn new(inp: &FrameInputs) -> FrameValues {
        let p_gl = inp.proj_gl;
        let p_d3d = d3d_projection(p_gl);
        let vp = [p_gl * inp.view_rh, p_d3d * inp.view_rh];
        let cam_view = Mat4::from_scale(Vec3::new(1.0, 1.0, -1.0)) * inp.view_rh;
        FrameValues {
            view: inp.view_rh,
            view_inv: inp.view_rh.inverse(),
            proj: [p_gl, p_d3d],
            proj_inv: [p_gl.inverse(), p_d3d.inverse()],
            vp_inv: [vp[0].inverse(), vp[1].inverse()],
            vp,
            cam_proj: p_gl,
            cam_proj_inv: p_gl.inverse(),
            cam_view,
            cam_view_inv: cam_view.inverse(),
        }
    }

    /// Unity sets the UnityPerCameraRare matrices per camera; Graphics.Blit's GL.LoadOrtho keeps
    /// them.
    pub(in crate::vivify) fn with_camera(self, camera: &FrameInputs) -> FrameValues {
        let c = FrameValues::new(camera);
        FrameValues {
            cam_proj: c.cam_proj,
            cam_proj_inv: c.cam_proj_inv,
            cam_view: c.cam_view,
            cam_view_inv: c.cam_view_inv,
            ..self
        }
    }
}
