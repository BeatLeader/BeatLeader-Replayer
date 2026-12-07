//! site/src/app/map-settings.ts's rules: bsr-shell-play's mapsettings (Heck's SettingsSetter request as the viewer's
//! settings, the Vivify content's marks).

use bsr_shell_core::json::{self, Json};
use bsr_shell_play::mapsettings::banner::{self, BannerFacts, MapLayer, SettingRows};
use bsr_shell_play::mapsettings::{map_request, skipped_lines, vivify_marks};
use wasm_bindgen::prelude::*;

fn parse(text: &str) -> Json {
    json::parse(text).unwrap_or(Json::Null)
}

/// Player.map_settings's JSON ({settings, difficulty}, else null) as the request: null when there is none, else
/// {values: {key: value}, sources: {key: text}, lines: [[label, value, reason]] (what does not apply, a mod's group in
/// one line), invalid: [{path, value}] (values Heck cannot convert: left out)}.
#[wasm_bindgen]
pub fn map_settings_request(raw: &str) -> String {
    let raw = parse(raw);
    let Some(settings) = raw.get("settings").filter(|settings| settings.truthy()) else {
        return "null".into();
    };
    let difficulty = raw
        .get("difficulty")
        .filter(|difficulty| difficulty.truthy())
        .map_or_else(String::new, Json::to_js_string);
    let request = map_request(settings, &difficulty);
    let lines = skipped_lines(&request.skipped)
        .into_iter()
        .map(|(label, value, reason)| {
            Json::Arr(vec![Json::Str(label), Json::Str(value), Json::str(reason)])
        })
        .collect();
    let invalid = request
        .invalid
        .into_iter()
        .map(|(path, value)| {
            Json::Obj(vec![
                ("path".into(), Json::Str(path)),
                ("value".into(), value),
            ])
        })
        .collect();
    Json::Obj(vec![
        ("values".into(), Json::Obj(request.values)),
        ("sources".into(), Json::Obj(request.sources)),
        ("lines".into(), Json::Arr(lines)),
        ("invalid".into(), Json::Arr(invalid)),
    ])
    .stringify()
}

/// Player.vivify_controlled's JSON as the settings a Vivify map's content controls: [[key, text, lock]]; `notes`
/// stands for every row of the Notes tab's settings.
#[wasm_bindgen]
pub fn map_settings_vivify_marks(controlled: &str) -> String {
    let marks = vivify_marks(&parse(controlled))
        .into_iter()
        .map(|(key, text, lock)| Json::Arr(vec![Json::Str(key), Json::str(text), Json::Bool(lock)]))
        .collect();
    Json::Arr(marks).stringify()
}

/// The settings panel's map settings banner and the marks of the rows an applied request holds, over the panel's rows
/// (shared/settings-panel.json).
#[wasm_bindgen]
pub struct MapSettingsBanner(SettingRows);

/// `option_text(key, value, text)`: an option's text as the page changed it.
fn option_text_of(f: &js_sys::Function) -> impl Fn(&str, &str, &str) -> String + '_ {
    move |key, value, text| {
        f.call3(
            &JsValue::NULL,
            &JsValue::from_str(key),
            &JsValue::from_str(value),
            &JsValue::from_str(text),
        )
        .ok()
        .and_then(|v| v.as_string())
        .unwrap_or_else(|| text.to_owned())
    }
}

/// A map layer's entries: its values or its sources.
type Entries = Vec<(String, Json)>;

/// `map`: JSON {values, sources, applied} (null: no request).
fn map_layer(map: &Json) -> Option<(Entries, Entries, bool)> {
    let object = |key: &str| {
        map.get(key)
            .and_then(Json::as_object)
            .unwrap_or_default()
            .to_vec()
    };
    map.as_object()?;
    Some((
        object("values"),
        object("sources"),
        map.get("applied").is_some_and(Json::truthy),
    ))
}

#[wasm_bindgen]
impl MapSettingsBanner {
    #[wasm_bindgen(constructor)]
    pub fn new(panel: &str) -> MapSettingsBanner {
        MapSettingsBanner(SettingRows::parse(panel))
    }

    /// The banner: JSON {shown, applied, toggleShown, title, detail, lines: [{label, value, title, kind: '' | 'same' |
    /// 'skipped'}]}. `map`: the settings' map layer (JSON {values, sources, applied}, null: none); `user`: JSON of the
    /// user's own values; `skipped`: the request's lines ([[label, value, reason]]); `vivify_marks`: how many marks the
    /// Vivify content set.
    pub fn banner(
        &self,
        map: &str,
        user: &str,
        skipped: &str,
        vivify_marks: u32,
        game_view: bool,
        option_text: &js_sys::Function,
    ) -> String {
        let layer = map_layer(&parse(map));
        let user = parse(user);
        let user_value = |key: &str| user.get(key).cloned();
        let skipped: Vec<(String, String, String)> = parse(skipped)
            .as_array()
            .unwrap_or_default()
            .iter()
            .map(|line| {
                let at = |i: usize| {
                    line.as_array()
                        .and_then(|l| l.get(i))
                        .map_or_else(String::new, Json::to_js_string)
                };
                (at(0), at(1), at(2))
            })
            .collect();
        let facts = BannerFacts {
            map: layer.as_ref().map(|(values, sources, applied)| MapLayer {
                values,
                sources,
                applied: *applied,
            }),
            user: &user_value,
            skipped: &skipped,
            vivify_marks: vivify_marks as usize,
            game_view,
        };
        let b = banner::banner(&self.0, &facts, &option_text_of(option_text));
        let lines = b
            .lines
            .into_iter()
            .map(|l| {
                Json::Obj(vec![
                    ("label".into(), Json::Str(l.label)),
                    ("value".into(), Json::Str(l.value)),
                    ("title".into(), Json::Str(l.title)),
                    ("kind".into(), Json::str(l.kind.name())),
                ])
            })
            .collect();
        Json::Obj(vec![
            ("shown".into(), Json::Bool(b.shown)),
            ("applied".into(), Json::Bool(b.applied)),
            ("toggleShown".into(), Json::Bool(b.toggle_shown)),
            ("title".into(), Json::Str(b.title)),
            ("detail".into(), Json::Str(b.detail)),
            ("lines".into(), Json::Arr(lines)),
        ])
        .stringify()
    }

    /// The marks of an applied request's rows: JSON [[key, title]] (none when not applied).
    pub fn map_marks(&self, map: &str, user: &str, option_text: &js_sys::Function) -> String {
        let Some((values, sources, applied)) = map_layer(&parse(map)) else {
            return "[]".into();
        };
        let user = parse(user);
        let option_text = option_text_of(option_text);
        let layer = MapLayer {
            values: &values,
            sources: &sources,
            applied,
        };
        let marks = if applied {
            values
                .iter()
                .map(|(key, _)| {
                    let yours = self.0.text(key, user.get(key), &option_text);
                    Json::Arr(vec![
                        Json::str(key),
                        Json::Str(banner::map_mark_title(&layer, key, &yours)),
                    ])
                })
                .collect()
        } else {
            Vec::new()
        };
        Json::Arr(marks).stringify()
    }
}
