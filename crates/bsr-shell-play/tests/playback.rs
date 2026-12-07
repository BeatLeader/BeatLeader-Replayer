//! timeline, speed, skip, ending and hotkeys against tests/fixtures/js-playback.json (what timeline.ts, speed.svelte.ts,
//! compositor-protocol.ts and extras.ts computed).

use bsr_shell_core::json::{self, Json};
use bsr_shell_play::ending::{self, Countdown, EndAction, RandomScore};
use bsr_shell_play::hotkeys::{self, Hotkey, Key};
use bsr_shell_play::skip::{IntroSkip, SkipFrame};
use bsr_shell_play::speed::{self, SlowMo, Speed};
use bsr_shell_play::timeline::{self, Marker, TimelineData};

fn fixture() -> Json {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-playback.json");
    json::parse(&std::fs::read_to_string(path).expect("tests/fixtures/js-playback.json")).unwrap()
}

fn arr(v: &Json) -> &[Json] {
    v.as_array()
        .unwrap_or_else(|| panic!("not an array: {}", v.stringify()))
}

/// Numbers; the fixture writes non-finite ones as {num: "NaN"}.
fn f(v: &Json) -> f64 {
    match v {
        Json::Num(n) => *n,
        Json::Obj(_) => match v.get("num").and_then(Json::as_str) {
            Some("Infinity") => f64::INFINITY,
            Some("-Infinity") => f64::NEG_INFINITY,
            _ => f64::NAN,
        },
        _ => f64::NAN,
    }
}

fn same(a: f64, b: f64) -> bool {
    a == b || (a.is_nan() && b.is_nan())
}

fn s(v: &Json) -> &str {
    v.as_str()
        .unwrap_or_else(|| panic!("not a string: {}", v.stringify()))
}

fn get<'a>(v: &'a Json, key: &str) -> &'a Json {
    v.get(key).unwrap_or(&Json::Null)
}

fn marker_of(m: &Json) -> Option<Marker> {
    Some(Marker {
        kind: s(get(m, "type")).parse().ok()?,
        time: f(get(m, "time")),
        accuracy: f(get(m, "accuracy")),
        duration: m.get("duration").and_then(Json::as_f64),
        count: m.get("count").and_then(Json::as_f64),
    })
}

#[test]
fn times_and_wheel_as_timeline_ts() {
    let fx = fixture();
    for c in arr(get(&fx, "formatSeconds")) {
        let c = arr(c);
        let t = f(&c[0]);
        assert_eq!(timeline::format_seconds(t, false), s(&c[1]), "{t}");
        assert_eq!(timeline::format_seconds(t, true), s(&c[2]), "{t} precise");
    }
    for c in arr(get(&fx, "wheels")) {
        let c = arr(c);
        let got = timeline::wheel_seek_time(
            f(&c[0]),
            f(&c[1]),
            f(&c[2]),
            c[3] == Json::Bool(true),
            f(&c[4]),
        );
        assert!(
            same(got, f(&c[5])),
            "{}: {got}",
            Json::Arr(c.to_vec()).stringify()
        );
    }
}

#[test]
fn markers_as_timeline_ts() {
    let fx = fixture();
    for c in arr(get(&fx, "markerSettings")) {
        let c = arr(c);
        match s(&c[0]).parse::<timeline::MarkerKind>() {
            Ok(kind) => assert_eq!(kind.setting(), s(&c[1])),
            Err(_) => assert_eq!(s(&c[0]), "other"),
        }
    }
    for c in arr(get(&fx, "markerTexts")) {
        let c = arr(c);
        let m = marker_of(&c[0]).unwrap();
        assert_eq!(m.text(), s(&c[1]), "{}", c[0].stringify());
    }
    for c in arr(get(&fx, "gridSteps")) {
        let c = arr(c);
        assert_eq!(
            timeline::grid_step(f(&c[0])),
            f(&c[1]),
            "{}",
            c[0].stringify()
        );
    }
}

