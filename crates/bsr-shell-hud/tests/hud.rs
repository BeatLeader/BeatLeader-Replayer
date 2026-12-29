//! tmp_text, hsv, hit_scores and hud against the page's JS (tests/fixtures/js-hud.json), bit for bit.

use bsr_shell_core::json::{self, Json};
use bsr_shell_hud::atlas::ATLAS_HEIGHT;
use bsr_shell_hud::hit_scores::{self, FrameInputs, HitKind, HitScores, Look};
use bsr_shell_hud::hsv::{self, Details, DisplayMode, Gameplay};
use bsr_shell_hud::hsvedit::choice;
use bsr_shell_hud::hud::{Hud, HudSettings, HudUi};
use bsr_shell_hud::tmp_text::{text_quads, TextOptions, TmpFont, ITALIC};

fn fixture() -> Json {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-hud.json");
    json::parse(
        &std::fs::read_to_string(&path)
            .expect("tests/fixtures/js-hud.json: run node tools/shell-fixtures.mjs"),
    )
    .unwrap()
}

fn web(p: &str) -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../web")
            .join(p),
    )
    .unwrap()
}

fn font() -> TmpFont {
    let mut f = TmpFont::from_json(&web("assets/hitscores/teko-medium-sdf.json")).unwrap();
    f.atlas_x = 0.0;
    f.atlas_y = 512.0;
    hit_scores::add_arrow_glyphs(&mut f);
    f
}

/// The fixtures' quads sample an atlas 1024 texels high.
fn same_quad_float(i: usize, got: f32, want: f32) -> bool {
    if matches!(i % 28, 13 | 15) {
        let want = f64::from(want) * 1024.0 / ATLAS_HEIGHT as f64;
        return (f64::from(got) - want).abs() <= 1e-6;
    }
    got.to_bits() == want.to_bits() || got == want
}

fn arr(v: &Json) -> &[Json] {
    v.as_array()
        .unwrap_or_else(|| panic!("not an array: {}", v.stringify()))
}

fn f(v: &Json) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

fn nums(v: &Json) -> Vec<f64> {
    arr(v).iter().map(f).collect()
}

fn opt3(v: &Json) -> Option<[f64; 3]> {
    v.as_array().map(|a| [f(&a[0]), f(&a[1]), f(&a[2])])
}

fn named_options(name: &str) -> TextOptions {
    match name {
        "score" => hit_scores::score_text(),
        "hsv" => hit_scores::hsv_text(),
        "scoreRich" => TextOptions {
            rich_text: true,
            style: ITALIC,
            ..hit_scores::score_text()
        },
        "scoreRich0" => TextOptions {
            rich_text: true,
            style: 0,
            ..hit_scores::score_text()
        },
        _ => unreachable!(),
    }
}

#[test]
fn tmp_layouts() {
    let fx = fixture();
    let font = font();
    let mut n = 0;
    let mut failures = Vec::new();
    for case in arr(fx.get("layouts").unwrap()) {
        let text = case.get("text").unwrap().as_str().unwrap();
        let (o, options) = match case.get("opts").unwrap().as_str() {
            Some(name) => (name.to_owned(), named_options(name)),
            None => {
                let i = case.get("inline").unwrap();
                let base = if i.get("hsv").unwrap().truthy() {
                    hit_scores::hsv_text()
                } else {
                    hit_scores::score_text()
                };
                (
                    "inline".to_owned(),
                    TextOptions {
                        font_size: f(i.get("fontSize").unwrap()),
                        style: f(i.get("style").unwrap()) as u32,
                        rich_text: i.get("richText").unwrap().truthy(),
                        parse_control_characters: i.get("parseCtrl").unwrap().truthy(),
                        ..base
                    },
                )
            }
        };
        let got = text_quads(text, &font, &options);
        let want = arr(case.get("quads").unwrap());
        if got.len() != want.len() {
            failures.push(format!(
                "{o} {text:?}: {} quads, the page {}",
                got.len(),
                want.len()
            ));
            continue;
        }
        for (k, (g, w)) in got.iter().zip(want).enumerate() {
            let pts: Vec<f64> = arr(w.get("pts").unwrap()).iter().flat_map(nums).collect();
            let gp: Vec<f64> = g.corners.iter().flatten().copied().collect();
            let same = gp == pts
                && (g.solid || g.uv.to_vec() == nums(w.get("uv").unwrap()))
                && g.bold == w.get("bold").unwrap().truthy()
                && g.solid == w.get("solid").unwrap().truthy()
                && g.color == opt3(w.get("color").unwrap())
                && g.alpha == w.get("alpha").unwrap().as_f64();
            if !same {
                failures.push(format!(
                    "{o} {text:?} quad {k}: {g:?}\n    the page {}",
                    w.stringify()
                ));
                break;
            }
            n += 1;
        }
    }
    assert!(
        failures.is_empty(),
        "{} layouts differ:\n  {}",
        failures.len(),
        failures.join("\n  ")
    );
    assert!(n > 1000, "{n} quads");
}

