//! The page's trims and `\s` on JS's whitespace (U+FEFF is one, U+0085 is not), where the fixtures have no case: every
//! expectation from node running the page's JS.

use bsr_shell_hud::hsv::Gameplay;
use bsr_shell_hud::hsvedit::{advanced, config_id_of, sample_details, tag_info};

#[test]
fn config_ids_trim_as_the_page() {
    for (text, want) in [
        ("\u{feff}123\u{feff}", Some("123")),
        ("\u{85}123", None),
        ("123\u{85}", None),
        ("\u{3000}https://x/?hsvConfig=7\u{2029}", Some("7")),
        ("\u{85}https://x/?hsvConfig=7", Some("7")),
    ] {
        assert_eq!(config_id_of(text).as_deref(), want, "{text:?}");
    }
}

#[test]
fn advanced_numbers_trim_as_the_page() {
    for (text, integer, default, want) in [
        ("\u{feff}", true, 7.0, 7.0),
        ("\u{85}", true, 7.0, f64::NAN),
        ("\u{85}", false, 7.0, f64::NAN),
        ("\u{3000} ", false, 2.5, 2.5),
        ("\u{feff}3.7\u{feff}", true, 0.0, 3.0),
        ("\u{85}3.7", false, 0.0, f64::NAN),
    ] {
        let got = advanced::number(text, integer, default);
        assert!(
            got == want || (got.is_nan() && want.is_nan()),
            "{text:?}: {got}"
        );
    }
}

#[test]
fn tags_read_as_tag_info() {
    for (raw, name, value) in [
        ("<size\u{85}=5>", "size", None),
        ("<size\u{feff}=\u{feff}5>", "size", Some("5")),
        ("<size=\u{a0}5\u{85}>", "size", Some("5\u{85}")),
        (
            "<color=\u{feff}\"#ff0000\"\u{feff}>",
            "color",
            Some("#ff0000"),
        ),
        ("<alpha=#80\u{2028}>", "alpha", Some("#80")),
    ] {
        let got = tag_info(raw);
        assert_eq!(
            (got.name.as_str(), got.value.as_deref(), got.close),
            (name, value, false),
            "{raw:?}"
        );
    }
}

#[test]
fn sample_time_dependence_as_math_min_max() {
    for (td, z) in [
        (-0.0, 0.0),
        (0.0, 0.0),
        (-0.5, 0.0),
        (0.5, 0.5),
        (2.0, 0.99),
    ] {
        let got = sample_details(70.0, 15.0, 30.0, Gameplay::Normal, td).cut_normal[2];
        assert_eq!(got.to_bits(), f64::to_bits(z), "{td}");
    }
}
