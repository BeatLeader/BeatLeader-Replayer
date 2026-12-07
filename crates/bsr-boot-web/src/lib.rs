//! The page's startup logic (bsr_shell_core's query, settings, hosts, volume, environments and the loads' first
//! rules) as a small wasm module (site/src/app/pkg-boot): the page's head requests it at once and
//! site/src/app/boot-pkg.ts instantiates it before early.ts parses the URL, so the code that runs before the engine
//! package and everything after it share it. Values cross as JSON text in the page's shapes.
//!
//! Build: `wasm-pack build crates/bsr-boot-web --target web --out-dir ../../site/src/app/pkg-boot --release`.
#![cfg(target_arch = "wasm32")]

mod environment;
mod loading;
mod query;
mod settings;
mod sources;
mod volume;

use bsr_shell_core::json::{self, Json, Object};

fn parse_json(text: &str) -> Json {
    json::parse(text).unwrap_or(Json::Null)
}

fn parse_object(text: &str) -> Object {
    match parse_json(text) {
        Json::Obj(object) => object,
        _ => Object::new(),
    }
}

fn object<const N: usize>(entries: [(&str, Json); N]) -> Json {
    Json::Obj(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    )
}
