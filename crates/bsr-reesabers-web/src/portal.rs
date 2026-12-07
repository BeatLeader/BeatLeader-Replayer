use bsr_shell_core::json::Json;
use bsr_shell_reesabers::{
    self as reesabers, page_count, BrowsePage, BrowseQuery, PortalCard, Scope,
};
use wasm_bindgen::prelude::*;

use crate::object;
use crate::profile::body_json;

#[allow(clippy::too_many_arguments)]
#[wasm_bindgen]
pub fn browse_url(
    api: &str,
    tab: &str,
    search: &str,
    sort: &str,
    desc: bool,
    parts: u32,
    tags: u32,
    page: u32,
) -> String {
    let scope = Scope::ALL
        .into_iter()
        .find(|scope| scope.tab() == tab)
        .unwrap_or(Scope::ALL[0]);
    let query = BrowseQuery {
        search: search.to_owned(),
        sort: sort.parse().unwrap_or_default(),
        desc,
        parts,
        tags,
        page,
    };
    query.url(api, scope)
}

fn card_json(card: PortalCard) -> Json {
    Json::Obj(object([
        ("id", card.id.map_or(Json::Null, Json::Num)),
        ("name", Json::Str(card.name)),
        ("owner", Json::Str(card.owner)),
        ("parts", Json::Num(f64::from(card.parts))),
        ("cover", card.cover.map_or(Json::Null, Json::Str)),
        ("record", card.record.unwrap_or(Json::Null)),
    ]))
}

#[wasm_bindgen]
pub fn browse_page(text: &str) -> String {
    let answer = match BrowsePage::read(text) {
        Ok(page) => {
            let pages = page_count(page.total);
            let cards = page.cards.into_iter().map(card_json).collect();
            object([
                ("cards", Json::Arr(cards)),
                ("pages", Json::Num(f64::from(pages))),
            ])
        }
        Err(error) => object([("error", Json::Str(error))]),
    };
    Json::Obj(answer).stringify()
}

#[wasm_bindgen]
pub fn player_setup(status: Option<u16>, text: &str) -> String {
    reesabers::player_answer(status, text)
        .map_or(Json::Null, |body| body_json(&body))
        .stringify()
}
