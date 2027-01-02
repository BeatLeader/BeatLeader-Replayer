//! The JS player's orthographic side views (Back, Right, Top), composited over the frame by depth
//! coverage: out = view + (1 − coverage) · frame; with the Bloom on, the composite applies the
//! MainEffect's local self-glow.

use glam::{Mat4, Quat, Vec3, Vec4};

mod composite;
mod targets;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) use composite::composite_source;
use composite::Composite;
use targets::{Blit, MainQuarter, ViewTargets};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SideView {
    pub enabled: bool,
    /// Metres (the "zoom").
    pub frustum: f32,
    /// Metres (the "render distance").
    pub far: f32,
    /// Metres along the camera's own screen right and up.
    pub pan: [f32; 2],
}

impl SideView {
    /// The JS player's defaults.
    pub const BACK: SideView = SideView {
        enabled: false,
        frustum: 1.4,
        far: 25.0,
        pan: [0.0; 2],
    };
    pub const RIGHT: SideView = SideView {
        enabled: false,
        frustum: 2.0,
        far: 10.0,
        pan: [0.0; 2],
    };
    pub const TOP: SideView = SideView {
        enabled: false,
        frustum: 2.4,
        far: 10.0,
        pan: [0.0; 2],
    };
}

/// Back, Right, Top: also the draw order.
pub const VIEW_COUNT: usize = 3;
/// The free view's slot, after them.
pub const FREE_VIEW: usize = VIEW_COUNT;
pub(crate) const SLOTS: usize = VIEW_COUNT + 1;
const ASPECT: f32 = 1.333;
const NEAR: f32 = 0.005;

/// (position, rotation, viewport corner: 0 top left, 1 top right, 2 bottom right, 3 bottom left),
/// Unity space.
fn placement(view: usize) -> (Vec3, Quat, u32) {
    match view {
        // looking +Z
        0 => (Vec3::new(0.0, 1.4, -4.0), Quat::IDENTITY, 2),
        // looking -X, screen right toward +Z
        1 => (
            Vec3::new(2.0, 1.4, 0.0),
            Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2),
            1,
        ),
        // looking down, screen up toward +Z
        _ => (
            Vec3::new(0.0, 4.0, 0.0),
            Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
            3,
        ),
    }
}

/// An orthographic view over the whole canvas, turned freely around what it looks at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FreeView {
    pub target: Vec3,
    /// Degrees: 0 looks the way the player does (+Z), 90 to their right (+X).
    pub yaw: f32,
    /// Degrees: 90 looks straight down.
    pub pitch: f32,
    /// Metres from the middle of the canvas to its top.
    pub half_height: f32,
    /// Metres drawn in front of the target and behind it.
    pub depth: f32,
    /// Leaves the environment out.
    pub objects_only: bool,
}

impl FreeView {
    pub fn rotation(&self) -> Quat {
        Quat::from_rotation_y(self.yaw.to_radians())
            * Quat::from_rotation_x(self.pitch.to_radians())
    }

    fn camera(&self, width: u32, height: u32) -> Option<ViewCamera> {
        if width < 2 || height < 2 {
            return None;
        }
        let rotation = self.rotation();
        let depth = self.depth.clamp(0.05, 500.0);
        let position = self.target - rotation * Vec3::Z * (depth + NEAR);
        let half = self.half_height.clamp(0.005, 100.0);
        let far = 2.0 * depth + NEAR;
        Some(ViewCamera {
            view: Mat4::from_rotation_translation(rotation, position).inverse(),
            proj: ortho_projection(half * width as f32 / height as f32, half, NEAR, far),
            position,
            near: NEAR,
            far,
            rect: [0, 0, width, height],
        })
    }
}

pub struct ViewCamera {
    pub view: Mat4,
    pub proj: Mat4,
    pub position: Vec3,
    pub near: f32,
    pub far: f32,
    /// Output pixels: x, y (from the top), width, height.
    pub rect: [u32; 4],
}

impl ViewCamera {
    /// Unity's UNITY_MATRIX_V[2].xyz while unity_OrthoParams.w is 1; negated: this view space looks
    /// down +Z.
    pub fn backward(&self) -> Vec3 {
        -Vec3::new(self.view.x_axis.z, self.view.y_axis.z, self.view.z_axis.z).normalize()
    }
}

