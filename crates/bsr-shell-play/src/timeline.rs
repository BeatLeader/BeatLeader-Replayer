//! The timeline's texts and numbers: the times, the accuracy graph's range and grid lines, the markers' settings and
//! texts, the hover label, the wheel's seek.

use std::fmt;
use std::str::FromStr;

use bsr_shell_core::json::{self, Json};
use bsr_shell_core::number::{
    js_max, js_min, js_number, js_parse_float, js_parse_int, js_to_fixed,
};

pub use bsr_shell_core::number::format_seconds;

/// The bar's song length: '-:--' while unknown.
pub fn duration_text(duration: f64) -> String {
    if duration > 0.0 {
        format_seconds(duration, false)
    } else {
        "-:--".into()
    }
}

/// The timeline's buffered part while files stream: the fraction of the song both the replay frames received and the
/// decoded song reach (None: all of what streams is in), and its title.
pub fn buffered(frames: Option<f64>, song: Option<f64>, duration: f64) -> Option<(f64, String)> {
    if (frames.is_none() && song.is_none()) || duration.is_nan() || duration <= 0.0 {
        return None;
    }
    let mut parts = Vec::new();
    if let Some(frames) = frames {
        parts.push(format!(
            "replay frames to {}",
            format_seconds(frames, false)
        ));
    }
    if let Some(song) = song {
        parts.push(format!("song decoded to {}", format_seconds(song, false)));
    }
    let reach = js_min(
        js_min(
            frames.unwrap_or(f64::INFINITY),
            song.unwrap_or(f64::INFINITY),
        ),
        duration,
    );
    Some((reach / duration, format!("Loaded: {}", parts.join(" · "))))
}

/// A map view bookmark's title: "Drop · beat 32.5 · 0:15.250".
pub fn bookmark_title(name: &str, beat: f64, time: f64) -> String {
    format!(
        "{} · beat {} · {}",
        if name.is_empty() { "Bookmark" } else { name },
        js_number(js_parse_float(&js_to_fixed(beat, 3))),
        format_seconds(time, true)
    )
}

/// Where the wheel over the timeline or the scene seeks to; Shift + wheel comes as a horizontal scroll in some browsers
/// (Chrome on Windows).
pub fn wheel_seek_time(time: f64, delta_y: f64, delta_x: f64, shift: bool, speed: f64) -> f64 {
    let delta = if delta_y != 0.0 && !delta_y.is_nan() {
        delta_y
    } else if shift {
        delta_x
    } else {
        0.0
    };
    time - (delta / if shift { 4000.0 } else { 356.0 }) * js_max(speed, 0.01)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkerKind {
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
    pub const ALL: [MarkerKind; 8] = [
        MarkerKind::Pause,
        MarkerKind::Fail,
        MarkerKind::Start,
        MarkerKind::MaxStreak,
        MarkerKind::Miss,
        MarkerKind::BadCut,
        MarkerKind::Wall,
        MarkerKind::Bomb,
    ];

    pub const fn name(self) -> &'static str {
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

    /// The setting that shows it; "Start and fail" is one setting.
    pub fn setting(self) -> String {
        match self {
            MarkerKind::Start => "failMarkers".into(),
            kind => format!("{}Markers", kind.name()),
        }
    }
}

impl fmt::Display for MarkerKind {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[derive(Debug)]
pub struct UnknownMarker;

impl FromStr for MarkerKind {
    type Err = UnknownMarker;

    fn from_str(name: &str) -> Result<MarkerKind, UnknownMarker> {
        MarkerKind::ALL
            .into_iter()
            .find(|kind| kind.name() == name)
            .ok_or(UnknownMarker)
    }
}

/// A marker of Player.timeline(): `duration` for a pause or a wall, `count` for the max streak; None when null or
/// missing.
#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    pub kind: MarkerKind,
    pub time: f64,
    pub accuracy: f64,
    pub duration: Option<f64>,
    pub count: Option<f64>,
}

impl Marker {
    pub fn text(&self) -> String {
        let at = format_seconds(self.time, false);
        match self.kind {
            MarkerKind::Pause => {
                // parseInt(String(duration))
                let whole = self
                    .duration
                    .map_or(f64::NAN, |d| js_parse_int(&js_number(d), 10));
                format!("Pause at {at} for {}", format_seconds(whole, false))
            }
            MarkerKind::Fail => format!("Failed at {at}"),
            MarkerKind::Start => format!("Started at {at}"),
            MarkerKind::MaxStreak => format!(
                "{} streak of 115s at {at}",
                self.count.map_or_else(|| "undefined".into(), js_number)
            ),
            MarkerKind::Miss => format!("Miss at {at}"),
            MarkerKind::BadCut => format!("Bad cut at {at}"),
            MarkerKind::Wall => format!("Wall hit at {at}"),
            MarkerKind::Bomb => format!("Bomb hit at {at}"),
        }
    }

    /// Its place along a song of `duration` s, 0..1.
    pub fn fraction(&self, duration: f64) -> f64 {
        if duration > 0.0 {
            self.time / duration
        } else {
            0.0
        }
    }
}

/// The accuracy graph: [time, accuracy %] per note, the markers of the known kinds, the accuracy span shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TimelineData {
    pub notes: Vec<[f64; 2]>,
    pub markers: Vec<Marker>,
    pub range: [f64; 2],
}

