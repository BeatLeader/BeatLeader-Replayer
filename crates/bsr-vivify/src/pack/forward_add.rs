use serde::{Deserialize, Serialize};

use super::PassEntry;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AddLight {
    #[default]
    Point,
    Spot,
    Directional,
    DirectionalCookie,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AddShadow {
    #[default]
    None,
    Hard,
    Soft,
}

/// Drawn additively once per per-pixel light of its kind reaching the renderer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForwardAdd {
    pub light: AddLight,
    pub shadow: AddShadow,
    pub pass: PassEntry,
}

impl AddLight {
    pub fn keyword(self) -> &'static str {
        match self {
            AddLight::Point => "POINT",
            AddLight::Spot => "SPOT",
            AddLight::Directional => "DIRECTIONAL",
            AddLight::DirectionalCookie => "DIRECTIONAL_COOKIE",
        }
    }

    pub fn shadow_keyword(self) -> &'static str {
        match self {
            AddLight::Point => "SHADOWS_CUBE",
            AddLight::Spot => "SHADOWS_DEPTH",
            AddLight::Directional | AddLight::DirectionalCookie => "SHADOWS_SCREEN",
        }
    }

    pub fn directional(self) -> bool {
        matches!(self, AddLight::Directional | AddLight::DirectionalCookie)
    }
}

pub fn add_keywords(light: AddLight, shadow: AddShadow) -> Vec<&'static str> {
    let mut out = vec![light.keyword()];
    if shadow != AddShadow::None {
        out.push(light.shadow_keyword());
    }
    if shadow == AddShadow::Soft {
        out.push("SHADOWS_SOFT");
    }
    out
}
