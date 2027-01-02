//! Settings, setting calls, camera and song clock against tests/fixtures/js-shell.json; camera poses within ulps. The
//! volume's levels and steps are bsr-shell-core's (tests/fixtures/js-volume.json there).

use bsr_shell_core::json::{self, Json};
use bsr_shell_core::number::js_number;
use bsr_shell_core::query::Params;
use bsr_shell_core::settings::{self, Device, Settings};
use bsr_shell_play::camera::{fpv_call, is_fpv_key, CameraParams, CameraPreset, Cameras};
use bsr_shell_play::settings_apply::{Applier, Call, SIDE_VIEWS};
use bsr_shell_play::songclock::{
    Browser, Command, Element, Observed, PageCommand, Quirks, SongClock, Voice,
};

fn fixture() -> Json {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-shell.json");
    let text = std::fs::read_to_string(&path)
        .expect("tests/fixtures/js-shell.json: run node tools/shell-fixtures.mjs");
    json::parse(&text).unwrap()
}

fn arr(v: &Json) -> &[Json] {
    v.as_array()
        .unwrap_or_else(|| panic!("not an array: {}", v.stringify()))
}

fn text(v: &Json) -> &str {
    v.as_str()
        .unwrap_or_else(|| panic!("not a string: {}", v.stringify()))
}

fn f(v: &Json) -> f64 {
    v.as_f64()
        .unwrap_or_else(|| panic!("not a number: {}", v.stringify()))
}

fn obj(v: &Json) -> json::Object {
    v.as_object().unwrap().to_vec()
}

fn player_calls(calls: Vec<Call>) -> Json {
    Json::Arr(
        calls
            .into_iter()
            .filter(Call::is_player)
            .map(|c| c.to_json())
            .collect(),
    )
}

#[test]
fn defaults_and_game_settings() {
    let fx = fixture();
    assert_eq!(
        Json::Obj(settings::defaults(Device::DESKTOP)),
        fx.get("defaults").unwrap().get("wide").unwrap().clone()
    );
    assert_eq!(
        Json::Obj(settings::defaults(Device::default())),
        fx.get("defaults").unwrap().get("narrow").unwrap().clone()
    );
    assert_eq!(
        Json::Obj(settings::game_settings()),
        fx.get("game").unwrap().clone()
    );
}

#[test]
fn stored_configs() {
    let fx = fixture();
    for case in arr(fx.get("stored").unwrap()) {
        let stored = case.get("stored").unwrap().as_str();
        let s = Settings::new(stored, Vec::new(), Device::DESKTOP);
        assert_eq!(
            s.stored_text(),
            text(case.get("user").unwrap()),
            "stored {stored:?}: user"
        );
        assert_eq!(
            Json::Obj(s.effective().to_vec()).stringify(),
            text(case.get("effective").unwrap()),
            "stored {stored:?}: effective"
        );
    }
}

