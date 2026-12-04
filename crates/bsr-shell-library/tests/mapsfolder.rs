//! mapsfolder against the page's JS (tests/fixtures/js-mapsfolder.json), every number the same double.

use bsr_shell_core::json::{self, Json};
use bsr_shell_library::mapsfolder::{self, MapInfo};

fn fixture() -> Json {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-mapsfolder.json");
    json::parse(
        &std::fs::read_to_string(&path)
            .expect("tests/fixtures/js-mapsfolder.json: run node tools/shell-fixtures.mjs"),
    )
    .unwrap()
}

fn arr(v: &Json) -> &[Json] {
    v.as_array()
        .unwrap_or_else(|| panic!("not an array: {}", v.stringify()))
}

fn f(v: &Json) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

fn info_json(i: &MapInfo) -> Json {
    let s = |v: &str| Json::str(v);
    let sets = i
        .sets
        .iter()
        .map(|set| {
            let ds = set
                .difficulties
                .iter()
                .map(|d| {
                    let mut o = Vec::new();
                    if let Some(x) = &d.difficulty {
                        o.push(("difficulty".to_owned(), s(x)));
                    }
                    o.push(("label".to_owned(), d.label.as_deref().map_or(Json::Null, s)));
                    Json::Obj(o)
                })
                .collect();
            Json::Obj(vec![
                ("characteristic".into(), s(&set.characteristic)),
                ("difficulties".into(), Json::Arr(ds)),
            ])
        })
        .collect();
    Json::Obj(vec![
        ("song".into(), s(&i.song)),
        ("sub".into(), s(&i.sub)),
        ("artist".into(), s(&i.artist)),
        ("mapper".into(), s(&i.mapper)),
        ("bpm".into(), Json::Num(i.bpm)),
        ("cover".into(), s(&i.cover)),
        ("songFile".into(), s(&i.song_file)),
        ("environment".into(), s(&i.environment)),
        ("sets".into(), Json::Arr(sets)),
    ])
}

#[test]
fn my_maps_as_maps_folder_js() {
    let fx = fixture();
    for c in arr(fx.get("kinds").unwrap()) {
        let c = arr(c);
        let children: Vec<&str> = arr(&c[1]).iter().map(|x| x.as_str().unwrap()).collect();
        assert_eq!(
            mapsfolder::classify_folder(c[0].as_str().unwrap(), &children).as_str(),
            c[2].as_str().unwrap()
        );
    }
    let mut infos = Vec::new();
    for c in arr(fx.get("infos").unwrap()) {
        let c = arr(c);
        let got = mapsfolder::parse_info(c[0].as_str().unwrap());
        assert_eq!(
            got.as_ref()
                .map(info_json)
                .unwrap_or(Json::Null)
                .stringify(),
            c[1].stringify(),
            "parseInfo({})",
            c[0].stringify()
        );
        if let Some(i) = &got {
            let b = mapsfolder::badges(i);
            let want = &c[2];
            assert_eq!(
                b.characteristic,
                want.get("characteristic").and_then(Json::as_str).unwrap()
            );
            assert_eq!(
                b.list,
                arr(want.get("list").unwrap())
                    .iter()
                    .map(|x| x.as_str().unwrap().to_owned())
                    .collect::<Vec<_>>()
            );
            assert_eq!(b.others as f64, f(want.get("others").unwrap()));
        }
        infos.push(got);
    }
    let cards: Vec<(String, Option<MapInfo>)> = arr(fx.get("cards").unwrap())
        .iter()
        .map(|c| {
            let folder = c.get("folder").and_then(Json::as_str).unwrap().to_owned();
            // The cards' infos are the fixture's first two (v2 / v4) samples.
            let info = match folder.as_str() {
                "1a2b (Song - Mapper)" => infos[0].clone(),
                "WIP thing" => infos[1].clone(),
                _ => None,
            };
            (folder, info)
        })
        .collect();
    for c in arr(fx.get("filters").unwrap()) {
        let c = arr(c);
        let q = c[0].as_str().unwrap();
        let got: Vec<Json> = cards
            .iter()
            .map(|(folder, info)| Json::Bool(mapsfolder::matches_filter(folder, info.as_ref(), q)))
            .collect();
        assert_eq!(Json::Arr(got).stringify(), c[1].stringify(), "filter {q:?}");
    }
    for c in arr(fx.get("agos").unwrap()) {
        let c = arr(c);
        assert_eq!(mapsfolder::ago(f(&c[0]), f(&c[1])), c[2].as_str().unwrap());
    }
}
