use bsr_shell_core::json::Json;
use bsr_shell_core::settings::trails::{
    hand_trails, trail_rows, trail_type_pick, trail_type_row, TrailRows, TrailStyle,
};

fn json_values(pairs: &[(&str, Json)], custom: bool) -> impl Fn(&str) -> Option<Json> {
    let mut all: Vec<(String, Json)> = pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect();
    all.push(("customSaberEnabled".into(), Json::Bool(custom)));
    move |key| all.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
}

fn values(pairs: &[(&str, &str)], custom: bool) -> impl Fn(&str) -> Option<Json> {
    let pairs: Vec<(&str, Json)> = pairs.iter().map(|(k, v)| (*k, Json::str(v))).collect();
    json_values(&pairs, custom)
}

fn rows(bright: bool, styled: bool, any: bool, td: bool, custom: bool) -> TrailRows {
    TrailRows {
        bright,
        styled,
        any,
        time_dependence: td,
        custom_sabers: custom,
    }
}

fn picked(pairs: Vec<(&str, Json)>) -> Vec<String> {
    pairs
        .into_iter()
        .map(|(k, v)| format!("{k}={}", v.stringify()))
        .collect()
}

#[test]
fn styles_read_and_name() {
    for style in TrailStyle::ALL {
        assert_eq!(TrailStyle::parse(style.id()), Some(style));
    }
    assert_eq!(TrailStyle::parse("game"), None);
    assert_eq!(TrailStyle::TimeDependence.label(), "Time dependence");
}

#[test]
fn rows_follow_the_trail_type_without_custom_sabers() {
    let of = |trail: &str| {
        trail_rows(&values(
            &[("trailType", trail), ("customTrailLeft", "dim")],
            false,
        ))
    };
    assert_eq!(of("bright"), rows(true, false, true, false, false));
    assert_eq!(of("timeDependence"), rows(false, true, true, true, false));
    assert_eq!(of("slim"), rows(false, true, true, false, false));
    assert_eq!(of("none"), rows(false, false, false, false, false));
    assert_eq!(of("other"), rows(false, false, false, false, false));
    assert_eq!(of(""), rows(false, false, false, false, false));
    assert_eq!(of(" dim "), rows(false, true, true, false, false));
    assert_eq!(of("bright\n"), rows(true, false, true, false, false));
}

#[test]
fn stored_trail_values_read_trimmed() {
    assert_eq!(TrailStyle::read(" slim\t"), Some(TrailStyle::Slim));
    assert_eq!(TrailStyle::read("Slim"), None);
    assert_eq!(TrailStyle::read(""), None);
    let off = |value: Json| hand_trails(&json_values(&[("trailType", value)], false));
    assert_eq!(
        off(Json::str(" timeDependence")),
        [TrailStyle::TimeDependence; 2]
    );
    assert_eq!(off(Json::str("bright")), [TrailStyle::Bright; 2]);
    assert_eq!(off(Json::Arr(vec![Json::str("dim")])), [TrailStyle::Dim; 2]);
    assert_eq!(
        off(Json::Arr(vec![Json::str("bright")])),
        [TrailStyle::Bright; 2]
    );
    assert_eq!(off(Json::str("constructor")), [TrailStyle::None; 2]);
    assert_eq!(off(Json::Num(1.0)), [TrailStyle::None; 2]);
    assert_eq!(off(Json::Null), [TrailStyle::None; 2]);
    assert_eq!(hand_trails(&values(&[], false)), [TrailStyle::None; 2]);
    let on = |left: Json, right: Json| {
        hand_trails(&json_values(
            &[
                ("trailType", Json::str("none")),
                ("customTrailLeft", left),
                ("customTrailRight", right),
            ],
            true,
        ))
    };
    assert_eq!(
        on(Json::str(" dim"), Json::str("slim ")),
        [TrailStyle::Dim, TrailStyle::Slim]
    );
    assert_eq!(
        on(Json::Arr(vec![Json::str("none")]), Json::Null),
        [TrailStyle::None, TrailStyle::Bright]
    );
    assert_eq!(
        on(Json::str("beatmods:7"), Json::Num(3.0)),
        [TrailStyle::Bright; 2]
    );
    assert_eq!(hand_trails(&values(&[], true)), [TrailStyle::Bright; 2]);
}

