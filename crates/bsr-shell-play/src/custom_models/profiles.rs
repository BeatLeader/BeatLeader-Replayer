use bsr_shell_core::json::{obj_get, Json, Object};
use bsr_shell_core::settings::trails::{
    CUSTOM_TRAIL_CLAMP, CUSTOM_TRAIL_COLOR, CUSTOM_TRAIL_FLIP, GAME_TRAIL_LENGTH, SABER_LENGTH,
    SABER_ROTATION, TRAIL_WIDTH,
};

use super::selection::Part;
use super::ModelKind;

pub const PROFILES_KEY: &str = "customProfiles";
pub const PROFILE_KEY: &str = "customProfile";
pub const MAX_NAME: usize = 40;

const TWEAK_KEYS: [&str; 7] = [
    CUSTOM_TRAIL_COLOR,
    CUSTOM_TRAIL_FLIP,
    CUSTOM_TRAIL_CLAMP,
    SABER_LENGTH,
    SABER_ROTATION,
    GAME_TRAIL_LENGTH,
    TRAIL_WIDTH,
];

pub fn profile_keys() -> Vec<&'static str> {
    Part::ALL
        .iter()
        .map(|part| part.key())
        .chain(TWEAK_KEYS)
        .chain(ModelKind::ALL.iter().map(|kind| kind.enabled_key()))
        .collect()
}

fn entries(profiles: Option<&Json>) -> &[(String, Json)] {
    profiles.and_then(Json::as_object).unwrap_or(&[])
}

pub fn profile_names(profiles: Option<&Json>) -> Vec<String> {
    entries(profiles)
        .iter()
        .filter(|(_, values)| values.as_object().is_some())
        .map(|(name, _)| name.clone())
        .collect()
}

pub fn snapshot(get: &dyn Fn(&str) -> Option<Json>) -> Json {
    Json::Obj(
        profile_keys()
            .into_iter()
            .filter_map(|key| Some((key.to_owned(), get(key)?)))
            .collect(),
    )
}

pub fn check_name(
    profiles: Option<&Json>,
    name: &str,
    renaming: Option<&str>,
) -> Result<String, &'static str> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Type a name.");
    }
    if name.chars().count() > MAX_NAME {
        return Err("Use at most 40 characters.");
    }
    let taken = entries(profiles)
        .iter()
        .any(|(other, _)| other == name && Some(other.as_str()) != renaming);
    if taken {
        return Err("A profile has that name.");
    }
    Ok(name.to_owned())
}

pub fn save(profiles: Option<&Json>, name: &str, get: &dyn Fn(&str) -> Option<Json>) -> Json {
    let mut out: Object = entries(profiles).to_vec();
    let values = snapshot(get);
    match out.iter_mut().find(|(other, _)| other == name) {
        Some((_, old)) => *old = values,
        None => out.push((name.to_owned(), values)),
    }
    Json::Obj(out)
}

pub fn rename(profiles: Option<&Json>, from: &str, to: &str) -> Json {
    Json::Obj(
        entries(profiles)
            .iter()
            .map(|(name, values)| {
                let name = if name == from { to } else { name };
                (name.to_owned(), values.clone())
            })
            .collect(),
    )
}

pub fn remove(profiles: Option<&Json>, name: &str) -> Json {
    Json::Obj(
        entries(profiles)
            .iter()
            .filter(|(other, _)| other != name)
            .cloned()
            .collect(),
    )
}

pub fn apply(
    profiles: Option<&Json>,
    name: &str,
    default_of: &dyn Fn(&str) -> Option<Json>,
) -> Option<Vec<(String, Json)>> {
    let values = obj_get(entries(profiles), name)?.as_object()?;
    let mut out: Vec<(String, Json)> = profile_keys()
        .into_iter()
        .filter_map(|key| {
            let value = obj_get(values, key).cloned().or_else(|| default_of(key))?;
            Some((key.to_owned(), value))
        })
        .collect();
    out.push((PROFILE_KEY.to_owned(), Json::str(name)));
    Some(out)
}

pub fn changed(
    profiles: Option<&Json>,
    name: &str,
    get: &dyn Fn(&str) -> Option<Json>,
    default_of: &dyn Fn(&str) -> Option<Json>,
) -> bool {
    let Some(values) = obj_get(entries(profiles), name).and_then(Json::as_object) else {
        return false;
    };
    profile_keys().into_iter().any(|key| {
        let kept = obj_get(values, key).cloned().or_else(|| default_of(key));
        let now = get(key);
        match (kept, now) {
            (Some(kept), Some(now)) => !same(&kept, &now),
            _ => false,
        }
    })
}

fn same(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Num(n), Json::Str(text)) | (Json::Str(text), Json::Num(n)) => {
            text.trim().parse::<f64>().is_ok_and(|value| value == *n)
        }
        _ => a == b,
    }
}

pub fn options(profiles: Option<&Json>, current: &str, changed: bool) -> Vec<(String, String)> {
    let mut out = vec![(String::new(), "None".to_owned())];
    for name in profile_names(profiles) {
        let label = if name == current && changed {
            format!("{name} (changed)")
        } else {
            name.clone()
        };
        out.push((name, label));
    }
    out
}
