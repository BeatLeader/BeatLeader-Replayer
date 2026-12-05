//! deeplink.rs against web/query.js (tests/fixtures/js-deeplink.json, from tools/shell-fixtures.mjs): every query the
//! website's and the page's links carry passes the whitelist with the page's load and the viewer's values unchanged.

use super::{app_link, parse};
use bsr_shell_core::json::{self, Json};
use bsr_shell_core::query::{Load, MapSource};

fn fixture() -> Json {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-deeplink.json");
    json::parse(
        &std::fs::read_to_string(&path)
            .expect("tests/fixtures/js-deeplink.json: run node tools/shell-fixtures.mjs"),
    )
    .unwrap()
}

/// web/data.js's environment packs (the app embeds the same file).
fn known_pack(p: &str) -> bool {
    static DATA: &str = include_str!("../../../../../web/data.js");
    DATA.contains(&format!("\"{p}\": \""))
}

fn s(v: &Option<String>) -> Json {
    v.as_ref().map_or(Json::Null, |x| Json::str(x))
}

fn source(m: &MapSource) -> Json {
    match m {
        MapSource::Hash(h) => Json::Obj(vec![("hash".into(), Json::str(h))]),
        MapSource::Key(k) => Json::Obj(vec![("key".into(), Json::str(k))]),
        MapSource::Zip(z) => Json::Obj(vec![("zip".into(), Json::str(z))]),
    }
}

/// A load as query.js loadOf returns it.
fn js_load(l: &Option<Load>) -> Json {
    let o = |kind: &str, rest: Vec<(&str, Json)>| {
        Json::Obj(
            std::iter::once(("kind".to_owned(), Json::str(kind)))
                .chain(rest.into_iter().map(|(k, v)| (k.to_owned(), v)))
                .collect(),
        )
    };
    match l {
        None => Json::Null,
        Some(Load::Live { player_id }) => o("live", vec![("playerId", Json::str(player_id))]),
        Some(Load::Score { score_id, playlist }) => o(
            "score",
            vec![("scoreId", Json::str(score_id)), ("playlist", s(playlist))],
        ),
        Some(Load::Link { link, playlist }) => o(
            "link",
            vec![("link", Json::str(link)), ("playlist", s(playlist))],
        ),
        Some(Load::Files { map, bsor }) => o(
            "files",
            vec![("map", Json::str(map)), ("bsor", Json::str(bsor))],
        ),
        Some(Load::PlayerScore {
            id,
            hash,
            player_id,
            difficulty,
            mode,
            context,
        }) => o(
            "playerScore",
            vec![
                ("id", s(id)),
                ("hash", s(hash)),
                ("playerID", Json::str(player_id)),
                ("difficulty", Json::str(difficulty)),
                ("mode", Json::str(mode)),
                ("context", Json::str(context)),
            ],
        ),
        Some(Load::Preview {
            source: m,
            difficulty,
            mode,
        }) => o(
            "preview",
            vec![
                ("source", source(m)),
                ("difficulty", s(difficulty)),
                ("mode", s(mode)),
            ],
        ),
        Some(Load::MapScore {
            score_id,
            source: m,
            difficulty,
            mode,
        }) => o(
            "mapScore",
            vec![
                ("scoreId", Json::str(score_id)),
                ("source", source(m)),
                ("difficulty", s(difficulty)),
                ("mode", s(mode)),
            ],
        ),
        Some(Load::Playlist { playlist }) => o("playlist", vec![("playlist", Json::str(playlist))]),
    }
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
        let opt = |s: Option<&str>| s.map_or(Json::Null, Json::str);
        let got = Json::Obj(vec![
            ("zen".into(), Json::Bool(v.zen)),
            (
                "zenWalls".into(),
                opt(v.zen_walls.map(|walls| walls.as_str())),
            ),
            (
                "hide".into(),
                Json::Arr(v.hide.iter().map(|kind| Json::str(kind.name())).collect()),
            ),
            ("hud".into(), v.hud.map_or(Json::Null, Json::Bool)),
            ("stream".into(), Json::Bool(v.stream)),
        ]);
        assert_eq!(got, c[1], "{q}: viewOf");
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
