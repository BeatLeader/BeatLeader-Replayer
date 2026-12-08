use super::{cinema, rings, scheme};
use serde_json::Value;

#[derive(Clone, Debug)]
pub struct LightOptions {
    /// The loaded environment is the map's own (the game's !usingOverrideEnvironment)
    pub map_environment: bool,
    pub frame_times: Option<Vec<f32>>,
    /// pcref `?fixedRandom=p`: every IRandom draw answers p, else the stand-in streams.
    pub fixed_random: Option<f32>,
    /// The song's real-time scale (song speed modifiers, practice speed)
    pub time_scale: f32,
    /// A pcref run's own fixed steps for the ring simulation; None = the song-time grid.
    pub fixed_steps: Option<FixedSteps>,
    /// pcref: (frame song time, TimeHelper.Time) at the run's freeze dumps
    pub time_helper: Vec<(f32, f64)>,
    /// pcref: the capture times the harness froze at.
    pub freezes: Vec<f32>,
    pub scheme_override: Option<scheme::SchemeOverride>,
    /// The quality settings GraphicSettingsConditionalActivators read at Start
    pub quality: GraphicsQuality,
    /// Cinema's environment modifications for a playing video.
    pub cinema: Option<cinema::CinemaEnv>,
    /// Chroma's player settings (Disable Chroma Events, Disable Environment Enhancements)
    pub chroma: crate::ChromaSettings,
}

impl Default for LightOptions {
    fn default() -> LightOptions {
        LightOptions {
            map_environment: true,
            frame_times: None,
            fixed_random: None,
            time_scale: 1.0,
            fixed_steps: None,
            time_helper: Vec::new(),
            freezes: Vec::new(),
            scheme_override: None,
            quality: GraphicsQuality::default(),
            cinema: None,
            chroma: crate::ChromaSettings::default(),
        }
    }
}

/// The quality flags environment activators read: `smokeGraphics`, `screenDisplacementEffects`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GraphicsQuality {
    pub smoke: bool,
    pub screen_displacement: bool,
    pub post_process: bool,
}

impl Default for GraphicsQuality {
    fn default() -> GraphicsQuality {
        GraphicsQuality {
            smoke: true,
            screen_displacement: true,
            post_process: true,
        }
    }
}

/// The FixedUpdates of a pcref game run: which song-time interval each step closes
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FixedSteps {
    /// The run's Time.fixedDeltaTime (0.0199999921 in the harness).
    pub dt: f32,
    /// Per FixedUpdate, the song time the callbacks had reached (the previous frame's)
    pub cuts: Vec<f32>,
    /// (frame song time, TimeHelper.InterpolationFactor) at the run's freeze dumps
    pub interp: Vec<(f32, f32)>,
}

impl FixedSteps {
    /// From a pcref gameclock.json (`fixedDeltaTime`, `cuts` with null = before the song).
    pub fn from_gameclock(v: &Value) -> Option<FixedSteps> {
        let cuts: Vec<f32> = v["cuts"]
            .as_array()?
            .iter()
            .map(|c| c.as_f64().map_or(f32::NEG_INFINITY, |x| x as f32))
            .collect();
        if cuts.is_empty() {
            return None;
        }
        Some(FixedSteps {
            dt: v["fixedDeltaTime"]
                .as_f64()
                .map_or(rings::FIXED_DT, |x| x as f32),
            cuts,
            interp: Vec::new(),
        })
    }

    /// The InterpolationFactor dumped for the frame at `t` (within 1 ms).
    pub(crate) fn interp_at(&self, t: f32) -> Option<f32> {
        self.interp
            .iter()
            .find(|(ft, _)| (ft - t).abs() < 1e-3)
            .map(|x| x.1)
    }
}
