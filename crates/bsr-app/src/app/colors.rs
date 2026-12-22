use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use bsr_shell_core::json::Json;
use bsr_shell_play::settings_apply::{has_profile_role, PROFILE_KEYS};
use serde::Deserialize;
use serde_json::{json, Value};

use super::App;
use crate::account::{HttpRequest, Method};
use crate::net::uri;

/// A key is saved to the profile once it went this long without a change.
const SAVE_DELAY: Duration = Duration::from_millis(1000);

/// The server does not store pure black.
fn is_pure_black(color: &str) -> bool {
    matches!(color.len(), 7 | 9) && color.starts_with('#') && color[1..].bytes().all(|c| c == b'0')
}

#[derive(Default)]
pub(super) struct ProfileSaves {
    /// The replay player's, known with their profile settings.
    pub(super) player_id: Option<String>,
    due: Vec<(&'static str, String, Instant)>,
}

/// Every environment's default scheme.
#[derive(Deserialize)]
pub(super) struct ColorScheme {
    pub id: String,
    pub name: String,
    #[serde(flatten)]
    pub colors: HashMap<String, Value>,
}

pub(super) fn color_schemes() -> &'static [ColorScheme] {
    static SCHEMES: OnceLock<Vec<ColorScheme>> = OnceLock::new();
    SCHEMES.get_or_init(|| {
        serde_json::from_str(include_str!("../../../../web/assets/color-schemes.json"))
            .unwrap_or_default()
    })
}

/// (id, label): Custom, then every preset.
pub(crate) fn color_preset_options() -> &'static [(&'static str, &'static str)] {
    static OPTIONS: OnceLock<Vec<(&'static str, &'static str)>> = OnceLock::new();
    OPTIONS.get_or_init(|| {
        let mut options = vec![("custom", "Custom")];
        for scheme in color_schemes() {
            options.push((scheme.id.as_str(), scheme.name.as_str()));
        }
        options
    })
}

impl App {
    /// The viewer's own replay, with a role whose profile shows its colors: a change is saved to the profile.
    pub(super) fn own_replay(&self) -> bool {
        let viewer = self
            .account_player()
            .filter(|p| has_profile_role(&p.role))
            .map(|p| p.id.as_str());
        viewer.is_some() && viewer == self.profile_saves.player_id.as_deref()
    }

    /// The profile's colors for this replay; the viewer's own replay saves them to the profile too.
    pub(super) fn profile_color(&mut self, index: usize, value: Option<String>) {
        if index >= self.applier.profile.len() {
            return;
        }
        let was_set = self.applier.profile[index].is_some();
        self.applier.profile[index] = value.clone();
        let colors = self.applier.colors(&self.settings);
        self.dispatch(vec![colors]);
        self.event("profileColor", json!({"key": PROFILE_KEYS[index], "value": value, "applies": self.applier.profile_applies(&self.settings)}));
        if value.is_some() || was_set {
            self.save_profile_color(PROFILE_KEYS[index], value.as_deref().unwrap_or(""));
        }
    }

    fn save_profile_color(&mut self, key: &'static str, color: &str) {
        if !self.own_replay() || is_pure_black(color) {
            return;
        }
        let due = &mut self.profile_saves.due;
        due.retain(|(k, _, _)| *k != key);
        due.push((key, color.to_owned(), Instant::now() + SAVE_DELAY));
    }

    pub(super) fn profile_saves_tick(&mut self) {
        if self.profile_saves.due.is_empty() {
            return;
        }
        let now = Instant::now();
        let (ready, waiting) = std::mem::take(&mut self.profile_saves.due)
            .into_iter()
            .partition(|(_, _, at)| *at <= now);
        self.profile_saves.due = waiting;
        let api = bsr_shell_core::sources::api_url("replayer.beatleader.com");
        for (key, color, _) in ready {
            let url = format!("{api}/user?{key}={}", uri::encode_component(&color));
            self.net.call(HttpRequest::new(Method::Patch, url, None));
            self.event("profileColorSave", json!({"key": key, "value": color}));
        }
    }

    pub(super) fn reset_colors(&mut self) {
        for (key, value) in bsr_shell_play::settings_apply::colors_reset_values() {
            self.settings.write(key, Json::str(value));
        }
        for (index, key) in PROFILE_KEYS.iter().enumerate() {
            if self.applier.profile[index].is_some() {
                self.save_profile_color(key, "");
            }
        }
        self.applier.profile = Default::default();
        self.settings.sync();
        let calls = self.applier.changed(&self.settings, None);
        self.dispatch(calls);
        self.event("resetColors", json!({}));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn pure_black_as_the_page_tests_it() {
        for (color, black) in [
            ("#000000", true),
            ("#00000000", true),
            ("#000000ff", false),
            ("#0000001", false),
            ("#000001", false),
            ("", false),
            ("#00000", false),
        ] {
            assert_eq!(super::is_pure_black(color), black, "{color:?}");
        }
    }
}