#[test]
fn arrow_glyphs() {
    let fx = fixture();
    let a = fx.get("arrows").unwrap();
    let mut font = TmpFont::from_json(&web("assets/hitscores/teko-medium-sdf.json")).unwrap();
    let alpha = hit_scores::add_arrow_glyphs(&mut font);
    let mut fnv: u32 = 0x811c9dc5;
    for &v in &alpha {
        fnv = (fnv ^ v as u32).wrapping_mul(16777619);
    }
    assert_eq!(
        fnv as f64,
        f(a.get("fnv").unwrap()),
        "the band's SDF (FNV-1a)"
    );
    assert_eq!(
        alpha.iter().map(|&v| v as f64).sum::<f64>(),
        f(a.get("sum").unwrap())
    );
    for g in arr(a.get("glyphs").unwrap()) {
        let v = nums(g);
        let got = font.glyph(v[0] as u32).unwrap();
        assert_eq!(
            [
                got.x,
                got.y,
                got.width,
                got.height,
                got.bearing_x,
                got.bearing_y,
                got.advance,
                got.scale
            ]
            .to_vec(),
            v[1..].to_vec()
        );
    }
}

#[test]
fn hsv_loads() {
    let fx = fixture();
    for case in arr(fx.get("loads").unwrap()) {
        let input = case.get("input").unwrap();
        let r = hsv::load_config(input);
        let at = input.stringify();
        assert_eq!(
            r.state.as_str(),
            case.get("state").unwrap().as_str().unwrap(),
            "{at}: state"
        );
        assert_eq!(
            r.usable,
            case.get("usable").unwrap().truthy(),
            "{at}: usable"
        );
        assert_eq!(
            r.migrated,
            case.get("migrated").unwrap().truthy(),
            "{at}: migrated"
        );
        assert_eq!(
            r.error.is_some(),
            case.get("error").unwrap().truthy(),
            "{at}: error {:?}",
            r.error
        );
        let warnings: Vec<Json> = r.warnings.iter().map(|w| Json::str(w)).collect();
        assert_eq!(
            Json::Arr(warnings),
            *case.get("warnings").unwrap(),
            "{at}: warnings"
        );
        let config = r.config.as_ref().map_or(Json::Null, hsv::write_config);
        assert_eq!(
            config.stringify(),
            case.get("config").unwrap().stringify(),
            "{at}: config"
        );
    }
}

fn configs(fx: &Json) -> Vec<(&'static str, hsv::Config)> {
    let load = |j: Json| hsv::load_config(&j).config.unwrap();
    let hs = fx.get("hitScores").unwrap();
    let default = load(hs.get("builtins").unwrap().get("default").unwrap().clone());
    let vanilla = load(hs.get("builtins").unwrap().get("vanilla").unwrap().clone());
    let custom = custom();
    let with = |mode: DisplayMode| hsv::Config {
        display_mode: mode,
        ..custom.clone()
    };
    vec![
        ("default", default),
        ("vanilla", vanilla),
        ("custom", custom.clone()),
        ("scoreOnTop", with(DisplayMode::ScoreOnTop)),
        ("directions", with(DisplayMode::Directions)),
        ("textOnly", with(DisplayMode::TextOnly)),
        ("none", with(DisplayMode::None)),
        ("numeric", with(DisplayMode::Numeric)),
    ]
}

