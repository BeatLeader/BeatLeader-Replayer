//! A map's settings request (Heck's SettingsSetter), laid over the user's settings without saving them, as "Map
//! settings overrides" says (never in the game's view); and the settings a Vivify map controls.

use std::sync::Arc;

use bsr_shell_core::json::{self, Json};
use bsr_shell_play::mapsettings::{map_request, skipped_lines, MapRequest};

use super::App;
use crate::app::setting_keys as keys;
use crate::ui::MapSettingsView;

/// How far the load is: the map's info (or a failed load), the session, the Vivify content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReadStage {
    Info,
    Session,
    Vivify,
}

#[derive(Default)]
pub(super) struct MapSettingsState {
    /// The raw request text this load mapped.
    key: Option<String>,
    request: Option<MapRequest>,
    /// Vivify-controlled settings: (key, text, locked).
    marks: Vec<(String, &'static str, bool)>,
    /// (load serial, stage) last read.
    read: Option<(u32, ReadStage)>,
}

impl App {
    pub(super) fn map_settings_new_load(&mut self) {
        self.map_settings.key = None;
    }

    /// Read once per stage. The same request keeps the load's Revert / Apply.
    pub(super) fn map_settings_tick(&mut self) {
        let Some(l) = self.load.as_ref() else { return };
        let stage = if l.vivify_done && l.session_seen {
            ReadStage::Vivify
        } else if l.session_seen {
            ReadStage::Session
        } else if l.loader.map_ready || l.loader.failed.is_some() {
            ReadStage::Info
        } else {
            return;
        };
        if self.map_settings.read == Some((self.serial, stage)) {
            return;
        }
        self.map_settings.read = Some((self.serial, stage));
        self.map_settings_load();
        if stage == ReadStage::Vivify {
            let controlled = json::parse(&self.player.vivify_controlled()).unwrap_or(Json::Null);
            self.map_settings.marks = bsr_shell_play::mapsettings::vivify_marks(&controlled);
        }
    }

    fn map_settings_load(&mut self) {
        let raw = self.player.map_settings();
        if self.map_settings.key.as_deref() == Some(raw.as_str()) {
            return;
        }
        self.map_settings.key = Some(raw.clone());
        let parsed = json::parse(&raw).unwrap_or(Json::Null);
        let request = parsed.get("settings").filter(|s| s.truthy()).map(|s| {
            map_request(
                s,
                parsed
                    .get("difficulty")
                    .and_then(Json::as_str)
                    .unwrap_or(""),
            )
        });
        if let Some(r) = request.as_ref().filter(|r| !r.invalid.is_empty()) {
            eprintln!(
                "map settings: values Heck cannot convert, left out: {}",
                Json::Arr(r.invalid.iter().map(|(p, _)| Json::str(p)).collect()).stringify()
            );
        }
        self.map_settings.request = request.clone();
        self.map_settings.marks.clear();
        let applied =
            !self.applier.game_view && !self.settings.is(keys::MAP_SETTINGS_OVERRIDES, "ignore");
        let changed = self
            .settings
            .set_map(request.map(|r| (r.values, r.sources)), applied);
        self.event("mapSettings", serde_json::json!({"keys": self.settings.map.as_ref().map(|m| m.values.len()), "applied": applied, "changed": changed}));
        self.apply_changed(changed);
    }

    /// The banner's Revert / Apply, for this load.
    pub(super) fn map_settings_apply(&mut self, on: bool) {
        let changed = self.settings.apply_map(on);
        self.event(
            "mapSettingsApply",
            serde_json::json!({"on": on, "changed": changed}),
        );
        self.apply_changed(changed);
    }

    /// The settings panel's banner and its rows' tags; None: no request, no Vivify marks.
    pub(super) fn map_settings_view(&self) -> Option<Arc<MapSettingsView>> {
        let map = self.settings.map.as_ref();
        let marks = &self.map_settings.marks;
        if map.is_none() && marks.is_empty() {
            return None;
        }
        let keys = map.map_or_else(Vec::new, |m| {
            m.values
                .iter()
                .map(|(k, v)| {
                    (
                        k.clone(),
                        v.clone(),
                        self.settings.user_value(k).cloned(),
                        json::obj_get(&m.sources, k)
                            .and_then(Json::as_str)
                            .unwrap_or("")
                            .to_owned(),
                    )
                })
                .collect()
        });
        let skipped = self
            .map_settings
            .request
            .as_ref()
            .map_or_else(Vec::new, |r| skipped_lines(&r.skipped));
        Some(Arc::new(MapSettingsView {
            has_map: map.is_some(),
            applied: map.is_some_and(|m| m.applied),
            game_view: self.applier.game_view,
            keys,
            skipped,
            marks: marks.clone(),
            environment_option: self
                .environment_label
                .as_ref()
                .map(|(_, label)| label.option.clone()),
        }))
    }
}
