use bsr_shell_core::json::Json;

use super::config::is_present;

/// PlaybackManagerPatchEventMapper.SceneTransitionCalled's environmentWhitelist.
const WHITELIST: [&str; 17] = [
    "BigMirrorEnvironment",
    "OriginsEnvironment",
    "BTSEnvironment",
    "KDAEnvironment",
    "RocketEnvironment",
    "DragonsEnvironment",
    "Dragons2Environment",
    "LinkinParkEnvironment",
    "KaleidoscopeEnvironment",
    "GlassDesertEnvironment",
    "MonstercatEnvironment",
    "CrabRaveEnvironment",
    "SkrillexEnvironment",
    "WeaveEnvironment",
    "PyroEnvironment",
    "EDMEnvironment",
    "LizzoEnvironment",
];
const OVERRIDE_SCENE: &str = "BigMirrorEnvironment";

/// VideoConfig.EnvironmentModified.
fn environment_modified(config: &Json) -> bool {
    config
        .get("environment")
        .and_then(Json::as_array)
        .is_some_and(|environment| !environment.is_empty())
        || config.get("screenPosition").is_some_and(Json::truthy)
        || is_present(config.get("screenHeight"))
}

pub fn cinema_scene(config: &Json, map_scene: &str, overrides: bool, big_mirror: bool) -> String {
    if !overrides {
        return map_scene.to_owned();
    }
    if let Some(name) = config.get("environmentName").filter(|name| name.truthy()) {
        return name.to_js_string();
    }
    if environment_modified(config) || !big_mirror || WHITELIST.contains(&map_scene) {
        return map_scene.to_owned();
    }
    OVERRIDE_SCENE.to_owned()
}
