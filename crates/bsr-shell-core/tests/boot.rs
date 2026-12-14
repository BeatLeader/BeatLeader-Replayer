//! The rules the page runs through the boot package (crates/bsr-boot-web) against its TypeScript before they moved
//! (tests/fixtures/js-boot.json, frozen in tools/shell-fixtures.mjs): query.ts's TARF / TA live loads, .tarf links,
//! integrationPage and sameMapView; settings.ts's configured keys, iframe switches, layers under the page's own object,
//! labels and tables; net.ts's hosts; loader.ts's helpers.

use bsr_shell_core::json::{self, Json, Object};
use bsr_shell_core::query::{self, error_json, MapViewKey, Params};
use bsr_shell_core::settings::{self, Device, FrameSwitch, Holder, Settings};
use bsr_shell_core::sources;

fn fixture() -> Json {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-boot.json");
    json::parse(&std::fs::read_to_string(path).expect("tests/fixtures/js-boot.json")).unwrap()
}

fn cases<'a>(fx: &'a Json, key: &str) -> &'a [Json] {
    fx.get(key).and_then(Json::as_array).unwrap()
}

fn text(v: &Json) -> &str {
    v.as_str().unwrap()
}

fn object(v: &Json) -> Object {
    v.as_object().map(<[_]>::to_vec).unwrap_or_default()
}

#[test]
fn tarf_and_ta_live_loads() {
    let fx = fixture();
    for case in cases(&fx, "loads") {
        let [query, want] = case.as_array().unwrap() else {
            panic!("{case:?}")
        };
        let got = query::load_of(&Params::parse(text(query))).map_or(Json::Null, |l| l.page_json());
        assert_eq!(&got, want, "{query:?}");
    }
}

#[test]
fn tarf_links_in_the_fields() {
    let fx = fixture();
    for case in cases(&fx, "replayQueries") {
        let [field, want] = case.as_array().unwrap() else {
            panic!("{case:?}")
        };
        let got = query::parse_replay_query(text(field)).map_or_else(error_json, |q| q.page_json());
        assert_eq!(&got, want, "{field:?}");
    }
    for case in cases(&fx, "mapQueries") {
        let [field, want] = case.as_array().unwrap() else {
            panic!("{case:?}")
        };
        let got = query::parse_map_query(text(field)).map_or_else(error_json, |q| q.page_json());
        assert_eq!(&got, want, "{field:?}");
    }
}

#[test]
fn broadcast_settings_in_links() {
    let fx = fixture();
    for case in cases(&fx, "integration") {
        let [query, want] = case.as_array().unwrap() else {
            panic!("{case:?}")
        };
        let got = Json::Obj(query::integration_page(&Params::parse(text(query))));
        assert_eq!(got.stringify(), want.stringify(), "{query:?}");
    }
}

fn map_view(v: &Json) -> MapViewKey {
    let field = |v: Option<&Json>| v.and_then(Json::as_str).map(str::to_owned);
    let source = v.get("source");
    MapViewKey {
        key: field(source.and_then(|s| s.get("key"))),
        source_hash: field(source.and_then(|s| s.get("hash"))),
        hash: field(v.get("hash")),
        difficulty: field(v.get("difficulty")),
        mode: field(v.get("mode")),
    }
}

#[test]
fn same_map_views() {
    let fx = fixture();
    for case in cases(&fx, "sameMapView") {
        let [a, b, want] = case.as_array().unwrap() else {
            panic!("{case:?}")
        };
        // the page's glue answers false for no view
        if *a == Json::Null || *b == Json::Null {
            assert_eq!(*want, Json::Bool(false));
            continue;
        }
        let got = query::same_map_view(&map_view(a), &map_view(b));
        assert_eq!(Json::Bool(got), *want, "{a:?} / {b:?}");
    }
}

