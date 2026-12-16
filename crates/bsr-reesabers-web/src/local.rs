use bsr_shell_core::json::Json;
use bsr_shell_reesabers::{self as reesabers, Source, UrlFailure};
use wasm_bindgen::prelude::*;

use crate::links::{link_of, records_of};
use crate::setup::added_json;
use crate::{object, parse, setup};

/// JSON {record} or {error}: a picked file's or a URL's bytes as a local preset.
#[wasm_bindgen]
pub fn read_local(bytes: &[u8], file_name: &str, url: Option<String>) -> String {
    Json::Obj(
        match reesabers::read_local(bytes, file_name, url.as_deref()) {
            Ok(record) => object([("record", record)]),
            Err(error) => object([("error", Json::str(&error))]),
        },
    )
    .stringify()
}

#[wasm_bindgen]
pub fn local_record_of(record: &str) -> String {
    reesabers::local_record_of(&parse(record))
        .unwrap_or(Json::Null)
        .stringify()
}

#[wasm_bindgen]
pub fn local_origin(record: &str) -> Option<String> {
    reesabers::local_origin(&parse(record))
}

/// JSON {setup, showMine, message} or {error}.
#[wasm_bindgen]
pub fn add_local(setup_document: &str, record: &str, source: &str, link: &str) -> String {
    let source = source.parse().unwrap_or(Source::Player);
    let added = reesabers::add_local(
        &setup(setup_document),
        &parse(record),
        source,
        link_of(link).as_ref(),
    );
    Json::Obj(match added {
        Ok(added) => added_json(&added),
        Err(error) => object([("error", Json::str(&error))]),
    })
    .stringify()
}

/// JSON {url} or {error}.
#[wasm_bindgen]
pub fn local_url(text: &str) -> String {
    Json::Obj(match reesabers::local_url(text) {
        Ok(url) => object([("url", Json::str(&url))]),
        Err(error) => object([("error", Json::str(error))]),
    })
    .stringify()
}

#[wasm_bindgen]
pub fn url_file_name(url: &str) -> String {
    reesabers::url_file_name(url)
}

/// `status`: the site's HTTP error; none: fetch threw (no answer, or CORS); `too_big`: past the limit.
#[wasm_bindgen]
pub fn local_url_error(url: &str, status: Option<u16>, too_big: bool) -> String {
    let failure = match (status, too_big) {
        (_, true) => UrlFailure::TooBig,
        (Some(status), _) => UrlFailure::Status(status),
        (None, _) => UrlFailure::Blocked,
    };
    reesabers::local_url_error(url, failure)
}

#[wasm_bindgen]
pub fn local_missing(record: &str) -> String {
    let record = parse(record);
    reesabers::local_missing(Some(&record).filter(|record| record.truthy()))
}

#[wasm_bindgen]
pub fn local_not_kept(record: &str) -> String {
    reesabers::local_not_kept(&parse(record))
}

/// Why the profile save and the link wait for the setup's local presets (`records`: [[id, record], ...]).
#[wasm_bindgen]
pub fn local_notice(setup_document: &str, records: &str) -> Option<String> {
    let names = reesabers::local_names(&setup(setup_document), &records_of(records));
    reesabers::local_notice(&names)
}

#[wasm_bindgen]
pub fn local_ids(setup_document: &str) -> Vec<f64> {
    setup(setup_document).local_ids()
}
