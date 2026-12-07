//! The request queue's settings (PROTOCOL 2.6) as the drawer's rows.

use bsr_shell_core::json::Json;
use bsr_shell_core::number::{js_number, js_string_to_number};

use crate::chat::texts::length_text;
use crate::js::{present, truthy};

/// The request settings' longest song: s (0 any) and label.
pub const MAX_DURATIONS: [(f64, &str); 6] = [
    (0.0, "Any"),
    (180.0, "3:00"),
    (240.0, "4:00"),
    (300.0, "5:00"),
    (420.0, "7:00"),
    (600.0, "10:00"),
];

/// A row of the request queue's settings, in the drawer's order.
#[derive(Clone, Debug, PartialEq)]
pub enum RequestRow {
    Toggle {
        label: &'static str,
        key: &'static str,
        on: bool,
    },
    Number {
        label: &'static str,
        key: &'static str,
        min: f64,
        max: f64,
        unit: &'static str,
        value: String,
    },
    /// The longest song: its options (value, label), one more for a length set elsewhere, and the one set.
    Length {
        options: Vec<(String, String)>,
        value: String,
    },
    StandardOnly {
        on: bool,
    },
    /// Who may request: one of the first three roles.
    MinRole {
        value: String,
    },
}

/// The settings (info.requests) as rows: only the switch while requests are off.
pub fn request_rows(settings: &Json) -> Vec<RequestRow> {
    let on = |key: &str| truthy(settings.get(key));
    let mut rows = vec![RequestRow::Toggle {
        label: "Requests on (!bsr)",
        key: "enabled",
        on: on("enabled"),
    }];
    if !on("enabled") {
        return rows;
    }
    let number = |label, key: &'static str, min, max, unit| RequestRow::Number {
        label,
        key,
        min,
        max,
        unit,
        value: present(Some(settings), key).map_or_else(|| "0".into(), Json::to_js_string),
    };
    rows.extend([
        RequestRow::Toggle {
            label: "Queue open",
            key: "open",
            on: on("open"),
        },
        RequestRow::Toggle {
            label: "The bot answers in chat",
            key: "announce",
            on: on("announce"),
        },
        number("Queue size", "maxQueue", 1.0, 100.0, ""),
        number("Per viewer", "maxPerUser", 1.0, 20.0, ""),
        number("Per VIP", "maxPerVip", 1.0, 20.0, ""),
        number("Cooldown", "cooldown", 0.0, 3600.0, "s"),
    ]);
    let mut options: Vec<(String, String)> = MAX_DURATIONS
        .iter()
        .map(|(seconds, label)| (js_number(*seconds), (*label).to_owned()))
        .collect();
    let longest = settings.get("maxDuration");
    let listed = longest
        .and_then(Json::as_f64)
        .filter(|longest| MAX_DURATIONS.iter().any(|(seconds, _)| seconds == longest));
    let mut value = listed.map_or_else(|| "0".into(), js_number);
    if let Some(longest) = longest.filter(|longest| longest.truthy() && listed.is_none()) {
        value = longest.to_js_string();
        options.push((value.clone(), length_text(longest)));
    }
    rows.push(RequestRow::Length { options, value });
    rows.push(number(
        "No repeats for",
        "noRepeatMinutes",
        0.0,
        1440.0,
        "min",
    ));
    let modes = settings
        .get("modes")
        .and_then(Json::as_array)
        .unwrap_or(&[]);
    rows.push(RequestRow::StandardOnly {
        on: matches!(modes, [Json::Str(mode)] if mode == "Standard"),
    });
    rows.push(RequestRow::MinRole {
        value: present(Some(settings), "minRole")
            .map_or_else(|| "viewer".into(), Json::to_js_string),
    });
    rows
}

/// A number typed into a setting: the value to set, None when outside its range (the input shows the setting again).
pub fn request_number(input: &str, min: f64, max: f64) -> Option<f64> {
    let value = js_string_to_number(input).floor();
    (value >= min && value <= max).then_some(value)
}