/// shell-fixtures.mjs hudFixtures `custom`.
fn custom() -> hsv::Config {
    let text = r#"{"majorVersion":3,"minorVersion":7,"patchVersion":4,"displayMode":"format",
        "judgments":[{"threshold":113,"text":"%b|%c|%a|%t|%B|%C|%A|%T|%d|%s|%p|%%|%n|%x|%","color":[1,1,1,1]},{"threshold":100,"text":"<color=yellow>%s</color> %d","color":[0,1,0,1],"fade":true},{"threshold":50,"text":"%s<size=50%>%p%</size>","color":[1,0,0,1],"fade":true},{"threshold":0,"text":"%s","color":[0.2,0.2,0.2,1]}],
        "chainHeadJudgments":[{"threshold":80,"text":"H%s","color":[0,0,1,1]},{"threshold":0,"text":"h%s","color":[0,1,1,1],"fade":true}],
        "chainLinkDisplay":{"text":"L%s","color":[1,0,1,1]},
        "beforeCutAngleJudgments":[{"threshold":70,"text":"+"},{"threshold":0,"text":"-"}],
        "accuracyJudgments":[{"threshold":15,"text":"<u>"},{"threshold":10,"text":"~"}],
        "afterCutAngleJudgments":[{"threshold":30,"text":"+"}],
        "timeDependenceDecimalPrecision":3,"timeDependenceDecimalOffset":1,
        "timeDependenceJudgments":[{"threshold":0.5,"text":"hi %t %% %n %q"},{"threshold":0,"text":"lo %t"}],
        "randomizeBadCutDisplays":false,
        "badCutDisplays":[{"text":"WD","color":[1,1,0,1],"type":"WrongDirection"},{"text":"WC","color":[1,0,1,1],"type":"WrongColor"},{"text":"B","color":[0,1,1,1],"type":"Bomb"},{"text":"A<b>!</b>","color":[1,1,1,1],"type":"All"}],
        "randomizeMissDisplays":true,
        "missDisplays":[{"text":"MISS 1","color":[1,0,0,1]},{"text":"MISS 2","color":[1,0.5,0,1]},{"text":"<i>m3</i>","color":[1,1,1,1]}],
        "fixedPosition":null,"targetPositionOffset":{"x":0.5,"y":0.25,"z":-1}}"#;
    let r = hsv::load_config(&Json::str(text));
    assert!(r.usable, "{:?} {:?}", r.state, r.warnings);
    r.config.unwrap()
}

fn gameplay(name: &str) -> Option<Gameplay> {
    name.parse().ok()
}