#[test]
fn frame_switches() {
    let fx = fixture();
    for case in cases(&fx, "frame") {
        let flag = |key: &str| case.get(key).and_then(Json::as_bool).unwrap();
        let value = flag("value");
        let mut s = Settings::new(None, Object::new(), Device::DESKTOP);
        s.write(FrameSwitch::Loop.key(), Json::Bool(value));
        s.write(FrameSwitch::Autoplay.key(), Json::Bool(value));
        if flag("configured") {
            s.set_page(vec![
                (FrameSwitch::Loop.key().into(), Json::Bool(value)),
                (FrameSwitch::Autoplay.key().into(), Json::Bool(value)),
            ]);
        }
        let in_frame = flag("inFrame");
        let search = Params::parse(text(case.get("search").unwrap()));
        for (switch, want) in [
            (FrameSwitch::Loop, "loop"),
            (FrameSwitch::Autoplay, "autoplay"),
        ] {
            let param = search.get(switch.param()).filter(|_| in_frame);
            let got = s.frame_switch(switch, s.truthy(switch.key()), in_frame, param);
            assert_eq!(got, flag(want), "{case:?}: {want}");
        }
    }
}

fn holder_name(holder: Option<Holder>) -> Json {
    match holder {
        Some(Holder::Page) => Json::str("page"),
        Some(Holder::Map) => Json::str("map"),
        None => Json::Null,
    }
}

fn changed_json(changed: Vec<String>) -> Json {
    Json::Arr(changed.iter().map(|key| Json::str(key)).collect())
}

#[test]
fn embedder_pages_and_the_compositor_reset() {
    let fx = fixture();
    for run in cases(&fx, "pageRuns") {
        let stored = text(run.get("stored").unwrap());
        let mut s = Settings::new(
            Some(stored),
            object(run.get("page").unwrap()),
            Device::DESKTOP,
        );
        for step in cases(run, "steps") {
            let op = text(step.get("op").unwrap());
            let arg = step.get("arg").unwrap();
            let changed = match op {
                "setPage" => changed_json(s.set_page(object(arg))),
                "replacePage" => changed_json(s.replace_page(object(arg))),
                "set" => {
                    let pair = arg.as_array().unwrap();
                    s.set(text(&pair[0]), pair[1].clone());
                    Json::Null
                }
                "resetUser" => {
                    s.reset_user(Device::DESKTOP);
                    Json::Null
                }
                other => panic!("{other}"),
            };
            let what = format!("{op} {}", arg.stringify());
            assert_eq!(&changed, step.get("changed").unwrap(), "{what}: changed");
            for key in cases(step, "configured") {
                assert!(s.is_configured(text(key)), "{what}: {key:?} configured");
            }
            assert_eq!(
                Json::Obj(s.page.clone()).stringify(),
                text(step.get("page").unwrap()),
                "{what}: page"
            );
            assert_eq!(
                s.stored_text(),
                text(step.get("user").unwrap()),
                "{what}: user"
            );
            assert_eq!(
                Json::Obj(s.effective().clone()).stringify(),
                text(step.get("effective").unwrap()),
                "{what}: effective"
            );
            let holders =
                ["showHud", "environment", "volume", "fov"].map(|key| holder_name(s.holder(key)));
            assert_eq!(
                Json::Arr(holders.into()),
                *step.get("holders").unwrap(),
                "{what}: holders"
            );
        }
    }
    assert!(!Settings::new(None, Object::new(), Device::DESKTOP).is_configured("fov"));
}

