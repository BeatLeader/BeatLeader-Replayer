#![allow(dead_code)]

use bsr_shell_core::json::{self, Json};

pub fn fixture() -> Json {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-live.json");
    // what the page's JS live modules computed before the page ran this crate; it stays the reference
    json::parse(&std::fs::read_to_string(&path).expect("tests/fixtures/js-live.json")).unwrap()
}

pub fn arr(v: &Json) -> &[Json] {
    v.as_array()
        .unwrap_or_else(|| panic!("not an array: {}", v.stringify()))
}

pub fn get<'a>(v: &'a Json, key: &str) -> &'a Json {
    v.get(key)
        .unwrap_or_else(|| panic!("no {key} in {}", v.stringify()))
}

pub fn text(v: &Json) -> &str {
    v.as_str()
        .unwrap_or_else(|| panic!("not a string: {}", v.stringify()))
}

pub fn num(v: &Json) -> f64 {
    v.as_f64()
        .unwrap_or_else(|| panic!("not a number: {}", v.stringify()))
}

pub fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|k| u8::from_str_radix(&text[k..k + 2], 16).unwrap())
        .collect()
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn obj(pairs: Vec<(&str, Json)>) -> Json {
    Json::Obj(pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}

pub fn opt_num(v: Option<f64>) -> Json {
    v.map_or(Json::Null, Json::Num)
}

/// The values compared one by one, so a failure names its first difference.
pub fn same(got: &Json, want: &Json, what: &str) {
    assert!(
        got == want,
        "{what}\n  got  {}\n  want {}",
        got.stringify(),
        want.stringify()
    );
}
