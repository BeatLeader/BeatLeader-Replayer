use bsr_shell_core::number::{js_number, js_round};
use egui::Id;

use super::banner;
use super::reset::reset_button;
use super::rows::{row_tip, slider_rect, typed_rect, typed_value, PaneCtx, TYPED_VALUE_W};
use crate::ui::widgets::{self, range, range_row};
use crate::ui::{Action, Ui};

const DEGREES_PER_RADIAN: f64 = 180.0 / std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PosePart {
    X,
    Y,
    Z,
    Pitch,
    Yaw,
}

pub(in crate::ui) struct PoseRow {
    id: &'static str,
    part: PosePart,
    pub(in crate::ui) label: &'static str,
    pub(in crate::ui) title: &'static str,
    min: f64,
    max: f64,
    step: f64,
    default: f64,
    unit: &'static str,
}

pub(in crate::ui) const POSE_ROWS: [PoseRow; 5] = [
    PoseRow {
        id: "freeCameraX",
        part: PosePart::X,
        label: "X position",
        title: "How far left (-) or right (+) of the middle the camera sits.",
        min: -5.0,
        max: 5.0,
        step: 0.05,
        default: 0.0,
        unit: "m",
    },
    PoseRow {
        id: "freeCameraY",
        part: PosePart::Y,
        label: "Y position",
        title: "How high above the floor the camera sits.",
        min: 0.0,
        max: 5.0,
        step: 0.05,
        default: 1.75,
        unit: "m",
    },
    PoseRow {
        id: "freeCameraZ",
        part: PosePart::Z,
        label: "Z position",
        title: "How far behind (+) or in front of (-) the player the camera sits.",
        min: -5.0,
        max: 5.0,
        step: 0.05,
        default: 2.0,
        unit: "m",
    },
    PoseRow {
        id: "freeCameraPitch",
        part: PosePart::Pitch,
        label: "X rotation",
        title: "Tilt the camera up or down.",
        min: -90.0,
        max: 90.0,
        step: 1.0,
        default: 0.0,
        unit: "\u{b0}",
    },
    PoseRow {
        id: "freeCameraYaw",
        part: PosePart::Yaw,
        label: "Y rotation",
        title: "Turn the camera left or right.",
        min: -180.0,
        max: 180.0,
        step: 1.0,
        default: 0.0,
        unit: "\u{b0}",
    },
];

fn rounded(value: f64, decimals: i32) -> f64 {
    let scale = 10f64.powi(decimals);
    js_round(value * scale) / scale
}

impl PosePart {
    fn index(self) -> usize {
        self as usize
    }

    fn is_angle(self) -> bool {
        matches!(self, PosePart::Pitch | PosePart::Yaw)
    }

    fn shown(self, pose: [f64; 5]) -> f64 {
        let value = pose[self.index()];
        match self {
            PosePart::Pitch => rounded(value * DEGREES_PER_RADIAN, 1),
            PosePart::Yaw => {
                let degrees = rounded(-value * DEGREES_PER_RADIAN, 1);
                if degrees.abs() > 180.0 {
                    rounded(degrees - 360.0 * js_round(degrees / 360.0), 1)
                } else {
                    degrees
                }
            }
            _ => rounded(value, 2),
        }
    }

    fn pose_value(self, shown: f64) -> f64 {
        match self {
            PosePart::Pitch => shown / DEGREES_PER_RADIAN,
            PosePart::Yaw => 0.0 - shown / DEGREES_PER_RADIAN,
            _ => shown,
        }
    }
}

impl Ui {
    pub(super) fn free_camera_pose(
        &self,
        ui: &mut egui::Ui,
        y: &mut f32,
        cx: PaneCtx,
        shown: &dyn Fn(usize) -> bool,
        actions: &mut Vec<Action>,
    ) {
        let view = cx.view;
        let set = |part: PosePart, value: f64| Action::FreeCameraPose(part, part.pose_value(value));
        for (k, row) in POSE_ROWS.iter().enumerate().filter(|(k, _)| shown(*k)) {
            let r = cx.row_rect(y);
            row_tip(ui, r, Id::unique("pose-row").with(row.id), row.title);
            let (lr, sw) = range_row(ui, r, row.label, TYPED_VALUE_W);
            let value = row.part.shown(view.free_camera);
            if !view.pov
                && value != row.default
                && reset_button(ui, lr, row.id, &js_number(row.default))
            {
                actions.push(set(row.part, row.default));
            }
            let text = js_number(value);
            let typed = typed_value(
                ui,
                r,
                Id::unique("pose-typed").with(row.id),
                Some(&text),
                row.unit,
                !view.pov,
            );
            widgets::probe(ui, || format!("typed:{}", row.id), typed_rect(r), None);
            let sr = slider_rect(r, sw, TYPED_VALUE_W);
            widgets::probe(ui, || format!("range:{}", row.id), sr, None);
            let moved = range(
                ui,
                sr,
                Id::unique("pose").with(k),
                value.clamp(row.min, row.max),
                row.min,
                row.max,
                row.step,
            );
            if view.pov {
                banner::dim(ui, sr);
                banner::dim(ui, typed_rect(r));
                continue;
            }
            let typed = typed.map(|v| {
                if row.part.is_angle() {
                    v.clamp(row.min, row.max)
                } else {
                    v
                }
            });
            if let Some(v) = moved.or(typed) {
                actions.push(set(row.part, v));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::PosePart;

    #[test]
    fn angles_show_in_degrees_up_and_to_the_right() {
        let pose = [1.234, 1.75, 2.0, 0.5, -0.5];
        assert_eq!(PosePart::X.shown(pose), 1.23);
        assert_eq!(PosePart::Pitch.shown(pose), 28.6);
        assert_eq!(PosePart::Yaw.shown(pose), 28.6);
        let turned = [0.0, 0.0, 0.0, 0.0, -4.0];
        assert_eq!(PosePart::Yaw.shown(turned), -130.8);
    }

    #[test]
    fn a_shown_value_goes_back_to_the_pose() {
        for part in [PosePart::X, PosePart::Pitch, PosePart::Yaw] {
            let mut pose = [0.0; 5];
            pose[part.index()] = part.pose_value(42.0);
            assert!((part.shown(pose) - 42.0).abs() < 1e-9);
        }
    }
}
