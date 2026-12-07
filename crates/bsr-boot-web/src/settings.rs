//! site/src/app/settings.ts's rules: the defaults, the game's view, the stored file's migration, the layers'
//! composition and the import. The page keeps the effective values in an object of its own, which its modules read and
//! write: each method that changes the layers takes that object as it is now (`effective`) and returns how it changes,
//! so a value that does not change keeps its object.

use bsr_shell_core::json::{obj_get, Json, Object};
use bsr_shell_core::settings::{self, FrameSwitch, Holder, Settings, IMPORT_CORRUPTED};
use wasm_bindgen::prelude::*;

use crate::{object, parse_json, parse_object};

#[wasm_bindgen]
pub fn settings_defaults(wide: bool) -> String {
    Json::Obj(settings::defaults(wide)).stringify()
}

/// {game: GAME_SETTINGS, unsupported: {key: what it needs}}
#[wasm_bindgen]
pub fn settings_tables() -> String {
    let unsupported = settings::UNSUPPORTED.map(|(key, need)| (key.to_owned(), Json::str(need)));
    object([
        ("game", Json::Obj(settings::game_settings())),
        ("unsupported", Json::Obj(unsupported.into())),
    ])
    .stringify()
}

/// A range's unit as its label shows it after the value.
#[wasm_bindgen]
pub fn setting_unit(key: &str) -> String {
    settings::unit(key).to_owned()
}

/// The layers (user, an applied map request, the page's own values) and the keys an embedder's configuration set.
#[wasm_bindgen]
pub struct SettingsStore(Settings);

/// How the page's object changes: {keys: its keys in their new order, set: [[key, value]] of the values that change}.
fn difference(before: &Object, after: &Object) -> Json {
    let keys = after.iter().map(|(key, _)| Json::str(key)).collect();
    let set = after
        .iter()
        .filter(|(key, value)| obj_get(before, key) != Some(value))
        .map(|(key, value)| Json::Arr(vec![Json::str(key), value.clone()]))
        .collect();
    object([("keys", Json::Arr(keys)), ("set", Json::Arr(set))])
}

impl SettingsStore {
    fn change(&mut self, effective: &str, run: impl FnOnce(&mut Settings)) -> Json {
        let before = parse_object(effective);
        self.0.set_effective(before.clone());
        run(&mut self.0);
        difference(&before, self.0.effective())
    }
}

#[wasm_bindgen]
impl SettingsStore {
    /// `stored`: localStorage's 'settings'; `page`: the page's own values.
    #[wasm_bindgen(constructor)]
    pub fn new(stored: Option<String>, page: &str, wide: bool) -> SettingsStore {
        SettingsStore(Settings::new(stored.as_deref(), parse_object(page), wide))
    }

    pub fn effective(&self) -> String {
        Json::Obj(self.0.effective().clone()).stringify()
    }

    pub fn user(&self) -> String {
        Json::Obj(self.0.user.clone()).stringify()
    }

    pub fn page(&self) -> String {
        Json::Obj(self.0.page.clone()).stringify()
    }

    /// {values, sources, applied} or null
    pub fn map(&self) -> String {
        self.0
            .map
            .as_ref()
            .map_or(Json::Null, |map| {
                object([
                    ("values", Json::Obj(map.values.clone())),
                    ("sources", Json::Obj(map.sources.clone())),
                    ("applied", Json::Bool(map.applied)),
                ])
            })
            .stringify()
    }

    /// The user's value as JSON, None when the user's values have no such key.
    pub fn user_value(&self, key: &str) -> Option<String> {
        self.0.user_value(key).map(Json::stringify)
    }

    /// "page", "map" or None (the user's).
    pub fn holder(&self, key: &str) -> Option<String> {
        self.0.holder(key).map(|holder| {
            match holder {
                Holder::Page => "page",
                Holder::Map => "map",
            }
            .to_owned()
        })
    }

    pub fn configured(&self, key: &str) -> bool {
        self.0.is_configured(key)
    }

    /// The values written to the page's object go to their layers: [[key, value]] of the keys an applied map request
    /// holds, whose values go back to the request's.
    pub fn absorb(&mut self, effective: &str) -> String {
        self.0.set_effective(parse_object(effective));
        let reverted = self.0.absorb();
        let entries = reverted.iter().map(|key| {
            let value = self.0.get(key).cloned().unwrap_or(Json::Null);
            Json::Arr(vec![Json::str(key), value])
        });
        Json::Arr(entries.collect()).stringify()
    }

    /// The text localStorage keeps.
    pub fn stored_text(&self) -> String {
        self.0.stored_text()
    }

    /// The settings file's text.
    pub fn export_text(&self) -> String {
        self.0.export_text()
    }

    pub fn compose(&mut self, effective: &str) -> String {
        self.change(effective, Settings::compose).stringify()
    }

    pub fn relayer(&mut self, effective: &str) -> String {
        self.change(effective, |s| drop(s.relayer())).stringify()
    }

    /// `request`: {values, sources} or null.
    pub fn set_map(&mut self, effective: &str, request: Option<String>, applied: bool) -> String {
        let request = request.map(|text| parse_json(&text)).and_then(|request| {
            let layer = |key: &str| match request.get(key) {
                Some(Json::Obj(values)) => values.clone(),
                _ => Object::new(),
            };
            (request != Json::Null).then(|| (layer("values"), layer("sources")))
        });
        self.change(effective, |s| drop(s.set_map(request, applied)))
            .stringify()
    }

    /// None when there is no request or it is already so.
    pub fn apply_map(&mut self, effective: &str, on: bool) -> Option<String> {
        let changes = self.0.map.as_ref().is_some_and(|map| map.applied != on);
        changes.then(|| {
            self.change(effective, |s| drop(s.apply_map(on)))
                .stringify()
        })
    }

    pub fn set_page(&mut self, effective: &str, values: &str) -> String {
        let values = parse_object(values);
        self.change(effective, |s| drop(s.set_page(values)))
            .stringify()
    }

    pub fn replace_page(&mut self, effective: &str, values: &str) -> String {
        let values = parse_object(values);
        self.change(effective, |s| drop(s.replace_page(values)))
            .stringify()
    }

    pub fn reset_user(&mut self, effective: &str, wide: bool) -> String {
        self.change(effective, |s| s.reset_user(wide)).stringify()
    }

    /// `loop_switch`: `?loop=` over loopReplays, else `?autoplay=` over autoplayOnLoad; `value`: the setting's
    /// truthiness in the page's object.
    pub fn frame_switch(
        &self,
        loop_switch: bool,
        value: bool,
        in_frame: bool,
        param: Option<String>,
    ) -> bool {
        let switch = if loop_switch {
            FrameSwitch::Loop
        } else {
            FrameSwitch::Autoplay
        };
        self.0
            .frame_switch(switch, value, in_frame, param.as_deref())
    }

    /// A settings file's text: {alert, difference} once imported, {alert} when the file lacks a settings file's keys,
    /// {error} when it is no JSON object.
    pub fn import_text(&mut self, effective: &str, text: &str, wide: bool) -> String {
        let mut answer = Ok("");
        let difference = self.change(effective, |s| answer = s.import_text(text, wide));
        match answer {
            Ok(message) => object([("alert", Json::str(message)), ("difference", difference)]),
            Err(message) if message == IMPORT_CORRUPTED => object([("alert", Json::str(&message))]),
            Err(message) => object([("error", Json::str(&message))]),
        }
        .stringify()
    }
}
