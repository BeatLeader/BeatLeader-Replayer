mod call;
mod colors;
mod gameplay;
mod hsl;
mod note_style;
mod viewer;

pub use call::Call;
pub use colors::{
    colors_changed, colors_reset_values, has_profile_role, profile_note, profile_unset_shows,
    PROFILE_KEYS, SCHEME_KEYS,
};
pub use gameplay::{query_jd, JumpKind};
pub use hsl::{brighten, hex_to_hsl};
pub use note_style::{
    gradient_css_stops, gradient_name, parse_stops, preset_of, GRADIENT_PRESETS,
    MAX_GRADIENT_STOPS, MIN_GRADIENT_STOPS,
};
pub use viewer::SIDE_VIEWS;

use bsr_shell_core::json::Json;
use bsr_shell_core::query::{hidden_mask, LightshowMode, ObjectKind};
use bsr_shell_core::settings::Settings;
use bsr_shell_core::volume::volume_levels;

use crate::camera::{fpv_call, is_fpv_key, is_player_key, player_call};

const PITCH_COMPENSATION_PREFIX: &str = "pitchCompensation";
const HIT_SOUND_LEVEL_KEYS: [&str; 3] = ["volume", "hitSoundMix", LightshowMode::KEY];
const HIT_SOUND_KEYS: [&str; 3] = ["hitSoundChoice", "hitSound", "badCutSound"];
const HIT_SCORE_KEYS: [&str; 5] = [
    "hitScoreConfig",
    "hitScoreConfigs",
    "applyPlayerSettings",
    "hitScores",
    "hitScoreItalics",
];
const SONG_LEVEL_KEYS: [&str; 2] = ["volume", "musicMix"];

#[derive(Clone, Debug, Default)]
pub struct Applier {
    pub game_view: bool,
    preview: Option<bool>,
    pub session: bool,
    pub slider_jd: f64,
    pub query_jd: Option<f64>,
    headset_requested: bool,
    pub fullscreen: Option<usize>,
    pub profile: [Option<String>; 9],
    /// The replay's own colors (its header's): `set_colors` keys and '#rrggbb'.
    recorded: Vec<(&'static str, String)>,
    /// The replay's own environment effects preset, for environmentEffects `player`.
    recorded_effects: Option<f64>,
    hidden_objects: u32,
    pack: Option<String>,
}

impl Applier {
    pub fn new(game_view: bool) -> Applier {
        Applier {
            game_view,
            ..Applier::default()
        }
    }

    pub fn init(&mut self, settings: &Settings) -> Vec<Call> {
        let mut calls = vec![self.view(settings), self.colors(settings)];
        calls.extend(self.switches(settings));
        calls.push(viewer::game_options(settings));
        calls.push(viewer::anti_aliasing(settings));
        calls.push(viewer::effects_filter(settings, self.recorded_effects));
        calls.push(viewer::env_parts(settings, self.pack.as_deref()));
        calls.extend(self.side_views(settings));
        calls.push(viewer::chroma(settings));
        calls.push(viewer::song_view(settings));
        calls.extend(self.objects(settings));
        calls.push(note_style::note_style(settings));
        calls
    }

    /// The replay's own environment effects preset (None: none, as between replays).
    pub fn recorded_effects(&mut self, settings: &Settings, preset: Option<f64>) -> Vec<Call> {
        self.recorded_effects = preset;
        vec![viewer::effects_filter(settings, preset)]
    }

    /// An environment was loaded (`pack`: its name). hidePlatform's part is named by the pack.
    pub fn environment(&mut self, settings: &Settings, pack: &str) -> Option<Call> {
        self.pack = Some(pack.to_owned()).filter(|pack| !pack.is_empty());
        settings
            .truthy("hidePlatform")
            .then(|| viewer::env_parts(settings, self.pack.as_deref()))
    }

    fn objects(&mut self, settings: &Settings) -> Option<Call> {
        let mask = hidden_mask(&|key| settings.get(key).cloned());
        if mask == self.hidden_objects {
            return None;
        }
        self.hidden_objects = mask;
        Some(Call::SetHiddenObjects(mask as f64))
    }