#[test]
fn hsv_judgments_and_picks() {
    let fx = fixture();
    let configs = configs(&fx);
    for case in arr(fx.get("judgeds").unwrap()) {
        let name = case.get("config").unwrap().as_str().unwrap();
        let c = &configs.iter().find(|(n, _)| *n == name).unwrap().1;
        let d = case.get("details").unwrap();
        let v3 = |k: &str| {
            let v = nums(d.get(k).unwrap());
            [v[0], v[1], v[2]]
        };
        let details = Details {
            gameplay: gameplay(d.get("gameplay").unwrap().as_str().unwrap()),
            before: f(d.get("before").unwrap()),
            center: f(d.get("center").unwrap()),
            after: f(d.get("after").unwrap()),
            total: f(d.get("total").unwrap()),
            max: f(d.get("max").unwrap()),
            cut_normal: v3("cutNormal"),
            note_position: v3("notePosition"),
            cut_point: v3("cutPoint"),
        };
        let (text, color) = hsv::judge(c, &details);
        assert_eq!(
            text,
            case.get("text").unwrap().as_str().unwrap(),
            "{name} {}",
            d.stringify()
        );
        assert_eq!(
            color.to_vec(),
            nums(case.get("color").unwrap()),
            "{name} {}: color",
            d.stringify()
        );
    }
    for case in arr(fx.get("offs").unwrap()) {
        let n = nums(case.get("n").unwrap());
        let p = nums(case.get("p").unwrap());
        assert_eq!(
            hsv::off_direction([n[0], n[1], n[2]], [p[0], p[1], p[2]], [0.0, 1.0, 0.0]),
            case.get("arrow").unwrap().as_str().unwrap()
        );
    }
    let custom = custom();
    for case in arr(fx.get("picks").unwrap()) {
        let kind: HitKind = case.get("kind").unwrap().as_str().unwrap().parse().unwrap();
        let d = hsv::pick_display(
            &custom,
            kind,
            case.get("ok").unwrap().truthy(),
            f(case.get("ordinal").unwrap()),
            f(case.get("random").unwrap()),
        );
        assert_eq!(
            d.and_then(|d| d.text.clone()),
            case.get("text").unwrap().as_str().map(str::to_owned),
            "{}",
            case.stringify()
        );
    }
}

fn f32s(v: &Json) -> Vec<f32> {
    arr(v).iter().map(|x| f(x) as f32).collect()
}

