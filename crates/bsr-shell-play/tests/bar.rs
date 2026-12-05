//! The bar's centred time, the effects toggle and the characteristic icons; expectations from web/map-view.js
//! (centerLayout, effectsToggle, EffectsToggle) and web/preview-ui.js (characteristicIcon) run in node.

use bsr_shell_play::mapview::{
    center_layout, effects_toggle, BarWidths, EffectsButton, EnvironmentEffects, BAR_GAP,
};
use bsr_shell_play::preview::characteristic_icon;

fn widths(row: f64, mid: f64, right: f64, left: f64) -> BarWidths {
    BarWidths {
        row,
        mid,
        right,
        left,
        gap: BAR_GAP,
    }
}

fn effects(value: &str) -> Option<EnvironmentEffects> {
    value.parse().ok()
}

#[test]
fn centres_the_time_as_map_view_js() {
    let cases = [
        (false, widths(1248.0, 100.0, 300.0, 200.0), false),
        (true, widths(1248.0, 100.0, 300.0, 200.0), true),
        (true, widths(0.0, 100.0, 300.0, 200.0), false),
        (true, widths(f64::NAN, 100.0, 300.0, 200.0), false),
        (true, widths(616.0, 100.0, 250.0, 100.0), true),
        (true, widths(616.0, 100.0, 249.0, 100.0), true),
        (true, widths(616.0, 100.0, 100.0, 250.0), true),
        (true, widths(616.0, 100.0, 100.0, 251.0), false),
        (true, widths(358.0, 90.0, 126.0, 100.0), true),
        (true, widths(1248.0, 400.5, 312.0, 300.25), true),
        (
            true,
            BarWidths {
                gap: 0.0,
                ..widths(1248.0, 400.5, 312.0, 300.25)
            },
            true,
        ),
        (true, widths(100.0, 200.0, 0.0, 0.0), false),
    ];
    for (on, w, want) in cases {
        assert_eq!(center_layout(on, w), want, "{on} {w:?}");
    }
}

#[test]
fn effects_toggle_as_map_view_js() {
    // (value, lastOn, held) -> (on, label, next); "" / "bogus": not one of the three
    let cases = [
        ("all", "all", false, true, "All effects", Some("none")),
        ("all", "strobeFilter", true, true, "All effects", None),
        (
            "strobeFilter",
            "all",
            false,
            true,
            "Strobe filter",
            Some("none"),
        ),
        (
            "strobeFilter",
            "strobeFilter",
            true,
            true,
            "Strobe filter",
            None,
        ),
        ("none", "all", false, false, "No effects", Some("all")),
        (
            "none",
            "strobeFilter",
            false,
            false,
            "No effects",
            Some("strobeFilter"),
        ),
        ("none", "none", false, false, "No effects", Some("all")),
        ("none", "strobeFilter", true, false, "No effects", None),
        ("", "strobeFilter", false, true, "All effects", Some("none")),
        ("bogus", "all", true, true, "All effects", None),
    ];
    for (value, last_on, held, on, label, next) in cases {
        let last_on = effects(last_on).unwrap();
        let got = effects_toggle(effects(value), last_on, held);
        assert_eq!(
            (got.on, got.label, got.next.map(EnvironmentEffects::as_str)),
            (on, label, next),
            "{value} {last_on:?} {held}"
        );
    }
}

#[test]
fn effects_titles_and_clicks_as_map_view_js() {
    let titles = [
        (
            "all",
            false,
            "Environment effects: All effects (click: No effects)",
        ),
        (
            "all",
            true,
            "Environment effects: All effects, set by this map (Settings: Revert)",
        ),
        (
            "strobeFilter",
            false,
            "Environment effects: Strobe filter (click: No effects)",
        ),
        (
            "none",
            false,
            "Environment effects: No effects (click: All effects)",
        ),
        (
            "none",
            true,
            "Environment effects: No effects, set by this map (Settings: Revert)",
        ),
        (
            "bogus",
            false,
            "Environment effects: All effects (click: No effects)",
        ),
    ];
    for (value, held, want) in titles {
        let mut button = EffectsButton::default();
        assert_eq!(button.state(effects(value), held).title(), want);
    }
    let mut button = EffectsButton::default();
    let mut value = EnvironmentEffects::StrobeFilter;
    let mut seen = vec![value.as_str()];
    for _ in 0..3 {
        value = button.state(Some(value), false).next.unwrap();
        seen.push(value.as_str());
    }
    assert_eq!(seen, ["strobeFilter", "none", "strobeFilter", "none"]);
    assert_eq!(
        button.state(Some(value), false).title(),
        "Environment effects: No effects (click: Strobe filter)"
    );
}

#[test]
fn characteristic_icons_as_preview_ui_js() {
    let cases = [
        ("Standard", Some("standard")),
        ("standard", Some("standard")),
        ("STANDARD", Some("standard")),
        ("OneSaber", Some("onesaber")),
        ("NoArrows", Some("noarrows")),
        ("90Degree", Some("90degree")),
        ("360Degree", Some("360degree")),
        ("Lightshow", Some("lightshow")),
        ("Lawless", Some("lawless")),
        ("Legacy", Some("legacy")),
        ("Generated90Degree", Some("generated90degree")),
        ("Generated360Degree", Some("generated360degree")),
        ("HorizontalStandard", Some("horizontalstandard")),
        ("InverseStandard", Some("inversestandard")),
        ("InvertedStandard", Some("invertedstandard")),
        ("VerticalStandard", Some("verticalstandard")),
        ("RhythmGameStandard", Some("rhythmgamestandard")),
        (
            "Standard-PinkPlay_Controllable",
            Some("standard-controllable-icon"),
        ),
        (
            "OneSaber-PinkPlay_Controllable",
            Some("onesaber-controllable-icon"),
        ),
        (
            "Lawless-PinkPlay_Controllable",
            Some("lawless-controllable-icon"),
        ),
        ("ReBeat_Standard", Some("rebeatstandard")),
        ("ReBeat_OneSaber", Some("rebeatonesaber")),
        ("ReBeat_NoArrows", Some("rebeatnoarrows")),
        ("ReBeat_90Degree", Some("rebeat90degree")),
        ("ReBeat_360Degree", Some("rebeat360degree")),
        ("ReBeat_Lawless", Some("rebeatlawless")),
        ("ReBeat_Lightshow", Some("rebeatlightshow")),
        ("", None),
        ("Unknown", None),
        ("Standard ", None),
        ("Degree360", None),
    ];
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/assets/characteristics");
    for (name, want) in cases {
        assert_eq!(characteristic_icon(name), want, "{name}");
        if let Some(file) = want {
            assert!(dir.join(format!("{file}.svg")).is_file(), "{file}.svg");
        }
    }
}
