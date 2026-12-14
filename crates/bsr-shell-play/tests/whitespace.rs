//! The page's trims and `\s` on JS's whitespace (U+FEFF is one, U+0085 is not), where the fixtures have no case: every
//! expectation from node running the page's JS.

use bsr_shell_core::json::{self, Json};
use bsr_shell_core::settings::{Device, Settings};
use bsr_shell_play::cinema::{sources_of, Source};
use bsr_shell_play::mapsettings::map_request;
use bsr_shell_play::mapview::clamp_text;
use bsr_shell_play::settings_apply::{
    brighten, has_profile_role, hex_to_hsl, parse_stops, Applier,
};

fn parse(text: &str) -> Json {
    json::parse(text).unwrap()
}

#[test]
fn map_requests_trim_as_the_page() {
    // (_graphics, values, invalid paths)
    let cases = [
        (
            r#"{"_smokeGraphicsSettings":"\u0085true","_screenDisplacementEffectsEnabled":"﻿false﻿"}"#,
            r#"{"screenDisplacementEffects":false}"#,
            vec!["_graphics._smokeGraphicsSettings"],
        ),
        (
            r#"{"_mirrorGraphicsSettings":"﻿2","_mainEffectGraphicsSettings":"\u00851","_maxShockwaveParticles":"　 3  "}"#,
            r#"{"mirrorQuality":"medium","maxShockwaveParticles":"1"}"#,
            vec!["_graphics._mainEffectGraphicsSettings"],
        ),
        (
            r#"{"_mirrorGraphicsSettings":"1\u0085","_smokeGraphicsSettings":" TRUE᠎"}"#,
            "{}",
            vec![
                "_graphics._mirrorGraphicsSettings",
                "_graphics._smokeGraphicsSettings",
            ],
        ),
    ];
    for (graphics, values, invalid) in cases {
        let request = parse(&format!(r#"{{"_graphics":{graphics}}}"#));
        let got = map_request(&request, "Easy");
        assert_eq!(Json::Obj(got.values), parse(values), "{graphics}");
        let paths: Vec<&str> = got.invalid.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(paths, invalid, "{graphics}");
    }
}

#[test]
fn precision_text_as_clamp_value() {
    let cases = [
        ("5", Some(5)),
        (" 5", Some(5)),
        ("\u{feff}5", Some(5)),
        ("\u{85}5", None),
        ("5\u{85}", None),
        ("+5", Some(5)),
        ("-5", Some(1)),
        (".5", Some(1)),
        ("5.", Some(5)),
        ("1e1", Some(10)),
        ("0x10", Some(16)),
        ("", None),
        (" ", None),
        ("\u{3000}", None),
        ("\u{85}", None),
        ("64", Some(64)),
        ("65", Some(64)),
        ("0", Some(1)),
        ("abc", None),
        ("2.5", Some(3)),
        ("3.5", Some(4)),
    ];
    for (text, want) in cases {
        assert_eq!(clamp_text(text), want, "{text:?}");
    }
}

#[test]
fn cinema_video_ids_trim_as_the_page() {
    let cases = [
        (r#"{"videoID":"﻿abc﻿"}"#, "abc", "abc"),
        (
            r#"{"videoID":"\u0085","videoUrl":"https://youtu.be/YT1"}"#,
            "\u{85}",
            "%C2%85",
        ),
        (
            r#"{"videoID":"　 ","videoUrl":"https://youtu.be/YT1"}"#,
            "YT1",
            "YT1",
        ),
        (r#"{"videoID":" a\u0085 "}"#, "a\u{85}", "a%C2%85"),
    ];
    for (config, id, path) in cases {
        let got = sources_of(&parse(config), false, &Json::str("720"));
        match got.first() {
            Some(Source::Youtube { id: got_id, url }) => {
                assert_eq!(got_id, id, "{config}");
                assert_eq!(
                    *url,
                    format!("https://ytproxy.beatleader.pro/{path}?quality=720"),
                    "{config}"
                );
            }
            other => panic!("{config}: {other:?}"),
        }
    }
}

#[test]
fn profile_roles_and_colors_trim_as_the_page() {
    for (role, want) in [
        ("\u{85}admin", false),
        ("\u{feff}admin", true),
        ("x,\u{3000}supporter\u{a0}", true),
        (" Admin ", true),
        ("tipper\u{85}", false),
        ("creator\u{180e}", false),
    ] {
        assert_eq!(has_profile_role(role), want, "{role:?}");
    }
    let settings = Settings::new(None, Vec::new(), Device::DESKTOP);
    for (color, want) in [
        ("\u{feff}#A0B1C2", Some("#a0b1c2")),
        ("\u{85}#a0b1c2", None),
        ("#a0b1c2ff\u{3000}", Some("#a0b1c2")),
        ("#a0b1c2\u{85}", None),
        (" #A0B1C2 ", Some("#a0b1c2")),
    ] {
        let mut applier = Applier::new(false);
        let profile = Json::Obj(vec![("leftSaberColor".into(), Json::str(color))]);
        applier.replay_player(&settings, Some(&profile));
        assert_eq!(applier.profile[0].as_deref(), want, "{color:?}");
    }
}

#[test]
fn gradient_stops_trim_as_the_page() {
    let cases: [(&str, &[&str]); 3] = [
        ("\u{85}#ff0000,#00ff00,#0000ff", &["#00ff00", "#0000ff"]),
        ("\u{feff}#ff0000\u{feff},#00ff00", &["#ff0000", "#00ff00"]),
        (
            "#ff0000\u{85},#00ff00\u{180e},#0000ff",
            &[
                "#ff0000", "#ffff00", "#00ff00", "#00ffff", "#0000ff", "#ff00ff",
            ],
        ),
    ];
    for (text, want) in cases {
        assert_eq!(parse_stops(Some(&Json::str(text))), want, "{text:?}");
    }
}

#[test]
fn hex_pairs_as_utf16_slices() {
    assert!(hex_to_hsl("#1\u{1f600}2233").iter().all(|v| v.is_nan()));
    assert_eq!(brighten("#1\u{1f600}2233"), "#NaNNaNNaN");
    assert_eq!(
        hex_to_hsl("#11223\u{1f600}"),
        [0.25806451612903225, 0.8378378378378379, 0.07254901960784313]
    );
    assert_eq!(brighten("#11223\u{1f600}"), "#240d01");
    assert!(hex_to_hsl("#a\u{1f600}\u{1f600}b0")
        .iter()
        .all(|v| v.is_nan()));
    let signs = |hex: &str| hex_to_hsl(hex).map(f64::is_sign_negative);
    assert_eq!(signs("#00-000"), [false; 3]);
    assert_eq!(signs("#-0-0-0"), [false, false, true]);
    assert_eq!(brighten("#-0-0-0"), "#000000");
}
