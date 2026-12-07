#![allow(dead_code)]

use bsr_shell_core::json::{self, Json};
use bsr_shell_reesabers::Setup;

pub fn fixture() -> Json {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-reesabers.json");
    json::parse(
        &std::fs::read_to_string(&path)
            .expect("tests/fixtures/js-reesabers.json: run node tools/shell-fixtures.mjs"),
    )
    .unwrap()
}

pub fn section<'a>(fx: &'a Json, path: &[&str]) -> &'a [Json] {
    let mut v = fx;
    for k in path {
        v = v.get(k).unwrap_or_else(|| panic!("fixture: no {path:?}"));
    }
    v.as_array()
        .unwrap_or_else(|| panic!("fixture: {path:?} is not a list"))
}

pub fn case(c: &Json) -> &[Json] {
    c.as_array().expect("a case is a list")
}

/// As JSON.stringify writes it: a non-finite number is null.
pub fn num(n: f64) -> Json {
    if n.is_finite() {
        Json::Num(n)
    } else {
        Json::Null
    }
}

pub fn setup_of(doc: &Json) -> Setup {
    Setup::normalize(Some(doc))
}

pub fn records_of(v: &Json) -> Vec<(f64, Json)> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|r| (case(r)[0].as_f64().unwrap(), case(r)[1].clone()))
        .collect()
}
