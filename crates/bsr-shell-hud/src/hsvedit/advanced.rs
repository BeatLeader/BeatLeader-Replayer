use bsr_shell_core::json::{obj_get, obj_remove, obj_set, Json};
use bsr_shell_core::number::js_trim;

use super::colors::from_hex;
use super::js::{list_mut, to_number, white};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Judgment,
    Segment { fractional: bool },
    Display { bad_cut: bool },
}

#[derive(Clone, Copy, Debug)]
pub struct FormList {
    pub key: &'static str,
    pub label: &'static str,
    pub kind: RowKind,
    pub nullable: bool,
}

const fn form_list(
    key: &'static str,
    label: &'static str,
    kind: RowKind,
    nullable: bool,
) -> FormList {
    FormList {
        key,
        label,
        kind,
        nullable,
    }
}

/// The chain link display goes after the chain head judgments, the Random switches before their lists.
pub const LISTS: [FormList; 8] = [
    form_list(
        "judgments",
        "Judgments (highest threshold first)",
        RowKind::Judgment,
        false,
    ),
    form_list(
        "chainHeadJudgments",
        "Chain head judgments",
        RowKind::Judgment,
        false,
    ),
    form_list(
        "beforeCutAngleJudgments",
        "Before cut (%B, 0-70)",
        RowKind::Segment { fractional: false },
        true,
    ),
    form_list(
        "accuracyJudgments",
        "Accuracy (%C, 0-15)",
        RowKind::Segment { fractional: false },
        true,
    ),
    form_list(
        "afterCutAngleJudgments",
        "After cut (%A, 0-30)",
        RowKind::Segment { fractional: false },
        true,
    ),
    form_list(
        "timeDependenceJudgments",
        "Time dependence (%T, 0-1)",
        RowKind::Segment { fractional: true },
        true,
    ),
    form_list(
        "badCutDisplays",
        "Bad cut displays",
        RowKind::Display { bad_cut: true },
        true,
    ),
    form_list(
        "missDisplays",
        "Miss displays",
        RowKind::Display { bad_cut: false },
        true,
    ),
];

pub const DISPLAY_MODES: [&str; 6] = [
    "None",
    "Format",
    "TextOnly",
    "Numeric",
    "ScoreOnTop",
    "Directions",
];

fn object(entries: Vec<(&str, Json)>) -> Json {
    Json::Obj(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    )
}

fn vector_object(x: f64, y: f64, z: f64) -> Json {
    object(vec![
        ("x", Json::Num(x)),
        ("y", Json::Num(y)),
        ("z", Json::Num(z)),
    ])
}

pub fn new_item(kind: RowKind) -> Json {
    match kind {
        RowKind::Judgment => object(vec![
            ("threshold", Json::Num(0.0)),
            ("text", Json::str("%s")),
            ("color", white()),
            ("fade", Json::Bool(false)),
        ]),
        RowKind::Segment { .. } => {
            object(vec![("threshold", Json::Num(0.0)), ("text", Json::str(""))])
        }
        RowKind::Display { bad_cut: true } => object(vec![
            ("text", Json::str("Bad cut")),
            ("color", white()),
            ("type", Json::str("All")),
        ]),
        RowKind::Display { bad_cut: false } => {
            object(vec![("text", Json::str("MISS")), ("color", white())])
        }
    }
}

pub fn new_chain_link() -> Json {
    object(vec![("text", Json::str("%s")), ("color", white())])
}

pub fn number(text: &str, integer: bool, default: f64) -> f64 {
    let n = if js_trim(text).is_empty() {
        default
    } else {
        to_number(Some(&Json::str(text)))
    };
    if integer {
        n.trunc()
    } else {
        n
    }
}

/// JS Number(text) || 0.
pub fn number_or_zero(text: &str) -> f64 {
    let n = to_number(Some(&Json::str(text)));
    if n.is_nan() || n == 0.0 {
        0.0
    } else {
        n
    }
}

/// String(displayMode || 'None'), any case.
pub fn display_mode(json: &Json) -> Option<usize> {
    let mode = json
        .get("displayMode")
        .filter(|mode| mode.truthy())
        .map_or_else(|| "None".to_owned(), Json::to_js_string)
        .to_lowercase();
    DISPLAY_MODES
        .iter()
        .position(|option| option.to_lowercase() == mode)
}

pub fn vector(json: &Json, key: &str) -> Option<[f64; 3]> {
    let coordinate = |value: Option<&Json>| value.map_or(0.0, |value| to_number(Some(value)));
    match json.get(key)? {
        Json::Arr(items) => Some([0, 1, 2].map(|i| coordinate(items.get(i)))),
        axes @ Json::Obj(_) => Some(["x", "y", "z"].map(|axis| coordinate(axes.get(axis)))),
        _ => None,
    }
}

pub fn vector_toggle(json: &mut Json, key: &str, on: bool) {
    if let Json::Obj(entries) = json {
        if on {
            obj_set(entries, key, vector_object(0.0, 0.0, 0.0));
        } else {
            obj_remove(entries, key);
        }
    }
}

pub fn vector_set(json: &mut Json, key: &str, axis: usize, value: f64) {
    let Some([x, y, z]) = vector(json, key) else {
        return;
    };
    let Json::Obj(entries) = json else {
        return;
    };
    if matches!(obj_get(entries, key), Some(Json::Arr(_))) {
        obj_set(entries, key, vector_object(x, y, z));
    }
    if let Some((_, Json::Obj(coordinates))) = entries.iter_mut().find(|(k, _)| k == key) {
        obj_set(coordinates, ["x", "y", "z"][axis.min(2)], Json::Num(value));
    }
}

