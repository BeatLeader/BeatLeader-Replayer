use serde_json::Value;

/// The keys Vivify's SetRenderingSettingsData reads; it skips any other key or category.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SettingKind {
    Float,
    Vector,
    AssetName,
}

pub(super) fn setting_kind(category: &str, key: &str) -> Option<SettingKind> {
    use SettingKind::*;
    Some(match (category, key) {
        (
            "renderSettings",
            "ambientIntensity"
            | "ambientMode"
            | "defaultReflectionMode"
            | "defaultReflectionResolution"
            | "flareFadeSpeed"
            | "flareStrength"
            | "fog"
            | "fogDensity"
            | "fogEndDistance"
            | "fogMode"
            | "fogStartDistance"
            | "haloStrength"
            | "reflectionBounces"
            | "reflectionIntensity",
        ) => Float,
        (
            "renderSettings",
            "ambientEquatorColor"
            | "ambientGroundColor"
            | "ambientLight"
            | "ambientSkyColor"
            | "fogColor"
            | "subtractiveShadowColor",
        ) => Vector,
        ("renderSettings", "skybox" | "sun") => AssetName,
        (
            "qualitySettings",
            "anisotropicFiltering"
            | "antiAliasing"
            | "pixelLightCount"
            | "realtimeReflectionProbes"
            | "shadowCascades"
            | "shadowDistance"
            | "shadowmaskMode"
            | "shadowNearPlaneOffset"
            | "shadowProjection"
            | "shadowResolution"
            | "shadows"
            | "softParticles",
        ) => Float,
        ("xrSettings", "useOcclusionMesh") => Float,
        _ => return None,
    })
}

impl SettingKind {
    pub(super) fn prop_type(self) -> &'static str {
        match self {
            SettingKind::Float => "Float",
            SettingKind::Vector => "Vector",
            SettingKind::AssetName => "Texture",
        }
    }

    /// None where Vivify's cast throws and drops the event; a list is a point definition.
    pub(super) fn accepted(self, value: &Value) -> Option<Value> {
        match (self, value) {
            (SettingKind::AssetName, Value::String(_)) => Some(value.clone()),
            (SettingKind::AssetName, Value::Number(n)) => Some(Value::String(n.to_string())),
            (SettingKind::AssetName, _) => None,
            (_, Value::Array(_)) => Some(value.clone()),
            (SettingKind::Float, Value::Number(_)) => Some(value.clone()),
            _ => None,
        }
    }
}