#[test]
fn graph_data_as_timeline_ts() {
    let fx = fixture();
    for g in arr(get(&fx, "graphs")) {
        let duration = f(get(g, "duration"));
        let source = s(get(g, "source"));
        let d = TimelineData::parse(source).unwrap();
        let notes: Vec<[f64; 2]> = arr(get(g, "notes"))
            .iter()
            .map(|n| [f(&arr(n)[0]), f(&arr(n)[1])])
            .collect();
        assert_eq!(d.notes, notes);
        let range = arr(get(g, "range"));
        assert_eq!(d.range, [f(&range[0]), f(&range[1])], "{source}");
        let markers = arr(get(g, "markers"));
        assert_eq!(d.markers.len(), markers.len());
        for (m, want) in d.markers.iter().zip(markers) {
            assert_eq!(m.kind.name(), s(get(want, "type")));
            assert_eq!(m.fraction(duration), f(get(want, "frac")));
        }
        let labels: Vec<String> = if d.notes.is_empty() {
            Vec::new()
        } else {
            timeline::grid_lines(d.range)
                .into_iter()
                .map(|(_, label)| label)
                .collect()
        };
        let want: Vec<&str> = arr(get(g, "labels")).iter().map(s).collect();
        assert_eq!(labels, want, "{source}");
        for n in arr(get(g, "next")) {
            let n = arr(n);
            let x = f(&n[0]);
            let got = if d.notes.is_empty() || duration.is_nan() || duration <= 0.0 {
                None
            } else {
                d.next_note(x / 800.0 * duration)
            };
            assert_eq!(got.map(|i| i as f64), n[1].as_f64(), "{source} at {x}");
        }
    }
}

#[test]
fn speed_as_speed_svelte_ts() {
    let fx = fixture();
    for run in arr(get(&fx, "speedRuns")) {
        let name = s(get(run, "name"));
        let mut values = get(run, "settings").clone();
        let read = |values: &Json| SlowMo::read(|k| values.get(k).cloned());
        let mut sp = Speed::new(read(&values));
        let mut now = 0.0;
        for step in arr(get(run, "steps")) {
            let op = s(get(step, "op"));
            let mut calls = Vec::new();
            match op {
                "set" => {
                    let v = match get(step, "value") {
                        Json::Str(t) => bsr_shell_core::number::js_parse_float(t),
                        v => f(v),
                    };
                    calls.push(sp.set(v, now));
                }
                "wheel" => {
                    let v = speed::wheeled(
                        f(get(step, "from")),
                        get(step, "up") == &Json::Bool(true),
                        f(get(step, "step")),
                    );
                    calls.push(sp.set(v, now));
                }
                "replay" => {
                    let info = get(step, "info");
                    let modifiers = info.get("modifiers").and_then(Json::as_str).unwrap_or("");
                    let speed = info.get("speed").and_then(Json::as_f64);
                    if let Some(v) =
                        sp.replay(speed, modifiers, get(step, "fromUrl") == &Json::Bool(true))
                    {
                        calls.push(sp.set(v, now));
                    }
                }
                "markers" => {
                    let markers = get(step, "markers")
                        .as_array()
                        .map(|m| m.iter().filter_map(marker_of).collect::<Vec<_>>());
                    sp.set_slow_mo(read(&values));
                    sp.set_markers(markers.as_deref());
                }
                "settings" => {
                    for (k, v) in get(step, "values").as_object().unwrap() {
                        bsr_shell_core::json::obj_set(
                            match &mut values {
                                Json::Obj(o) => o,
                                _ => unreachable!(),
                            },
                            k,
                            v.clone(),
                        );
                    }
                    sp.set_slow_mo(read(&values));
                }
                "update" => {
                    now = f(get(step, "now"));
                    let u = sp.update(f(get(step, "t")), now);
                    calls.extend(u.set_speed);
                    assert_eq!(
                        u.effective,
                        s(get(step, "effective")),
                        "{name}: {}",
                        step.stringify()
                    );
                }
                "effective" => now = f(get(step, "now")),
                "reset" => sp.reset(),
                _ => unreachable!(),
            }
            let want: Vec<f64> = arr(get(step, "setSpeed")).iter().map(f).collect();
            assert!(
                calls.len() == want.len() && calls.iter().zip(&want).all(|(a, b)| same(*a, *b)),
                "{name}: {} -> {calls:?}",
                step.stringify()
            );
            assert!(
                same(sp.base, f(get(step, "base"))),
                "{name}: {}",
                step.stringify()
            );
            let texts = sp.texts();
            assert_eq!(texts.button, s(get(step, "buttonLabel")));
            assert_eq!(texts.label, s(get(step, "label")));
            assert_eq!(texts.title, s(get(step, "title")));
            assert_eq!(
                speed::SpeedModifier::at(sp.base).map(|m| m.code()),
                get(step, "modifier").as_str()
            );
            assert_eq!(
                sp.replay_modifier.map(|m| m.code()),
                get(step, "replayModifier").as_array().map(|m| s(&m[0]))
            );
            let presets: Vec<(String, f64, bool)> = sp
                .presets()
                .into_iter()
                .map(|p| (p.label, p.value, p.modifier))
                .collect();
            let want: Vec<(String, f64, bool)> = arr(get(step, "presets"))
                .iter()
                .map(|p| {
                    (
                        s(get(p, "label")).to_owned(),
                        f(get(p, "value")),
                        get(p, "modifier") == &Json::Bool(true),
                    )
                })
                .collect();
            assert_eq!(presets, want);
            assert!(
                same(sp.effective_speed(now), f(get(step, "effectiveSpeed"))),
                "{name}: {}",
                step.stringify()
            );
            let preset: Vec<bool> = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 0.85, 1.2]
                .iter()
                .map(|v| sp.is_preset(*v))
                .collect();
            let want: Vec<bool> = arr(get(step, "isPreset"))
                .iter()
                .map(|b| b == &Json::Bool(true))
                .collect();
            assert_eq!(preset, want);
        }
    }
    for c in arr(get(&fx, "replaySpeeds")) {
        let c = arr(c);
        let info = &c[0];
        let modifiers = info.get("modifiers").and_then(Json::as_str).unwrap_or("");
        let got = speed::replay_speed(info.get("speed").and_then(Json::as_f64), modifiers).0;
        assert_eq!(got, f(&c[1]), "{}", info.stringify());
    }
}