#[test]
fn rows_follow_the_hands_with_custom_sabers() {
    let of = |left: &str, right: &str| {
        trail_rows(&values(
            &[
                ("trailType", "none"),
                ("customTrailLeft", left),
                ("customTrailRight", right),
            ],
            true,
        ))
    };
    assert_eq!(of("", ""), rows(true, false, true, false, true));
    assert_eq!(
        of("beatmods:7", "none"),
        rows(true, false, true, false, true)
    );
    assert_eq!(
        of("timeDependence", "slim"),
        rows(false, true, true, true, true)
    );
    assert_eq!(of("dim", ""), rows(true, true, true, false, true));
    assert_eq!(of("none", "none"), rows(false, false, false, false, true));
    assert_eq!(of(" none", "none "), rows(false, false, false, false, true));
    assert_eq!(of(" slim", "x"), rows(true, true, true, false, true));
}

#[test]
fn the_trail_type_row_without_custom_sabers() {
    let get = values(&[("trailType", "slim"), ("customTrailLeft", "dim")], false);
    let row = trail_type_row(&get);
    assert!(row.options.is_empty());
    assert_eq!(row.value, "slim");
    assert_eq!(row.keys, ["trailType"]);
    assert_eq!(row.reset, None);
    assert_eq!(picked(trail_type_pick(&get, "dim")), ["trailType=\"dim\""]);
    assert!(trail_type_pick(&get, "custom").is_empty());
    let value = |trail: Json| trail_type_row(&json_values(&[("trailType", trail)], false)).value;
    assert_eq!(value(Json::str(" slim ")), "slim");
    assert_eq!(value(Json::str("other")), "other");
    assert_eq!(value(Json::Arr(vec![Json::str("dim")])), "dim");
    assert_eq!(value(Json::Null), "null");
}

#[test]
fn the_trail_type_row_shows_and_sets_the_hands() {
    let row = |left: &str, right: &str| {
        trail_type_row(&values(
            &[
                ("trailType", "bright"),
                ("customTrailLeft", left),
                ("customTrailRight", right),
            ],
            true,
        ))
    };
    let both = row("timeDependence", "timeDependence");
    assert_eq!(both.value, "timeDependence");
    assert_eq!(both.keys, ["customTrailLeft", "customTrailRight"]);
    assert_eq!(both.reset, Some("custom"));
    let labels: Vec<&str> = both.options.iter().map(|(_, l)| *l).collect();
    assert_eq!(
        labels,
        [
            "Custom selection",
            "Bright",
            "Dim",
            "Time dependence",
            "Slim",
            "None"
        ]
    );
    assert_eq!(row("slim", "timeDependence").value, "custom");
    assert_eq!(row("slim", "").value, "custom");
    assert_eq!(row("", "").value, "custom");
    assert_eq!(row("none", "none").value, "none");
    assert_eq!(row(" dim", "dim\t").value, "dim");
    assert_eq!(row("beatmods:7", "beatmods:7").value, "custom");
    let get = values(&[("customTrailLeft", "slim")], true);
    assert_eq!(
        picked(trail_type_pick(&get, "timeDependence")),
        [
            "customTrailLeft=\"timeDependence\"",
            "customTrailRight=\"timeDependence\"",
            "trailType=\"timeDependence\""
        ]
    );
    assert_eq!(
        picked(trail_type_pick(&get, "custom")),
        ["customTrailLeft=\"\"", "customTrailRight=\"\""]
    );
    assert!(trail_type_pick(&get, "game").is_empty());
}
