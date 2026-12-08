use crate::session::{Setup, SetupStage};
use crate::to_err;
use crate::{Error, Player};
use glam::Vec3;
use serde_json::json;

impl Player {
    /// VideoProjectionEffect: 1 the map's cover (no basic event of its `_videoEventType`), 2 an
    /// event would pick a clip (not drawn).
    pub fn video_screen(&self) -> u32 {
        let (Some(session), Some(event_type)) = (&self.session, self.renderer.video_event_type())
        else {
            return 0;
        };
        if session
            .map
            .beatmap
            .basic_events
            .iter()
            .any(|e| e.event_type == event_type)
        {
            2
        } else {
            1
        }
    }

    pub fn set_video_cover(&mut self, rgba: &[u8], width: u32, height: u32) {
        let image = (!rgba.is_empty()).then_some((rgba, width, height));
        self.renderer
            .set_video_cover(&self.gpu.device, &self.gpu.queue, image);
    }

    pub fn set_cinema_screen(&mut self, json: &str) -> Result<(), Error> {
        let screen = if json.trim().is_empty() {
            None
        } else {
            let v: serde_json::Value = serde_json::from_str(json).map_err(to_err)?;
            let v3 = |k: &str| {
                Vec3::new(
                    v[k][0].as_f64().unwrap_or(0.0) as f32,
                    v[k][1].as_f64().unwrap_or(0.0) as f32,
                    v[k][2].as_f64().unwrap_or(0.0) as f32,
                )
            };
            let f = |k: &str, d: f64| v[k].as_f64().unwrap_or(d) as f32;
            Some(bsr_engine::cinema::Screen {
                position: v3("position"),
                rotation: v3("rotation"),
                width: f("width", 25.0 * 16.0 / 9.0),
                height: f("height", 25.0),
                curvature: v["curvature"].as_f64().map(|c| c as f32),
                subsurfaces: v["subsurfaces"].as_u64().map(|n| n as u32),
                curve_y: v["curveY"].as_bool().unwrap_or(false),
                vignette: (
                    v["vignette"][0].as_bool().unwrap_or(false),
                    v["vignette"][1].as_f64().unwrap_or(1.0) as f32,
                    v["vignette"][2].as_f64().unwrap_or(0.005) as f32,
                ),
                body: v["body"].as_bool().unwrap_or(false),
                cc: v["cc"].is_object().then(|| {
                    let c = |k: &str, d: f64| v["cc"][k].as_f64().unwrap_or(d) as f32;
                    [
                        c("brightness", 1.0),
                        c("contrast", 1.0),
                        c("saturation", 1.0),
                        c("hue", 0.0),
                        c("exposure", 1.0),
                        c("gamma", 1.0),
                    ]
                }),
                additional: v["additional"].as_array().map_or(Vec::new(), |a| {
                    let v3 = |e: &serde_json::Value, d: f32| {
                        Vec3::new(
                            e[0].as_f64().map_or(d, |x| x as f32),
                            e[1].as_f64().map_or(d, |x| x as f32),
                            e[2].as_f64().map_or(d, |x| x as f32),
                        )
                    };
                    a.iter()
                        .map(|e| [v3(&e[0], 0.0), v3(&e[1], 0.0), v3(&e[2], 1.0)])
                        .collect()
                }),
                // CustomBloomPrePass.BloomIntensity
                bloom: f("bloom", 1.0).clamp(0.0, 2.0),
                // LightManager.OnGameSceneLoaded's per-environment values
                light: (
                    v["light"][0].as_f64().unwrap_or(2.0) as f32,
                    v["light"][1].as_f64().unwrap_or(15.0) as f32,
                ),
            })
        };
        self.renderer.cinema.set_screen(screen);
        Ok(())
    }

    pub fn set_cinema_video_ready(&mut self, ready: bool) {
        if ready {
            // Theater's light reads the frame's mean colour back
            self.renderer.cinema.video_frame();
        } else {
            self.renderer.cinema.clear_video();
        }
    }

    pub fn cinema_still_ready(&self) -> bool {
        self.renderer.cinema.still_ready
    }

    pub fn set_cinema_still_shown(&mut self, on: bool) {
        self.renderer.cinema.set_still_shown(on);
    }

    /// The mod's 0.92 x its fades, linearized as Material.color does.
    pub fn set_cinema_brightness(&mut self, brightness: f32) {
        self.renderer.cinema.brightness = if brightness.is_finite() {
            brightness.clamp(0.0, 1.0)
        } else {
            0.0
        };
    }

    pub fn set_cinema_env(&mut self, json: &str) -> Result<(), Error> {
        let env = if json.trim().is_empty() {
            None
        } else {
            Some(bsr_game::lights::cinema::CinemaEnv::parse(json).map_err(to_err)?)
        };
        if env == self.cinema_env {
            return Ok(());
        }
        self.cinema_env = env.clone();
        if let Some(Setup {
            stage:
                Some(
                    SetupStage::Objects(session)
                    | SetupStage::Debris(session)
                    | SetupStage::Lights(session),
                ),
            ..
        }) = self.setup.as_deref_mut()
        {
            session.cinema_env = env.clone();
            self.light_setup = None;
        }
        if let Some(session) = &mut self.session {
            session.cinema_env = env;
            self.relight_session();
        }
        Ok(())
    }

    pub fn map_cinema_capability(&self) -> String {
        let incoming = &self.incoming;
        let Some(Ok(info)) = incoming.map.info() else {
            return "null".into();
        };
        let has = |d: &bsr_format::info::DifficultyInfo| {
            let Some(cd) = d
                .custom_data
                .as_ref()
                .and_then(|r| serde_json::from_str::<serde_json::Value>(r.get()).ok())
            else {
                return false;
            };
            [
                "_requirements",
                "_suggestions",
                "requirements",
                "suggestions",
            ]
            .iter()
            .any(|k| {
                cd[*k].as_array().is_some_and(|a| {
                    a.iter().filter_map(|c| c.as_str()).any(|c| {
                        c.eq_ignore_ascii_case("cinema") || c.eq_ignore_ascii_case("theater")
                    })
                })
            })
        };
        let any = info
            .difficulty_sets
            .iter()
            .flat_map(|s| s.difficulties.iter())
            .any(|d| has(d));
        let played = info
            .find_difficulty(&incoming.mode, &incoming.difficulty)
            .map(|(_, d)| has(d));
        json!({"any": any, "played": played}).to_string()
    }

    pub fn cinema_env_status(&self) -> String {
        let applied = self
            .session
            .as_ref()
            .and_then(|s| s.lights.as_ref())
            .and_then(|(show, _)| show.cinema_applied());
        match applied {
            Some(a) => json!({"moved": a.moved, "toggled": a.toggled, "skipped": a.skipped, "touched": a.touched}).to_string(),
            None => "null".into(),
        }
    }
}
