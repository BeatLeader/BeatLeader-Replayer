mod defaults;
mod file;
mod panel;

pub use defaults::{
    defaults, game_settings, highlight_defaults, HighlightCategory, HighlightEffect,
    DEFAULT_COLORS, DEFAULT_SCHEME, HIGHLIGHT_CATEGORIES, HIGHLIGHT_EFFECTS, RAINBOW,
};
pub use file::{IMPORT_CORRUPTED, REMOVED};
pub use panel::{panel_defaults, unit, UNITS, UNSUPPORTED};

use crate::json::{obj_get, obj_set, Json, Object};
use crate::number::js_parse_float;

/// A map's settings request (Heck's SettingsSetter).
#[derive(Clone, Debug, PartialEq)]
pub struct MapLayer {
    pub values: Object,
    pub sources: Object,
    pub applied: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holder {
    Page,
    Map,
}

/// Values are JavaScript's: a range input stores its string, a checkbox a boolean.
#[derive(Clone, Debug)]
pub struct Settings {
    pub user: Object,
    pub page: Object,
    pub map: Option<MapLayer>,
    effective: Object,
    dirty: bool,
}

impl Settings {
    pub fn new(stored: Option<&str>, page: Object, wide: bool) -> Settings {
        let user = file::user_values(stored, wide);
        let mut settings = Settings {
            user,
            page,
            map: None,
            effective: Object::new(),
            dirty: false,
        };
        settings.compose();
        settings
    }

    pub fn get(&self, key: &str) -> Option<&Json> {
        obj_get(&self.effective, key)
    }

    pub fn effective(&self) -> &Object {
        &self.effective
    }

    pub fn user_value(&self, key: &str) -> Option<&Json> {
        obj_get(&self.user, key)
    }

    pub fn num(&self, key: &str) -> f64 {
        self.get(key)
            .map_or(f64::NAN, |value| js_parse_float(&value.to_js_string()))
    }

    pub fn truthy(&self, key: &str) -> bool {
        self.get(key).is_some_and(Json::truthy)
    }

    pub fn is(&self, key: &str, value: &str) -> bool {
        self.get(key).and_then(Json::as_str) == Some(value)
    }

    pub fn set(&mut self, key: &str, value: Json) {
        self.write(key, value);
        self.sync();
    }

    pub fn write(&mut self, key: &str, value: Json) {
        obj_set(&mut self.effective, key, value);
    }

    pub fn sync(&mut self) {
        self.absorb();
        self.dirty = true;
    }

    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub fn compose(&mut self) {
        let (user, page) = (&self.user, &self.page);
        self.effective
            .retain(|(key, _)| obj_get(user, key).is_some() || obj_get(page, key).is_some());
        let map_values = self
            .map
            .iter()
            .filter(|map| map.applied)
            .flat_map(|map| &map.values);
        for (key, value) in self.user.iter().chain(map_values).chain(&self.page) {
            obj_set(&mut self.effective, key, value.clone());
        }
    }

    pub fn absorb(&mut self) {
        let held = self
            .map
            .as_ref()
            .filter(|map| map.applied)
            .map(|map| &map.values);
        for (key, value) in &mut self.effective {
            let key = key.as_str();
            if obj_get(&self.page, key).is_some() {
                obj_set(&mut self.page, key, value.clone());
            } else if let Some(map_value) = held.and_then(|values| obj_get(values, key)) {
                if *value != *map_value {
                    obj_set(&mut self.user, key, value.clone());
                    *value = map_value.clone();
                }
            } else {
                obj_set(&mut self.user, key, value.clone());
            }
        }
    }

    pub fn relayer(&mut self) -> Vec<String> {
        let before = self.effective.clone();
        self.compose();
        self.effective
            .iter()
            .filter(|(key, value)| obj_get(&before, key) != Some(value))
            .map(|(key, _)| key.clone())
            .collect()
    }

    pub fn set_map(&mut self, request: Option<(Object, Object)>, applied: bool) -> Vec<String> {
        self.map = request
            .filter(|(values, _)| !values.is_empty())
            .map(|(values, sources)| MapLayer {
                values,
                sources,
                applied,
            });
        self.relayer()
    }

    pub fn apply_map(&mut self, on: bool) -> Vec<String> {
        match self.map.as_mut() {
            Some(map) if map.applied != on => {
                map.applied = on;
                self.relayer()
            }
            _ => Vec::new(),
        }
    }

    pub fn holder(&self, key: &str) -> Option<Holder> {
        if obj_get(&self.page, key).is_some() {
            return Some(Holder::Page);
        }
        if self
            .map
            .as_ref()
            .is_some_and(|map| map.applied && obj_get(&map.values, key).is_some())
        {
            return Some(Holder::Map);
        }
        None
    }
}
