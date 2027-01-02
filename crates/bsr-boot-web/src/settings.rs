//! Methods that change the layers take the page's effective values as they are now and return how they change.

use bsr_shell_core::json::{obj_get, parse_or_null, Json, Object};
use bsr_shell_core::settings::{self, Device, FrameSwitch, Holder, Settings, IMPORT_CORRUPTED};
use wasm_bindgen::prelude::*;

use crate::parse_object;

#[wasm_bindgen]
pub fn settings_defaults(wide: bool, phone: bool) -> String {
    Json::Obj(settings::defaults(Device { wide, phone })).stringify()
}

#[wasm_bindgen]
pub fn settings_tables() -> String {
    let unsupported = settings::UNSUPPORTED.map(|(key, need)| (key.to_owned(), Json::str(need)));
    Json::object([
        ("game", Json::Obj(settings::game_settings())),
        ("unsupported", Json::Obj(unsupported.into())),
    ])
    .stringify()
}

#[wasm_bindgen]
pub fn setting_unit(key: &str) -> String {
    settings::unit(key).to_owned()
}

#[wasm_bindgen]
pub fn settings_search_is_query(query: &str) -> bool {
    settings::SettingsSearch::new(query).is_some()
}

#[wasm_bindgen]
pub fn settings_search_matches(query: &str, text: &str) -> bool {
    settings::SettingsSearch::new(query).is_some_and(|search| search.matches(text))
}

#[wasm_bindgen]
pub struct SettingsStore(Settings);

fn difference(before: &Object, after: &Object) -> Json {
    let keys = after.iter().map(|(key, _)| Json::str(key)).collect();
    let set = after
        .iter()
        .filter(|(key, value)| obj_get(before, key) != Some(value))
        .map(|(key, value)| Json::Arr(vec![Json::str(key), value.clone()]))
        .collect();
    Json::object([("keys", Json::Arr(keys)), ("set", Json::Arr(set))])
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
    #[wasm_bindgen(constructor)]
    pub fn new(stored: Option<String>, page: &str, wide: bool, phone: bool) -> SettingsStore {
        SettingsStore(Settings::new(
            stored.as_deref(),
            parse_object(page),
            Device { wide, phone },
        ))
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

    pub fn map(&self) -> String {
        self.0
            .map
            .as_ref()
            .map_or(Json::Null, |map| {
                Json::object([
                    ("values", Json::Obj(map.values.clone())),
                    ("sources", Json::Obj(map.sources.clone())),
                    ("applied", Json::Bool(map.applied)),
                ])
            })
            .stringify()
    }

    pub fn user_value(&self, key: &str) -> Option<String> {
        self.0.user_value(key).map(Json::stringify)
    }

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

    pub fn absorb(&mut self, effective: &str) -> String {
        self.0.set_effective(parse_object(effective));
        let reverted = self.0.absorb();
        let entries = reverted.iter().map(|key| {
            let value = self.0.get(key).cloned().unwrap_or(Json::Null);
            Json::Arr(vec![Json::str(key), value])
        });
        Json::Arr(entries.collect()).stringify()
    }

    pub fn stored_text(&self) -> String {
        self.0.stored_text()
    }

    pub fn export_text(&self) -> String {
        self.0.export_text()
    }

    pub fn compose(&mut self, effective: &str) -> String {
        self.change(effective, Settings::compose).stringify()
    }

    pub fn relayer(&mut self, effective: &str) -> String {
        self.change(effective, |s| drop(s.relayer())).stringify()
    }

    pub fn set_map(&mut self, effective: &str, request: Option<String>, applied: bool) -> String {
        let request = request
            .map(|text| parse_or_null(&text))
            .and_then(|request| {
                let layer = |key: &str| match request.get(key) {
                    Some(Json::Obj(values)) => values.clone(),
                    _ => Object::new(),
                };
                (request != Json::Null).then(|| (layer("values"), layer("sources")))
            });
        self.change(effective, |s| drop(s.set_map(request, applied)))
            .stringify()
    }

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

    pub fn reset_user(&mut self, effective: &str, wide: bool, phone: bool) -> String {
        self.change(effective, |s| s.reset_user(Device { wide, phone }))
            .stringify()
    }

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

    pub fn import_text(&mut self, effective: &str, text: &str, wide: bool, phone: bool) -> String {
        let mut answer = Ok("");
        let difference = self.change(effective, |s| {
            answer = s.import_text(text, Device { wide, phone })
        });
        match answer {
            Ok(message) => {
                Json::object([("alert", Json::str(message)), ("difference", difference)])
            }
            Err(message) if message == IMPORT_CORRUPTED => {
                Json::object([("alert", Json::str(&message))])
            }
            Err(message) => Json::object([("error", Json::str(&message))]),
        }
        .stringify()
    }
}
