//! HSV's Newtonsoft.Json reading: case-insensitive names, enums by name or number, nulls ignored.

use bsr_shell_core::json::Json;
use bsr_shell_core::number::{js_number, js_parse_int};

use super::{BadCutType, Config, Display, DisplayMode, Judgment, Segment};

type ReadResult<T> = Result<T, String>;

fn is_js_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

/// Newtonsoft takes comments and trailing commas; JSON.parse takes neither.
pub(super) fn lenient_json(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut in_string = false;
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            out.push(c);
            if c == '\\' {
                if let Some(&escaped) = chars.get(i + 1) {
                    out.push(escaped);
                }
                i += 2;
                continue;
            }
            if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_string = true;
            out.push(c);
            i += 1;
        } else if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && chars.get(i + 1) == Some(&'*') {
            let rest: String = chars[i + 2..].iter().collect();
            i = rest
                .find("*/")
                .map_or(chars.len(), |at| i + 2 + rest[..at].chars().count() + 2);
        } else if c == ',' && trailing_comma(&chars[i + 1..(i + 200).min(chars.len())]) {
            i += 1;
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// `/^\s*[\]}]/` on the next 200 characters with their comments removed.
fn trailing_comma(next: &[char]) -> bool {
    let next: String = next.iter().collect();
    let mut cleaned = String::new();
    let mut rest = next.as_str();
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("//") {
            rest = after.find('\n').map_or("", |at| &after[at..]);
        } else if let Some(after) = rest.strip_prefix("/*") {
            match after.find("*/") {
                Some(at) => rest = &after[at + 2..],
                None => {
                    // No closing */: the regex doesn't match, the text stays.
                    cleaned.push_str("/*");
                    rest = after;
                }
            }
        } else {
            let c = rest.chars().next().unwrap();
            cleaned.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    cleaned
        .trim_start_matches(is_js_space)
        .starts_with([']', '}'])
}

/// Newtonsoft's lookup: the exact name first, then case-insensitive.
fn property<'a>(object: &'a Json, name: &str) -> Option<&'a Json> {
    let entries = object.as_object()?;
    if let Some((_, value)) = entries.iter().find(|(key, _)| key == name) {
        return Some(value);
    }
    let lower = name.to_lowercase();
    entries
        .iter()
        .find(|(key, _)| key.to_lowercase() == lower)
        .map(|(_, value)| value)
}

fn present<'a>(object: &'a Json, name: &str) -> Option<&'a Json> {
    property(object, name).filter(|value| !matches!(value, Json::Null))
}

fn read_int(value: &Json, what: &str, unsigned: bool) -> ReadResult<f64> {
    let n = match value {
        Json::Str(text) => {
            let trimmed = text.trim_matches(is_js_space);
            let digits = trimmed.strip_prefix(['+', '-']).unwrap_or(trimmed);
            if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
                return Err(format!("{what}: \"{text}\" is not an integer"));
            }
            js_parse_int(text, 10)
        }
        Json::Num(n) => *n,
        _ => return Err(format!("{what}: not a number")),
    };
    if !n.is_finite() {
        return Err(format!("{what}: not a number"));
    }
    if n.fract() != 0.0 {
        return Err(format!("{what}: {} is not an integer", js_number(n)));
    }
    if unsigned && n < 0.0 {
        return Err(format!("{what}: {} is negative", js_number(n)));
    }
    Ok(n)
}

