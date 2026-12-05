//! hsvedit, gradients and brighten against the page's JS (tests/fixtures/js-hsv.json).

use bsr_shell_core::json::{self, Json};
use bsr_shell_hud::hsv::{self, ConfigState, Gameplay};
use bsr_shell_hud::hsvedit::{self as e, Item, Style, StyleState, StyleValue, TokenSet};
use bsr_shell_play::settings_apply::{
    gradient_css_stops, parse_stops, preset_of, GRADIENT_PRESETS,
};

fn fixture() -> Json {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-hsv.json");
    json::parse(
        &std::fs::read_to_string(&path)
            .expect("tests/fixtures/js-hsv.json: run node tools/shell-fixtures.mjs"),
    )
    .unwrap()
}

fn arr(v: &Json) -> &[Json] {
    v.as_array().unwrap_or(&[])
}
fn s(v: &Json) -> &str {
    v.as_str().unwrap_or("")
}
fn n(v: &Json) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}
fn num(v: f64) -> Json {
    if v.is_finite() {
        Json::Num(v)
    } else {
        Json::Null
    }
}
fn items_json(items: &[Item]) -> Json {
    Json::Arr(
        items
            .iter()
            .map(|it| Json::Arr(vec![Json::str(it.kind()), Json::str(it.value())]))
            .collect(),
    )
}
fn items_of(v: &Json) -> Vec<Item> {
    arr(v)
        .iter()
        .map(|p| {
            let p = arr(p);
            let v = s(&p[1]).to_owned();
            match s(&p[0]) {
                "tok" => Item::Token(v),
                "tag" => Item::Tag(v),
                _ => Item::Text(v),
            }
        })
        .collect()
}
fn list(v: &Json) -> Vec<Json> {
    arr(v).to_vec()
}
fn details_json(d: &hsv::Details) -> Json {
    let v3 = |a: [f64; 3]| Json::Arr(a.iter().map(|x| Json::Num(*x)).collect());
    Json::Obj(vec![
        (
            "gameplay".into(),
            Json::str(d.gameplay.map_or("", Gameplay::as_str)),
        ),
        ("before".into(), Json::Num(d.before)),
        ("center".into(), Json::Num(d.center)),
        ("after".into(), Json::Num(d.after)),
        ("total".into(), Json::Num(d.total)),
        ("max".into(), Json::Num(d.max)),
        ("cutNormal".into(), v3(d.cut_normal)),
        ("notePosition".into(), v3(d.note_position)),
        ("cutPoint".into(), v3(d.cut_point)),
    ])
}

