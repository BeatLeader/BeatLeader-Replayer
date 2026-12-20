use crate::session::eye_tracking;
use crate::{viewer, Player};

impl Player {
    pub fn set_side_view(
        &mut self,
        index: u32,
        enabled: bool,
        frustum: f32,
        far: f32,
        pan_x: f32,
        pan_y: f32,
    ) {
        let ok = |v: f32, d: f32| if v.is_finite() && v > 0.0 { v } else { d };
        let pan = |v: f32| {
            if v.is_finite() {
                v.clamp(-50.0, 50.0)
            } else {
                0.0
            }
        };
        self.renderer.side_views.set(
            index as usize,
            bsr_engine::side_views::SideView {
                enabled,
                frustum: ok(frustum, 1.8),
                far: ok(far, 10.0),
                pan: [pan(pan_x), pan(pan_y)],
            },
        );
    }

    pub fn set_side_view_fullscreen(&mut self, index: i32) {
        self.renderer.side_views.fullscreen = usize::try_from(index)
            .ok()
            .filter(|&i| i < bsr_engine::side_views::VIEW_COUNT);
    }

    pub fn set_side_view_scale(&mut self, index: u32, scale: f32) {
        let i = index as usize;
        if i < bsr_engine::side_views::VIEW_COUNT && scale.is_finite() {
            self.renderer.side_views.size_scale[i] = scale.clamp(0.10, 0.75);
        }
    }

    pub fn set_trail_style(
        &mut self,
        kind: u32,
        length: f32,
        good: &[f32],
        bad: &[f32],
        cover: f32,
        tip: bool,
    ) {
        let c = |v: &[f32]| {
            [
                v.first().copied().unwrap_or(0.0),
                v.get(1).copied().unwrap_or(0.0),
                v.get(2).copied().unwrap_or(0.0),
            ]
        };
        let cover = if cover.is_finite() {
            cover.clamp(0.01, 1.0)
        } else {
            1.0
        };
        self.trail_style = viewer::TrailStyle {
            kind: if kind <= 3 { kind } else { 0 },
            length: if length.is_finite() { length } else { 20.0 },
            good: c(good),
            bad: c(bad),
            cover,
            tip,
        };
        self.renderer.objects.trail_styled = self.trail_style.kind != 0;
        if self.trail_style.kind == 0 && !tip {
            self.renderer.overlay.trails.clear();
            self.renderer.overlay.trail_style = None;
        }
    }

    pub fn set_debug_views(
        &mut self,
        hitboxes: bool,
        axes: bool,
        headset: f32,
        gaze: bool,
        gaze_smoothing_ms: f32,
    ) {
        self.debug = viewer::DebugViews {
            hitboxes,
            axes,
            headset: headset.clamp(0.0, 1.0),
            gaze,
            gaze_smoothing: (gaze_smoothing_ms / 1000.0).max(0.0),
        };
        if !self.debug.any() {
            self.renderer.overlay.lines.clear();
            self.renderer.overlay.tris.clear();
        }
    }

    pub fn set_headset_model(&mut self, obj: &str) {
        let mesh = viewer::HeadsetMesh::parse(obj);
        self.renderer
            .objects
            .set_headset_mesh(&self.gpu.device, &self.gpu.queue, &mesh.vertices());
        self.headset = Some(mesh);
    }

    pub fn has_eye_tracking(&mut self) -> bool {
        let Some(session) = &mut self.session else {
            return false;
        };
        eye_tracking(session).is_some()
    }

    pub fn has_tricks(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| s.replay.custom_data("reesabers:tricks-replay").is_some())
    }
}