#[test]
fn writes_to_the_page_object_absorbed() {
    let fx = fixture();
    let run = &cases(&fx, "absorbRuns")[0];
    let mut s = Settings::new(
        None,
        vec![("showHud".into(), Json::Bool(false))],
        Device::DESKTOP,
    );
    let configs = |name: &str| {
        Json::Arr(vec![json::parse(&format!(
            r#"{{"id":"a","name":"{name}","config":{{}},"updated":1}}"#
        ))
        .unwrap()])
    };
    for step in cases(run, "steps") {
        let op = text(step.get("op").unwrap());
        let mut effective = s.effective().clone();
        let mut write = |key: &str, value: Json| json::obj_set(&mut effective, key, value);
        match op {
            "map" => {
                let values = json::parse(r#"{"noteJumpType":"static","fov":90}"#).unwrap();
                let sources = json::parse(r#"{"noteJumpType":"x"}"#).unwrap();
                s.set_map(Some((object(&values), object(&sources))), true);
            }
            "write held + free" => {
                write("noteJumpType", Json::str("dynamic"));
                write("volume", Json::Num(0.7));
                write("showHud", Json::Bool(true));
                write("brandNew", Json::str("x"));
                s.set_effective(effective);
                s.sync();
            }
            "push in place" | "mutate in place" => {
                write(
                    "hitScoreConfigs",
                    configs(if op == "push in place" { "A" } else { "B" }),
                );
                s.set_effective(effective);
                s.sync();
            }
            "envParts" => s.set("envParts", json::parse(r#"{"weave":["a","b"]}"#).unwrap()),
            "unapply" => drop(s.apply_map(false)),
            other => panic!("{other}"),
        }
        assert_eq!(
            s.stored_text(),
            text(step.get("user").unwrap()),
            "{op}: user"
        );
        assert_eq!(
            Json::Obj(s.page.clone()).stringify(),
            text(step.get("page").unwrap()),
            "{op}: page"
        );
        assert_eq!(
            Json::Obj(s.effective().clone()).stringify(),
            text(step.get("effective").unwrap()),
            "{op}: effective"
        );
    }
}

#[test]
fn labels_and_tables() {
    let fx = fixture();
    for case in cases(&fx, "rangeLabels") {
        let [key, value, want] = case.as_array().unwrap() else {
            panic!("{case:?}")
        };
        let got = format!("{}{}", value.to_js_string(), settings::unit(text(key)));
        assert_eq!(got, text(want), "{key:?} {value:?}");
    }
    let unsupported: Object = settings::UNSUPPORTED
        .iter()
        .map(|(k, v)| (k.to_string(), Json::str(v)))
        .collect();
    assert_eq!(Json::Obj(unsupported), *fx.get("unsupported").unwrap());
    let removed: Vec<&str> = cases(&fx, "removed").iter().map(text).collect();
    assert_eq!(removed, settings::REMOVED);
}

#[test]
fn hosts_and_loader_helpers() {
    let fx = fixture();
    for case in cases(&fx, "net") {
        let field = |key: &str| text(case.get(key).unwrap());
        let host = field("host");
        let api = sources::api_url(host);
        assert_eq!(api, field("api"), "{host}");
        assert_eq!(
            sources::replace_cdn_url("https://cdn.replays.beatleader.xyz/a.bsor", host),
            field("cdn"),
            "{host}"
        );
        assert_eq!(
            sources::normalize_link("https://api.beatleader.xyz/replay/1", api),
            field("link"),
            "{host}"
        );
        assert_eq!(
            sources::data_url("objects-abc.bsobj.gz"),
            field("data"),
            "{host}"
        );
    }
    let loader = fx.get("loader").unwrap();
    for case in cases(loader, "difficulties") {
        let [id, want] = case.as_array().unwrap() else {
            panic!("{case:?}")
        };
        let id = id.as_f64().unwrap();
        let got = (id >= 0.0)
            .then(|| sources::difficulty_from_id(id as u32))
            .flatten();
        assert_eq!(got.map_or(Json::Null, Json::str), *want, "{id}");
    }
    for case in cases(loader, "layouts") {
        let [offsets, want] = case.as_array().unwrap() else {
            panic!("{case:?}")
        };
        // the page's glue answers null for no offsets
        if *offsets == Json::Null {
            assert_eq!(*want, Json::Null);
            continue;
        }
        let at = |key: &str| offsets.get(key).and_then(Json::as_f64).map(|v| v as u64);
        let got = sources::layout_from_offsets(
            at("frames").unwrap_or(0),
            at("notes").unwrap_or(0),
            at("customData"),
        );
        let got = got.map_or(Json::Null, |l| {
            json::parse(&format!(
                r#"{{"framesAt":{},"framesEnd":{},"customDataAt":{}}}"#,
                l.frames_at,
                l.frames_end,
                l.custom_data_at.map_or("null".into(), |at| at.to_string())
            ))
            .unwrap()
        });
        assert_eq!(got, *want, "{offsets:?}");
    }
    for case in cases(loader, "folderPaths") {
        let [mode, difficulty, want] = case.as_array().unwrap() else {
            panic!("{case:?}")
        };
        assert_eq!(
            sources::map_folder_difficulty_path(text(mode), text(difficulty)),
            text(want)
        );
    }
    for case in cases(loader, "hashes") {
        let [hash, want] = case.as_array().unwrap() else {
            panic!("{case:?}")
        };
        assert_eq!(sources::normalize_hash(text(hash)), text(want));
    }
}