#[test]
fn text_model_as_the_page() {
    let fx = fixture();
    let cases = arr(fx.get("text").unwrap());
    assert!(cases.len() >= 60);
    for c in cases {
        let t = s(c.get("t").unwrap());
        let ctx: TokenSet = s(c.get("ctx").unwrap()).parse().unwrap();
        let what = format!("{t:?} in {}", ctx.as_str());
        let items = e::parse(t, ctx);
        assert_eq!(items_json(&items), *c.get("items").unwrap(), "parse {what}");
        assert_eq!(
            e::serialize(&items, ctx),
            s(c.get("ser").unwrap()),
            "serialize {what}"
        );
        assert_eq!(e::serialize(&items, ctx), t, "round trip {what}");
        let labels: Vec<Json> = items.iter().map(|it| Json::str(&e::label(it))).collect();
        assert_eq!(
            Json::Arr(labels),
            *c.get("labels").unwrap(),
            "labels {what}"
        );
        for (i, want) in arr(c.get("styles").unwrap()).iter().enumerate() {
            let got: Vec<(String, Json)> = e::styles_at(&items, i)
                .into_iter()
                .filter_map(|(k, v)| match v {
                    StyleState::On => Some((k, Json::Bool(true))),
                    StyleState::Value(x) => Some((k, Json::Str(x))),
                    StyleState::Unset => None,
                })
                .collect();
            assert_eq!(Json::Obj(got), *want, "stylesAt {i} {what}");
        }
        for (i, want) in arr(c.get("partners").unwrap()).iter().enumerate() {
            if !matches!(want, Json::Null) {
                assert_eq!(
                    e::partner(&items, i).map_or(-1.0, |k| k as f64),
                    n(want),
                    "partner {i} {what}"
                );
            }
        }
        for (i, want) in arr(c.get("removes").unwrap()).iter().enumerate() {
            assert_eq!(
                items_json(&e::remove_item(&items, i)),
                *want,
                "removeItem {i} {what}"
            );
        }
    }
    for t in arr(fx.get("tags").unwrap()) {
        let t = arr(t);
        let got = e::tag_info(s(&t[0]));
        let want = &t[1];
        assert_eq!(got.name, s(want.get("name").unwrap()), "{}", s(&t[0]));
        assert_eq!(
            got.value.as_deref().map(Json::str).unwrap_or(Json::Null),
            *want.get("value").unwrap(),
            "{}",
            s(&t[0])
        );
        assert_eq!(
            Json::Bool(got.close),
            *want.get("close").unwrap(),
            "{}",
            s(&t[0])
        );
    }
    for c in arr(fx.get("styleCases").unwrap()) {
        let items = e::parse(s(c.get("t").unwrap()), TokenSet::Format);
        let (a, b) = (
            n(c.get("a").unwrap()) as usize,
            n(c.get("b").unwrap()) as usize,
        );
        let style: Style = s(c.get("style").unwrap()).parse().unwrap();
        let value = match c.get("value").unwrap() {
            Json::Null | Json::Bool(false) => StyleValue::None,
            Json::Bool(true) => StyleValue::On,
            Json::Num(x) => StyleValue::Num(*x),
            Json::Str(x) => StyleValue::Str(x.clone()),
            _ => StyleValue::None,
        };
        let what = c.stringify();
        assert_eq!(
            Json::Bool(e::wrapped_by(&items, a, b, style)),
            *c.get("wrapped").unwrap(),
            "wrappedBy {what}"
        );
        assert_eq!(
            items_json(&e::apply_style(&items, a, b, style, &value)),
            *c.get("out").unwrap(),
            "applyStyle {what}"
        );
    }
    for c in arr(fx.get("inserts").unwrap()) {
        let c = arr(c);
        let it = items_of(&Json::Arr(vec![c[2].clone()])).remove(0);
        assert_eq!(
            items_json(&e::insert_item(
                &e::parse(s(&c[0]), TokenSet::Format),
                n(&c[1]) as usize,
                it
            )),
            c[3]
        );
    }
}

#[test]
fn regions_as_the_page() {
    let fx = fixture();
    let maxes = [115.0, 85.0, 1.0, 30.0];
    let values = [
        -1.0, 0.0, 0.05, 0.3, 0.75, 9.0, 10.0, 50.0, 59.0, 60.0, 99.5, 100.0, 114.0, 115.0, 200.0,
    ];
    for c in arr(fx.get("regionCases").unwrap()) {
        let l = list(c.get("list").unwrap());
        let what = Json::Arr(l.clone()).stringify();
        for (k, want) in arr(c.get("regions").unwrap()).iter().enumerate() {
            let got: Vec<Json> = e::regions(&l, maxes[k])
                .iter()
                .map(|r| {
                    Json::Obj(vec![
                        ("index".into(), Json::Num(r.index as f64)),
                        ("from".into(), num(r.from)),
                        ("to".into(), num(r.to)),
                    ])
                })
                .collect();
            assert_eq!(Json::Arr(got), *want, "regions max {} {what}", maxes[k]);
        }
        let at: Vec<Json> = values
            .iter()
            .map(|v| Json::Num(e::region_at(&l, *v).map_or(-1.0, |i| i as f64)))
            .collect();
        assert_eq!(Json::Arr(at), *c.get("at").unwrap(), "regionAt {what}");
        for sp in arr(c.get("split").unwrap()) {
            let sp = arr(sp);
            assert_eq!(
                Json::Arr(e::split_region(&l, n(&sp[0]) as usize, n(&sp[1]))),
                sp[2],
                "split {} {} {what}",
                n(&sp[0]),
                n(&sp[1])
            );
        }
        for mv in arr(c.get("move").unwrap()) {
            let mv = arr(mv);
            assert_eq!(
                Json::Arr(e::move_threshold(
                    &l,
                    n(&mv[0]) as usize,
                    n(&mv[1]),
                    n(&mv[2])
                )),
                mv[3],
                "move {} {} {} {what}",
                n(&mv[0]),
                n(&mv[1]),
                n(&mv[2])
            );
        }
        for (i, want) in arr(c.get("remove").unwrap()).iter().enumerate() {
            assert_eq!(
                Json::Arr(e::remove_region(&l, i)),
                *want,
                "remove {i} {what}"
            );
        }
        let lj = Json::Arr(l.clone());
        for (k, (min, req)) in [(0.0, true), (0.0, false), (50.0, true)]
            .into_iter()
            .enumerate()
        {
            let got = e::coverage(Some(&lj), min, req).map_or(Json::Null, Json::Str);
            assert_eq!(
                got,
                arr(c.get("coverage").unwrap())[k],
                "coverage {min} {req} {what}"
            );
        }
    }
}