#[test]
fn layers() {
    let fx = fixture();
    for (name, page) in [("user", Vec::new()), ("game", settings::game_settings())] {
        let mut s = Settings::new(None, page, Device::DESKTOP);
        for (k, step) in arr(fx.get("layers").unwrap().get(name).unwrap())
            .iter()
            .enumerate()
        {
            let op = text(step.get("op").unwrap());
            let changed: Option<Vec<String>> = match op {
                "map" => {
                    let r = step.get("request").unwrap();
                    let request = (!matches!(r, Json::Null)).then(|| {
                        (
                            obj(r.get("values").unwrap()),
                            obj(r.get("sources").unwrap()),
                        )
                    });
                    Some(s.set_map(request, step.get("applied").unwrap().truthy()))
                }
                "apply" => Some(s.apply_map(step.get("on").unwrap().truthy())),
                "set" => {
                    s.set(
                        text(step.get("key").unwrap()),
                        step.get("value").unwrap().clone(),
                    );
                    None
                }
                "write" => {
                    s.write(
                        text(step.get("key").unwrap()),
                        step.get("value").unwrap().clone(),
                    );
                    s.sync();
                    None
                }
                _ => unreachable!(),
            };
            let want_changed = match step.get("changed").unwrap() {
                Json::Null => None,
                v => Some(
                    arr(v)
                        .iter()
                        .map(|x| text(x).to_owned())
                        .collect::<Vec<_>>(),
                ),
            };
            let at = format!("{name} step {k} ({op})");
            assert_eq!(changed, want_changed, "{at}: changed");
            assert_eq!(
                s.stored_text(),
                text(step.get("user").unwrap()),
                "{at}: user"
            );
            assert_eq!(
                Json::Obj(s.effective().to_vec()).stringify(),
                text(step.get("effective").unwrap()),
                "{at}: effective"
            );
            assert_eq!(
                Json::Obj(s.page.clone()).stringify(),
                text(step.get("page").unwrap()),
                "{at}: page"
            );
            let holders: Vec<Json> = ["showHud", "noteJumpType", "headsetOpacity", "volume"]
                .iter()
                .map(|k| match s.holder(k) {
                    Some(settings::Holder::Page) => Json::str("page"),
                    Some(settings::Holder::Map) => Json::str("map"),
                    None => Json::Null,
                })
                .collect();
            assert_eq!(
                Json::Arr(holders),
                step.get("holders").unwrap().clone(),
                "{at}: holders"
            );
        }
    }
}

#[test]
fn imports_and_num() {
    let fx = fixture();
    for case in arr(fx.get("imports").unwrap()) {
        let mut s = Settings::new(None, Vec::new(), Device::DESKTOP);
        let alerts: Vec<Json> =
            match s.import_text(text(case.get("text").unwrap()), Device::DESKTOP) {
                Ok(m) => vec![Json::str(m)],
                Err(m) if m == settings::IMPORT_CORRUPTED => vec![Json::str(&m)],
                Err(m) => panic!("import: {m}"),
            };
        assert_eq!(Json::Arr(alerts), case.get("alerts").unwrap().clone());
        assert_eq!(s.stored_text(), text(case.get("user").unwrap()));
        assert_eq!(
            Json::Obj(s.effective().to_vec()).stringify(),
            text(case.get("effective").unwrap())
        );
    }
    for case in arr(fx.get("nums").unwrap()) {
        let mut s = Settings::new(None, Vec::new(), Device::DESKTOP);
        s.write("volume", case.get("value").unwrap().clone());
        assert_eq!(
            js_number(s.num("volume")),
            text(case.get("num").unwrap()),
            "num of {}",
            case.get("value").unwrap().stringify()
        );
    }
}

#[test]
fn custom_saber_trail_color_switch() {
    let mut s = Settings::new(None, Vec::new(), Device::DESKTOP);
    let mut a = Applier::new(false);
    a.init(&s);
    let mut set = |value: &str| {
        s.set("customSaberTrailColor", Json::str(value));
        a.changed(&s, Some("customSaberTrailColor"))
            .into_iter()
            .find_map(|c| match c {
                Call::SetSwitches {
                    custom_trail_saber_colors,
                    ..
                } => Some(custom_trail_saber_colors),
                _ => None,
            })
    };
    assert_eq!(set("saber"), Some(true));
    assert_eq!(set("model"), Some(false));
}

fn trail_style(calls: Vec<Call>) -> Option<([f64; 2], [f64; 2], bool)> {
    calls.into_iter().find_map(|c| match c {
        Call::SetTrailStyle {
            kinds,
            lengths,
            good,
            ..
        } => Some((kinds, lengths, good != [0.0; 3])),
        _ => None,
    })
}