/// Reversed Z.
pub fn ortho_projection(half_w: f32, half_h: f32, near: f32, far: f32) -> Mat4 {
    let r = 1.0 / (far - near).max(1e-6);
    Mat4::from_cols(
        Vec4::new(1.0 / half_w, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 1.0 / half_h, 0.0, 0.0),
        Vec4::new(0.0, 0.0, -r, 0.0),
        Vec4::new(0.0, 0.0, far * r, 1.0),
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EditorOverrides {
    pub near: Option<f32>,
    pub far: Option<f32>,
    pub fade: Option<[f32; 2]>,
    pub hide_spawn_glow: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct PreviewCamera {
    pub view: Mat4,
    pub proj: Mat4,
    pub position: Vec3,
    pub near: f32,
    pub far: f32,
    pub fade: [f32; 2],
    /// Output pixels: x, y (from the top), width, height.
    pub rect: [u32; 4],
    /// Rendered pixels per output pixel.
    pub resolution: f32,
}

pub struct SideViews {
    pub views: [Option<SideView>; VIEW_COUNT],
    pub fullscreen: Option<usize>,
    /// Drawn alone while it is on.
    pub free: Option<FreeView>,
    pub widths: [f32; VIEW_COUNT],
    pub editor: [EditorOverrides; VIEW_COUNT],
    targets: [Option<ViewTargets>; SLOTS],
    preview_target: Option<ViewTargets>,
    composite: Option<Composite>,
    main_quarter: Option<MainQuarter>,
    blit: Option<Blit>,
}

impl Default for SideViews {
    fn default() -> Self {
        Self {
            views: [None; VIEW_COUNT],
            fullscreen: None,
            free: None,
            widths: [0.25; VIEW_COUNT],
            editor: Default::default(),
            targets: Default::default(),
            preview_target: None,
            composite: None,
            main_quarter: None,
            blit: None,
        }
    }
}

impl SideViews {
    pub fn has_preview(&self) -> bool {
        self.preview_target.is_some()
    }

    /// 0 Back, 1 Right, 2 Top; None or disabled: not drawn.
    pub fn set(&mut self, index: usize, view: SideView) {
        if index < VIEW_COUNT {
            self.views[index] = Some(view).filter(|v| v.enabled && v.frustum > 0.0 && v.far > NEAR);
            if self.views[index].is_none() {
                self.targets[index] = None;
            }
        }
    }

    pub fn any(&self) -> bool {
        self.free.is_some() || self.views.iter().any(Option::is_some)
    }

    pub fn fullscreen_view(&self) -> Option<usize> {
        if self.free.is_some() {
            return Some(FREE_VIEW);
        }
        self.fullscreen
            .filter(|&i| self.views.get(i).is_some_and(Option::is_some))
    }

    /// The top-left quarter under a fullscreen side view; None while the main view is fullscreen.
    pub fn main_rect(&self, width: u32, height: u32) -> Option<[u32; 4]> {
        self.fullscreen_view()?;
        Some([
            0,
            0,
            ((width as f32 / 4.0).round() as u32).max(1),
            ((height as f32 / 4.0).round() as u32).max(1),
        ])
    }

    pub fn order(&self) -> Vec<usize> {
        if self.free.is_some() {
            return vec![FREE_VIEW];
        }
        let full = self.fullscreen_view();
        full.into_iter()
            .chain((0..VIEW_COUNT).filter(|&i| Some(i) != full))
            .collect()
    }

    /// None: off or too small.
    pub fn camera(&self, index: usize, width: u32, height: u32) -> Option<ViewCamera> {
        if index == FREE_VIEW {
            return self.free?.camera(width, height);
        }
        let v = self.views.get(index).copied().flatten()?;
        let (mut position, rotation, corner) = placement(index);
        if v.pan != [0.0; 2] {
            position += rotation * Vec3::new(v.pan[0], v.pan[1], 0.0);
        }
        let editor = self.editor[index];
        let near = editor.near.unwrap_or(NEAR).max(NEAR);
        let far = editor.far.unwrap_or(v.far).max(near + 0.01);
        let view = Mat4::from_rotation_translation(rotation, position).inverse();
        if self.fullscreen_view() == Some(index) {
            // a centred viewport of the aspect covering the canvas (landscape: height x aspect
            // wide, cut at the sides)
            let (cw, ch) = (width as f32, height as f32);
            let (vx, vy, vw, vh) = if cw > ch {
                (-(ch * ASPECT - cw) / 2.0, 0.0, ch * ASPECT, ch)
            } else {
                (0.0, -(cw / ASPECT - ch) / 2.0, cw, cw / ASPECT)
            };
            let (x0, y0) = (vx.max(0.0).round(), vy.max(0.0).round());
            let (x1, y1) = ((vx + vw).min(cw).round(), (vy + vh).min(ch).round());
            let (w, h) = (x1 - x0, y1 - y0);
            if w < 2.0 || h < 2.0 {
                return None;
            }
            let proj = ortho_projection(v.frustum * w / vw, v.frustum / ASPECT * h / vh, near, far);
            return Some(ViewCamera {
                view,
                proj,
                position,
                near,
                far,
                rect: [x0 as u32, y0 as u32, w as u32, h as u32],
            });
        }
        let w = (width as f32 * self.widths[index].clamp(0.1, 0.75)).round();
        let h = (w / ASPECT).round();
        if w < 2.0 || h < 2.0 {
            return None;
        }
        let (x, y) = match corner {
            0 => (0.0, 0.0),
            1 => (width as f32 - w, 0.0),
            2 => (width as f32 - w, height as f32 - h),
            _ => (0.0, height as f32 - h),
        };
        let proj = ortho_projection(v.frustum, v.frustum / ASPECT, near, far);
        Some(ViewCamera {
            view,
            proj,
            position,
            near,
            far,
            rect: [x.max(0.0) as u32, y.max(0.0) as u32, w as u32, h as u32],
        })
    }
}