#[test]
fn hit_score_frames() {
    let fx = fixture();
    let hs = fx.get("hitScores").unwrap();
    let sprites = hs.get("sprites").unwrap();
    let size = |k: &str| {
        let v = nums(sprites.get(k).unwrap());
        (v[2] as usize, v[3] as usize)
    };
    let tmp = TmpFont::from_json(&web("assets/hitscores/teko-medium-sdf.json")).unwrap();
    let (mut h, arrows) = HitScores::new(tmp, [size("missed"), size("bad"), size("line")]);
    assert_eq!(
        (arrows.x, arrows.y, arrows.width, arrows.height),
        (520, 140, 264, 132),
        "the arrows' band in the atlas"
    );
    for (k, name) in ["missed", "bad", "line"].iter().enumerate() {
        let v = nums(sprites.get(name).unwrap());
        let s = h.sprites[k];
        assert_eq!(
            [s.x, s.y, s.width, s.height, s.size[0], s.size[1]].to_vec(),
            v,
            "sprite {name}"
        );
    }
    let recs = f32s(hs.get("recs").unwrap());
    let configs = configs(&fx);
    let cfg = |n: &str| configs.iter().find(|(x, _)| *x == n).unwrap().1.clone();
    let mut frames = 0;
    let mut failures = Vec::new();
    for fr in arr(hs.get("frames").unwrap()) {
        let look = fr.get("look").unwrap().as_str().unwrap();
        h.set_look(match look {
            "game" => Look::Game,
            "master" | "masterGolf" => Look::Master(hsv::master_config()),
            "hsv-default" => Look::Hsv(cfg("default")),
            "hsv-vanilla" => Look::Hsv(cfg("vanilla")),
            _ => Look::Hsv(cfg("custom")),
        });
        let time = f(fr.get("time").unwrap());
        let inp = FrameInputs {
            floor_type: f(fr.get("floorType").unwrap()) as i32,
            italics_off: fr.get("italicsOff").unwrap().truthy(),
            bloom: false,
            context: fr.get("context").unwrap().as_f64(),
        };
        let got = h.quads(&recs, time, inp);
        let want = f32s(fr.get("quads").unwrap());
        frames += 1;
        if got.len() != want.len() {
            failures.push(format!(
                "{look} at {time}: {} quads, the page {}",
                got.len() / 28,
                want.len() / 28
            ));
            continue;
        }
        if let Some((i, (a, b))) = got
            .iter()
            .zip(&want)
            .enumerate()
            .find(|&(i, (&a, &b))| !same_quad_float(i, a, b))
        {
            failures.push(format!(
                "{look} at {time}: float {i} (quad {}, field {}): {a} vs {b}",
                i / 28,
                i % 28
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} frames differ:\n  {}",
        failures.len(),
        failures.join("\n  ")
    );
    assert_eq!(frames, 36);
}

#[test]
fn hit_score_looks() {
    let fx = fixture();
    let b = fx.get("hitScores").unwrap().get("builtins").unwrap();
    let local = json::parse(r#"[{"id":"abc","name":"x","config":{"majorVersion":3,"minorVersion":7,"patchVersion":4,"judgments":[{"threshold":0,"text":"%s"}],"chainHeadJudgments":[{"threshold":0,"text":"%s"}]}},{"id":"bad","config":{"majorVersion":9}}]"#).unwrap();
    let plays = |selected: &str| {
        choice::playing(&choice::Choice {
            hit_scores: true,
            apply_player_settings: false,
            game_view: false,
            shared: None,
            player: None,
            recorded: false,
            selected,
            local: local.as_array().unwrap(),
            server: &[],
            server_json: &|_| None,
        })
        .plays
    };
    for (id, key) in [("hsv-default", "default"), ("hsv-vanilla", "vanilla")] {
        match plays(id) {
            choice::Plays::Hsv(c) => assert_eq!(
                hsv::write_config(&c).stringify(),
                b.get(key).unwrap().stringify(),
                "{id}"
            ),
            other => panic!("{id}: {other:?}"),
        }
    }
    assert!(matches!(plays("game"), choice::Plays::Game));
    assert!(matches!(plays("server:5"), choice::Plays::Classic));
    assert!(matches!(plays("local:abc"), choice::Plays::Hsv(_)));
    assert!(matches!(plays("local:bad"), choice::Plays::Classic));
    assert!(matches!(plays("local:none"), choice::Plays::Classic));
}

#[test]
fn hud_updates() {
    let fx = fixture();
    let mut hud = Hud::new(&web("assets/fonts/Teko-Bold.json")).unwrap();
    for (k, step) in arr(fx.get("hud").unwrap()).iter().enumerate() {
        let ui = step.get("ui").unwrap();
        let b = |key: &str| ui.get(key).is_some_and(Json::truthy);
        let n = |key: &str| ui.get(key).map_or(0.0, f);
        let u = HudUi {
            session: b("session"),
            preview: b("preview"),
            paused: b("paused"),
            finished: b("finished"),
            fps: n("fps"),
            replay_fps: n("replayFps"),
        };
        let s = step.get("settings").map_or(
            HudSettings {
                show_hud: true,
                ..HudSettings::default()
            },
            |s| HudSettings {
                show_hud: s.get("showHud").unwrap().truthy(),
                show_fps: s.get("showFps").unwrap().truthy(),
                lightshow_only: s.get("lightshowMode").and_then(Json::as_str)
                    == Some("full-lightshow"),
            },
        );
        hud.button_hover = step.get("hover").is_some_and(Json::truthy);
        let score = step.get("hud").map_or_else(Vec::new, f32s);
        let cam = f32s(step.get("cam").unwrap());
        let got = hud.update(&u, s, &score, &cam, f(step.get("now").unwrap()));
        match step.get("quads").unwrap() {
            Json::Null => assert!(got.is_none(), "step {k}: no update expected"),
            q => {
                let want = f32s(q);
                let got = got.unwrap_or_else(|| panic!("step {k}: an update expected"));
                assert_eq!(got.len(), want.len(), "step {k}: floats");
                for (i, (a, b)) in got.iter().zip(&want).enumerate() {
                    assert!(
                        same_quad_float(i, *a, *b),
                        "step {k}: float {i} (quad {}, field {}): {a} vs {b}",
                        i / 28,
                        i % 28
                    );
                }
            }
        }
    }
}

#[test]
fn picks_only_whole_list_indexes() {
    let custom = custom();
    for (kind, ordinal, random, text) in [
        (HitKind::Bad, 1.0, 0.0, Some("A<b>!</b>")),
        (HitKind::Bad, 1.5, 0.0, None),
        (HitKind::Bad, 0.5, 0.0, None),
        (HitKind::Bad, -1.0, 0.0, None),
        (HitKind::Bad, 3.0, 0.0, Some("A<b>!</b>")),
        (HitKind::Bomb, 2.25, 0.0, None),
        (HitKind::Miss, 0.0, f64::NAN, None),
        (HitKind::Miss, 0.7, 0.5, Some("MISS 2")),
        (HitKind::Miss, 0.0, 1.5, Some("<i>m3</i>")),
    ] {
        let display = hsv::pick_display(&custom, kind, true, ordinal, random);
        assert_eq!(
            display.and_then(|d| d.text.as_deref()),
            text,
            "{kind:?} {ordinal} {random}"
        );
    }
}

#[test]
fn color_regex_skips_javascript_whitespace() {
    let color = |text: &str| hsv::read_color(Some(&Json::str(text)));
    assert_eq!(
        color("[\u{a0}1,\u{3000}0.5, 0\u{2028}, 1\u{feff}]"),
        [1.0, 0.5, 0.0, 1.0]
    );
    assert_eq!(color("[\u{85}1, 0, 0, 1]"), [0.0; 4]);
    assert_eq!(color("[1,\u{180e}0, 0, 1]"), [0.0; 4]);
}

/// Answers of the page's hsv-config.js before the page ran this crate, none of them in the fixtures.
#[test]
fn hsv_edges_as_the_page() {
    let error = |text: &str| hsv::load_config(&Json::str(text)).error;
    assert_eq!(error("[1]").as_deref(), Some("config: not an object"));
    assert_eq!(error("\"x\"").as_deref(), Some("config: not an object"));
    assert_eq!(
        error("null").as_deref(),
        Some("the config is not a JSON object")
    );
    assert_eq!(
        hsv::load_document(&Json::str("x")).error.as_deref(),
        Some("config: not an object")
    );
    // the trailing comma's lookahead: 199 UTF-16 units
    let emoji = |n: usize| "\u{1F600}".repeat(n);
    assert_eq!(hsv::lenient_json(&format!("[1,/*{}*/]", emoji(90))), "[1]");
    assert_eq!(
        hsv::lenient_json(&format!("[1,/*{}*/]", emoji(120))),
        "[1,]"
    );
    let config = |judgment: &str| {
        let text = format!(
            r#"{{"majorVersion":3,"minorVersion":7,"patchVersion":4,"displayMode":"format","judgments":[{judgment}],"chainHeadJudgments":[{{"threshold":0,"text":"%s"}}],"timeDependenceDecimalPrecision":20,"timeDependenceDecimalOffset":0}}"#
        );
        hsv::load_config(&json::parse(&text).unwrap())
            .config
            .unwrap()
    };
    let cut = |total: f64, max: f64, normal_z: f64| Details {
        gameplay: Some(Gameplay::Normal),
        before: 0.0,
        center: 0.0,
        after: 0.0,
        total,
        max,
        cut_normal: [0.0, 1.0, normal_z],
        note_position: [0.0, 1.0, 0.0],
        cut_point: [0.0, 1.0, 0.0],
    };
    let plain = |text: &str| config(&format!(r#"{{"threshold":0,"text":"{text}"}}"#));
    // Math.round, which floor(x + 0.5) is not at 0.49999999999999994
    assert_eq!(
        hsv::judge(&plain("%p"), &cut(0.49999999999999994, 100.0, 0.0)).0,
        "0"
    );
    // toLocaleString: the shortest round-trip digits, then zeros
    assert_eq!(
        hsv::judge(&plain("%t"), &cut(0.0, 115.0, 0.1)).0,
        "0.10000000149011612000"
    );
    let fade = config(r#"{"threshold":5,"text":"%s","color":[1,0,0,1],"fade":true}"#);
    let (_, color) = hsv::judge(&fade, &cut(f64::NAN, 115.0, 0.0));
    assert!(color.iter().all(|channel| channel.is_nan()), "{color:?}");
}
