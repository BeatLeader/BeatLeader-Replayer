use bsr_shell_core::json::Json;
use bsr_shell_core::number::{js_parse_int, js_to_fixed, js_trim};
use bsr_shell_core::settings::{
    highlight_defaults, Settings, HIGHLIGHT_CATEGORIES, HIGHLIGHT_EFFECTS, RAINBOW,
};

use super::Call;
use crate::js::{if_nan, is_hex_color, text_or_empty};

pub const MAX_GRADIENT_STOPS: usize = 8;
pub const MIN_GRADIENT_STOPS: usize = 2;
const PAINT_FLOATS: usize = 1 + 3 * MAX_GRADIENT_STOPS;

pub const GRADIENT_PRESETS: [(&str, &str, &str); 7] = [
    ("rainbow", "Rainbow", RAINBOW),
    ("fire", "Fire", "#ff2a00,#ff8c00,#ffd000"),
    ("ice", "Ice", "#ffffff,#8fe3ff,#2f7dff"),
    ("gold", "Gold", "#fff2a8,#ffc21a,#c27c00"),
    ("neon", "Neon", "#ff00e1,#00f0ff"),
    ("toxic", "Toxic", "#c8ff00,#00ff6a"),
    ("sunset", "Sunset", "#ff3d7f,#ff9f43,#ffe66d"),
];

const NOTE_KEYS: [&str; 6] = [
    "noteScale",
    "highlightErrors",
    "highlight115s",
    "hlOutlineWidth",
    "hlOutlineGlow",
    "hlGradientSpeed",
];

enum Paint {
    Off,
    Color,
    Gradient,
}

impl Paint {
    fn of_setting(value: Option<&str>) -> Paint {
        match value {
            Some("color") => Paint::Color,
            Some("gradient") => Paint::Gradient,
            _ => Paint::Off,
        }
    }
}

pub fn parse_stops(text: Option<&Json>) -> Vec<String> {
    let stops: Vec<String> = text_or_empty(text)
        .split(',')
        .map(|stop| js_trim(stop).to_lowercase())
        .filter(|stop| is_hex_color(stop))
        .take(MAX_GRADIENT_STOPS)
        .collect();
    if stops.len() >= MIN_GRADIENT_STOPS {
        stops
    } else {
        RAINBOW.split(',').map(str::to_owned).collect()
    }
}

pub fn preset_of(stops: &[String]) -> &'static str {
    let text = stops.join(",");
    GRADIENT_PRESETS
        .iter()
        .find(|(_, _, preset_stops)| *preset_stops == text)
        .map_or("custom", |(id, _, _)| *id)
}

pub fn gradient_name(text: Option<&Json>) -> &'static str {
    let id = preset_of(&parse_stops(text));
    GRADIENT_PRESETS
        .iter()
        .find(|(preset_id, _, _)| *preset_id == id)
        .map_or("Custom", |(_, name, _)| *name)
}

pub fn gradient_css_stops(stops: &[String]) -> Vec<(String, String)> {
    let count = stops.len().max(1);
    stops
        .iter()
        .chain(stops.first())
        .enumerate()
        .map(|(i, stop)| {
            (
                stop.clone(),
                js_to_fixed(i as f64 / count as f64 * 100.0, 1),
            )
        })
        .collect()
}

fn rgb_of_hex(hex: &str) -> [f64; 3] {
    [1, 3, 5].map(|i| js_parse_int(&hex[i..i + 2], 16) / 255.0)
}

pub(super) fn is_note_key(key: &str) -> bool {
    NOTE_KEYS.contains(&key) || highlight_defaults().iter().any(|(k, _)| k == key)
}

fn paint_stops(settings: &Settings, key: &str) -> Vec<String> {
    match Paint::of_setting(settings.get(key).and_then(Json::as_str)) {
        Paint::Color => {
            let color_key = format!("{key}Color");
            let color = settings
                .get(&color_key)
                .map(Json::to_js_string)
                .filter(|color| is_hex_color(color));
            let fallback = highlight_defaults()
                .into_iter()
                .find(|(k, _)| *k == color_key)
                .and_then(|(_, value)| value.as_str().map(str::to_owned))
                .unwrap_or_default();
            vec![color.unwrap_or(fallback)]
        }
        Paint::Gradient => parse_stops(settings.get(&format!("{key}Gradient"))),
        Paint::Off => Vec::new(),
    }
}

pub(super) fn note_style(settings: &Settings) -> Call {
    let mut paints =
        vec![0f32; HIGHLIGHT_CATEGORIES.len() * HIGHLIGHT_EFFECTS.len() * PAINT_FLOATS];
    for (category_index, category) in HIGHLIGHT_CATEGORIES.iter().enumerate() {
        for (effect_index, effect) in HIGHLIGHT_EFFECTS.iter().enumerate() {
            let stops = paint_stops(settings, &format!("hl{effect}{category}"));
            let at = (category_index * HIGHLIGHT_EFFECTS.len() + effect_index) * PAINT_FLOATS;
            paints[at] = stops.len() as f32;
            for (stop_index, hex) in stops.iter().enumerate() {
                for (channel, value) in rgb_of_hex(hex).iter().enumerate() {
                    paints[at + 1 + 3 * stop_index + channel] = *value as f32;
                }
            }
        }
    }
    let scale = settings.num("noteScale");
    Call::SetNoteStyle {
        scale: if scale.is_nan() {
            settings.default_num("noteScale") / 100.0
        } else {
            scale / 100.0
        },
        outline_width: if_nan(settings.num("hlOutlineWidth"), settings.default_num("hlOutlineWidth")),
        gradient_speed: if_nan(settings.num("hlGradientSpeed"), settings.default_num("hlGradientSpeed")),
        outline_glow: settings.truthy("hlOutlineGlow"),
        paints,
    }
}