#[test]
fn samples_checks_keys_starts_as_the_page() {
    let fx = fixture();
    for c in arr(fx.get("samples").unwrap()) {
        let c = arr(c);
        let g = if s(&c[1]) == "chainHead" {
            Gameplay::ChainHead
        } else {
            Gameplay::Normal
        };
        assert_eq!(
            details_json(&e::sample_at(n(&c[0]), g, n(&c[2]))),
            c[3],
            "sampleAt {}",
            Json::Arr(c.to_vec()).stringify()
        );
    }
    for c in arr(fx.get("details").unwrap()) {
        let c = arr(c);
        let x = &c[0];
        let want = &c[1];
        let g = match s(want.get("gameplay").unwrap()) {
            "chainHead" => Gameplay::ChainHead,
            "chainLink" => Gameplay::ChainLink,
            _ => Gameplay::Normal,
        };
        let (b, ce, a) = (
            n(x.get("before").unwrap()),
            n(x.get("center").unwrap()),
            n(x.get("after").unwrap()),
        );
        let td = if g == Gameplay::Normal {
            0.06 + (115.0 - b - ce - a) * 0.008
        } else {
            0.12
        };
        assert_eq!(
            details_json(&e::sample_details(b, ce, a, g, td)),
            *want,
            "sampleDetails {}",
            x.stringify()
        );
    }
    for c in arr(fx.get("explains").unwrap()) {
        let config = c.get("config").unwrap();
        let ps = e::explain(config);
        let got: Vec<Json> = ps
            .iter()
            .map(|p| {
                Json::Arr(vec![
                    Json::str(p.list),
                    Json::str(&p.message),
                    Json::str(p.label),
                ])
            })
            .collect();
        assert_eq!(
            Json::Arr(got),
            *c.get("problems").unwrap(),
            "explain {}",
            config.stringify()
        );
        for (k, want) in arr(c.get("fixed").unwrap()).iter().enumerate() {
            let mut j = config.clone();
            e::apply_fix(&mut j, &ps[k].fix);
            assert_eq!(j, *want, "fix {} of {}", ps[k].label, config.stringify());
        }
    }
    for c in arr(fx.get("keyCases").unwrap()) {
        let c = arr(c);
        let mut j = c[0].clone();
        let renamed = e::canonical_keys(&mut j);
        assert_eq!(
            renamed as f64,
            n(&c[1]),
            "canonicalKeys count {}",
            c[0].stringify()
        );
        assert_eq!(j, c[2], "canonicalKeys {}", c[0].stringify());
    }
    for c in arr(fx.get("builtins").unwrap()) {
        let c = arr(c);
        let got = e::builtin_json(s(&c[0])).unwrap();
        let (go, wo) = (got.as_object().unwrap(), c[1].as_object().unwrap());
        let keys = |o: &[(String, Json)]| {
            o.iter()
                .map(|(k, _)| k.clone())
                .collect::<Vec<_>>()
                .join(",")
        };
        assert_eq!(keys(go), keys(wo), "builtin {} keys", s(&c[0]));
        for ((k, a), (_, b)) in go.iter().zip(wo) {
            assert_eq!(a, b, "builtin {} {k}", s(&c[0]));
        }
    }
    for c in arr(fx.get("starts").unwrap()) {
        let c = arr(c);
        let cur = &c[0];
        let current = cur
            .get("kind")
            .filter(|k| s(k) == "hsv")
            .and(cur.get("json"))
            .filter(|j| j.truthy())
            .map(|j| (s(cur.get("name").unwrap()), j));
        let got: Vec<Json> = e::start_points(current)
            .into_iter()
            .map(|p| {
                Json::Arr(vec![
                    Json::str(p.id),
                    Json::Str(p.name),
                    Json::str(p.note),
                    p.json,
                ])
            })
            .collect();
        assert_eq!(Json::Arr(got), c[1], "startPoints {}", cur.stringify());
    }
}

