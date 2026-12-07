use bsr_shell_core::json::{parse_or_null, Json};
use bsr_shell_play::mapsettings::banner::{self, BannerFacts, MapLayer, SettingRows};
use bsr_shell_play::mapsettings::{map_request, skipped_lines, vivify_marks};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn map_settings_request(raw: &str) -> String {
    let raw = parse_or_null(raw);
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

#[wasm_bindgen]
pub fn map_settings_vivify_marks(controlled: &str) -> String {
    let marks = vivify_marks(&parse_or_null(controlled))
        .into_iter()
        .map(|(key, text, lock)| Json::Arr(vec![Json::Str(key), Json::str(text), Json::Bool(lock)]))
        .collect();
    Json::Arr(marks).stringify()
}

#[wasm_bindgen]
pub struct MapSettingsBanner(SettingRows);

fn option_text_of(option_text: &js_sys::Function) -> impl Fn(&str, &str, &str) -> String + '_ {
    move |key, value, text| {
        option_text
            .call3(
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

type Entries = Vec<(String, Json)>;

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

    pub fn banner(
        &self,
        map: &str,
        user: &str,
        skipped: &str,
        vivify_marks: u32,
        game_view: bool,
        option_text: &js_sys::Function,
    ) -> String {
        let layer = map_layer(&parse_or_null(map));
        let user = parse_or_null(user);
        let user_value = |key: &str| user.get(key).cloned();
        let skipped: Vec<(String, String, String)> = parse_or_null(skipped)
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
        let banner_view = banner::banner(&self.0, &facts, &option_text_of(option_text));
        let lines = banner_view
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
            ("shown".into(), Json::Bool(banner_view.shown)),
            ("applied".into(), Json::Bool(banner_view.applied)),
            ("toggleShown".into(), Json::Bool(banner_view.toggle_shown)),
            ("title".into(), Json::Str(banner_view.title)),
            ("detail".into(), Json::Str(banner_view.detail)),
            ("lines".into(), Json::Arr(lines)),
        ])
        .stringify()
    }

    pub fn map_marks(&self, map: &str, user: &str, option_text: &js_sys::Function) -> String {
        let Some((values, sources, applied)) = map_layer(&parse_or_null(map)) else {
            return "[]".into();
        };
        let user = parse_or_null(user);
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
