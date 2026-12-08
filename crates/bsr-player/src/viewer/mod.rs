use bsr_engine::objects::colors::ObjectColors;
use bsr_game::lights::scheme::SchemeOverride;
use serde_json::Value;

mod debug;
mod settings;
mod trail;

pub use debug::{debug_overlay, headset_pose, HeadsetMesh};
pub use trail::styled_trail;

/// Chroma's per-object and per-event colors still win.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ViewerColors {
    pub saber_a: Option<[f32; 4]>,
    pub saber_b: Option<[f32; 4]>,
    pub obstacle: Option<[f32; 4]>,
    pub bomb: Option<[f32; 3]>,
    pub lights: SchemeOverride,
}

/// A C# Color in gamma space.
fn hex(v: &Value) -> Option<[f32; 4]> {
    let s = v.as_str()?.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let c = |i: usize| {
        u8::from_str_radix(&s[i..i + 2], 16)
            .ok()
            .map(|x| x as f32 / 255.0)
    };
    Some([c(0)?, c(2)?, c(4)?, 1.0])
}

impl ViewerColors {
    pub fn parse(json: &str) -> Result<ViewerColors, String> {
        let v: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
        Ok(ViewerColors {
            saber_a: hex(&v["saberA"]),
            saber_b: hex(&v["saberB"]),
            obstacle: hex(&v["walls"]),
            bomb: hex(&v["bombs"]).map(|c| [c[0], c[1], c[2]]),
            lights: SchemeOverride {
                lights: [hex(&v["light0"]), hex(&v["light1"])],
                back: [hex(&v["back0"]), hex(&v["back1"])],
                lights_boost: [hex(&v["light0Boost"]), hex(&v["light1Boost"])],
                back_boost: [hex(&v["back0Boost"]), hex(&v["back1Boost"])],
                white: hex(&v["lightW"]),
                white_boost: hex(&v["lightWBoost"]),
            },
        })
    }

    pub fn objects(&self, mut c: ObjectColors) -> ObjectColors {
        c.saber_a = self.saber_a.unwrap_or(c.saber_a);
        c.saber_b = self.saber_b.unwrap_or(c.saber_b);
        c.obstacle = self.obstacle.unwrap_or(c.obstacle);
        c
    }

    pub fn scheme(&self) -> Option<SchemeOverride> {
        (!self.lights.is_empty()).then_some(self.lights)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TrailStyle {
    pub kind: u32,
    pub length: f32,
    pub good: [f32; 3],
    pub bad: [f32; 3],
    pub cover: f32,
    pub tip: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DebugViews {
    pub hitboxes: bool,
    pub axes: bool,
    pub headset: f32,
    pub gaze: bool,
    pub gaze_smoothing: f32,
}

impl DebugViews {
    pub fn any(&self) -> bool {
        self.hitboxes || self.axes || self.gaze
    }
}
