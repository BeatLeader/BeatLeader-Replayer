mod defaults;
mod file;
mod panel;
mod search;
pub mod trails;

pub use defaults::{
    defaults, game_settings, highlight_defaults, Device, HighlightCategory, HighlightEffect,
    DEFAULT_COLORS, DEFAULT_SCHEME, HIGHLIGHT_CATEGORIES, HIGHLIGHT_EFFECTS, RAINBOW,
};
pub use file::{IMPORT_CORRUPTED, REMOVED};
pub use panel::{panel_defaults, unit, UNSUPPORTED};
pub use search::SettingsSearch;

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

/// The settings an embedding frame's own parameter (`?loop=` / `?autoplay=`) overrides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameSwitch {
    Loop,
    Autoplay,
}

impl FrameSwitch {
    pub fn key(self) -> &'static str {
        match self {
            FrameSwitch::Loop => "loopReplays",
            FrameSwitch::Autoplay => "autoplayOnLoad",
        }
    }

    pub fn param(self) -> &'static str {
        match self {
            FrameSwitch::Loop => "loop",
            FrameSwitch::Autoplay => "autoplay",
        }
    }
}

/// A value as a number, as the page reads a range's: parseFloat of its text (none: NaN).
pub fn number(value: Option<&Json>) -> f64 {
    value.map_or(f64::NAN, |value| js_parse_float(&value.to_js_string()))
}

pub fn text(value: Option<&Json>) -> String {
    match value {
        Some(Json::Str(text)) => text.clone(),
        Some(Json::Null) | None => String::new(),
        Some(other) => other.to_js_string(),
    }
}

/// Values are JavaScript's: a range input stores its string, a checkbox a boolean.
#[derive(Clone, Debug)]
pub struct Settings {
    pub user: Object,
    pub page: Object,
    pub map: Option<MapLayer>,
    effective: Object,
    dirty: bool,
    /// The screen these settings are for: some defaults depend on it.
    device: Device,
    /// The keys an embedder's configuration set (set_page), in their first setting's order.
    configured: Vec<String>,
}

impl Settings {
    /// The screen these settings are for: some defaults depend on it.
    pub fn device(&self) -> Device {
        self.device
    }

    /// A key's default for this device as a number (NaN when the key has no default).
    pub fn default_num(&self, key: &str) -> f64 {
        number(obj_get(&defaults(self.device), key))
    }

    /// A key's default for this device as text (empty when the key has no default).
    pub fn default_str(&self, key: &str) -> String {
        obj_get(&defaults(self.device), key)
            .map_or_else(String::new, Json::to_js_string)
    }

    pub fn new(stored: Option<&str>, page: Object, device: Device) -> Settings {
        let user = file::user_values(stored, device);
        let mut settings = Settings {
            user,
            page,
            map: None,
            effective: Object::new(),
            dirty: false,
            device,
            configured: Vec::new(),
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

    /// A key's number: the effective value, or its default for this device when it is missing or unparseable
    /// (NaN when the key has no default).
    pub fn num(&self, key: &str) -> f64 {
        let value = obj_get(&self.effective, key).map_or(f64::NAN, |value| number(Some(value)));
        if value.is_nan() {
            self.default_num(key)
        } else {
            value
        }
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

    /// Returns the keys an applied map request holds whose writes became the user's (their effective value reverted).
    pub fn absorb(&mut self) -> Vec<String> {
        let held = self
            .map
            .as_ref()
            .filter(|map| map.applied)
            .map(|map| &map.values);
        let mut reverted = Vec::new();
        for (key, value) in &mut self.effective {
            if obj_get(&self.page, key).is_some() {
                obj_set(&mut self.page, key, value.clone());
            } else if let Some(map_value) = held.and_then(|values| obj_get(values, key)) {
                if *value != *map_value {
                    obj_set(&mut self.user, key, value.clone());
                    *value = map_value.clone();
                    reverted.push(key.clone());
                }
            } else {
                obj_set(&mut self.user, key, value.clone());
            }
        }
        reverted
    }

    /// The effective values as another holder of them (the page's own object) has them now, not yet absorbed.
    pub fn set_effective(&mut self, effective: Object) {
        self.effective = effective;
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

    /// An embedder's settings: page values, notified as changes by hand.
    pub fn set_page(&mut self, values: Object) -> Vec<String> {
        for (key, value) in values {
            if !self.configured.contains(&key) {
                self.configured.push(key.clone());
            }
            obj_set(&mut self.page, &key, value);
        }
        self.relayer()
    }

    /// The page layer replaced by an embedder's settings.
    pub fn replace_page(&mut self, values: Object) -> Vec<String> {
        self.page = values.clone();
        self.set_page(values)
    }

    pub fn is_configured(&self, key: &str) -> bool {
        self.configured.iter().any(|k| k == key)
    }

    /// The user's own values back at the defaults (not saved until the next change).
    pub fn reset_user(&mut self, device: Device) {
        self.user = defaults(device);
        self.compose();
    }

    /// An embedding frame's own parameter ("true" / "false") overrides the setting's truthiness (`value`) unless the
    /// embedder's configuration set it.
    pub fn frame_switch(
        &self,
        switch: FrameSwitch,
        value: bool,
        in_frame: bool,
        param: Option<&str>,
    ) -> bool {
        if self.is_configured(switch.key()) || !in_frame {
            return value;
        }
        match param {
            Some("true") => true,
            Some("false") => false,
            _ => value,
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