#[test]
fn editor_numbers_as_the_page() {
    let fx = fixture();
    let fmt_values = [0.0, 0.5, 1.005, 59.5, 114.49, -0.5, 0.125];
    for c in arr(fx.get("fmts").unwrap()) {
        let c = arr(c);
        let l = e::list_spec(s(&c[0]));
        let got: Vec<Json> = fmt_values
            .iter()
            .map(|v| Json::Str(l.format_value(*v)))
            .collect();
        assert_eq!(Json::Arr(got), c[1], "fmt {}", s(&c[0]));
    }
    for c in arr(fx.get("views").unwrap()) {
        let c = arr(c);
        let l = e::list_spec(s(&c[0]));
        let lst = list(&c[1]);
        let vals: Option<Vec<f64>> = c[2].as_array().map(|a| a.iter().map(n).collect());
        let v = e::view_of(l, &lst, vals.as_deref(), c[3].truthy());
        let got = Json::Obj(vec![
            ("min".into(), num(v.min)),
            ("max".into(), num(v.max)),
            ("step".into(), num(v.step)),
            ("cells".into(), num(v.cells)),
            ("zoomed".into(), Json::Bool(v.zoomed)),
            ("zoomable".into(), Json::Bool(v.zoomable)),
        ]);
        let what = Json::Arr(c.to_vec()).stringify();
        assert_eq!(got, c[4], "viewOf {what}");
        let cells: Vec<Json> = [0.0, 1.0, 5.0, v.cells - 1.0]
            .iter()
            .map(|k| num(v.cell_value(*k)))
            .collect();
        assert_eq!(Json::Arr(cells), c[5], "cellValue {what}");
    }
    let values = [
        -1.0, 0.0, 0.05, 0.3, 0.75, 9.0, 10.0, 50.0, 59.0, 60.0, 99.5, 100.0, 114.0, 115.0, 200.0,
    ];
    for c in arr(fx.get("colors").unwrap()) {
        let c = arr(c);
        let lst = list(&c[0]);
        for (k, want) in arr(&c[1]).iter().enumerate() {
            let got = Json::Arr(e::color_at(&lst, values[k]).into_iter().map(num).collect());
            assert_eq!(got, *want, "colorAt {} {}", values[k], c[0].stringify());
        }
    }
    for c in arr(fx.get("editors").unwrap()) {
        let c = arr(c);
        let l = e::list_spec(s(&c[0]));
        let lst = list(&c[1]);
        let i = n(&c[2]) as usize;
        let numbers = l.region_numbers(&lst, i);
        let what = Json::Arr(c.to_vec()).stringify();
        assert_eq!(numbers.upper, s(&c[3]), "upper {what}");
        assert_eq!(Json::Bool(numbers.can_split), c[4], "canSplit {what}");
        assert_eq!(
            Json::Arr(e::split_region(&lst, i, numbers.middle)),
            c[5],
            "split at the middle {what}"
        );
    }
    for c in arr(fx.get("modes").unwrap()) {
        let c = arr(c);
        let j = if matches!(c[0], Json::Null) {
            Json::Obj(Vec::new())
        } else {
            Json::Obj(vec![("displayMode".into(), c[0].clone())])
        };
        assert_eq!(
            e::token_set_for(&j).as_str(),
            s(&c[1]),
            "ctxFor {}",
            c[0].stringify()
        );
    }
    for c in arr(fx.get("tds").unwrap()) {
        let c = arr(c);
        assert_eq!(
            e::time_dependence_preview(s(&c[0]), &c[1]),
            s(&c[2]),
            "tdPreview {}",
            Json::Arr(c.to_vec()).stringify()
        );
    }
    for c in arr(fx.get("opacities").unwrap()) {
        let c = arr(c);
        assert_eq!(e::opacity_of(s(&c[0])), n(&c[1]), "opacity of {}", s(&c[0]));
        for w in arr(&c[2]) {
            let w = arr(w);
            assert_eq!(
                e::with_opacity(s(&c[0]), n(&w[0]) as u32),
                s(&w[1]),
                "opacity {} on {}",
                n(&w[0]),
                s(&c[0])
            );
        }
    }
}

