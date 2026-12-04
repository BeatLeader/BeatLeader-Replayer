use bsr_shell_core::json::{Json, Object};

use super::{Config, Display, Judgment, Segment};

fn entries<const N: usize>(pairs: [(&str, Json); N]) -> Object {
    pairs
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect()
}

fn color_json(color: &[f64; 4]) -> Json {
    Json::Arr(color.iter().map(|&channel| Json::Num(channel)).collect())
}

/// A null text stays: JSON.stringify leaves out only undefined.
fn text_json(text: &Option<String>) -> Json {
    text.as_deref().map_or(Json::Null, Json::str)
}

fn vector_json(vector: [f64; 3]) -> Json {
    Json::Obj(entries([
        ("x", Json::Num(vector[0])),
        ("y", Json::Num(vector[1])),
        ("z", Json::Num(vector[2])),
    ]))
}

fn judgment_json(judgment: &Judgment) -> Json {
    Json::Obj(entries([
        ("threshold", Json::Num(judgment.threshold)),
        ("text", text_json(&judgment.text)),
        ("color", color_json(&judgment.color)),
        ("fade", Json::Bool(judgment.fade)),
    ]))
}

fn segment_json(segment: &Segment) -> Json {
    Json::Obj(entries([
        ("threshold", Json::Num(segment.threshold)),
        ("text", text_json(&segment.text)),
    ]))
}

fn display_json(display: &Display) -> Json {
    let mut out = entries([
        ("text", text_json(&display.text)),
        ("color", color_json(&display.color)),
    ]);
    if let Some(kind) = display.kind {
        out.push(("type".into(), Json::str(kind.as_str())));
    }
    Json::Obj(out)
}

/// HSV's SaveConfig: nulls left out, the [Obsolete] fixedPos* not written.
pub fn write_config(config: &Config) -> Json {
    let mut out = Object::new();
    let mut put = |key: &str, value: Json| out.push((key.to_owned(), value));
    put("majorVersion", Json::Num(config.major));
    put("minorVersion", Json::Num(config.minor));
    put("patchVersion", Json::Num(config.patch));
    put("displayMode", Json::str(config.display_mode.hsv_name()));
    if let Some(position) = config.fixed_position {
        put("fixedPosition", vector_json(position));
    }
    if let Some(offset) = config.target_position_offset {
        put("targetPositionOffset", vector_json(offset));
    }
    put(
        "doIntermediateUpdates",
        Json::Bool(config.do_intermediate_updates),
    );
    put(
        "assumeMaxPostSwing",
        Json::Bool(config.assume_max_post_swing),
    );
    let judgments = |list: &Option<Vec<Judgment>>| {
        Json::Arr(list.iter().flatten().map(judgment_json).collect())
    };
    put("judgments", judgments(&config.judgments));
    put(
        "chainHeadJudgments",
        judgments(&config.chain_head_judgments),
    );
    if let Some(display) = &config.chain_link_display {
        let link = entries([
            ("text", text_json(&display.text)),
            ("color", color_json(&display.color)),
        ]);
        put("chainLinkDisplay", Json::Obj(link));
    }
    for (key, list) in [
        (
            "beforeCutAngleJudgments",
            &config.before_cut_angle_judgments,
        ),
        ("accuracyJudgments", &config.accuracy_judgments),
        ("afterCutAngleJudgments", &config.after_cut_angle_judgments),
    ] {
        if let Some(list) = list {
            put(key, Json::Arr(list.iter().map(segment_json).collect()));
        }
    }
    put(
        "timeDependenceDecimalPrecision",
        Json::Num(config.time_dependence_decimal_precision),
    );
    put(
        "timeDependenceDecimalOffset",
        Json::Num(config.time_dependence_decimal_offset),
    );
    if let Some(list) = &config.time_dependence_judgments {
        put(
            "timeDependenceJudgments",
            Json::Arr(list.iter().map(segment_json).collect()),
        );
    }
    put(
        "randomizeBadCutDisplays",
        Json::Bool(config.randomize_bad_cut_displays),
    );
    if let Some(list) = &config.bad_cut_displays {
        put(
            "badCutDisplays",
            Json::Arr(list.iter().map(display_json).collect()),
        );
    }
    put(
        "randomizeMissDisplays",
        Json::Bool(config.randomize_miss_displays),
    );
    if let Some(list) = &config.miss_displays {
        put(
            "missDisplays",
            Json::Arr(list.iter().map(display_json).collect()),
        );
    }
    Json::Obj(out)
}