#[test]
fn trails_per_hand() {
    let (bright, dim, td, slim, none) = (0.0, 1.0, 2.0, 3.0, 4.0);
    let mut s = Settings::new(None, Vec::new(), Device::DESKTOP);
    let mut a = Applier::new(false);
    assert_eq!(
        trail_style(a.init(&s)),
        Some(([bright; 2], [24.0; 2], false))
    );
    let mut set = |key: &str, value: Json| {
        s.set(key, value);
        trail_style(a.changed(&s, Some(key)))
    };
    assert_eq!(
        set("trailType", Json::str("timeDependence")),
        Some(([td; 2], [20.0; 2], true))
    );
    assert_eq!(
        set("trailType", Json::str("none")),
        Some(([none; 2], [20.0; 2], false))
    );
    assert_eq!(
        set("customTrailLeft", Json::str("slim")),
        Some(([none; 2], [20.0; 2], false)),
        "the hands' choices wait for the custom sabers"
    );
    assert_eq!(
        set("customSaberEnabled", Json::Bool(true)),
        Some(([slim, bright], [20.0, 24.0], true)),
        "trailType none hides no custom trail: the right hand's model draws its own"
    );
    for (value, kind) in [
        ("timeDependence", td),
        ("dim", dim),
        ("none", none),
        ("bright", bright),
        ("beatmods:7976", bright),
        ("0123456789abcdef0123456789abcdef", bright),
        ("", bright),
    ] {
        let lengths = [20.0, if kind == bright { 24.0 } else { 20.0 }];
        assert_eq!(
            set("customTrailRight", Json::str(value)),
            Some(([slim, kind], lengths, true)),
            "{value:?}"
        );
    }
    set("gameTrailLength", Json::Num(48.0));
    assert_eq!(
        set("customTrailLeft", Json::str("")),
        Some(([bright; 2], [48.0; 2], false))
    );
    assert_eq!(
        set("customSaberEnabled", Json::Bool(false)),
        Some(([none; 2], [20.0; 2], false)),
        "trailType drives both hands again"
    );
}

#[test]
fn trail_types_read_like_object_keys() {
    let mut s = Settings::new(None, Vec::new(), Device::DESKTOP);
    let mut a = Applier::new(false);
    a.init(&s);
    for (value, kind, length, styled) in [
        (Json::str("constructor"), 4.0, 20.0, false),
        (Json::str("toString"), 4.0, 20.0, false),
        (Json::Arr(vec![Json::str("bright")]), 0.0, 24.0, false),
        (Json::Arr(vec![Json::str("dim")]), 1.0, 20.0, true),
        (Json::str(" slim\n"), 3.0, 20.0, true),
        (Json::str(" bright"), 0.0, 24.0, false),
    ] {
        s.set("trailType", value.clone());
        assert_eq!(
            trail_style(a.changed(&s, Some("trailType"))),
            Some(([kind; 2], [length; 2], styled)),
            "{value:?}"
        );
    }
}

#[test]
fn stored_trail_values_read_alike() {
    use bsr_shell_core::settings::trails::{trail_rows, TrailStyle};
    use bsr_shell_play::custom_models::{Choice, Part, Selection};
    let codes = [
        (TrailStyle::Bright, 0.0),
        (TrailStyle::Dim, 1.0),
        (TrailStyle::TimeDependence, 2.0),
        (TrailStyle::Slim, 3.0),
        (TrailStyle::None, 4.0),
    ];
    let mut s = Settings::new(None, Vec::new(), Device::DESKTOP);
    let mut a = Applier::new(false);
    s.set("customSaberEnabled", Json::Bool(true));
    a.init(&s);
    for value in [
        Json::str(" dim"),
        Json::str("slim\t"),
        Json::str("\ntimeDependence "),
        Json::str(" none "),
        Json::Arr(vec![Json::str("dim")]),
        Json::str("Dim"),
        Json::Num(2.0),
    ] {
        s.set("customTrailLeft", value.clone());
        let kinds = trail_style(a.changed(&s, Some("customTrailLeft"))).map(|t| t.0);
        let get = |key: &str| s.get(key).cloned();
        let session = match Selection::read(&get).choice(Part::TrailLeft) {
            Choice::Style(style) => Some(*style),
            _ => None,
        };
        let drawn = session.unwrap_or(TrailStyle::Bright);
        let code = codes.iter().find(|(style, _)| *style == drawn).unwrap().1;
        assert_eq!(kinds, Some([code, 0.0]), "{value:?}");
        let rows = trail_rows(&get);
        assert_eq!(
            rows.styled,
            drawn != TrailStyle::Bright && drawn != TrailStyle::None,
            "{value:?}"
        );
        assert_eq!(
            rows.time_dependence,
            drawn == TrailStyle::TimeDependence,
            "{value:?}"
        );
    }
}