/// JS Number(string).
fn js_number_of(text: &str) -> f64 {
    let trimmed = text.trim_matches(is_js_space);
    if trimmed.is_empty() {
        return 0.0;
    }
    match trimmed {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    let lower = trimmed.to_ascii_lowercase();
    for (prefix, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if let Some(digits) = lower.strip_prefix(prefix) {
            return if !digits.is_empty() && digits.chars().all(|c| c.is_digit(radix)) {
                u128::from_str_radix(digits, radix).map_or(f64::NAN, |value| value as f64)
            } else {
                f64::NAN
            };
        }
    }
    let decimal = trimmed
        .bytes()
        .all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-'));
    if decimal && !trimmed.contains("inf") {
        trimmed.parse::<f64>().unwrap_or(f64::NAN)
    } else {
        f64::NAN
    }
}

fn read_float(value: &Json, what: &str) -> ReadResult<f64> {
    let (n, blank) = match value {
        Json::Str(text) => (
            js_number_of(text),
            text.trim_matches(is_js_space).is_empty(),
        ),
        Json::Num(n) => (*n, false),
        _ => return Err(format!("{what}: not a number")),
    };
    if !n.is_finite() || blank {
        return Err(format!("{what}: not a number"));
    }
    Ok(n)
}

fn read_bool(value: &Json, what: &str) -> ReadResult<bool> {
    match value {
        Json::Bool(b) => Ok(*b),
        Json::Str(text) if text.trim_matches(is_js_space).eq_ignore_ascii_case("true") => Ok(true),
        Json::Str(text) if text.trim_matches(is_js_space).eq_ignore_ascii_case("false") => {
            Ok(false)
        }
        Json::Num(n) if n.fract() == 0.0 && n.is_finite() => Ok(*n != 0.0),
        _ => Err(format!("{what}: not a boolean")),
    }
}

fn read_text(value: Option<&Json>, what: &str) -> ReadResult<Option<String>> {
    match value {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Arr(_)) | Some(Json::Obj(_)) => Err(format!("{what}: not a string")),
        Some(value) => Ok(Some(value.to_js_string())),
    }
}

fn read_enum(value: &Json, names: &[&str], what: &str) -> ReadResult<usize> {
    if let Json::Num(n) = value {
        if n.fract() == 0.0 && *n >= 0.0 && (*n as usize) < names.len() {
            return Ok(*n as usize);
        }
    }
    if let Json::Str(text) = value {
        let trimmed = text.trim_matches(is_js_space);
        if let Some(index) = names
            .iter()
            .position(|name| name.to_lowercase() == trimmed.to_lowercase())
        {
            return Ok(index);
        }
        if !trimmed.is_empty() && trimmed.bytes().all(|c| c.is_ascii_digit()) {
            if let Ok(index) = trimmed.parse::<usize>() {
                if index < names.len() {
                    return Ok(index);
                }
            }
        }
    }
    Err(format!(
        "{what}: \"{}\" is not one of {}",
        value.to_js_string(),
        names.join(", ")
    ))
}

/// Newtonsoft's JValue.ToString: .NET's "R", scientific below 1e-5 and from 1e15 on.
fn net_number_text(n: f64) -> String {
    if !n.is_finite() {
        return "NaN".into();
    }
    let magnitude = n.abs();
    if magnitude != 0.0 && !(1e-5..1e15).contains(&magnitude) {
        let text = format!("{n:e}");
        let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
        let exponent: i32 = exponent.parse().unwrap_or(0);
        let sign = if exponent < 0 { "-" } else { "+" };
        return format!("{mantissa}E{sign}{}", exponent.abs());
    }
    js_number(n)
}

/// HSV's COLOR_REGEX search: `[r, g, b, a]`, each `\d+(\.?\d+)?`, whitespace around.
fn color_regex(text: &str) -> Option<[f64; 4]> {
    let bytes = text.as_bytes();
    let skip_space = |i: &mut usize| {
        while *i < bytes.len() && matches!(bytes[*i], b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c) {
            *i += 1;
        }
    };
    let number = |i: &mut usize| -> Option<f64> {
        let start = *i;
        while *i < bytes.len() && bytes[*i].is_ascii_digit() {
            *i += 1;
        }
        if *i == start {
            return None;
        }
        // (\.?\d+)?: digits alone were already taken greedily.
        if *i + 1 < bytes.len() && bytes[*i] == b'.' && bytes[*i + 1].is_ascii_digit() {
            *i += 1;
            while *i < bytes.len() && bytes[*i].is_ascii_digit() {
                *i += 1;
            }
        }
        text[start..*i].parse().ok()
    };
    let color_at = |open: usize| -> Option<[f64; 4]> {
        let mut i = open + 1;
        let mut color = [0.0; 4];
        for (k, channel) in color.iter_mut().enumerate() {
            skip_space(&mut i);
            *channel = number(&mut i)?;
            skip_space(&mut i);
            let separator = if k < 3 { b',' } else { b']' };
            if bytes.get(i) != Some(&separator) {
                return None;
            }
            i += 1;
        }
        Some(color)
    };
    (0..bytes.len())
        .filter(|&i| bytes[i] == b'[')
        .find_map(color_at)
}