#[test]
fn skip_as_extras_ts() {
    let fx = fixture();
    for run in arr(get(&fx, "skipRuns")) {
        let name = s(get(run, "name"));
        let settings = get(run, "settings");
        let auto = (
            get(settings, "autoSkipIntro").truthy(),
            get(settings, "autoSkipOutro").truthy(),
        );
        let mut skip = IntroSkip::default();
        let mut span: Vec<f32> = arr(get(run, "span")).iter().map(|v| f(v) as f32).collect();
        let (mut now, mut playing) = (0.0, true);
        for step in arr(get(run, "steps")) {
            if let Some(n) = step.get("now") {
                now = f(n);
            }
            if let Some(p) = step.get("playing") {
                playing = p == &Json::Bool(true);
            }
            if let Some(sp) = step.get("span") {
                span = arr(sp).iter().map(|v| f(v) as f32).collect();
            }
            let mut seeks = Vec::new();
            let mut notices = Vec::new();
            match s(get(step, "op")) {
                "tick" => {
                    let duration = f(get(step, "duration"));
                    if skip.wants_map(duration) {
                        skip.read_map(duration, &span);
                    }
                    let frame = SkipFrame {
                        time: f(get(step, "t")),
                        playing,
                        auto_intro: auto.0,
                        auto_outro: auto.1,
                        now_ms: now,
                    };
                    seeks.extend(skip.tick(frame));
                }
                "skip" => seeks.extend(skip.skip(now)),
                "key" => {
                    if let Some(kind) = skip.kind {
                        let n = kind.notice();
                        notices.push((n.text.to_owned(), n.icon.to_owned()));
                    }
                    seeks.extend(skip.skip(now));
                }
                "reset" => skip.reset(),
                _ => unreachable!(),
            }
            let want: Vec<f64> = arr(get(step, "seeks")).iter().map(f).collect();
            assert_eq!(seeks, want, "{name}: {}", step.stringify());
            let want: Vec<(String, String)> = arr(get(step, "notices"))
                .iter()
                .map(|n| (s(&arr(n)[0]).to_owned(), s(&arr(n)[1]).to_owned()))
                .collect();
            assert_eq!(notices, want);
            assert_eq!(
                skip.kind.map_or("", |k| k.name()),
                s(get(step, "kind")),
                "{name}: {}",
                step.stringify()
            );
        }
    }
}