#[test]
fn saber_shape_and_custom_trail_switches() {
    let mut s = Settings::new(None, Vec::new(), Device::DESKTOP);
    let mut a = Applier::new(false);
    let switches = |calls: Vec<Call>| {
        calls.into_iter().find_map(|c| match c {
            Call::SetSwitches {
                saber_width,
                saber_length,
                saber_rotation,
                custom_trail_flip,
                custom_trail_clamp,
                ..
            } => Some((
                saber_width,
                saber_length,
                saber_rotation,
                custom_trail_flip,
                custom_trail_clamp,
            )),
            _ => None,
        })
    };
    let game_trail = |calls: Vec<Call>| {
        calls.into_iter().find_map(|c| match c {
            Call::SetGameTrail { length, cover } => Some((length, cover)),
            _ => None,
        })
    };
    assert_eq!(switches(a.init(&s)), Some((1.0, 1.0, 0.0, false, false)));
    s.set("saberLength", Json::Num(150.0));
    assert_eq!(
        switches(a.changed(&s, Some("saberLength"))),
        Some((1.0, 1.5, 0.0, false, false))
    );
    s.set("saberRotation", Json::Num(-30.0));
    s.set("customTrailFlip", Json::Bool(true));
    s.set("customTrailClamp", Json::Bool(true));
    assert_eq!(
        switches(a.changed(&s, Some("customTrailClamp"))),
        Some((1.0, 1.5, -30.0, true, true))
    );
    s.set("gameTrailLength", Json::Num(48.0));
    s.set("trailWidth", Json::Num(50.0));
    assert_eq!(
        game_trail(a.changed(&s, Some("trailWidth"))),
        Some((48.0, 0.5))
    );
    for key in [
        "customSaberLength",
        "customSaberRotation",
        "customTrailLength",
        "customTrailWidth",
    ] {
        assert_eq!(s.get(key), None, "{key} is gone");
    }
}

