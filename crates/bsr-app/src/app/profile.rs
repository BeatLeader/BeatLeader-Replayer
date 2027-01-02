use bsr_shell_core::json::Json;
use serde_json::Value;

use super::shell_json::shell_json;
use super::App;
use crate::load::Recorded;

impl App {
    /// The replay's BeatLeader player (None between replays): the card, the avatar, the profile's colors and its hit
    /// score config.
    pub(super) fn on_player(&mut self, player: Option<&Value>) {
        self.reesabers_player(player);
        self.card.player = player.cloned();
        self.art.avatar_url = player
            .and_then(|p| p["avatar"].as_str())
            .filter(|a| !a.is_empty())
            .map(str::to_owned);
        let profile_settings = player
            .and_then(|p| p.get("profileSettings"))
            .filter(|v| !v.is_null())
            .map(shell_json);
        if player.is_none() || profile_settings.is_some() {
            let calls = self
                .applier
                .replay_player(&self.settings, profile_settings.as_ref());
            self.dispatch(calls);
            self.profile_saves.player_id = player.and_then(|p| crate::net::json::id_of(&p["id"]));
        }
        let config_id = profile_settings
            .as_ref()
            .and_then(|p| p.get("hsvConfigId"))
            .filter(|v| !matches!(v, Json::Null))
            .map(Json::to_js_string);
        let Some(overlay) = &mut self.overlay else {
            return;
        };
        if overlay.player_config.as_ref().map(|(i, _)| i) == config_id.as_ref() {
            return;
        }
        overlay.player_config = config_id.clone().map(|i| (i, None));
        overlay.resolve(&self.settings, self.applier.game_view);
        if let Some(id) = config_id.filter(|_| !self.applier.game_view) {
            self.hsv_request(&id, false);
        }
    }

    /// The replay's own colors (the base scheme: the viewer's overrides and the profile still win),
    /// HitScoreVisualizer config and environment effects, a TARF recording's; None between replays.
    pub(super) fn set_recorded(&mut self, recorded: Option<&Recorded>) {
        let colors = recorded
            .and_then(|r| r.colors.as_deref())
            .map(|text| bsr_shell_core::json::parse(text).unwrap_or(Json::Null));
        let calls = self
            .applier
            .recorded_colors(&self.settings, colors.as_ref());
        self.dispatch(calls);
        let effects = recorded.and_then(|r| r.effects).map(f64::from);
        let calls = self.applier.recorded_effects(&self.settings, effects);
        self.dispatch(calls);
        self.custom_recorded_saber(recorded.and_then(|r| r.saber.clone()));
        let Some(overlay) = &mut self.overlay else {
            return;
        };
        overlay.recorded_config = recorded
            .and_then(|r| r.hsv.as_ref())
            .map(|text| bsr_shell_hud::hsv::load_config(&Json::Str(text.clone())))
            .filter(|loaded| loaded.usable)
            .and_then(|loaded| loaded.config);
        overlay.resolve(&self.settings, self.applier.game_view);
    }
}
