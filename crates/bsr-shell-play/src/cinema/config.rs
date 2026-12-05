use bsr_shell_core::json::{self, Json};
use bsr_shell_core::number::{js_max, js_min};

pub const CONFIG_NAMES: [&str; 2] = ["cinema-video.json", "theater-video.json"];

pub(super) fn finite_or(value: Option<&Json>, fallback: f64) -> f64 {
    finite(value).unwrap_or(fallback)
}

pub(super) fn finite(value: Option<&Json>) -> Option<f64> {
    match value {
        Some(Json::Num(n)) if n.is_finite() => Some(*n),
        _ => None,
    }
}

/// JS `Math.min(max, Math.max(min, value))`.
pub(super) fn clamp(value: f64, min: f64, max: f64) -> f64 {
    js_min(max, js_max(min, value))
}

pub(super) fn is_present(value: Option<&Json>) -> bool {
    !matches!(value, None | Some(Json::Null))
}

/// JS typeof 'object' for a non-null value: arrays count.
pub(super) fn is_object(value: Option<&Json>) -> bool {
    matches!(value, Some(Json::Obj(_) | Json::Arr(_)))
}

pub(super) fn is_true(value: Option<&Json>) -> bool {
    value == Some(&Json::Bool(true))
}

pub fn parse_config(bytes: &[u8]) -> Result<Option<Json>, String> {
    let text = String::from_utf8_lossy(bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let config = json::parse(text)?;
    Ok(matches!(config, Json::Obj(_) | Json::Arr(_)).then_some(config))
}

pub(super) fn video_time(config: &Json, time: f64, user_ms: f64, duration: f64) -> f64 {
    let mut video_time = time * finite_or(config.get("playbackSpeed"), 1.0)
        + (finite_or(config.get("offset"), 0.0) + user_ms) / 1000.0;
    if is_true(config.get("loop")) && duration > 0.0 {
        video_time = ((video_time % duration) + duration) % duration;
    }
    video_time
}

pub fn duration_of(config: &Json, source: f64, broken: bool) -> f64 {
    let duration = if broken { 0.0 } else { source };
    if duration > 0.0 {
        duration
    } else {
        finite_or(config.get("duration"), 0.0)
    }
}

pub(super) fn end_of(config: &Json, duration: f64) -> f64 {
    if is_present(config.get("endVideoAt")) {
        finite_or(config.get("endVideoAt"), f64::INFINITY)
    } else if is_true(config.get("loop")) {
        f64::INFINITY
    } else if duration > 0.0 {
        duration
    } else {
        f64::INFINITY
    }
}

pub fn user_offset(offsets: &Json, hash: Option<&str>) -> f64 {
    hash.map_or(0.0, |hash| {
        finite_or(offsets.get(&hash.to_uppercase()), 0.0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_as_javascript() {
        assert!(clamp(f64::NAN, 0.0, 1.0).is_nan());
        assert_eq!(clamp(5.0, 0.0, 1.0), 1.0);
        assert_eq!(clamp(-0.0, 0.0, 1.0).to_bits(), 0);
        assert_eq!(clamp(0.25, 0.0, 1.0), 0.25);
    }
}
