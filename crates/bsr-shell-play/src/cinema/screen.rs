use bsr_shell_core::json::Json;
use bsr_shell_core::number::js_round;

use super::config::{clamp, finite, finite_or, is_object, is_present, is_true};

#[derive(Clone, Copy)]
struct Placement {
    position: [f64; 3],
    rotation: [f64; 3],
    height: f64,
    /// None: auto; 0: flat.
    curvature: Option<f64>,
}

const fn placement(
    position: [f64; 3],
    rotation: [f64; 3],
    height: f64,
    curvature: Option<f64>,
) -> Placement {
    Placement {
        position,
        rotation,
        height,
        curvature,
    }
}

/// Placement.SoloGameplayPlacement / GetDefaultEnvironmentPlacement.
const DEFAULT_PLACEMENT: Placement = placement([0.0, 12.4, 67.8], [-7.0, 0.0, 0.0], 25.0, None);
const ENVIRONMENT_PLACEMENTS: [(&str, Placement); 13] = [
    (
        "LinkinParkEnvironment",
        placement([0.0, 6.2, 52.7], [0.0, 0.0, 0.0], 16.0, Some(0.0)),
    ),
    (
        "BTSEnvironment",
        placement([0.0, 12.4, 80.0], [-7.0, 0.0, 0.0], 25.0, None),
    ),
    (
        "OriginsEnvironment",
        placement([0.0, 12.4, 66.7], [-7.0, 0.0, 0.0], 25.0, None),
    ),
    (
        "KaleidoscopeEnvironment",
        placement([0.0, -0.5, 35.0], [0.0, 0.0, 0.0], 12.0, None),
    ),
    (
        "InterscopeEnvironment",
        placement([0.0, 6.3, 37.0], [0.0, 0.0, 0.0], 12.5, None),
    ),
    (
        "CrabRaveEnvironment",
        placement([0.0, 5.46, 40.0], [-5.0, 0.0, 0.0], 13.0, None),
    ),
    (
        "MonstercatEnvironment",
        placement([0.0, 5.46, 40.0], [-5.0, 0.0, 0.0], 13.0, None),
    ),
    (
        "SkrillexEnvironment",
        placement([0.0, 1.5, 40.0], [0.0, 0.0, 0.0], 12.0, None),
    ),
    (
        "WeaveEnvironment",
        placement([0.0, 1.5, 21.0], [0.0, 0.0, 0.0], 4.3, Some(0.0)),
    ),
    (
        "PyroEnvironment",
        placement([0.0, 12.0, 60.0], [0.0, 0.0, 0.0], 24.0, Some(0.0)),
    ),
    (
        "EDMEnvironment",
        placement([0.0, 1.5, 25.0], [0.0, 0.0, 0.0], 8.0, None),
    ),
    (
        "LizzoEnvironment",
        placement([0.0, 8.0, 63.0], [0.0, 0.0, 0.0], 16.0, None),
    ),
    (
        "Dragons2Environment",
        placement([0.0, 5.8, 67.0], [0.0, 0.0, 0.0], 33.0, None),
    ),
];
/// Theater's LightManager.OnGameSceneLoaded: [intensity, world pitch (deg)].
const DEFAULT_SCREEN_LIGHT: [f64; 2] = [2.0, 15.0];
const SCREEN_LIGHTS: [(&str, [f64; 2]); 3] = [
    ("BillieEnvironment", [1.2, 42.0]),
    ("BTSEnvironment", [1.6, 55.0]),
    ("LizzoEnvironment", [1.0, 42.0]),
];
const OVAL_VIGNETTES: [&str; 3] = ["oval", "elliptical", "ellipse"];
const DEFAULT_SUBSURFACES: f64 = 32.0;
const CORNER_SOFTNESS: f64 = 0.02;

/// An object's x / y / z (an array's are 0).
fn xyz(value: Option<&Json>) -> Option<[f64; 3]> {
    let value = value.filter(|value| is_object(Some(value)))?;
    Some(["x", "y", "z"].map(|axis| finite_or(value.get(axis), 0.0)))
}

fn json_numbers(values: &[f64]) -> Json {
    Json::Arr(values.iter().map(|&value| Json::Num(value)).collect())
}

/// ScreenManager's clamps.
pub fn color_correction(config: &Json) -> Option<Json> {
    let correction = config
        .get("colorCorrection")
        .filter(|value| is_object(Some(value)))?;
    let field = |key: &str, min: f64, max: f64, fallback: f64| {
        (
            key.to_owned(),
            Json::Num(clamp(finite_or(correction.get(key), fallback), min, max)),
        )
    };
    Some(Json::Obj(vec![
        field("brightness", 0.0, 2.0, 1.0),
        field("contrast", 0.0, 5.0, 1.0),
        field("saturation", 0.0, 5.0, 1.0),
        field("hue", -360.0, 360.0, 0.0),
        field("exposure", 0.0, 5.0, 1.0),
        field("gamma", 0.0, 5.0, 1.0),
    ]))
}

