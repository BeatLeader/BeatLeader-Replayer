use bsr_shell_core::json::{self, Json};
use bsr_shell_reesabers::*;

fn parse(text: &str) -> Json {
    json::parse(text).unwrap()
}

#[test]
fn preferences_as_beatleader_keeps_them() {
    let none = Setup::normalize(Some(&parse(r#"{"version":1,"equipped":{}}"#)));
    assert_eq!(none.preferences, None);
    assert!(none.to_json().get("preferences").is_none());
    let null = Setup::normalize(Some(&parse(r#"{"equipped":{},"preferences":null}"#)));
    assert_eq!(null.preferences, None);

    let doc = parse(
        r#"{"equipped":{},"preferences":{"effects":{"cutSparks":{"mode":2},"bombExplosion":{"mode":3,"visibility":{"desktop":false,"layerOverride":24}},"burnMarks":null,"arcSparks":{"mode":9}}}}"#,
    );
    let setup = Setup::normalize(Some(&doc));
    let p = setup.preferences.clone().unwrap();
    assert_eq!(p.effect("cutSparks").unwrap().mode, EffectMode::Hide);
    let explosion = p.effect("bombExplosion").unwrap();
    assert_eq!(explosion.mode, EffectMode::Custom);
    assert!(!explosion.visibility.desktop && explosion.visibility.hmd);
    assert_eq!(explosion.visibility.layer_override, Some(24));
    assert_eq!(p.effect("burnMarks"), Some(&EffectSetting::AUTO));
    assert_eq!(p.effect("arcSparks"), Some(&EffectSetting::AUTO));
    let stored = setup.to_json();
    let effects = stored.get("preferences").unwrap().get("effects").unwrap();
    assert_eq!(
        effects
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, _)| k.as_str())
            .collect::<Vec<_>>(),
        EFFECTS.iter().map(|e| e.key).collect::<Vec<_>>()
    );
    assert_eq!(
        effects.get("saberClash").unwrap().stringify(),
        r#"{"mode":0,"visibility":{"mode":0,"hmd":true,"desktop":true,"reflections":true,"layerOverride":null,"inGame":true,"inMenu":true,"inVR":true,"inFPFC":true}}"#
    );
    assert_eq!(Setup::normalize(Some(&stored)), setup);
    // a link keeps what differs from the defaults
    assert_eq!(decode_setup(&encode_setup(&setup)).unwrap(), setup);
    let defaults = Setup {
        preferences: Some(Preferences::default()),
        ..Setup::default()
    };
    assert_eq!(
        decode_setup(&encode_setup(&defaults)).unwrap().preferences,
        None
    );

    // the module runs for an effect the viewer draws that looks other than the game's
    assert!(p.change_drawing());
    assert!(!setup.draws_nothing() && setup.is_empty());
    let mut undrawn = Preferences::default();
    undrawn.effects[3].mode = EffectMode::Hide;
    assert!(!undrawn.change_drawing());
    let mut custom = Preferences::default();
    custom.effects[0].mode = EffectMode::Custom;
    assert!(!custom.change_drawing(), "Custom with Everything leaves it");
    custom.effects[0].visibility.reflections = false;
    assert!(custom.change_drawing());
}

#[test]
fn modes_stay_numbers_in_the_json() {
    for (index, mode) in EffectMode::ALL.into_iter().enumerate() {
        assert_eq!(EffectMode::from_index(index), Some(mode));
        assert_eq!(mode.name(), EFFECT_MODES[index].0);
        let text = format!(r#"{{"effects":{{"cutSparks":{{"mode":{index}}}}}}}"#);
        let preferences = Preferences::normalize(&parse(&text));
        assert_eq!(preferences.effects[0].mode, mode);
        assert_eq!(
            preferences
                .to_json()
                .get("effects")
                .unwrap()
                .get("cutSparks")
                .unwrap()
                .stringify(),
            format!(
                r#"{{"mode":{index},"visibility":{{"mode":0,"hmd":true,"desktop":true,"reflections":true,"layerOverride":null,"inGame":true,"inMenu":true,"inVR":true,"inFPFC":true}}}}"#
            )
        );
    }
    assert_eq!(EffectMode::from_index(4), None);
    for kept_as_auto in ["4", "-1", "2.5", "null", "\"x\"", "true"] {
        let text = format!(r#"{{"effects":{{"cutSparks":{{"mode":{kept_as_auto}}}}}}}"#);
        let preferences = Preferences::normalize(&parse(&text));
        assert_eq!(
            preferences.effects[0].mode,
            EffectMode::Auto,
            "{kept_as_auto}"
        );
    }
    assert_eq!(
        Preferences::normalize(&parse(r#"{"effects":{"cutSparks":{"mode":"3"}}}"#)).effects[0].mode,
        EffectMode::Custom
    );

    for (index, mode) in VisibilityMode::ALL.into_iter().enumerate() {
        assert_eq!(VisibilityMode::from_index(index), Some(mode));
        assert_eq!(mode.name(), VISIBILITY_MODES[index]);
        let visibility = Visibility::normalize(Some(&parse(&format!(r#"{{"mode":{index}}}"#))));
        assert_eq!(visibility.mode, mode);
        assert_eq!(
            visibility.to_json().stringify(),
            format!(
                r#"{{"mode":{index},"hmd":true,"desktop":true,"reflections":true,"layerOverride":null,"inGame":true,"inMenu":true,"inVR":true,"inFPFC":true}}"#
            )
        );
    }
    assert_eq!(VisibilityMode::from_index(2), None);
    for simple in ["2", "\"1\"", "true", "1.5", "null"] {
        let visibility = Visibility::normalize(Some(&parse(&format!(r#"{{"mode":{simple}}}"#))));
        assert_eq!(visibility.mode, VisibilityMode::Simple, "{simple}");
    }
}

#[test]
fn visibility_flags_as_their_keys() {
    let keys: Vec<&str> = VisibilityFlag::ALL.iter().map(|flag| flag.key()).collect();
    let labels: Vec<&str> = VisibilityFlag::ALL
        .iter()
        .map(|flag| flag.label())
        .collect();
    assert_eq!(
        (keys, labels),
        VISIBILITY_FLAGS
            .iter()
            .copied()
            .unzip::<_, _, Vec<_>, Vec<_>>()
    );
    for flag in VisibilityFlag::ALL {
        let mut visibility = Visibility::EVERYTHING;
        *visibility.flag_mut(flag) = false;
        assert!(!visibility.flag(flag));
        let json = visibility.to_json();
        let off: Vec<&str> = json
            .as_object()
            .unwrap()
            .iter()
            .filter(|(_, value)| *value == Json::Bool(false))
            .map(|(key, _)| key.as_str())
            .collect();
        assert_eq!(off, [flag.key()]);
    }
    assert_eq!(VISIBILITY_LAYERS.len(), 32);
}

/// Only the flags that change what the viewer draws: no menus, no FPFC replays; an effect reads its layer and whether
/// it shows, and its sparkles never reach a mirror.
#[test]
fn visibility_shows_what_the_viewer_draws() {
    let shown = |mode, of| {
        let visibility = Visibility {
            mode,
            ..Visibility::EVERYTHING
        };
        visibility
            .shown_flags(of)
            .map(VisibilityFlag::key)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        shown(VisibilityMode::Simple, VisibilityOf::Group),
        ["hmd", "desktop", "reflections", "inGame", "inVR"]
    );
    assert_eq!(
        shown(VisibilityMode::Advanced, VisibilityOf::Group),
        ["inGame", "inVR"]
    );
    assert_eq!(
        shown(VisibilityMode::Simple, VisibilityOf::Effect),
        ["hmd", "desktop"]
    );
    assert!(shown(VisibilityMode::Advanced, VisibilityOf::Effect).is_empty());
}

#[test]
fn color_inputs_as_their_keys() {
    let mut color = ColorSettings::IDENTITY;
    for (n, input) in COLOR_INPUTS.iter().enumerate() {
        *color.input_mut(input.key).unwrap() = n as f64 + 0.5;
    }
    assert_eq!(
        color.to_json().stringify(),
        r#"{"type":0,"hue":1.5,"saturation":2.5,"value":3.5,"hueShiftPerSecond":4.5,"fakeGlowMultiplier":0.5,"colorSource":0}"#
    );
    assert_eq!(color.input("value"), Some(3.5));
    assert_eq!(color.input("type"), None);
}

#[test]
fn effect_titles_say_what_the_mode_does() {
    let cut = &EFFECTS[0];
    let titles: Vec<String> = EffectMode::ALL
        .into_iter()
        .map(|mode| effect_title(cut, mode))
        .collect();
    assert_eq!(
        titles,
        [
            "The sparks and flash where a note is cut. Shown: no preset can replace this effect yet.",
            "The sparks and flash where a note is cut. Always drawn, even under an equipped preset.",
            "The sparks and flash where a note is cut. Never drawn.",
            "The sparks and flash where a note is cut.",
        ]
    );
}

fn op_names(plan: &Plan) -> Vec<String> {
    plan.ops
        .iter()
        .map(|op| match op {
            Op::Preferences { preferences } => {
                let p = Preferences::normalize(&parse(preferences));
                let modes: Vec<String> = p
                    .effects
                    .iter()
                    .map(|e| (e.mode as u8).to_string())
                    .collect();
                format!("preferences {}", modes.join(""))
            }
            other => format!("{other:?}")
                .split([' ', '{'])
                .next()
                .unwrap()
                .to_owned(),
        })
        .collect()
}

fn carry_out(applied: &Applied, setup: &Setup, records: &[(f64, Result<Json, String>)]) -> Plan {
    match plan(applied, false, setup, records) {
        Planned::Done(plan) => plan,
        Planned::Fetch(pending) => {
            let downloads = vec![Ok(()); pending.files.len()];
            pending.finish(&downloads, |_| Ok(Vec::new())).unwrap()
        }
    }
}

#[test]
fn preferences_go_to_the_module() {
    let hide_cut = Setup::normalize(Some(&parse(
        r#"{"equipped":{},"preferences":{"effects":{"cutSparks":{"mode":2}}}}"#,
    )));
    let first = carry_out(&Applied::default(), &hide_cut, &[]);
    assert_eq!(op_names(&first), ["Start", "preferences 2000000"]);
    assert!(first.applied.module);
    assert_eq!(first.outcome.as_ref().unwrap().slots, []);
    // unchanged: nothing sent
    assert!(carry_out(&first.applied, &hide_cut, &[]).ops.is_empty());

    let record = normalize_record(&parse(
        r#"{"id":1,"name":"P","files":[{"id":10,"name":"a","rootType":0}]}"#,
    ))
    .unwrap();
    let records = vec![(1.0, Ok(record))];
    let mut sabers = Setup::normalize(Some(&parse(
        r#"{"equipped":{"leftSabers":[{"presetId":1,"fileId":10}]},"preferences":{"effects":{"cutSparks":{"mode":2}}}}"#,
    )));
    let next = carry_out(&first.applied, &sabers, &records);
    assert_eq!(op_names(&next), ["Asset", "Equip"]);
    // back to the defaults: sent, the module stays for the sabers
    sabers.preferences = None;
    let defaults = carry_out(&next.applied, &sabers, &records);
    assert_eq!(op_names(&defaults), ["preferences 0000000"]);
    // a restart sends them again after its Hello
    sabers.preferences = hide_cut.preferences.clone();
    let restart = carry_out(&Applied::default(), &sabers, &records);
    assert_eq!(
        op_names(&restart),
        ["Start", "preferences 2000000", "Asset", "Equip"]
    );
    // without groups the module stops once nothing it draws changes
    let undrawn = Setup::normalize(Some(&parse(
        r#"{"equipped":{},"preferences":{"effects":{"burnMarks":{"mode":2}}}}"#,
    )));
    assert_eq!(
        op_names(&carry_out(&restart.applied, &undrawn, &records)),
        ["Stop"]
    );
    assert!(carry_out(&Applied::default(), &undrawn, &[]).ops.is_empty());
}

#[test]
fn preferences_alone_show_the_viewers_setup() {
    let mine = Setup::normalize(Some(&parse(
        r#"{"equipped":{},"preferences":{"effects":{"bombExplosion":{"mode":2}}}}"#,
    )));
    assert!(matches!(
        effective(None, false, Source::Mine, None, &mine),
        Shown::Setup(_, Origin::Mine)
    ));
    let plain = Setup::default();
    assert!(matches!(
        effective(None, false, Source::Mine, None, &plain),
        Shown::Nothing
    ));
}

#[test]
fn effects_by_category_as_the_mod() {
    let all = |category: &str| {
        EFFECTS
            .iter()
            .filter(|e| e.category == category)
            .map(|e| e.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        all("sabers"),
        ["Clash", "Wall Sparks", "Floor Sparks", "Burn Marks"]
    );
    assert_eq!(all("notes"), ["Cut Sparks", "Arc Sparks"]);
    assert_eq!(all("bombs"), ["Explosion"]);
    // the settings list only the drawn ones
    let shown = |category: &str| effects_of(category).map(|e| e.key).collect::<Vec<_>>();
    assert!(shown("sabers").is_empty());
    assert_eq!(shown("notes"), ["cutSparks"]);
    assert_eq!(shown("bombs"), ["bombExplosion"]);
}