fn number(value: Option<&Json>) -> f64 {
    value.and_then(Json::as_f64).unwrap_or(f64::NAN)
}

impl TimelineData {
    /// Player.timeline()'s JSON; None without its accuracy list (no session yet).
    pub fn parse(text: &str) -> Option<TimelineData> {
        let value = json::parse(text).ok()?;
        let accuracy = value.get("accuracy").filter(|a| a.truthy())?;
        let notes: Vec<[f64; 2]> = accuracy
            .as_array()
            .unwrap_or_default()
            .iter()
            .map(|note| {
                let pair = note.as_array().unwrap_or_default();
                [number(pair.first()), number(pair.get(1)) * 100.0]
            })
            .collect();
        let markers = value
            .get("markers")
            .and_then(Json::as_array)
            .unwrap_or_default()
            .iter()
            .filter_map(|marker| {
                let kind = marker.get("type")?.as_str()?.parse().ok()?;
                Some(Marker {
                    kind,
                    time: number(marker.get("time")),
                    accuracy: number(marker.get("accuracy")),
                    duration: marker.get("duration").and_then(Json::as_f64),
                    count: marker.get("count").and_then(Json::as_f64),
                })
            })
            .collect();
        let range = accuracy_range(&notes);
        Some(TimelineData {
            notes,
            markers,
            range,
        })
    }

    /// The first note after `time` (the hover label's next note).
    pub fn next_note(&self, time: f64) -> Option<usize> {
        let (mut lo, mut hi) = (0, self.notes.len());
        while lo < hi {
            let mid = (lo + hi) >> 1;
            if self.notes[mid][0] > time {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        (lo < self.notes.len()).then_some(lo)
    }
}

/// The curve's accuracy span with a little air above and below, at least half a percent.
fn accuracy_range(notes: &[[f64; 2]]) -> [f64; 2] {
    let (mut min, mut max) = (100.0, 0.0);
    for note in notes {
        min = js_min(min, note[1]);
        max = js_max(max, note[1]);
    }
    if notes.is_empty() {
        (min, max) = (0.0, 100.0);
    }
    let pad = js_max(0.15, (max - min) * 0.08);
    let mut range = [js_max(0.0, min - pad), js_min(100.0, max + pad)];
    if range[1] - range[0] < 0.5 {
        range = [js_max(0.0, range[1] - 0.5), range[1]];
    }
    range
}

/// About three lines over an accuracy span (percent).
pub fn grid_step(span: f64) -> f64 {
    [0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 25.0]
        .into_iter()
        .find(|step| span / step <= 4.0)
        .unwrap_or(50.0)
}

/// The graph's grid lines: (accuracy %, label).
pub fn grid_lines(range: [f64; 2]) -> Vec<(f64, String)> {
    let [lo, hi] = range;
    let step = grid_step(hi - lo);
    let mut lines = Vec::new();
    let mut accuracy = (lo / step).ceil() * step;
    while accuracy <= hi + 1e-6 {
        let digits = if step < 1.0 { 1 } else { 0 };
        lines.push((accuracy, format!("{}%", js_to_fixed(accuracy, digits))));
        accuracy += step;
    }
    lines
}

/// The next note's accuracy and, with beats shown, its beat.
#[derive(Clone, Copy, Debug)]
pub struct NextNote {
    pub accuracy: f64,
    pub beat: Option<f64>,
}

/// The texts of the timeline's hover label.
#[derive(Clone, Debug, PartialEq)]
pub struct HoverLabel {
    pub time: String,
    /// The map view's spectrogram: the beat under the cursor.
    pub beat: Option<String>,
    pub note_beat: Option<String>,
    pub note_accuracy: Option<String>,
}

/// `beats`: the time with milliseconds; `cursor_beat`: the spectrogram's beat under the cursor.
pub fn hover_label(
    seconds: f64,
    beats: bool,
    cursor_beat: Option<f64>,
    note: Option<NextNote>,
) -> HoverLabel {
    HoverLabel {
        time: format_seconds(seconds, beats),
        beat: cursor_beat.map(|beat| js_to_fixed(beat, 2)),
        note_beat: note.and_then(|n| n.beat).map(|beat| js_to_fixed(beat, 3)),
        note_accuracy: note.map(|n| js_to_fixed(n.accuracy, 2)),
    }
}
