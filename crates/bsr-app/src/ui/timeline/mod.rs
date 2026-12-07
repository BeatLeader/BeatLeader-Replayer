use egui::Color32;
use serde_json::Value;

mod graph;
mod track;

pub use bsr_shell_play::timeline::TimelineData;

#[derive(Clone, Debug)]
pub struct Bookmark {
    pub time: f64,
    pub beat: f64,
    pub name: String,
    pub color: Color32,
    pub dark: bool,
}

pub fn bookmarks_from_json(text: &str) -> Vec<Bookmark> {
    let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    v.as_array()
        .map(|l| {
            l.iter()
                .map(|b| {
                    let c: Vec<f64> = b["color"]
                        .as_array()
                        .map(|c| c.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect())
                        .unwrap_or_else(|| vec![0.62, 0.62, 0.66, 1.0]);
                    let to = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                    let lum = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
                    Bookmark {
                        time: b["time"].as_f64().unwrap_or(0.0),
                        beat: b["beat"].as_f64().unwrap_or(0.0),
                        name: b["name"].as_str().unwrap_or("").to_owned(),
                        color: Color32::from_rgb(to(c[0]), to(c[1]), to(c[2])),
                        dark: lum > 0.55,
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}
