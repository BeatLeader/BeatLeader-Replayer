//! The in-world HUD and hit scores, driven per frame as web/main.js drives them: hit score quads before the player's
//! frame, the HUD after it. One atlas holds the page's fonts and sprites.

mod assets;
mod atlas;

use bsr_player::Player;
use bsr_shell_core::json::Json;
use bsr_shell_core::query::LightshowMode;
use bsr_shell_core::settings::Settings;
use bsr_shell_hud::atlas::Atlas;
use bsr_shell_hud::hit_scores::{self, FrameInputs, HitScores};
use bsr_shell_hud::hsv::Config;
use bsr_shell_hud::hud::{Hud, HudSettings, HudUi};

pub(crate) use self::assets::{HUD_FONT_JSON, HUD_FONT_PNG, SPRITES, TMP_FONT_JSON, TMP_FONT_PNG};

/// Hit scores in view: those up to this many seconds old.
const HIT_SCORE_SECONDS: f32 = 3.0;

pub(crate) fn lightshow_only(settings: &Settings) -> bool {
    let mode = settings.get(LightshowMode::KEY).and_then(Json::as_str);
    LightshowMode::of_setting(mode).is_lightshow_only()
}

/// (BeatLeader id, the config once fetched).
pub(crate) type RemoteConfig = Option<(String, Option<Config>)>;

pub(crate) struct Overlay {
    hud: Hud,
    hits: HitScores,
    atlas: Atlas,
    shown: bool,
    /// The replay player's config (Apply player's settings) and the shared ?hsvConfig=.
    pub(crate) player_config: RemoteConfig,
    pub(crate) url_config: RemoteConfig,
    /// The logged-in viewer's BeatLeader configs' JSON by id, once fetched.
    pub(crate) server_configs: std::collections::HashMap<String, Json>,
    started: std::time::Instant,
}

impl Overlay {
    pub(crate) fn new() -> Result<Overlay, String> {
        let hud = Hud::new(HUD_FONT_JSON)?;
        let (atlas, hits) = atlas::build()?;
        Ok(Overlay {
            hud,
            hits,
            atlas,
            shown: false,
            player_config: None,
            url_config: None,
            server_configs: Default::default(),
            started: std::time::Instant::now(),
        })
    }

    fn elapsed_ms(&self) -> f64 {
        self.started.elapsed().as_secs_f64() * 1000.0
    }

    pub(crate) fn upload(&mut self, player: &mut Player) {
        if self.atlas.dirty {
            self.atlas.dirty = false;
            let size = bsr_shell_hud::atlas::ATLAS_WIDTH as u32;
            player.set_hud_atlas(size, size, self.atlas.rgba.clone());
        }
    }

    /// ?hsvConfig=, else the player's config (never in the game's view), else the selected one.
    pub(crate) fn resolve(&mut self, settings: &Settings, game_view: bool) {
        let usable = |remote: &RemoteConfig| remote.as_ref().and_then(|(_, c)| c.clone());
        let over = usable(&self.url_config).or_else(|| {
            (!game_view && settings.truthy("applyPlayerSettings"))
                .then(|| usable(&self.player_config))
                .flatten()
        });
        let selected = settings
            .get("hitScoreConfig")
            .filter(|v| v.truthy())
            .map_or_else(|| "master".to_owned(), Json::to_js_string);
        let look = match selected.strip_prefix("server:") {
            // A BeatLeader config plays as a local one would (none yet: the Classic look).
            Some(id) => {
                let config = self.server_configs.get(id).cloned().unwrap_or(Json::Null);
                let entry = Json::Obj(vec![
                    ("id".into(), Json::str("server")),
                    ("config".into(), config),
                ]);
                hit_scores::resolve("local:server", &[entry], over.as_ref())
            }
            None => {
                let local: Vec<Json> = settings
                    .get("hitScoreConfigs")
                    .and_then(Json::as_array)
                    .map(<[Json]>::to_vec)
                    .unwrap_or_default();
                hit_scores::resolve(&selected, &local, over.as_ref())
            }
        };
        self.hits.set_look(look);
    }

    /// Before the player's frame; `session`: a replay plays (not a preview).
    pub(crate) fn hit_scores(
        &mut self,
        player: &mut Player,
        scene_t: f64,
        session: bool,
        settings: &Settings,
        context: Option<f64>,
    ) {
        if !session || lightshow_only(settings) || !settings.truthy("hitScores") {
            if self.shown {
                player.set_hit_score_quads(&[]);
                self.shown = false;
            }
            return;
        }
        let inputs = FrameInputs {
            floor_type: player.floor_type(),
            italics_off: settings.get("hitScoreItalics") == Some(&Json::Bool(false)),
            context,
        };
        let records = player.hit_scores(scene_t as f32, HIT_SCORE_SECONDS);
        let quads = self.hits.quads(&records, scene_t, inputs);
        if !quads.is_empty() || self.shown {
            player.set_hit_score_quads(&quads);
        }
        self.shown = !quads.is_empty();
    }

    /// After the player's frame: the next frame's quads when they changed.
    pub(crate) fn hud(&mut self, player: &mut Player, ui: &HudUi, settings: &Settings) {
        let score = if ui.session && !ui.preview {
            player.score_hud()
        } else {
            Vec::new()
        };
        let camera = player.camera_state();
        let now = self.elapsed_ms();
        let hud_settings = HudSettings {
            show_hud: settings.truthy("showHud"),
            show_fps: settings.truthy("showFps"),
            lightshow_only: lightshow_only(settings),
        };
        if let Some(quads) = self.hud.update(ui, hud_settings, &score, &camera, now) {
            player.set_hud(&quads);
        }
    }

    /// The HUD texts' first-second fade-in is complete (held shots wait for it).
    pub(crate) fn settled(&self) -> bool {
        self.hud.faded_in(self.elapsed_ms())
    }

    pub(crate) fn set_button_hover(&mut self, on: bool) {
        self.hud.button_hover = on;
    }

    pub(crate) fn button_visible(&self) -> bool {
        self.hud.button_visible
    }
}