#[derive(Clone, Copy, Debug)]
pub struct ScreenOptions {
    pub curved: bool,
    pub transparent: bool,
    pub roundness: f64,
}

impl Default for ScreenOptions {
    fn default() -> ScreenOptions {
        ScreenOptions {
            curved: true,
            transparent: true,
            roundness: 0.0,
        }
    }
}

fn vignette(config: &Json, options: ScreenOptions) -> Json {
    let configured = config
        .get("vignette")
        .filter(|vignette| vignette.truthy() && is_object(Some(vignette)));
    if configured.is_none() && options.roundness > 0.0 {
        return Json::Arr(vec![
            Json::Bool(true),
            Json::Num(1.0 - clamp(options.roundness, 0.0, 1.0)),
            Json::Num(CORNER_SOFTNESS),
        ]);
    }
    let field = |key: &str| configured.and_then(|vignette| vignette.get(key));
    let kind = field("type")
        .filter(|kind| kind.truthy())
        .map_or(String::new(), Json::to_js_string)
        .to_lowercase();
    Json::Arr(vec![
        Json::Bool(OVAL_VIGNETTES.contains(&kind.as_str())),
        Json::Num(clamp(finite_or(field("radius"), 1.0), 0.0, 1.0)),
        Json::Num(clamp(finite_or(field("softness"), 0.005), 0.0, 1.0)),
    ])
}

fn curvature(config: &Json, placement: Placement, options: ScreenOptions) -> Option<f64> {
    let curvature = if is_present(config.get("screenCurvature")) {
        finite(config.get("screenCurvature"))
    } else {
        placement.curvature
    };
    if curvature.is_none() && !options.curved {
        Some(0.0)
    } else {
        curvature
    }
}

fn additional_screens(config: &Json) -> Json {
    let screens = config
        .get("additionalScreens")
        .and_then(Json::as_array)
        .unwrap_or(&[]);
    Json::Arr(
        screens
            .iter()
            .map(|screen| {
                let screen = Some(screen).filter(|screen| is_object(Some(screen)));
                let field = |key: &str, fallback: [f64; 3]| {
                    json_numbers(
                        &xyz(screen.and_then(|screen| screen.get(key))).unwrap_or(fallback),
                    )
                };
                Json::Arr(vec![
                    field("position", [0.0; 3]),
                    field("rotation", [0.0; 3]),
                    field("scale", [1.0; 3]),
                ])
            })
            .collect(),
    )
}

pub fn screen_of(
    config: &Json,
    scene: &str,
    aspect: f64,
    correction: Option<&Json>,
    options: ScreenOptions,
) -> Json {
    let placement = ENVIRONMENT_PLACEMENTS
        .iter()
        .find(|(name, _)| *name == scene)
        .map_or(DEFAULT_PLACEMENT, |(_, placement)| *placement);
    let height = finite_or(config.get("screenHeight"), placement.height);
    let optional = |value: Option<f64>| value.map_or(Json::Null, Json::Num);
    let subsurfaces = is_present(config.get("screenSubsurfaces")).then(|| {
        js_round(finite_or(
            config.get("screenSubsurfaces"),
            DEFAULT_SUBSURFACES,
        ))
    });
    let transparency = config.get("transparency");
    let body = transparency == Some(&Json::Bool(false))
        || (!is_present(transparency) && !options.transparent);
    let light = SCREEN_LIGHTS
        .iter()
        .find(|(name, _)| *name == scene)
        .map_or(DEFAULT_SCREEN_LIGHT, |(_, light)| *light);
    Json::Obj(vec![
        (
            "position".into(),
            json_numbers(&xyz(config.get("screenPosition")).unwrap_or(placement.position)),
        ),
        (
            "rotation".into(),
            json_numbers(&xyz(config.get("screenRotation")).unwrap_or(placement.rotation)),
        ),
        ("height".into(), Json::Num(height)),
        ("width".into(), Json::Num(height * aspect)),
        (
            "curvature".into(),
            optional(curvature(config, placement, options)),
        ),
        ("subsurfaces".into(), optional(subsurfaces)),
        (
            "curveY".into(),
            Json::Bool(is_true(config.get("curveYAxis"))),
        ),
        ("vignette".into(), vignette(config, options)),
        ("body".into(), Json::Bool(body)),
        ("cc".into(), correction.cloned().unwrap_or(Json::Null)),
        ("additional".into(), additional_screens(config)),
        (
            "bloom".into(),
            Json::Num(clamp(finite_or(config.get("bloom"), 1.0), 0.0, 2.0)),
        ),
        ("light".into(), json_numbers(&light)),
    ])
}
