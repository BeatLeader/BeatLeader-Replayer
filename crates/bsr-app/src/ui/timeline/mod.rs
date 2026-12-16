use egui::Color32;
use serde::Deserialize;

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

/// A bookmark as the player's `map_bookmarks` writes it (null for a number that isn't finite).
#[derive(Deserialize)]
struct BookmarkJson {
    time: Option<f64>,
    beat: Option<f64>,
    name: Option<String>,
    color: Option<Vec<Option<f64>>>,
}

pub fn bookmarks_from_json(text: &str) -> Vec<Bookmark> {
    let marks: Vec<BookmarkJson> = serde_json::from_str(text).unwrap_or_default();
    marks
        .into_iter()
        .map(|b| {
            let c: Vec<f64> = b
                .color
                .map(|c| c.into_iter().map(|x| x.unwrap_or(0.0)).collect())
                .unwrap_or_else(|| vec![0.62, 0.62, 0.66, 1.0]);
            let to = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            let lum = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
            Bookmark {
                time: b.time.unwrap_or(0.0),
                beat: b.beat.unwrap_or(0.0),
                name: b.name.unwrap_or_default(),
                color: Color32::from_rgb(to(c[0]), to(c[1]), to(c[2])),
                dark: lum > 0.55,
            }
        })
        .collect()
}
