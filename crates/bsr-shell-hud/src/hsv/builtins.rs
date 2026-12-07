use super::{Config, Display, DisplayMode, Judgment, Segment, WHITE};

fn judgment(threshold: f64, text: &str, color: [f64; 4], fade: bool) -> Judgment {
    Judgment {
        threshold,
        text: Some(text.to_owned()),
        color,
        fade,
    }
}

fn segment(threshold: f64, text: &str) -> Segment {
    Segment {
        threshold,
        text: Some(text.to_owned()),
    }
}

pub(super) fn chain_head_fallback() -> Vec<Judgment> {
    vec![judgment(0.0, "%s", WHITE, false)]
}

fn blank() -> Config {
    Config {
        major: 3.0,
        minor: 7.0,
        patch: 4.0,
        display_mode: DisplayMode::Format,
        use_fixed_pos: false,
        fixed_pos: [0.0; 3],
        fixed_position: None,
        target_position_offset: None,
        do_intermediate_updates: true,
        assume_max_post_swing: false,
        judgments: None,
        chain_head_judgments: None,
        chain_link_display: None,
        before_cut_angle_judgments: None,
        accuracy_judgments: None,
        after_cut_angle_judgments: None,
        time_dependence_decimal_precision: 1.0,
        time_dependence_decimal_offset: 2.0,
        time_dependence_judgments: None,
        randomize_bad_cut_displays: true,
        bad_cut_displays: None,
        randomize_miss_displays: true,
        miss_displays: None,
    }
}

/// HsvConfigModel.Default (3.7.4).
pub fn hsv_default_config() -> Config {
    let blue = [0.0, 0.5, 1.0, 1.0];
    let green = [0.0, 1.0, 0.0, 1.0];
    let yellow = [1.0, 1.0, 0.0, 1.0];
    let red = [1.0, 0.0, 0.0, 1.0];
    Config {
        judgments: Some(vec![
            judgment(115.0, "<size=150%><u>%s</u></size>", WHITE, false),
            judgment(110.0, "%B<size=120%>%C%s</u></size>%A", blue, false),
            judgment(105.0, "%B%C%s</u>%A", green, false),
            judgment(100.0, "%B%C%s</u>%A", yellow, false),
            judgment(50.0, "%B<size=80%>%s</size>%A", red, true),
            judgment(0.0, "%B<size=80%>%s</size>%A", red, false),
        ]),
        chain_head_judgments: Some(vec![
            judgment(85.0, "<size=150%><u>%s</u></size>", WHITE, false),
            judgment(80.0, "%B<size=120%>%C%s</u></size>", blue, false),
            judgment(75.0, "%B%C%s</u>", green, false),
            judgment(70.0, "%B%C%s</u>", yellow, false),
            judgment(35.0, "%B<size=80%>%s</size>", red, true),
            judgment(0.0, "%B<size=80%>%s</size>", red, false),
        ]),
        chain_link_display: Some(Display {
            text: Some("<alpha=#80><size=80%>%s".into()),
            color: WHITE,
            kind: None,
        }),
        before_cut_angle_judgments: Some(vec![
            segment(70.0, " + "),
            segment(0.0, "<color=#ff4f4f> - </color>"),
        ]),
        accuracy_judgments: Some(vec![segment(15.0, "<u>"), segment(0.0, "")]),
        after_cut_angle_judgments: Some(vec![
            segment(30.0, " + "),
            segment(0.0, "<color=#ff4f4f> - </color>"),
        ]),
        time_dependence_judgments: Some(Vec::new()),
        ..blank()
    }
}

/// HsvConfigModel.Vanilla (3.7.4).
pub(crate) fn hsv_vanilla_config() -> Config {
    Config {
        judgments: Some(vec![
            judgment(104.0, "%C%s", WHITE, false),
            judgment(0.0, "<alpha=#4C>%C%s", WHITE, false),
        ]),
        chain_head_judgments: Some(vec![
            judgment(77.0, "%C%s", WHITE, false),
            judgment(0.0, "<alpha=#4C>%C%s", WHITE, false),
        ]),
        chain_link_display: Some(Display {
            text: Some("<u>%s".into()),
            color: WHITE,
            kind: None,
        }),
        accuracy_judgments: Some(vec![segment(15.0, "<u>")]),
        ..blank()
    }
}

/// The JS player's look.
pub fn master_config() -> Config {
    Config {
        display_mode: DisplayMode::Numeric,
        do_intermediate_updates: false,
        judgments: Some(vec![
            judgment(115.0, "<size=200%>%s</size>", [1.0, 1.0, 1.0, 1.0], false),
            judgment(
                113.0,
                "<size=200%>%s</size>",
                [0.5215, 0.0, 1.0, 1.0],
                false,
            ),
            judgment(
                110.0,
                "<size=200%>%s</size>",
                [0.0, 0.6392, 1.0, 1.0],
                false,
            ),
            judgment(106.0, "<size=200%>%s</size>", [0.0, 1.0, 0.0, 1.0], false),
            judgment(100.0, "<size=200%>%s</size>", [1.0, 1.0, 0.0, 1.0], false),
            judgment(-1.0, "<size=200%>%s</size>", [1.0, 0.0, 0.22, 1.0], false),
        ]),
        chain_head_judgments: Some(chain_head_fallback()),
        randomize_bad_cut_displays: false,
        randomize_miss_displays: false,
        ..blank()
    }
}