#[test]
fn setting_modules_calls() {
    let fx = fixture();
    let mut steps_run = 0;
    for run in arr(fx.get("apply").unwrap()) {
        let game = text(run.get("page").unwrap()) == "game";
        let page = match run.get("query") {
            Some(q) => bsr_shell_core::query::view_page(&bsr_shell_core::query::view_of(
                &Params::parse(text(q)),
            )),
            None if game => settings::game_settings(),
            None => Vec::new(),
        };
        let mut s = Settings::new(None, page, Device::DESKTOP);
        let (mut cameras, init) = Cameras::new(&mut s, &CameraParams::default());
        assert_eq!(
            player_calls(init),
            run.get("cameraInit").unwrap().clone(),
            "camera init"
        );
        let mut a = Applier::new(game);
        assert_eq!(
            player_calls(a.init(&s)),
            run.get("init").unwrap().clone(),
            "init ({})",
            text(run.get("page").unwrap())
        );
        for (k, step) in arr(run.get("steps").unwrap()).iter().enumerate() {
            let op = text(step.get("op").unwrap());
            let calls = match op {
                "set" => {
                    let key = text(step.get("key").unwrap());
                    s.set(key, step.get("value").unwrap().clone());
                    let mut calls = a.changed(&s, Some(key));
                    calls.extend(cameras.setting_changed(&mut s, key));
                    calls
                }
                "sync" => {
                    s.sync();
                    a.changed(&s, None)
                }
                "profile" => match step.get("value").unwrap() {
                    Json::Null => a.replay_player(&s, None),
                    p => match p.get("profileSettings") {
                        Some(ps) if ps.truthy() => a.replay_player(&s, Some(ps)),
                        _ => Vec::new(),
                    },
                },
                "fullscreen" => {
                    let view = text(step.get("view").unwrap());
                    vec![a.toggle_fullscreen(&s, SIDE_VIEWS.iter().position(|v| *v == view))]
                }
                "session" => {
                    a.session = step.get("on").unwrap().truthy();
                    a.slider_jd = f(step.get("slider").unwrap());
                    Vec::new()
                }
                "reset" => a.new_load(&s, step.get("first").unwrap().truthy()),
                "preview" => a.set_preview(&s, step.get("on").unwrap().truthy()),
                "environment" => a
                    .environment(&s, text(step.get("pack").unwrap()))
                    .into_iter()
                    .collect(),
                _ => unreachable!("{op}"),
            };
            let got = player_calls(calls);
            let want = step.get("calls").unwrap();
            assert_eq!(
                got,
                *want,
                "step {k}: {}\n got  {}\n want {}",
                step.stringify(),
                got.stringify(),
                want.stringify()
            );
            steps_run += 1;
        }
    }
    assert!(steps_run > 400);
}

fn close(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() <= 1e-12 * a.abs().max(b.abs()).max(1.0)
}

fn calls_close(got: &Json, want: &Json) -> bool {
    match (got, want) {
        (Json::Num(a), Json::Num(b)) => close(*a, *b),
        (Json::Arr(a), Json::Arr(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| calls_close(x, y))
        }
        _ => got == want,
    }
}

