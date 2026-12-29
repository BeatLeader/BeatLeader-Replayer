//! The in-world HUD and hit scores, driven per frame as web/main.js drives them: hit score quads before the player's
//! frame, the HUD after it. One atlas holds the page's fonts and sprites.

mod assets;
mod atlas;
mod glyphs;

use bsr_player::Player;
use bsr_shell_core::json::Json;
use bsr_shell_core::query::LightshowMode;
use bsr_shell_core::settings::Settings;
use bsr_shell_hud::atlas::{Atlas, ATLAS_HEIGHT, ATLAS_WIDTH};
use bsr_shell_hud::hit_scores::{FrameInputs, HitScores, Look};
use bsr_shell_hud::hsv::Config;
use bsr_shell_hud::hsvedit::choice::{self, Playing, Plays};

use crate::app::setting_keys as keys;
use bsr_shell_hud::hud::{Hud, HudSettings, HudUi};

pub(crate) use self::assets::{HUD_FONT_JSON, HUD_FONT_PNG, SPRITES, TMP_FONT_JSON, TMP_FONT_PNG};
pub(crate) use self::glyphs::SystemGlyphs;

/// Hit scores in view: those up to this many seconds old.
const HIT_SCORE_SECONDS: f32 = 3.0;

pub(crate) fn lightshow_only(settings: &Settings) -> bool {
    let mode = settings.get(LightshowMode::KEY).and_then(Json::as_str);
    LightshowMode::of_setting(mode).is_lightshow_only()
}

/// (BeatLeader id, its name and config once fetched and usable).
pub(crate) type RemoteConfig = Option<(String, Option<(String, Config)>)>;

/// What plays and the line saying so: `remote` the link's and the replay player's configs, `recorded` whether the
/// replay brought its own usable HitScoreVisualizer config (a TARF recording).
pub(crate) fn playing(
    settings: &Settings,
    game_view: bool,
    [shared, player]: [&RemoteConfig; 2],
    recorded: bool,
    server: &[choice::ServerConfig],
    server_configs: &std::collections::HashMap<String, Json>,
) -> Playing {
    fn name(remote: &RemoteConfig) -> Option<&str> {
        remote
            .as_ref()
            .and_then(|(_, loaded)| loaded.as_ref())
            .map(|(name, _)| name.as_str())
    }
    let selected = choice::selected_id(settings.get(keys::HIT_SCORE_CONFIG));
    let server_json = |id: &str| server_configs.get(id);
    choice::playing(&choice::Choice {
        hit_scores: settings.truthy(keys::HIT_SCORES),
        apply_player_settings: settings.truthy(keys::APPLY_PLAYER_SETTINGS),
        game_view,
        shared: name(shared),
        player: name(player),
        recorded,
        selected: &selected,
        local: settings
            .get(keys::HIT_SCORE_CONFIGS)
            .and_then(Json::as_array)
            .unwrap_or(&[]),
        server,
        server_json: &server_json,
    })
}

pub(crate) struct Overlay {
    hud: Hud,
    hits: HitScores,
    atlas: Atlas,
    shown: bool,
    /// The replay player's config (Apply player's settings) and the shared ?hsvConfig=.
    pub(crate) player_config: RemoteConfig,
    pub(crate) url_config: RemoteConfig,
    /// The replay's own usable config (a TARF recording's).
    pub(crate) recorded_config: Option<Config>,
    /// The logged-in viewer's BeatLeader configs and their JSON by id, once fetched.
    pub(crate) server_list: Vec<choice::ServerConfig>,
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
            recorded_config: None,
            server_list: Vec::new(),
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
            let (width, height) = (ATLAS_WIDTH as u32, ATLAS_HEIGHT as u32);
            player.set_hud_atlas(width, height, self.atlas.rgba.clone());
        }
    }

    pub(crate) fn playing(&self, settings: &Settings, game_view: bool) -> Playing {
        playing(
            settings,
            game_view,
            [&self.url_config, &self.player_config],
            self.recorded_config.is_some(),
            &self.server_list,
            &self.server_configs,
        )
    }

    pub(crate) fn resolve(&mut self, settings: &Settings, game_view: bool) {
        let config = |remote: &RemoteConfig| {
            remote
                .as_ref()
                .and_then(|(_, loaded)| loaded.as_ref())
                .map(|(_, config)| config.clone())
        };
        let look = match self.playing(settings, game_view).plays {
            Plays::Shared => config(&self.url_config).map(Look::Hsv),
            Plays::Player => config(&self.player_config).map(Look::Hsv),
            Plays::Game => Some(Look::Game),
            Plays::Hsv(config) => Some(Look::Hsv(*config)),
            Plays::Recorded => self.recorded_config.clone().map(Look::Hsv),
            Plays::Classic => None,
        };
        self.hits
            .set_look(look.unwrap_or_else(|| Look::Master(bsr_shell_hud::hsv::master_config())));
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
            bloom: settings.truthy("hitScoreBloom"),
            context,
        };
        let records = player.hit_scores(scene_t as f32, HIT_SCORE_SECONDS);
        let quads = self.hits.quads(&records, scene_t, inputs);
        for patch in self.hits.take_patches() {
            self.atlas
                .put(patch.x, patch.y, patch.width, patch.height, &patch.rgba);
        }
        self.upload(player);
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