    /// `key` None: every key. A jump setting's call comes last (the page's 120 ms timer).
    pub fn changed(&mut self, settings: &Settings, key: Option<&str>) -> Vec<Call> {
        let changed = Changed(key);
        let mut calls = Vec::new();
        if changed.matches(is_fpv_key) {
            calls.push(fpv_call(settings));
        }
        if changed.matches(is_player_key) {
            calls.push(player_call(settings));
        }
        if changed.matches(|key| key.starts_with(PITCH_COMPENSATION_PREFIX)) {
            calls.push(Call::PitchCompensation {
                enabled: settings.truthy("pitchCompensation"),
                threshold: settings.num("pitchCompensationTreshold"),
            });
        }
        if changed.is_any_of(&["environment"]) {
            calls.push(Call::Environment);
        }
        if changed.is_any_of(&gameplay::VIEW_KEYS) {
            calls.push(self.view(settings));
        }
        let jump = key
            .filter(|key| gameplay::JUMP_KEYS.contains(key) && self.session)
            .map(|_| self.jump_call(settings));
        if changed.matches(colors::is_color_key) {
            calls.push(self.colors(settings));
        }
        if changed.is_any_of(&viewer::SWITCH_KEYS) {
            calls.extend(self.switches(settings));
        }
        if changed.is_any_of(&viewer::GAME_KEYS) {
            calls.push(viewer::game_options(settings));
        }
        if changed.is_any_of(&["antiAliasing"]) {
            calls.push(viewer::anti_aliasing(settings));
        }
        if changed.is_any_of(&["environmentEffects"]) {
            calls.push(viewer::effects_filter(settings, self.recorded_effects));
        }
        if changed.is_any_of(&["envParts", "hidePlatform"]) {
            calls.push(viewer::env_parts(settings, self.pack.as_deref()));
        }
        if changed.matches(|key| key.starts_with(viewer::SIDE_VIEW_PREFIX)) {
            calls.extend(self.side_views(settings));
        }
        if changed.is_any_of(&viewer::CHROMA_KEYS) {
            calls.push(viewer::chroma(settings));
        }
        if changed.is_any_of(&viewer::SONG_VIEW_KEYS) {
            calls.push(viewer::song_view(settings));
        }
        if changed.matches(|key| {
            key == LightshowMode::KEY
                || ObjectKind::ALL.iter().any(|kind| kind.setting_key() == key)
        }) {
            calls.extend(self.objects(settings));
        }
        if changed.matches(note_style::is_note_key) {
            calls.push(note_style::note_style(settings));
        }
        if key == Some("mapSettingsOverrides") {
            calls.push(Call::ApplyMap(
                !self.game_view && !settings.is("mapSettingsOverrides", "ignore"),
            ));
        }
        if changed.is_any_of(&HIT_SOUND_LEVEL_KEYS) {
            calls.push(Call::HitSoundVolume(hit_volume(settings)));
        }
        if changed.is_any_of(&["realHitsounds"]) {
            calls.push(Call::HitSoundTimes);
        }
        if changed.is_any_of(&HIT_SOUND_KEYS) {
            calls.push(Call::HitSoundBuffer);
        }
        if changed.is_any_of(&["mapHotReload"]) {
            calls.push(Call::MapHotReload);
        }
        if changed.is_any_of(&HIT_SCORE_KEYS) {
            calls.push(Call::HitScoreLook);
        }
        if changed.is_any_of(&SONG_LEVEL_KEYS) {
            calls.push(Call::SongVolume(volume_levels(settings).song));
        }
        if key == Some("zenWalls") {
            calls.push(Call::ZenWalls);
        }
        calls.extend(jump);
        calls
    }
}

fn hit_volume(settings: &Settings) -> f64 {
    let mode = LightshowMode::of_setting(settings.get(LightshowMode::KEY).and_then(Json::as_str));
    if mode.is_lightshow_only() {
        0.0
    } else {
        volume_levels(settings).hit
    }
}

#[derive(Clone, Copy)]
struct Changed<'a>(Option<&'a str>);

impl Changed<'_> {
    fn is_any_of(self, keys: &[&str]) -> bool {
        self.0.is_none_or(|key| keys.contains(&key))
    }

    fn matches(self, listens: impl Fn(&str) -> bool) -> bool {
        self.0.is_none_or(listens)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bsr_shell_core::settings::Device;

    #[test]
    fn the_players_effects() {
        let mut settings = Settings::new(None, Vec::new(), Device::DESKTOP);
        let mut applier = Applier::new(false);
        settings.set("environmentEffects", Json::str("player"));
        let filter = |calls: Vec<Call>| match calls.as_slice() {
            [Call::SetEffectsFilter(preset)] => *preset,
            other => panic!("{other:?}"),
        };

        assert_eq!(filter(applier.recorded_effects(&settings, Some(2.0))), 2.0);
        let changed = applier.changed(&settings, Some("environmentEffects"));
        assert!(changed.contains(&Call::SetEffectsFilter(2.0)));
        assert_eq!(filter(applier.recorded_effects(&settings, None)), 0.0);

        settings.set("environmentEffects", Json::str("none"));
        assert_eq!(filter(applier.recorded_effects(&settings, Some(1.0))), 2.0);
    }
}