#[test]
fn list_helpers_and_gradients_as_the_page() {
    let fx = fixture();
    for c in arr(fx.get("ids").unwrap()) {
        let c = arr(c);
        assert_eq!(
            e::config_id_of(s(&c[0])).map_or(Json::Null, Json::Str),
            c[1],
            "configIdOf {}",
            s(&c[0])
        );
    }
    for c in arr(fx.get("hexes").unwrap()) {
        let c = arr(c);
        let v: Vec<f64> = arr(&c[0]).iter().map(n).collect();
        assert_eq!(e::to_hex(&v), s(&c[1]), "toHex {}", c[0].stringify());
    }
    for c in arr(fx.get("fromHexes").unwrap()) {
        let c = arr(c);
        assert_eq!(
            Json::Arr(e::from_hex(s(&c[0])).into_iter().map(num).collect()),
            c[1],
            "fromHex {}",
            s(&c[0])
        );
    }
    for c in arr(fx.get("imports").unwrap()) {
        let c = arr(c);
        let (text, name) = (s(&c[0]), s(&c[1]));
        match e::import_text(text, name) {
            Ok(imported) => {
                assert_eq!(c[2], Json::Bool(true), "import {text}");
                assert_eq!(
                    Json::Arr(vec![
                        Json::str(if name.is_empty() {
                            "Imported config"
                        } else {
                            name
                        }),
                        imported.config
                    ]),
                    c[3],
                    "import {text}"
                );
                assert_eq!(
                    Json::Arr(vec![
                        Json::Str(imported.message),
                        Json::Bool(imported.warns)
                    ]),
                    c[4],
                    "import {text}"
                );
            }
            Err(message) => {
                assert_eq!(c[2], Json::Bool(false), "import {text}");
                let want = s(&arr(&c[4])[0]);
                // A JSON syntax error's own words are V8's; only the page's part before them compares.
                match want.find("not valid JSON:") {
                    Some(k) => assert_eq!(
                        &message[..message.find("not valid JSON:").unwrap_or(0)],
                        &want[..k],
                        "import {text}"
                    ),
                    None => assert_eq!(message, want, "import {text}"),
                }
            }
        }
    }
    let state = |name: &str| match name {
        "Broken" => ConfigState::Broken,
        "Incompatible" => ConfigState::Incompatible,
        "ValidationFailed" => ConfigState::ValidationFailed,
        "NeedsMigration" => ConfigState::NeedsMigration,
        "Compatible" => ConfigState::Compatible,
        _ => ConfigState::NewerVersion,
    };
    for c in arr(fx.get("states").unwrap()) {
        let c = arr(c);
        let mut config = hsv::hsv_default_config();
        let with = c[1].as_array().map(|v| {
            [config.major, config.minor, config.patch] = [n(&v[0]), n(&v[1]), n(&v[2])];
            &config
        });
        assert_eq!(
            hsv::state_description(state(s(&c[0])), with),
            s(&c[2]),
            "{}",
            Json::Arr(c.to_vec()).stringify()
        );
    }
    let presets = arr(fx.get("presets").unwrap());
    assert_eq!(presets.len(), GRADIENT_PRESETS.len());
    for (p, (id, name, stops)) in presets.iter().zip(GRADIENT_PRESETS) {
        assert_eq!(
            (
                s(p.get("id").unwrap()),
                s(p.get("name").unwrap()),
                s(p.get("stops").unwrap())
            ),
            (id, name, stops)
        );
    }
    for c in arr(fx.get("gradients").unwrap()) {
        let c = arr(c);
        let stops = parse_stops(Some(&c[0]));
        assert_eq!(
            Json::Arr(stops.iter().map(|x| Json::str(x)).collect()),
            c[1],
            "parseStops {}",
            c[0].stringify()
        );
        assert_eq!(preset_of(&stops), s(&c[2]), "presetOf {}", c[0].stringify());
        let css = format!(
            "linear-gradient(90deg, {})",
            gradient_css_stops(&stops)
                .iter()
                .map(|(h, p)| format!("{h} {p}%"))
                .collect::<Vec<_>>()
                .join(", ")
        );
        assert_eq!(css, s(&c[3]), "cssGradient {}", c[0].stringify());
    }
}