/// HSV's ColorArrayConverter.ReadJson: the regex over the token's text.
pub fn read_color(value: Option<&Json>) -> [f64; 4] {
    let text = match value {
        None | Some(Json::Null) => return [0.0; 4],
        Some(Json::Arr(items)) => {
            let items: Vec<String> = items
                .iter()
                .map(|item| match item {
                    Json::Num(n) => net_number_text(*n),
                    _ => item.stringify(),
                })
                .collect();
            format!("[{}]", items.join(", "))
        }
        Some(object @ Json::Obj(_)) => object.stringify(),
        Some(value) => value.to_js_string(),
    };
    color_regex(&text).unwrap_or([0.0; 4])
}

fn read_vector(value: &Json, what: &str) -> ReadResult<Option<[f64; 3]>> {
    if value.as_object().is_none() {
        return Err(format!("{what}: not an object {{x, y, z}}"));
    }
    let mut out = [0.0; 3];
    for (i, axis) in ["x", "y", "z"].iter().enumerate() {
        if let Some(coordinate) = present(value, axis) {
            out[i] = read_float(coordinate, &format!("{what}.{axis}"))?;
        }
    }
    Ok(Some(out))
}

fn read_list<T>(
    value: &Json,
    what: &str,
    read_item: impl Fn(&Json, &str) -> ReadResult<Option<T>>,
) -> ReadResult<Option<Vec<Option<T>>>> {
    let Some(items) = value.as_array() else {
        return Err(format!("{what}: not a list"));
    };
    items
        .iter()
        .enumerate()
        .map(|(i, item)| read_item(item, &format!("{what}[{i}]")))
        .collect::<ReadResult<Vec<_>>>()
        .map(Some)
}

fn read_object<'a>(value: &'a Json, what: &str) -> ReadResult<Option<&'a Json>> {
    match value {
        Json::Null => Ok(None),
        Json::Obj(_) => Ok(Some(value)),
        _ => Err(format!("{what}: not an object")),
    }
}

fn read_judgment(value: &Json, what: &str) -> ReadResult<Option<Judgment>> {
    let Some(object) = read_object(value, what)? else {
        return Ok(None);
    };
    Ok(Some(Judgment {
        threshold: present(object, "threshold").map_or(Ok(0.0), |threshold| {
            read_int(threshold, &format!("{what}.threshold"), false)
        })?,
        text: read_text(property(object, "text"), &format!("{what}.text"))?,
        color: read_color(property(object, "color")),
        fade: present(object, "fade")
            .map_or(Ok(false), |fade| read_bool(fade, &format!("{what}.fade")))?,
    }))
}

fn read_segment(value: &Json, what: &str, fractional: bool) -> ReadResult<Option<Segment>> {
    let Some(object) = read_object(value, what)? else {
        return Ok(None);
    };
    let threshold_what = format!("{what}.threshold");
    let threshold = present(object, "threshold").map_or(Ok(0.0), |threshold| {
        if fractional {
            read_float(threshold, &threshold_what)
        } else {
            read_int(threshold, &threshold_what, false)
        }
    })?;
    Ok(Some(Segment {
        threshold,
        text: read_text(property(object, "text"), &format!("{what}.text"))?,
    }))
}

fn read_display(value: &Json, what: &str, bad_cut: bool) -> ReadResult<Option<Display>> {
    let Some(object) = read_object(value, what)? else {
        return Ok(None);
    };
    let kind = if bad_cut {
        let index = present(object, "type").map_or(Ok(0), |kind| {
            read_enum(kind, &BadCutType::NAMES, &format!("{what}.type"))
        })?;
        Some(BadCutType::ALL[index])
    } else {
        None
    };
    Ok(Some(Display {
        text: read_text(property(object, "text"), &format!("{what}.text"))?,
        color: read_color(property(object, "color")),
        kind,
    }))
}

/// A null entry makes the config Broken: the judging code would throw.
fn without_nulls<T>(list: Option<Vec<Option<T>>>, what: &str) -> ReadResult<Option<Vec<T>>> {
    match list {
        None => Ok(None),
        Some(items) => items
            .into_iter()
            .map(|item| item.ok_or_else(|| format!("{what}: a null entry")))
            .collect::<ReadResult<Vec<T>>>()
            .map(Some),
    }
}