#[test]
fn end_and_random_as_extras_ts() {
    let fx = fixture();
    for c in arr(get(&fx, "pauser")) {
        let c = arr(c);
        let got = ending::end_action(
            f(&c[2]),
            f(&c[1]),
            f(&c[3]),
            c[0] == Json::Bool(true),
            c[4] == Json::Bool(true),
        );
        let want: Vec<String> = arr(&c[5]).iter().map(|x| x.stringify()).collect();
        let want = match want.as_slice() {
            [] => None,
            [x] if x == "\"finish\"" => Some(EndAction::Finish),
            [x] if x == "[\"seek\",0]" => Some(EndAction::Loop),
            _ => panic!("{want:?}"),
        };
        assert_eq!(got, want, "{}", Json::Arr(c.to_vec()).stringify());
    }
    let random = get(&fx, "random");
    for c in arr(get(random, "sources")) {
        let c = arr(c);
        let urls: Vec<&str> = arr(&c[1])
            .iter()
            .map(s)
            .filter(|u| !u.ends_with("/user"))
            .collect();
        let source = ending::random_source(c[0].as_str());
        assert_eq!(
            urls,
            [ending::random_score_url(
                "https://api.beatleader.com",
                source
            )]
        );
    }
    let fallback: Vec<&str> = arr(get(random, "fallback")).iter().map(s).collect();
    assert_eq!(
        fallback,
        [
            ending::random_score_url("https://api.beatleader.com", "general"),
            ending::random_score_url("https://api.beatleader.com", ending::EVERYONE),
        ]
    );
    let countdown = get(random, "countdown");
    let score = RandomScore::parse(
        r#"{"id":77,"song":{"cover":"c.png","name":"Song"},"player":{"name":"P"}}"#,
    )
    .unwrap();
    let view = get(countdown, "view");
    assert_eq!(score.cover, s(get(view, "cover")));
    assert_eq!(score.player, s(get(view, "playerName")));
    assert_eq!(score.song, s(get(view, "songName")));
    assert_eq!(format!("/?scoreId={}", score.id), s(get(view, "href")));
    let mut c = Countdown::default();
    c.start();
    for t in arr(get(countdown, "texts")) {
        let t = arr(t);
        let play = c.tick();
        assert_eq!(c.text, s(&t[0]));
        assert_eq!(!play, t[1] == Json::Bool(true));
        if play {
            c.stop();
        }
    }
    // the page's bug: a later countdown showed the last one's "Next in 1 sec..." during its first second
    c.start();
    assert_eq!(c.text, "");
    assert!(!c.tick());
    assert_eq!(c.text, "Next in 10 sec...");
    c.stop();
    c.start();
    assert_eq!(c.text, "");
    c.start();
    c.tick();
    c.start();
    assert_eq!(
        c.text, "Next in 10 sec...",
        "a running countdown keeps its text"
    );
    assert!(RandomScore::parse(r#"{"id":1,"song":null,"player":{}}"#).is_none());
}

/// tools/compositor-tests.mjs's cases: BSOR speed is the practice speed (0 outside practice); TA live and TARF carry a
/// song speed.
#[test]
fn compositor_replay_speeds() {
    for (speed, modifiers, want) in [
        (Some(0.0), "SF,GN", 1.5),
        (Some(0.0), "FS", 1.2),
        (Some(0.0), "NF,SS", 0.85),
        (Some(0.7), "SF", 0.7),
        (Some(1.5), "NoFail", 1.5),
        (Some(0.0), "", 1.0),
        (None, "", 1.0),
    ] {
        assert_eq!(speed::replay_speed(speed, modifiers).0, want, "{modifiers}");
    }
}

#[test]
fn hotkeys_as_ui_svelte_ts() {
    let speed = |base: f64, key: Key, shift: bool| match Hotkey::of(key, shift, false) {
        Some(Hotkey::Speed { up, fine }) => speed::stepped(base, up, fine),
        other => panic!("{other:?}"),
    };
    // the chrome test's: 1.25 then "-" -> 1.15, "Speed: 115%"
    let next = speed(1.25, Key::Minus, false);
    assert_eq!(hotkeys::speed_notice(next).0, "Speed: 115%");
    assert_eq!(speed::rounded(next), 1.15);
    assert_eq!(speed(1.95, Key::Equal, false), 2.0);
    assert_eq!(speed(0.005, Key::Minus, true), 0.0);
    assert_eq!(Hotkey::of(Key::Minus, false, true), None);
    assert_eq!(Hotkey::of(Key::M, false, true), None);
    assert_eq!(Hotkey::of(Key::F, true, false), None);
    assert_eq!(Hotkey::of(Key::F, false, true), Some(Hotkey::Fullscreen));
    assert_eq!(
        Hotkey::of(Key::J, true, false),
        Some(Hotkey::Seek {
            forward: false,
            fine: true
        })
    );
    assert!(Hotkey::of(Key::O, false, false).unwrap().needs_load());
    assert!(!Hotkey::of(Key::ArrowUp, false, false).unwrap().needs_load());
    assert_eq!(hotkeys::seek_step(1.5, 5.0), 7.5);
    assert_eq!(hotkeys::seek_step(1.0, f64::NAN), 0.01);
    assert_eq!(hotkeys::seek_step(0.0, 5.0), 0.01);
    assert_eq!(hotkeys::beat_step(false, true), -0.1);
    assert_eq!(hotkeys::beat_notice(false, true).text, "-0.1 Beat");
    assert_eq!(hotkeys::volume_notice(0.025, false).0, "Volume: 3%");
    assert_eq!(hotkeys::volume_notice(0.0, true).0, "Volume: 0%");
}