pub fn color_rgb(item: &mut Json, hex: &str) {
    let alpha = item
        .get("color")
        .and_then(Json::as_array)
        .and_then(|color| color.get(3))
        .filter(|alpha| !matches!(alpha, Json::Null))
        .cloned()
        .unwrap_or(Json::Num(1.0));
    let [r, g, b] = from_hex(hex);
    if let Json::Obj(entries) = item {
        obj_set(
            entries,
            "color",
            Json::Arr(vec![Json::Num(r), Json::Num(g), Json::Num(b), alpha]),
        );
    }
}

pub fn color_alpha(item: &mut Json, text: &str) {
    let Json::Obj(entries) = item else {
        return;
    };
    let mut color = match obj_get(entries, "color") {
        Some(Json::Arr(channels)) => channels.clone(),
        _ => vec![Json::Num(1.0); 4],
    };
    while color.len() < 4 {
        color.push(Json::Num(1.0));
    }
    color[3] = Json::Num(number_or_zero(text));
    obj_set(entries, "color", Json::Arr(color));
}

pub fn list_up(json: &mut Json, key: &str, i: usize) {
    if let Some(list) = list_mut(json, key) {
        if i > 0 && i < list.len() {
            let row = list.remove(i);
            list.insert(i - 1, row);
        }
    }
}

pub fn list_remove(json: &mut Json, key: &str, i: usize) {
    if let Some(list) = list_mut(json, key) {
        if i < list.len() {
            list.remove(i);
        }
    }
}

pub fn list_add(json: &mut Json, key: &str, kind: RowKind) {
    if let Some(list) = list_mut(json, key) {
        list.push(new_item(kind));
    }
}

pub fn list_enable(json: &mut Json, key: &str, on: bool) {
    if let Json::Obj(entries) = json {
        if on {
            obj_set(entries, key, Json::Arr(Vec::new()));
        } else {
            obj_remove(entries, key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bsr_shell_core::json::parse;

    #[test]
    fn form_rules() {
        assert_eq!(number("", false, 2.0), 2.0);
        assert_eq!(number(" 7.9 ", true, 0.0), 7.0);
        assert_eq!(number("-7.9", true, 0.0), -7.0);
        assert_eq!(number("1e2", true, 0.0), 100.0);
        assert!(number("abc", true, 0.0).is_nan());
        assert_eq!(number_or_zero("abc"), 0.0);
        assert_eq!(number_or_zero("0.25"), 0.25);
        assert_eq!(
            display_mode(&parse(r#"{"displayMode":"format"}"#).unwrap()),
            Some(1)
        );
        assert_eq!(display_mode(&parse(r#"{}"#).unwrap()), Some(0));
        assert_eq!(
            display_mode(&parse(r#"{"displayMode":"odd"}"#).unwrap()),
            None
        );
        let mut json = parse(r#"{"fixedPosition":[1,2,3]}"#).unwrap();
        assert_eq!(vector(&json, "fixedPosition"), Some([1.0, 2.0, 3.0]));
        vector_set(&mut json, "fixedPosition", 1, 5.0);
        assert_eq!(json.stringify(), r#"{"fixedPosition":{"x":1,"y":5,"z":3}}"#);
        vector_toggle(&mut json, "fixedPosition", false);
        vector_toggle(&mut json, "targetPositionOffset", true);
        assert_eq!(
            json.stringify(),
            r#"{"targetPositionOffset":{"x":0,"y":0,"z":0}}"#
        );
        let mut item = parse(r#"{"text":"x","color":[0,0,0,0.5]}"#).unwrap();
        color_rgb(&mut item, "#ff8000");
        assert_eq!(item.stringify(), r#"{"text":"x","color":[1,0.502,0,0.5]}"#);
        color_alpha(&mut item, "");
        assert_eq!(item.stringify(), r#"{"text":"x","color":[1,0.502,0,0]}"#);
        let mut bare = parse(r#"{"text":"y"}"#).unwrap();
        color_rgb(&mut bare, "#000000");
        assert_eq!(bare.stringify(), r#"{"text":"y","color":[0,0,0,1]}"#);
        let mut config =
            parse(r#"{"judgments":[{"threshold":115,"text":"a"},{"threshold":100,"text":"b"}]}"#)
                .unwrap();
        list_up(&mut config, "judgments", 1);
        list_add(&mut config, "judgments", RowKind::Judgment);
        list_remove(&mut config, "judgments", 0);
        assert_eq!(
            config.stringify(),
            r#"{"judgments":[{"threshold":115,"text":"a"},{"threshold":0,"text":"%s","color":[1,1,1,1],"fade":false}]}"#
        );
        list_enable(&mut config, "missDisplays", true);
        list_add(
            &mut config,
            "missDisplays",
            RowKind::Display { bad_cut: false },
        );
        list_enable(&mut config, "badCutDisplays", true);
        list_add(
            &mut config,
            "badCutDisplays",
            RowKind::Display { bad_cut: true },
        );
        assert!(
            config.stringify().ends_with(
                r#""missDisplays":[{"text":"MISS","color":[1,1,1,1]}],"badCutDisplays":[{"text":"Bad cut","color":[1,1,1,1],"type":"All"}]}"#
            ),
            "{}",
            config.stringify()
        );
        list_enable(&mut config, "missDisplays", false);
        assert!(!config.stringify().contains("missDisplays"));
        assert_eq!(
            new_chain_link().stringify(),
            r#"{"text":"%s","color":[1,1,1,1]}"#
        );
        assert_eq!(
            new_item(RowKind::Segment { fractional: true }).stringify(),
            r#"{"threshold":0,"text":""}"#
        );
    }
}