#[test]
fn camera_events() {
    let fx = fixture();
    for run in arr(fx.get("camera").unwrap()) {
        let search = text(run.get("search").unwrap());
        let stored = run.get("stored").unwrap().as_str();
        let mut s = Settings::new(stored, Vec::new(), Device::DESKTOP);
        let params = CameraParams::from_query(&Params::parse(search));
        let (mut c, calls) = Cameras::new(&mut s, &params);
        let state = |c: &Cameras| -> Vec<Json> {
            let mut v: Vec<Json> = c
                .position
                .iter()
                .chain([c.pitch, c.yaw].iter())
                .chain(c.velocity.iter())
                .chain([c.zoom].iter())
                .map(|x| Json::Num(*x))
                .collect();
            v.push(Json::Bool(c.pov));
            v.push(Json::Bool(c.preview_pov));
            v
        };
        let init = run.get("init").unwrap();
        assert_eq!(
            player_calls(calls),
            *init.get("calls").unwrap(),
            "{search}: init"
        );
        assert!(
            calls_close(&Json::Arr(state(&c)), init.get("state").unwrap()),
            "{search}: init state"
        );
        assert_eq!(
            s.get("fpvCameraIsOn"),
            init.get("fpvCameraIsOn"),
            "{search}: fpvCameraIsOn"
        );
        for (k, step) in arr(run.get("steps").unwrap()).iter().enumerate() {
            let op = text(step.get("op").unwrap());
            let num = |key: &str| step.get(key).map_or(0.0, f);
            let flag = |key: &str| step.get(key).is_some_and(Json::truthy);
            let mut notices = Vec::new();
            let mut query = Json::Null;
            let mut calls = match op {
                "key" => {
                    let code = text(step.get("code").unwrap());
                    if flag("down") {
                        let focus_free = step.get("focus") != Some(&Json::Bool(false));
                        let (calls, notice) = c.key_down(
                            &mut s,
                            code,
                            num("keyCode") as u32,
                            flag("shift"),
                            flag("meta"),
                            focus_free,
                        );
                        notices.extend(notice);
                        calls
                    } else {
                        c.key_up(code);
                        Vec::new()
                    }
                }
                "blur" => {
                    c.blur();
                    Vec::new()
                }
                "mouse" => {
                    match text(step.get("type").unwrap()) {
                        "down" => c.mouse_down(num("button") as u32, num("x"), num("y")),
                        "move" => c.mouse_move(num("x"), num("y")),
                        _ => c.mouse_up(),
                    }
                    Vec::new()
                }
                "touch" => {
                    let points: Vec<(f64, f64)> = arr(step.get("points").unwrap())
                        .iter()
                        .map(|p| (f(&arr(p)[0]), f(&arr(p)[1])))
                        .collect();
                    match text(step.get("type").unwrap()) {
                        "start" => c.touch_start(&points),
                        "move" => c.touch_move(&points, (1280.0, 720.0)),
                        _ => c.touch_end(),
                    }
                    Vec::new()
                }
                "update" => c.update(&s, num("dt")),
                "preset" => {
                    let which = text(step.get("which").unwrap());
                    let preset =
                        CameraPreset::from_name(which).unwrap_or_else(|| panic!("preset {which}"));
                    c.preset(&mut s, preset)
                }
                "save" => {
                    c.save(&mut s);
                    Vec::new()
                }
                "restore" => {
                    c.restore(&mut s);
                    Vec::new()
                }
                "query" => {
                    query = Json::Str(c.position_query(&s));
                    Vec::new()
                }
                "preview" => c.set_preview(&mut s, flag("on")),
                "toHead" => {
                    c.to_head();
                    Vec::new()
                }
                "snap" => c.snap(),
                _ => unreachable!("{op}"),
            };
            for key in c.take_changed() {
                if is_fpv_key(key) {
                    calls.push(fpv_call(&s));
                }
            }
            let at = format!("{search} step {k}: {}", step.stringify());
            let got = player_calls(calls);
            assert!(
                calls_close(&got, step.get("calls").unwrap()),
                "{at}\n got {}",
                got.stringify()
            );
            assert!(
                calls_close(&Json::Arr(state(&c)), step.get("state").unwrap()),
                "{at}\n state {}",
                Json::Arr(state(&c)).stringify()
            );
            let want_notices: Vec<Json> = notices
                .iter()
                .map(|(t, i)| Json::Arr(vec![Json::str(t), Json::str(i)]))
                .collect();
            assert_eq!(
                Json::Arr(want_notices),
                *step.get("notices").unwrap(),
                "{at}: notices"
            );
            assert_eq!(query, *step.get("query").unwrap(), "{at}: query");
            let camera = json::parse(text(step.get("camera").unwrap())).unwrap();
            assert!(
                calls_close(&s.get("camera").cloned().unwrap_or(Json::Null), &camera),
                "{at}: camera"
            );
            assert_eq!(
                s.get("fpvCameraIsOn"),
                step.get("fpvCameraIsOn"),
                "{at}: fpvCameraIsOn"
            );
        }
    }
}

/// song.js's clock runs (its element's drift correction and checks off) for the app's clock and the page's (its
/// element: at the position it was sent to, playing, with data).
#[test]
fn song_clock() {
    song_clock_runs(false);
    song_clock_runs(true);
}

