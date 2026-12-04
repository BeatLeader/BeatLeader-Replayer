use std::collections::HashMap;
use std::sync::OnceLock;

use bsr_shell_core::json::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use super::App;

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
    /// For this replay only: never saved.
    pub(super) fn profile_color(&mut self, index: usize, value: Option<String>) {
        if index >= self.applier.profile.len() {
            return;
        }
        self.applier.profile[index] = value.clone();
        let colors = self.applier.colors(&self.settings);
        self.dispatch(vec![colors]);
        self.event("profileColor", json!({"key": bsr_shell_play::settings_apply::PROFILE_KEYS[index], "value": value, "applies": self.applier.profile_applies(&self.settings)}));
    }

    pub(super) fn reset_colors(&mut self) {
        for (key, value) in bsr_shell_play::settings_apply::colors_reset_values() {
            self.settings.write(key, Json::str(value));
        }
        self.applier.profile = Default::default();
        self.settings.sync();
        let calls = self.applier.changed(&self.settings, None);
        self.dispatch(calls);
        self.event("resetColors", json!({}));
    }
}
