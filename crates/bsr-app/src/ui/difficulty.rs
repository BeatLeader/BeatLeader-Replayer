use bsr_shell_core::query;
use egui::Color32;

const DIFFICULTY_COLORS: [(&str, Color32); 5] = [
    ("Easy", Color32::from_rgb(0x3c, 0xb3, 0x71)),
    ("Normal", Color32::from_rgb(0x59, 0xb0, 0xf4)),
    ("Hard", Color32::from_rgb(0xff, 0x63, 0x47)),
    ("Expert", Color32::from_rgb(0xbf, 0x2a, 0x42)),
    ("ExpertPlus", Color32::from_rgb(0x8f, 0x48, 0xdb)),
];

pub fn difficulty_name(d: &str) -> String {
    match query::normalize_difficulty(d) {
        Some("ExpertPlus") => "Expert+".into(),
        Some(n) => n.into(),
        None => d.into(),
    }
}

pub(super) fn difficulty_color(d: &str) -> Color32 {
    let n = query::normalize_difficulty(d).unwrap_or("");
    DIFFICULTY_COLORS
        .iter()
        .find(|(k, _)| *k == n)
        .map_or(Color32::from_gray(0x88), |(_, c)| *c)
}