pub(super) fn read_config(json: &Json) -> ReadResult<Config> {
    if !matches!(json, Json::Obj(_)) {
        return Err("the config is not a JSON object".into());
    }
    let get = |key: &str| present(json, key);
    let int = |key: &str, unsigned: bool, default: f64| {
        get(key).map_or(Ok(default), |v| read_int(v, key, unsigned))
    };
    let float = |key: &str| get(key).map_or(Ok(0.0), |v| read_float(v, key));
    let boolean = |key: &str, default: bool| get(key).map_or(Ok(default), |v| read_bool(v, key));
    let vector = |key: &str| get(key).map_or(Ok(None), |v| read_vector(v, key));
    let judgments = |key: &str| get(key).map_or(Ok(None), |v| read_list(v, key, read_judgment));
    let segments = |key: &str, fractional: bool| {
        get(key).map_or(Ok(None), |v| {
            read_list(v, key, |item, what| read_segment(item, what, fractional))
        })
    };
    let displays = |key: &str, bad_cut: bool| {
        get(key).map_or(Ok(None), |v| {
            read_list(v, key, |item, what| read_display(item, what, bad_cut))
        })
    };
    // The page's error order: every value in the model's order, then the null entries.
    let major = int("majorVersion", true, 0.0)?;
    let minor = int("minorVersion", true, 0.0)?;
    let patch = int("patchVersion", true, 0.0)?;
    let display_mode = get("displayMode").map_or(Ok(DisplayMode::None), |v| {
        read_enum(v, &DisplayMode::NAMES, "displayMode").map(|index| DisplayMode::ALL[index])
    })?;
    let use_fixed_pos = boolean("useFixedPos", false)?;
    let fixed_pos = [
        float("fixedPosX")?,
        float("fixedPosY")?,
        float("fixedPosZ")?,
    ];
    let fixed_position = vector("fixedPosition")?;
    let target_position_offset = vector("targetPositionOffset")?;
    let do_intermediate_updates = boolean("doIntermediateUpdates", true)?;
    let assume_max_post_swing = boolean("assumeMaxPostSwing", false)?;
    let judgment_list = judgments("judgments")?;
    let chain_head_list = judgments("chainHeadJudgments")?;
    let chain_link_display =
        get("chainLinkDisplay").map_or(Ok(None), |v| read_display(v, "chainLinkDisplay", false))?;
    let before_cut_list = segments("beforeCutAngleJudgments", false)?;
    let accuracy_list = segments("accuracyJudgments", false)?;
    let after_cut_list = segments("afterCutAngleJudgments", false)?;
    let time_dependence_decimal_precision = int("timeDependenceDecimalPrecision", false, 1.0)?;
    let time_dependence_decimal_offset = int("timeDependenceDecimalOffset", false, 2.0)?;
    let time_dependence_list = segments("timeDependenceJudgments", true)?;
    let randomize_bad_cut_displays = boolean("randomizeBadCutDisplays", true)?;
    let bad_cut_list = displays("badCutDisplays", true)?;
    let randomize_miss_displays = boolean("randomizeMissDisplays", true)?;
    let miss_list = displays("missDisplays", false)?;
    Ok(Config {
        major,
        minor,
        patch,
        display_mode,
        use_fixed_pos,
        fixed_pos,
        fixed_position,
        target_position_offset,
        do_intermediate_updates,
        assume_max_post_swing,
        judgments: without_nulls(judgment_list, "judgments")?,
        chain_head_judgments: without_nulls(chain_head_list, "chainHeadJudgments")?,
        chain_link_display,
        before_cut_angle_judgments: without_nulls(before_cut_list, "beforeCutAngleJudgments")?,
        accuracy_judgments: without_nulls(accuracy_list, "accuracyJudgments")?,
        after_cut_angle_judgments: without_nulls(after_cut_list, "afterCutAngleJudgments")?,
        time_dependence_decimal_precision,
        time_dependence_decimal_offset,
        time_dependence_judgments: without_nulls(time_dependence_list, "timeDependenceJudgments")?,
        randomize_bad_cut_displays,
        bad_cut_displays: without_nulls(bad_cut_list, "badCutDisplays")?,
        randomize_miss_displays,
        miss_displays: without_nulls(miss_list, "missDisplays")?,
    })
}
