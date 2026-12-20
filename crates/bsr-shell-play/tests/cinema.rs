//! cinema against tests/fixtures/js-cinema.json: texts, scenes, screens, sources and frame / sync steps.

use bsr_shell_core::json::{self, Json};
use bsr_shell_play::cinema::{
    self as c, Act, Element, FrameIn, ScreenOptions, Source, Still, VideoSync,
};

fn fixture() -> Json {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-cinema.json");
    json::parse(
        &std::fs::read_to_string(&path)
            .expect("tests/fixtures/js-cinema.json: run node tools/shell-fixtures.mjs"),
    )
    .unwrap()
}

fn list<'a>(fx: &'a Json, key: &str) -> &'a [Json] {
    fx.get(key)
        .and_then(Json::as_array)
        .unwrap_or_else(|| panic!("fixture {key}"))
}

fn s(v: &Json) -> &str {
    v.as_str().unwrap()
}

#[test]
fn texts_as_the_page() {
    let fx = fixture();
    for e in list(&fx, "safes") {
        let e = e.as_array().unwrap();
        assert_eq!(c::file_safe(s(&e[0])), s(&e[1]));
    }
    for e in list(&fx, "urls") {
        let e = e.as_array().unwrap();
        assert_eq!(
            bsr_shell_core::youtube::youtube_id(s(&e[0])).as_deref(),
            e[1].as_str(),
            "{}",
            s(&e[0])
        );
    }
    for e in list(&fx, "media") {
        let e = e.as_array().unwrap();
        assert_eq!(
            c::is_media_url(s(&e[0])),
            e[1] == Json::Bool(true),
            "{}",
            s(&e[0])
        );
    }
    for e in list(&fx, "configTexts") {
        let e = e.as_array().unwrap();
        let got = c::parse_config(s(&e[0]).as_bytes());
        match &e[1] {
            Json::Str(x) if x == "error" => assert!(got.is_err(), "{}", s(&e[0])),
            Json::Null => assert_eq!(got, Ok(None), "{}", s(&e[0])),
            want => assert_eq!(got, Ok(Some(want.clone())), "{}", s(&e[0])),
        }
    }
}

#[test]
fn scenes_and_screens_as_the_page() {
    let fx = fixture();
    let scenes = list(&fx, "sceneCases");
    for e in scenes {
        let e = e.as_array().unwrap();
        assert_eq!(
            c::cinema_scene(
                &e[0],
                s(&e[1]),
                e[2] == Json::Bool(true),
                e[3] == Json::Bool(true)
            ),
            s(&e[4]),
            "{}",
            e[0].stringify()
        );
    }
    let screens = list(&fx, "screens");
    for e in screens {
        let e = e.as_array().unwrap();
        let cc = c::color_correction(&e[0]);
        assert_eq!(
            cc.clone().unwrap_or(Json::Null),
            e[3],
            "ccOf {}",
            e[0].stringify()
        );
        let o = &e[4];
        let opts = ScreenOptions {
            curved: o.get("curved") == Some(&Json::Bool(true)),
            transparent: o.get("transparent") == Some(&Json::Bool(true)),
            roundness: o.get("roundness").and_then(Json::as_f64).unwrap(),
        };
        let got = c::screen_of(&e[0], s(&e[1]), e[2].as_f64().unwrap(), cc.as_ref(), opts);
        assert_eq!(
            got.stringify(),
            e[5].stringify(),
            "screenOf {} {}",
            e[0].stringify(),
            s(&e[1])
        );
    }
    assert!(scenes.len() >= 100 && screens.len() >= 100);
}