fn song_clock_runs(page: bool) {
    let fx = fixture();
    for (r, run) in arr(fx.get("clock").unwrap()).iter().enumerate() {
        let setup = run.get("setup").unwrap();
        let flag = |key: &str| setup.get(key).is_some_and(Json::truthy);
        let mut c = if page {
            SongClock::for_page(Quirks::of(Browser::Other), 0.0)
        } else {
            SongClock::new()
        };
        if flag("silent") {
            c.release(true, 0.0);
        }
        if flag("copy") {
            c.copy_ready = true;
            c.duration = 200.0;
        }
        c.media_ready = flag("media");
        c.take_commands();
        let (mut ctx, mut now) = (0.0, 0.0);
        let (mut context_running, mut element_time) = (true, 0.0);
        for (k, step) in arr(run.get("steps").unwrap()).iter().enumerate() {
            let op = text(step.get("op").unwrap());
            let num = |key: &str| f(step.get(key).unwrap());
            if page {
                c.observe(Observed {
                    now,
                    context_running,
                    media_ready: flag("media"),
                    duration: if flag("copy") { 200.0 } else { 0.0 },
                    element: Element {
                        future_data: true,
                        time: element_time,
                        ..Element::default()
                    },
                    ..Observed::default()
                });
            }
            let mut value = Json::Null;
            match op {
                "ctx" => ctx = num("t"),
                "now" => now = num("t"),
                "read" => value = Json::Num(c.current_time(ctx, now)),
                "start" => c.start(num("t"), ctx, now),
                "pause" => c.pause(ctx, now),
                "resume" => c.resume(ctx, now),
                "seek" => c.seek(num("t"), ctx, now),
                "speed" => c.set_speed(num("rate"), ctx, now),
                "pitch" => c.set_pitch_compensation(
                    step.get("enabled").unwrap().truthy(),
                    num("threshold"),
                    ctx,
                    now,
                ),
                "stall" => c.set_stall(Some(num("at")), None),
                "unstall" => c.set_stall(None, Some((num("position"), num("time")))),
                "at" => value = c.context_time_at(num("t")).map_or(Json::Null, Json::Num),
                "state" => {
                    value = Json::Arr(vec![
                        Json::Bool(c.playing),
                        c.pending_seek().map_or(Json::Null, Json::Num),
                        Json::Bool(c.picks_media()),
                        Json::Bool(c.wants_buffer_source()),
                        Json::Bool(c.is_media_source()),
                    ])
                }
                _ => unreachable!("{op}"),
            }
            let commands = c.take_commands();
            for command in &commands {
                match command {
                    Command::Suspend => context_running = false,
                    Command::Resume => context_running = true,
                    Command::Page(PageCommand::Seek(t) | PageCommand::SetTime(t)) => {
                        element_time = *t
                    }
                    _ => {}
                }
            }
            let events: Vec<Json> = commands
                .into_iter()
                .filter_map(|e| match e {
                    Command::Start {
                        voice,
                        when,
                        offset,
                        rate,
                    } => Some(Json::Arr(vec![
                        Json::str("start"),
                        Json::str(if voice == Voice::Resampled {
                            "copy"
                        } else {
                            "media"
                        }),
                        Json::Num(when),
                        Json::Num(offset),
                        Json::Num(rate),
                    ])),
                    Command::Suspend => Some(Json::Arr(vec![Json::str("suspend")])),
                    Command::Resume => Some(Json::Arr(vec![Json::str("resume")])),
                    Command::Stop | Command::Rate(_) | Command::Page(_) => None,
                })
                .collect();
            let host = if page { "page" } else { "app" };
            let at = format!("{host} clock run {r} step {k}: {}", step.stringify());
            assert_eq!(value, *step.get("value").unwrap(), "{at}");
            assert_eq!(
                Json::Arr(events),
                *step.get("events").unwrap(),
                "{at}: events"
            );
        }
    }
}

