//! deeplink.rs against web/query.js (tests/fixtures/js-deeplink.json, from tools/shell-fixtures.mjs): every query the
//! website's and the page's links carry passes the whitelist with the page's load and the viewer's values unchanged.

use super::{app_link, parse};
use bsr_shell_core::json::{self, Json};
use bsr_shell_core::query::Load;

fn fixture() -> Json {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-deeplink.json");
    json::parse(
        &std::fs::read_to_string(&path)
            .expect("tests/fixtures/js-deeplink.json: run node tools/shell-fixtures.mjs"),
    )
    .unwrap()
}

/// shared/data.json's environment packs (the app embeds the same file).
fn known_pack(p: &str) -> bool {
    static DATA: &str = include_str!("../../../../../shared/data.json");
    DATA.contains(&format!("\"{p}\": \""))
}

/// A load as query.js loadOf returns it.
fn js_load(l: &Option<Load>) -> Json {
    l.as_ref().map_or(Json::Null, Load::page_json)
}

#[test]
fn views_as_the_page() {
    use bsr_shell_core::query::{hidden_mask, hidden_names, view_of, view_page, Params};
    let fx = fixture();
    let views = fx.get("views").and_then(Json::as_array).unwrap();
    assert!(views.len() >= 20);
    for c in views {
        let c = c.as_array().unwrap();
        let q = c[0].as_str().unwrap();
        let v = view_of(&Params::parse(q));
        assert_eq!(v.page_json(), c[1], "{q}: viewOf");
        let page = view_page(&v);
        assert_eq!(Json::Obj(page.clone()), c[2], "{q}: viewPage");
        let get = |k: &str| bsr_shell_core::json::obj_get(&page, k).cloned();
        assert_eq!(Json::Num(hidden_mask(&get) as f64), c[3], "{q}: hiddenMask");
        assert_eq!(
            Json::Arr(hidden_names(&get).iter().map(|n| Json::str(n)).collect()),
            c[4],
            "{q}: hiddenNames"
        );
    }
}

#[test]
fn page_links_as_the_page() {
    let fx = fixture();
    let cases = fx.get("cases").and_then(Json::as_array).unwrap();
    assert!(cases.len() >= 19);
    for c in cases {
        let c = c.as_array().unwrap();
        let (query, want, viewer) = (c[0].as_str().unwrap(), &c[1], &c[2]);
        let link = parse(&app_link(query), &known_pack)
            .unwrap_or_else(|e| panic!("{query}: refused ({e})"));
        assert!(
            link.dropped.is_empty(),
            "{query}: dropped {:?}",
            link.dropped
        );
        assert_eq!(&js_load(&link.load()), want, "{query}");
        let Json::Obj(keys) = viewer else {
            panic!("{query}: viewer values")
        };
        for (k, v) in keys {
            assert_eq!(
                link.params.get(k).map_or(Json::Null, Json::str),
                *v,
                "{query}: {k}"
            );
        }
    }
}
