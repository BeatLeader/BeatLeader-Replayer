use super::view::is_on;
use super::LightshowMode;
use super::Params;
use crate::json::{obj_set, Json, Object};
use crate::number::{js_string_to_number, js_trim};
use std::ops::RangeInclusive;

/// The first of `names` holding a number in `range`, as JS Number() reads it.
fn number_of(params: &Params, names: &[&str], range: RangeInclusive<f64>) -> Option<f64> {
    names.iter().find_map(|name| {
        let raw = params.get(name)?;
        let n = js_string_to_number(raw);
        (!js_trim(raw).is_empty() && n.is_finite() && range.contains(&n)).then_some(n)
    })
}

/// A link's free camera's field of view (`?cfov=`).
pub fn free_camera_fov(params: &Params) -> Option<f64> {
    number_of(params, &["cfov"], 10.0..=150.0)
}

/// A broadcast's settings in a link (`?fpsLimit=` / `?maxFps=`, `?pixelRatio=` / `?renderScale=`, `?disableGameUI=`,
/// `?lights=`, `?lightshow=`) and its free camera's field of view (`?cfov=`) as the settings' page layer.
pub fn integration_page(params: &Params) -> Object {
    let mut page = Object::new();
    if let Some(fps) = number_of(params, &["fpsLimit", "maxFps"], 0.0..=240.0) {
        obj_set(&mut page, "fpsLimit", Json::Num(fps));
    }
    if let Some(ratio) = number_of(params, &["pixelRatio", "renderScale"], 0.1..=4.0) {
        obj_set(&mut page, "pixelRatio", Json::Num(ratio));
    }
    if let Some(fov) = free_camera_fov(params) {
        obj_set(&mut page, "freeCameraFov", Json::Num(fov));
    }
    if params.get("disableGameUI").is_some_and(is_on) {
        obj_set(&mut page, "showHud", Json::Bool(false));
    }
    let lights = params.get("lights");
    let effects = match lights {
        Some("full" | "full-lightshow") => Some("all"),
        Some("static") => Some("none"),
        Some("none") => Some("off"),
        _ => None,
    };
    if let Some(effects) = effects {
        obj_set(&mut page, "environmentEffects", Json::str(effects));
    }
    let lightshow = Some(LightshowMode::LightshowOnly.as_str());
    if params.get("lightshow") == lightshow || lights == lightshow {
        obj_set(
            &mut page,
            LightshowMode::KEY,
            Json::str(LightshowMode::LightshowOnly.as_str()),
        );
    }
    page
}
