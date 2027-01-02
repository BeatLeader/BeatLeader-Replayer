use super::trails::{GAME_TRAIL_LENGTH, SABER_LENGTH, SABER_ROTATION, TRAIL_WIDTH};
use super::{defaults, Device, Settings};
use crate::json::{Json, Object};
use crate::query::ObjectKind;

pub fn panel_defaults(device: Device) -> Object {
    let mut values = defaults(device);
    values.extend(
        ObjectKind::ALL
            .iter()
            .map(|kind| (kind.setting_key().to_owned(), Json::Bool(true))),
    );
    values
}

const UNITS: [(&str, &str); 36] = [
    ("headsetOpacity", "%"),
    ("cinemaCornerRoundness", "%"),
    ("saberWidth", "%"),
    (SABER_LENGTH, "%"),
    (SABER_ROTATION, "°"),
    ("noteScale", "%"),
    ("hlOutlineWidth", ""),
    ("hlGradientSpeed", " /s"),
    ("cameraXPosition", "m"),
    ("cameraYPosition", "m"),
    ("cameraZPosition", "m"),
    ("fov", "°"),
    ("cameraXRotation", "°"),
    ("cameraUprightTilt", "°"),
    ("cameraYRotation", "°"),
    ("cameraZRotation", "°"),
    ("freeCameraFov", "°"),
    ("playerFov", "°"),
    ("playerZPosition", "m"),
    ("playerXRotation", "°"),
    ("playerHeight", "m"),
    (GAME_TRAIL_LENGTH, " f"),
    (TRAIL_WIDTH, "%"),
    ("orthographicBackPanX", " m"),
    ("orthographicBackPanY", " m"),
    ("orthographicRightPanX", " m"),
    ("orthographicRightPanY", " m"),
    ("orthographicTopPanX", " m"),
    ("orthographicTopPanY", " m"),
    ("movementSmoothing", " ms"),
    ("eyeTrackingSmoothing", " ms"),
    ("noteJumpFixedDuration", " s"),
    ("saberOffset", " m"),
    ("trailLength", " f"),
    ("skipSeconds", " s"),
    ("skipSecondsShift", " s"),
];

pub fn unit(key: &str) -> &'static str {
    UNITS
        .iter()
        .find(|(k, _)| *k == key)
        .map_or("", |(_, unit)| unit)
}

pub const UNSUPPORTED: [(&str, &str); 1] = [(
    "showHeartrate",
    "replay custom data: HeartBeatQuest heart rate",
)];

impl Settings {
    pub fn label(&self, key: &str) -> String {
        let value = self
            .get(key)
            .map_or_else(|| "undefined".to_owned(), Json::to_js_string);
        format!("{value}{}", unit(key))
    }
}