#[test]
fn brighten_matches_colors_js() {
    let f = fixture();
    let cases = arr(f.get("brightens").unwrap());
    assert!(cases.len() > 60, "{}", cases.len());
    for c in cases {
        let c = arr(c);
        let hex = s(&c[0]);
        assert_eq!(
            bsr_shell_play::settings_apply::brighten(hex),
            s(&c[1]),
            "brighten {hex:?}"
        );
        let hsl = bsr_shell_play::settings_apply::hex_to_hsl(hex);
        for (k, v) in arr(&c[2]).iter().enumerate() {
            assert_eq!(num(hsl[k]), *v, "hexToHSL {hex:?} [{k}]");
        }
    }
}

#[test]
fn config_ids_past_non_ascii_text() {
    for (text, id) in [
        ("\u{130}?hsvConfig=123", "123"),
        ("\u{130}\u{130}\u{130}?hsvConfig=1", "1"),
        ("\u{130}/hsvconfig/77?x", "77"),
        ("\u{17f}?hsvConfig=5", "5"),
        ("\u{130}&HSVCONFIG=9/\u{130}", "9"),
    ] {
        assert_eq!(e::config_id_of(text).as_deref(), Some(id), "{text:?}");
    }
}

#[test]
fn numbers_as_javascript_number() {
    let number = |value: Json| e::to_number(Some(&value));
    assert_eq!(number(Json::str("0o17")), 15.0);
    assert_eq!(number(Json::str("\u{feff}5\u{feff}")), 5.0);
    assert_eq!(number(Json::str("0b11")), 3.0);
    assert!(number(Json::str(" \u{85}5")).is_nan());
    assert_eq!(number(Json::Arr(vec![Json::str("0o17")])), 15.0);
    assert_eq!(number(Json::Arr(vec![Json::str("\u{3000}7")])), 7.0);
    assert!(number(Json::str("-0")).is_sign_negative());
}

#[test]
fn samples_clamp_to_positive_zero() {
    for total in [-0.3, -0.0] {
        let details = e::sample_at(total, Gameplay::Normal, 0.12);
        for part in [details.before, details.center, details.after, details.total] {
            assert_eq!(part.to_bits(), 0, "{total}");
        }
    }
}
