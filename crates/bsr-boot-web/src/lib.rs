//! The page's startup package: instantiated before the URL is parsed, ahead of the engine package.
#![cfg(target_arch = "wasm32")]

mod environment;
mod loading;
mod query;
mod settings;
mod sources;
mod trails;
mod volume;

use bsr_shell_core::json::{parse_or_null, Json, Object};

fn parse_object(text: &str) -> Object {
    match parse_or_null(text) {
        Json::Obj(object) => object,
        _ => Object::new(),
    }
}
