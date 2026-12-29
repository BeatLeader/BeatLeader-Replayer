use bsr_shell_core::json::Json;
use bsr_shell_play::custom_models::profiles;

use super::{s, A, B};

#[test]
fn profiles_keep_the_settings() {
    let mut values: Vec<(String, Json)> = vec![
        ("customSaberEnabled".into(), Json::Bool(true)),
        ("customSaberLeft".into(), s(A)),
        ("trailWidth".into(), Json::Num(50.0)),
    ];
    let defaults = |key: &str| match key {
        "customSaberEnabled" | "customNoteEnabled" => Some(Json::Bool(false)),
        "customSaberLeft" | "customNote" => Some(s("")),
        "trailWidth" => Some(Json::Num(100.0)),
        _ => None,
    };
    let get = |values: &Vec<(String, Json)>, key: &str| {
        values
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
    };
    let saved = profiles::save(None, "Main", &|k| get(&values, k));
    assert_eq!(
        saved.stringify(),
        format!(
            r#"{{"Main":{{"customSaberLeft":"{A}","trailWidth":50,"customSaberEnabled":true}}}}"#
        )
    );
    assert_eq!(profiles::profile_names(Some(&saved)), vec!["Main"]);
    assert!(!profiles::changed(
        Some(&saved),
        "Main",
        &|k| get(&values, k),
        &defaults
    ));
    values[2].1 = s("50");
    assert!(!profiles::changed(
        Some(&saved),
        "Main",
        &|k| get(&values, k),
        &defaults
    ));
    values[2].1 = s("55");
    assert!(profiles::changed(
        Some(&saved),
        "Main",
        &|k| get(&values, k),
        &defaults
    ));
    values[2].1 = Json::Num(50.0);
    values[1].1 = s(B);
    assert!(profiles::changed(
        Some(&saved),
        "Main",
        &|k| get(&values, k),
        &defaults
    ));
    assert_eq!(
        profiles::check_name(Some(&saved), " Main ", None),
        Err("A profile has that name.")
    );
    assert_eq!(
        profiles::check_name(Some(&saved), " Main ", Some("Main")),
        Ok("Main".into())
    );
    assert_eq!(
        profiles::check_name(Some(&saved), "  ", None),
        Err("Type a name.")
    );
    assert_eq!(
        profiles::check_name(Some(&saved), &"x".repeat(41), None),
        Err("Use at most 40 characters.")
    );
    let two = profiles::save(Some(&saved), "Other", &|k| get(&values, k));
    assert_eq!(profiles::profile_names(Some(&two)), vec!["Main", "Other"]);
    let applied = profiles::apply(Some(&two), "Main", &defaults).unwrap();
    let applied: Vec<String> = applied
        .iter()
        .map(|(k, v)| format!("{k}={}", v.stringify()))
        .collect();
    assert_eq!(
        applied,
        vec![
            format!("customSaberLeft=\"{A}\""),
            "customNote=\"\"".into(),
            "trailWidth=50".into(),
            "customSaberEnabled=true".into(),
            "customNoteEnabled=false".into(),
            "customProfile=\"Main\"".into(),
        ]
    );
    assert_eq!(profiles::apply(Some(&two), "Gone", &defaults), None);
    let renamed = profiles::rename(Some(&two), "Main", "First");
    assert_eq!(
        profiles::profile_names(Some(&renamed)),
        vec!["First", "Other"]
    );
    let removed = profiles::remove(Some(&renamed), "First");
    assert_eq!(profiles::profile_names(Some(&removed)), vec!["Other"]);
    let options = profiles::options(Some(&two), "Main", true);
    let labels: Vec<&str> = options.iter().map(|(_, l)| l.as_str()).collect();
    assert_eq!(labels, vec!["None", "Main (changed)", "Other"]);
    let keys = profiles::profile_keys();
    for key in [
        "customDebris",
        "customTrailLeft",
        "customSaberTrailColor",
        "customTrailFlip",
        "customTrailClamp",
        "saberLength",
        "saberRotation",
        "gameTrailLength",
        "trailWidth",
        "customWallEnabled",
    ] {
        assert!(keys.contains(&key), "{key}");
    }
    for key in [
        "customSaberLength",
        "customSaberRotation",
        "customTrailLength",
        "customTrailWidth",
        "trailType",
    ] {
        assert!(!keys.contains(&key), "{key}");
    }
    assert_eq!(
        keys,
        [
            "customSaberLeft",
            "customSaberRight",
            "customTrailLeft",
            "customTrailRight",
            "customNote",
            "customBomb",
            "customDebris",
            "customWall",
            "customSaberTrailColor",
            "customTrailFlip",
            "customTrailClamp",
            "saberLength",
            "saberRotation",
            "gameTrailLength",
            "trailWidth",
            "customSaberEnabled",
            "customNoteEnabled",
            "customWallEnabled",
        ]
    );
}
