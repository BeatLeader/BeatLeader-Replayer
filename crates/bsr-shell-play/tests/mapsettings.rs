//! mapsettings against tests/fixtures/js-mapsettings.json.

use bsr_shell_core::json::{self, Json};
use bsr_shell_play::mapsettings::{map_request, skipped_lines, vivify_marks};

fn fixture() -> Json {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-mapsettings.json");
    json::parse(
        &std::fs::read_to_string(&path)
            .expect("tests/fixtures/js-mapsettings.json: run node tools/shell-fixtures.mjs"),
    )
    .unwrap()
}

#[test]
fn requests_as_the_page() {
    let fx = fixture();
    let cases = fx.get("requests").and_then(Json::as_array).unwrap();
    assert!(cases.len() > 100);
    for c in cases {
        let c = c.as_array().unwrap();
        let (raw, difficulty, want, lines) = (
            &c[0],
            c[1].as_str().unwrap(),
            &c[2],
            c[3].as_array().unwrap(),
        );
        let got = map_request(raw, difficulty);
        let what = format!("{} on {difficulty:?}", raw.stringify());
        assert_eq!(
            Json::Obj(got.values.clone()),
            *want.get("values").unwrap(),
            "values: {what}"
        );
        assert_eq!(
            Json::Obj(got.sources.clone()),
            *want.get("sources").unwrap(),
            "sources: {what}"
        );
        let skipped: Vec<Json> = got
            .skipped
            .iter()
            .map(|(p, v, r)| {
                Json::Obj(vec![
                    ("path".into(), Json::str(p)),
                    ("value".into(), v.clone()),
                    ("reason".into(), Json::str(r)),
                ])
            })
            .collect();
        assert_eq!(
            Json::Arr(skipped),
            *want.get("skipped").unwrap(),
            "skipped: {what}"
        );
        let invalid: Vec<Json> = got
            .invalid
            .iter()
            .map(|(p, v)| {
                Json::Obj(vec![
                    ("path".into(), Json::str(p)),
                    ("value".into(), v.clone()),
                ])
            })
            .collect();
        assert_eq!(
            Json::Arr(invalid),
            *want.get("invalid").unwrap(),
            "invalid: {what}"
        );
        let got_lines: Vec<Json> = skipped_lines(&got.skipped)
            .into_iter()
            .map(|(a, b, r)| Json::Arr(vec![Json::str(&a), Json::str(&b), Json::str(r)]))
            .collect();
        assert_eq!(
            Json::Arr(got_lines),
            Json::Arr(lines.to_vec()),
            "lines: {what}"
        );
    }
}

#[test]
fn vivify_marks_as_the_page() {
    let fx = fixture();
    for c in fx.get("marks").and_then(Json::as_array).unwrap() {
        let c = c.as_array().unwrap();
        let got: Vec<(String, Json)> = vivify_marks(&c[0])
            .into_iter()
            .map(|(k, text, lock)| {
                (
                    k,
                    Json::Obj(vec![
                        ("text".into(), Json::str(text)),
                        ("lock".into(), Json::Bool(lock)),
                    ]),
                )
            })
            .collect();
        assert_eq!(Json::Obj(got), c[1], "{}", c[0].stringify());
    }
}
