use bsr_shell_core::json::Json;
use bsr_shell_core::number::{js_max, js_min, js_round, js_to_fixed};

use super::js::to_number;
use super::text::{parse, Item, TokenSet};
use crate::hsv::{Details, Gameplay};

#[derive(Clone, Copy, Debug)]
pub struct SampleCut {
    pub label: &'static str,
    pub before: f64,
    pub center: f64,
    pub after: f64,
}

const fn sample(label: &'static str, before: f64, center: f64, after: f64) -> SampleCut {
    SampleCut {
        label,
        before,
        center,
        after,
    }
}

pub const SAMPLE_CUTS: [SampleCut; 7] = [
    sample("115", 70.0, 15.0, 30.0),
    sample("113", 70.0, 13.0, 30.0),
    sample("110", 70.0, 12.0, 28.0),
    sample("106", 68.0, 10.0, 28.0),
    sample("100", 65.0, 9.0, 26.0),
    sample("90", 60.0, 8.0, 22.0),
    sample("70", 45.0, 5.0, 20.0),
];

pub fn sample_at(total: f64, gameplay: Gameplay, time_dependence: f64) -> Details {
    let max_after = if gameplay == Gameplay::ChainHead {
        0.0
    } else {
        30.0
    };
    let max = 70.0 + 15.0 + max_after;
    let total = js_max(0.0, js_min(max, js_round(total)));
    let center = js_round(total * 15.0 / max);
    let after = js_round(total * max_after / max);
    sample_details(
        total - center - after,
        center,
        after,
        gameplay,
        time_dependence,
    )
}

pub fn sample_details(
    before: f64,
    center: f64,
    after: f64,
    gameplay: Gameplay,
    time_dependence: f64,
) -> Details {
    let max = match gameplay {
        Gameplay::ChainHead => 85.0,
        Gameplay::ChainLink => 20.0,
        _ => 115.0,
    };
    let after = if gameplay == Gameplay::ChainHead {
        0.0
    } else {
        after
    };
    let total = if gameplay == Gameplay::ChainLink {
        20.0
    } else {
        before + center + after
    };
    let z = js_min(0.99, js_max(0.0, time_dependence));
    let r = (1.0 - z * z).sqrt();
    Details {
        gameplay: Some(gameplay),
        before,
        center,
        after,
        total,
        max,
        cut_normal: [r * 0.6, r * 0.8, z],
        note_position: [0.0, 1.0, 0.0],
        cut_point: [0.04, 1.03, 0.0],
    }
}

fn present<'a>(json: &'a Json, key: &str) -> Option<&'a Json> {
    json.get(key).filter(|value| !matches!(value, Json::Null))
}

pub fn time_dependence_text(json: &Json, time_dependence: f64) -> String {
    let offset =
        present(json, "timeDependenceDecimalOffset").map_or(2.0, |value| to_number(Some(value)));
    let precision =
        present(json, "timeDependenceDecimalPrecision").map_or(1.0, |value| to_number(Some(value)));
    let decimals = js_max(0.0, js_min(20.0, precision));
    let decimals = if decimals.is_nan() {
        0
    } else {
        decimals.trunc() as usize
    };
    js_to_fixed(time_dependence * 10f64.powf(offset), decimals)
}

pub fn time_dependence_preview(text: &str, json: &Json) -> String {
    let sample = time_dependence_text(json, 0.123);
    parse(text, TokenSet::TimeDependence)
        .into_iter()
        .map(|item| match item {
            Item::Token(letter) => match letter.as_str() {
                "t" => sample.clone(),
                "n" => "\n".into(),
                "%" => "%".into(),
                _ => format!("%{letter}"),
            },
            Item::Text(text) | Item::Tag(text) => text,
        })
        .collect()
}
