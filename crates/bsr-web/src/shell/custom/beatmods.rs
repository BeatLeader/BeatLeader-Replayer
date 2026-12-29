use bsr_shell_core::json::Json;
use bsr_shell_play::custom_models::beatmods::{self, Asset, BrowseQuery, Failure};
use bsr_shell_play::custom_models::ModelRef;
use wasm_bindgen::prelude::*;

use super::models::{kind_of, object, parse, text};

fn asset_json(a: &Asset) -> Json {
    object(vec![
        ("id", Json::Num(a.id as f64)),
        ("type", text(&a.asset_type)),
        ("name", text(&a.name)),
        ("uploader", text(&a.uploader)),
        ("icon", text(&a.icon)),
        ("video", Json::Bool(a.icon_is_video())),
        ("md5", text(&a.md5)),
        ("size", Json::Num(a.size as f64)),
        ("download", text(&a.download)),
        ("file", text(&a.file_name())),
        ("refusal", a.refusal().map_or(Json::Null, |r| text(&r))),
        ("source", text(&ModelRef::BeatMods(a.id).text())),
        ("page", text(&beatmods::page_url(a.id))),
    ])
}

#[wasm_bindgen]
pub struct BeatModsList {
    assets: Vec<Asset>,
}

#[wasm_bindgen]
impl BeatModsList {
    #[wasm_bindgen(constructor)]
    pub fn new(answer: &str) -> Result<BeatModsList, JsValue> {
        beatmods::read_list(answer)
            .map(|assets| BeatModsList { assets })
            .map_err(|e| JsValue::from_str(&e))
    }

    pub fn browse(&self, query: &str) -> String {
        let query = BrowseQuery::from_json(&parse(query));
        let page = beatmods::browse(&self.assets, &query);
        let cards = page
            .shown
            .iter()
            .map(|k| {
                let a = &self.assets[*k];
                let mut card = asset_json(a);
                if let Json::Obj(fields) = &mut card {
                    fields.push(("sub".into(), text(&beatmods::card_sub(a))));
                    fields.push(("title".into(), text(&beatmods::card_title(a, &self.assets))));
                }
                card
            })
            .collect();
        object(vec![
            ("cards", Json::Arr(cards)),
            ("total", Json::Num(page.total as f64)),
            ("page", Json::Num(page.page as f64)),
            ("pages", Json::Num(page.pages as f64)),
            ("line", text(&beatmods::browse_line(&page))),
            (
                "chips",
                Json::Arr(
                    beatmods::tag_chips(&self.assets, &query.tags)
                        .iter()
                        .map(|t| text(t))
                        .collect(),
                ),
            ),
        ])
        .stringify()
    }

    pub fn asset(&self, id: f64) -> String {
        self.assets
            .iter()
            .find(|a| a.id as f64 == id)
            .map_or(Json::Null, asset_json)
            .stringify()
    }
}

#[wasm_bindgen]
pub fn beatmods_asset(answer: &str) -> Result<String, JsValue> {
    beatmods::read_asset(answer)
        .map(|a| asset_json(&a).stringify())
        .map_err(|e| JsValue::from_str(&e))
}

#[wasm_bindgen]
pub fn beatmods_list_url(asset_type: &str) -> String {
    beatmods::list_url(asset_type)
}

#[wasm_bindgen]
pub fn beatmods_asset_url(id: f64) -> String {
    beatmods::asset_url(id as u64)
}

#[wasm_bindgen]
pub fn beatmods_list_error(status: Option<u16>, why: Option<String>) -> String {
    beatmods::list_error(failure(status, why.as_deref()))
}

#[wasm_bindgen]
pub fn beatmods_download_error(name: &str, status: Option<u16>, why: Option<String>) -> String {
    beatmods::download_error(name, failure(status, why.as_deref()))
}

#[wasm_bindgen]
pub fn beatmods_mismatch_error(name: &str) -> String {
    beatmods::mismatch_error(name)
}

#[wasm_bindgen]
pub fn beatmods_kind_error(
    kind: &str,
    asset_type: &str,
    name: &str,
) -> Result<Option<String>, JsValue> {
    Ok(beatmods::kind_error(kind_of(kind)?, asset_type, name))
}

fn failure(status: Option<u16>, why: Option<&str>) -> Failure<'_> {
    match (status, why) {
        (Some(status), _) => Failure::Status(status),
        (None, Some(why)) => Failure::Failed(why),
        (None, None) => Failure::Blocked,
    }
}
