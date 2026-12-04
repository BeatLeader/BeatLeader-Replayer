use std::sync::Arc;

use egui::Color32;
use serde_json::Value;

mod graph;
mod track;

pub const MARKER_TYPES: [&str; 8] = [
    MarkerKind::Pause.name(),
    MarkerKind::Fail.name(),
    MarkerKind::Start.name(),
    MarkerKind::MaxStreak.name(),
    MarkerKind::Miss.name(),
    MarkerKind::BadCut.name(),
    MarkerKind::Wall.name(),
    MarkerKind::Bomb.name(),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::ui) enum MarkerKind {
    Pause,
    Fail,
    Start,
    MaxStreak,
    Miss,
    BadCut,
    Wall,
    Bomb,
}

impl MarkerKind {
    const ALL: [MarkerKind; 8] = [
        MarkerKind::Pause,
        MarkerKind::Fail,
        MarkerKind::Start,
        MarkerKind::MaxStreak,
        MarkerKind::Miss,
        MarkerKind::BadCut,
        MarkerKind::Wall,
        MarkerKind::Bomb,
    ];

    const fn name(self) -> &'static str {
        match self {
            MarkerKind::Pause => "pause",
            MarkerKind::Fail => "fail",
            MarkerKind::Start => "start",
            MarkerKind::MaxStreak => "maxStreak",
            MarkerKind::Miss => "miss",
            MarkerKind::BadCut => "badCut",
            MarkerKind::Wall => "wall",
            MarkerKind::Bomb => "bomb",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Marker {
    pub kind: usize,
    pub time: f64,
    pub accuracy: f64,
    pub count: f64,
    pub duration: f64,
}

#[derive(Clone, Debug, Default)]
pub struct TimelineData {
    /// [time, accuracy %].
    pub notes: Vec<[f64; 2]>,
    pub markers: Vec<Marker>,
    pub range: [f64; 2],
}

impl TimelineData {
    pub fn from_json(text: &str) -> Option<Arc<TimelineData>> {
        let v: Value = serde_json::from_str(text).ok()?;
        let notes: Vec<[f64; 2]> = v["accuracy"]
            .as_array()?
            .iter()
            .filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()? * 100.0]))
            .collect();
        let (mut min, mut max) = (100.0f64, 0.0f64);
        for n in &notes {
            min = min.min(n[1]);
            max = max.max(n[1]);
        }
        if notes.is_empty() {
            (min, max) = (0.0, 100.0);
        }
        let pad = 0.15f64.max((max - min) * 0.08);
        let mut range = [(min - pad).max(0.0), (max + pad).min(100.0)];
        if range[1] - range[0] < 0.5 {
            range = [(range[1] - 0.5).max(0.0), range[1]];
        }
        let markers = v["markers"]
            .as_array()
            .map(|m| {
                m.iter()
                    .filter_map(|m| {
                        let kind = MarkerKind::ALL
                            .iter()
                            .position(|k| m["type"].as_str() == Some(k.name()))?;
                        let num = |k: &str| {
                            m[k].as_f64()
                                .or_else(|| m[k].as_str().and_then(|s| s.parse().ok()))
                                .unwrap_or(0.0)
                        };
                        Some(Marker {
                            kind,
                            time: num("time"),
                            accuracy: num("accuracy"),
                            count: num("count"),
                            duration: num("duration"),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(Arc::new(TimelineData {
            notes,
            markers,
            range,
        }))
    }
}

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