#[test]
fn sources_as_the_page() {
    let fx = fixture();
    for e in list(&fx, "sources") {
        let e = e.as_array().unwrap();
        let local = e[1] == Json::Bool(true);
        let got = c::sources_of(&e[0], local, &e[2]);
        let tried: Vec<&str> = e[3].as_array().unwrap().iter().map(s).collect();
        let mut rest = got.as_slice();
        if local {
            match got.first() {
                Some(Source::Local(names)) => assert_eq!(
                    names.iter().map(String::as_str).collect::<Vec<_>>(),
                    tried,
                    "{}",
                    e[0].stringify()
                ),
                other => panic!("no local names: {other:?}"),
            }
            rest = &got[1..];
        } else {
            assert!(tried.is_empty());
        }
        let want = &e[4];
        match (rest.first(), want) {
            (None, Json::Null) => {}
            (Some(Source::Youtube { id, url }), w) => {
                assert_eq!(
                    w.get("kind").and_then(Json::as_str),
                    Some("youtube"),
                    "{}",
                    e[0].stringify()
                );
                assert_eq!(Some(id.as_str()), w.get("id").and_then(Json::as_str));
                assert_eq!(Some(url.as_str()), w.get("url").and_then(Json::as_str));
            }
            (Some(Source::File(url)), w) => {
                assert_eq!(
                    w.get("kind").and_then(Json::as_str),
                    Some("file"),
                    "{}",
                    e[0].stringify()
                );
                assert_eq!(Some(url.as_str()), w.get("url").and_then(Json::as_str));
            }
            (got, w) => panic!("{}: {got:?} vs {}", e[0].stringify(), w.stringify()),
        }
    }
}

fn act_of(j: &Json) -> Act {
    let a = j.as_array().unwrap();
    match s(&a[0]) {
        "preload" => Act::PreloadAuto,
        "play" => Act::Play,
        "pause" => Act::Pause,
        "seek" => Act::Seek(a[1].as_f64().unwrap()),
        "rate" => Act::Rate(a[1].as_f64().unwrap()),
        x => panic!("act {x}"),
    }
}

#[test]
fn frames_and_sync_as_the_page() {
    let fx = fixture();
    let mut total = 0;
    for run in list(&fx, "runs") {
        let config = run.get("config").unwrap();
        let youtube = run.get("youtube") == Some(&Json::Bool(true));
        let mut sync = VideoSync::new(run.get("startedAt").and_then(Json::as_f64).unwrap());
        let name = run.get("name").and_then(Json::as_str).unwrap();
        for (k, step) in run
            .get("steps")
            .and_then(Json::as_array)
            .unwrap()
            .iter()
            .enumerate()
        {
            let st = step.as_array().unwrap();
            let (i, want) = (&st[0], &st[1]);
            let f = |k: &str| i.get(k).and_then(Json::as_f64).unwrap();
            let b = |k: &str| i.get(k) == Some(&Json::Bool(true));
            let e = i.get("element").unwrap();
            let eb = |k: &str| e.get(k) == Some(&Json::Bool(true));
            let still = match i.get("still").unwrap() {
                Json::Str(x) if x == "off" => Still::Off,
                Json::Str(x) if x == "loading" => Still::Loading,
                Json::Str(x) if x == "none" => Still::None,
                Json::Num(a) => Still::Image(*a),
                x => panic!("still {x:?}"),
            };
            let broken = b("broken");
            let input = FrameIn {
                time: f("t"),
                playing: b("playing"),
                speed: f("speed"),
                now: f("now"),
                broken,
                aspect: i.get("aspect").and_then(Json::as_f64),
                still,
                still_ready: b("stillReady"),
                framed: b("framed"),
                duration: c::duration_of(config, f("sourceDuration"), broken),
                user_ms: f("userMs"),
                element: Element {
                    youtube: eb("youtube"),
                    ready: eb("ready"),
                    playing: eb("playing"),
                    seeking: eb("seeking"),
                    ended: eb("ended"),
                    buffered: eb("buffered"),
                    preload_auto: eb("preloadAuto"),
                    time: e.get("time").and_then(Json::as_f64).unwrap(),
                },
            };
            let out = sync.frame(config, youtube, &input);
            let acts: Vec<Act> = want
                .get("acts")
                .and_then(Json::as_array)
                .unwrap()
                .iter()
                .map(act_of)
                .collect();
            assert_eq!(out.acts, acts, "{name} step {k}");
            assert_eq!(
                out.brightness,
                want.get("brightness").and_then(Json::as_f64).unwrap(),
                "{name} step {k} brightness"
            );
            assert_eq!(
                out.still_shown,
                want.get("stillShown") == Some(&Json::Bool(true)),
                "{name} step {k} still"
            );
            // The page records width / height: the aspect within an ulp.
            let placed = want.get("placed").and_then(Json::as_f64);
            assert_eq!(
                out.placed.is_some(),
                placed.is_some(),
                "{name} step {k} placed"
            );
            if let (Some(a), Some(b)) = (out.placed, placed) {
                assert!((a - b).abs() < 1e-12, "{name} step {k} placed {a} vs {b}");
            }
            total += 1;
        }
    }
    assert!(total >= 2000, "{total} steps");
}
