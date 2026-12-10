//! The ReeSabers setups package, loaded on the page's first ReeSabers use.
#![cfg(target_arch = "wasm32")]

mod lines;
mod links;
mod local;
mod plan;
mod portal;
mod profile;
mod setup;
mod tables;

use bsr_shell_core::json::{self, Json, Object};
use bsr_shell_reesabers::Setup;
use wasm_bindgen::prelude::*;

pub use plan::ExtPlan;

fn parse(text: &str) -> Json {
    json::parse(text).unwrap_or(Json::Null)
}

fn setup(text: &str) -> Setup {
    Setup::normalize(Some(&parse(text)))
}

fn scalar(value: &JsValue) -> Json {
    value
        .as_f64()
        .map(Json::Num)
        .or_else(|| value.as_string().map(Json::Str))
        .unwrap_or(Json::Null)
}

pub(crate) fn object<const N: usize>(entries: [(&str, Json); N]) -> Object {
    entries
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect()
}

fn texts(items: &[&str]) -> Json {
    Json::Arr(items.iter().map(|item| Json::str(item)).collect())
}

fn range(bounds: [f64; 2]) -> Json {
    Json::Arr(bounds.map(Json::Num).to_vec())
}

fn bit_name((bit, name): (u32, &str)) -> Json {
    Json::Obj(object([
        ("bit", Json::Num(f64::from(bit))),
        ("name", Json::str(name)),
    ]))
}