#[test]
fn free_camera_field_of_view_is_a_setting() {
    let mut s = Settings::new(None, Vec::new(), Device::DESKTOP);
    let params = CameraParams::from_query(&Params::parse("cpy=1&cfov=55.5"));
    assert_eq!(params.fov, Some(55.5));
    for bad in ["cfov=", "cfov=9", "cfov=151", "cfov=wide"] {
        assert_eq!(CameraParams::from_query(&Params::parse(bad)).fov, None);
    }
    let (mut c, _) = Cameras::new(&mut s, &params);
    let fov = |calls: Vec<Call>| match calls.as_slice() {
        [Call::SetFreeCamera { fov, .. }] => *fov,
        _ => panic!("{calls:?}"),
    };
    assert_eq!(fov(c.update(&s, 0.0)), 80.0);
    // a range stores its input's text
    s.set("freeCameraFov", Json::str("55.5"));
    assert_eq!(fov(c.update(&s, 0.0)), 55.5);
    assert!(c.position_query(&s).ends_with("&cry=0.000&cfov=55.500"));
    s.set("freeCameraFov", Json::str("abc"));
    assert_eq!(fov(c.update(&s, 0.0)), 80.0);
    // entering a map preview's POV keeps the free camera's setting
    s.set("freeCameraFov", Json::str("55.5"));
    c.set_preview(&mut s, true);
    let calls = c.set_pov(&mut s, true, true);
    assert!(
        matches!(calls.first(), Some(Call::SetFreeCamera { fov, .. }) if *fov == 55.5),
        "{calls:?}"
    );
}

#[test]
fn the_saved_camera_has_its_field_of_view_and_restores_at_rest() {
    let mut s = Settings::new(None, Vec::new(), Device::DESKTOP);
    let (mut c, _) = Cameras::new(&mut s, &CameraParams::default());
    s.set("freeCameraFov", Json::str("70"));
    c.save(&mut s);
    let saved = c.position;
    s.set("freeCameraFov", Json::str("120"));
    c.velocity = [1.0, 0.0, -2.0];
    c.update(&s, 0.01);
    assert_ne!(c.position, saved);
    c.take_changed();
    c.restore(&mut s);
    assert_eq!(c.take_changed(), ["freeCameraFov"]);
    assert_eq!(s.num("freeCameraFov"), 70.0);
    c.update(&s, 0.01);
    assert_eq!(c.position, saved);

    s.set("savedCameraDefault", Json::Bool(true));
    let fov_of_new = |s: &Settings, query: &str| {
        let mut s = s.clone();
        s.set("freeCameraFov", Json::str("120"));
        Cameras::new(&mut s, &CameraParams::from_query(&Params::parse(query)));
        s.num("freeCameraFov")
    };
    assert_eq!(fov_of_new(&s, ""), 70.0);
    assert_eq!(fov_of_new(&s, "cfov=120"), 120.0, "the link's stays");

    s.set("camera", Json::Obj(vec![("px".to_owned(), Json::Num(1.0))]));
    s.set("freeCameraFov", Json::str("95"));
    c.restore(&mut s);
    assert_eq!(s.num("freeCameraFov"), 95.0, "saved without one");
}

#[test]
fn camera_pose_query_and_pitch_clamp_as_javascript() {
    use std::f64::consts::FRAC_PI_2;
    let mut s = Settings::new(None, Vec::new(), Device::DESKTOP);
    let params = CameraParams::from_query(&Params::parse("cpx=-0&cpy=abc&cpz=-0.0&crx=-2"));
    let (mut c, _) = Cameras::new(&mut s, &params);
    let is_positive_zero = |x: f64| x.to_bits() == 0;
    assert!(
        c.position.into_iter().all(is_positive_zero),
        "{:?}",
        c.position
    );
    assert_eq!(c.pitch, -2.0);
    assert!(is_positive_zero(c.yaw));
    for (dy, expected) in [(1000.0, -FRAC_PI_2), (-1000.0, FRAC_PI_2)] {
        c.pitch = 0.0;
        c.mouse_down(0, 0.0, 0.0);
        c.mouse_move(0.0, dy);
        assert_eq!(c.pitch, expected, "{dy}");
    }
    c.mouse_down(0, 0.0, 0.0);
    c.mouse_move(0.0, f64::NAN);
    assert!(c.pitch.is_nan());
    c.pitch = 0.0;
    c.touch_start(&[(0.0, 0.0)]);
    c.touch_move(&[(0.0, f64::NAN)], (100.0, 100.0));
    assert!(c.pitch.is_nan());
}
