mod applied;
pub mod banner;
mod labels;
mod vivify;

pub use vivify::vivify_marks;

use bsr_shell_core::json::{obj_get, obj_set, Json, Object};
use bsr_shell_core::number::{js_number, js_string_to_number, js_trim};

use applied::{Invalid, APPLIED};
use labels::{lookup, not_applied, FIELD_NAMES, GROUP_NAMES, MOD_GROUPS, NO_SETTING};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapRequest {
    pub values: Object,
    pub sources: Object,
    /// (path, raw value, reason).
    pub skipped: Vec<(String, Json, &'static str)>,
    pub invalid: Vec<(String, Json)>,
}

pub fn map_request(settings: &Json, difficulty: &str) -> MapRequest {
    let mut request = MapRequest::default();
    let Json::Obj(groups) = settings else {
        return request;
    };
    for applied in &APPLIED {
        let Some(Json::Obj(group)) = obj_get(groups, applied.group) else {
            continue;
        };
        if applied.when.is_some_and(|applies| !applies(difficulty)) {
            continue;
        }
        let given = obj_get(group, applied.field).filter(|value| **value != Json::Null);
        let raw = match (given, applied.missing) {
            (Some(value), _) => value.clone(),
            (None, Some(missing)) => Json::Bool(missing),
            (None, None) => continue,
        };
        let path = format!("{}.{}", applied.group, applied.field);
        let value = match (applied.read)(&raw) {
            Ok(value) => value,
            Err(Invalid) => {
                request.invalid.push((path, raw));
                continue;
            }
        };
        let Some(value) = value else {
            let reason = not_applied(&path).unwrap_or(NO_SETTING);
            request.skipped.push((path, raw, reason));
            continue;
        };
        let source = if given.is_some() {
            raw.stringify()
        } else {
            "absent (false)".to_owned()
        };
        obj_set(&mut request.values, applied.setting, value);
        obj_set(
            &mut request.sources,
            applied.setting,
            Json::str(&format!("{path}: {source}")),
        );
    }
    for (group_name, group) in groups {
        let Json::Obj(group) = group else {
            continue;
        };
        for (field, value) in group {
            let is_applied = APPLIED
                .iter()
                .any(|applied| applied.group == group_name && applied.field == field);
            if is_applied || *value == Json::Null {
                continue;
            }
            let path = format!("{group_name}.{field}");
            if let Some(reason) =
                not_applied(&path).or_else(|| not_applied(&format!("{group_name}.*")))
            {
                request.skipped.push((path, value.clone(), reason));
            }
        }
    }
    request
}

pub fn skipped_lines(
    skipped: &[(String, Json, &'static str)],
) -> Vec<(String, String, &'static str)> {
    let mut lines = Vec::new();
    let mut mod_groups: Vec<(&str, Vec<&'static str>)> = Vec::new();
    for (path, value, reason) in skipped {
        let (group, field) = path.split_once('.').unwrap_or((path.as_str(), ""));
        if MOD_GROUPS.contains(&group) {
            match mod_groups.iter_mut().find(|(name, _)| *name == group) {
                Some((_, reasons)) => reasons.push(reason),
                None => mod_groups.push((group, vec![reason])),
            }
            continue;
        }
        let label = format!(
            "[{}] {}",
            lookup(&GROUP_NAMES, group).unwrap_or(group),
            lookup(&FIELD_NAMES, field).unwrap_or(field)
        );
        lines.push((label, value.stringify(), *reason));
    }
    for (group, reasons) in mod_groups {
        let count = reasons.len();
        let label = format!(
            "[{}] {count} setting{}",
            lookup(&GROUP_NAMES, group).unwrap_or(group),
            if count > 1 { "s" } else { "" }
        );
        lines.push((label, String::new(), reasons[0]));
    }
    lines
}

pub fn comparable_text(value: Option<&Json>) -> String {
    match value {
        None => "undefined".into(),
        Some(Json::Str(text)) if !js_trim(text).is_empty() => {
            let n = js_string_to_number(text);
            if n.is_finite() {
                js_number(n)
            } else {
                text.clone()
            }
        }
        Some(value) => value.to_js_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparable_text_as_number() {
        for (text, expected) in [
            ("0x10", "16"),
            (" 0b11 ", "3"),
            ("\u{feff}5", "5"),
            ("\u{85}5", "\u{85}5"),
            ("1e400", "1e400"),
            ("", ""),
            (" ", " "),
            ("-0", "0"),
            ("1.50", "1.5"),
            ("abc", "abc"),
        ] {
            assert_eq!(
                comparable_text(Some(&Json::str(text))),
                expected,
                "{text:?}"
            );
        }
    }
}
