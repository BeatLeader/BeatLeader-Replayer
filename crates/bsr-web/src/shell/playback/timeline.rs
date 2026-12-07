use bsr_shell_core::json::Json;
use bsr_shell_play::timeline::{self, NextNote, TimelineData};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn format_seconds(time: f64, precise: bool) -> String {
    timeline::format_seconds(time, precise)
}

#[wasm_bindgen]
pub fn format_duration(duration: f64) -> String {
    timeline::duration_text(duration)
}

#[wasm_bindgen(getter_with_clone)]
pub struct BufferedPart {
    pub fraction: f64,
    pub title: String,
}

#[wasm_bindgen]
pub fn timeline_buffered(frames: f64, song: f64, duration: f64) -> Option<BufferedPart> {
    let reach = |s: f64| (s != f64::INFINITY).then_some(s);
    timeline::buffered(reach(frames), reach(song), duration)
        .map(|(fraction, title)| BufferedPart { fraction, title })
}

#[wasm_bindgen]
pub fn bookmark_title(name: &str, beat: f64, time: f64) -> String {
    timeline::bookmark_title(name, beat, time)
}

#[wasm_bindgen]
pub fn wheel_seek_time(t: f64, delta_y: f64, delta_x: f64, shift: bool, speed: f64) -> f64 {
    timeline::wheel_seek_time(t, delta_y, delta_x, shift, speed)
}

#[wasm_bindgen]
pub struct TimelineGraphData(pub(super) TimelineData);

#[wasm_bindgen]
impl TimelineGraphData {
    pub fn parse(json: &str) -> Option<TimelineGraphData> {
        TimelineData::parse(json).map(TimelineGraphData)
    }

    /// [time, accuracy %] per note.
    pub fn notes(&self) -> Vec<f64> {
        self.0.notes.iter().flatten().copied().collect()
    }

    pub fn range(&self) -> Vec<f64> {
        self.0.range.to_vec()
    }

    pub fn grid_values(&self) -> Vec<f64> {
        timeline::grid_lines(self.0.range)
            .into_iter()
            .map(|(v, _)| v)
            .collect()
    }

    pub fn grid_labels(&self) -> Vec<String> {
        timeline::grid_lines(self.0.range)
            .into_iter()
            .map(|(_, label)| label)
            .collect()
    }

    pub fn markers(&self, duration: f64) -> String {
        let markers = self
            .0
            .markers
            .iter()
            .map(|m| {
                Json::Obj(vec![
                    ("type".into(), Json::str(m.kind.name())),
                    ("setting".into(), Json::Str(m.kind.setting())),
                    ("time".into(), Json::Num(m.time)),
                    ("accuracy".into(), Json::Num(m.accuracy)),
                    ("frac".into(), Json::Num(m.fraction(duration))),
                    ("text".into(), Json::Str(m.text())),
                ])
            })
            .collect();
        Json::Arr(markers).stringify()
    }

    pub fn next_note(&self, t: f64) -> Option<u32> {
        self.0.next_note(t).map(|i| i as u32)
    }
}

#[wasm_bindgen(getter_with_clone)]
pub struct HoverTexts {
    pub time: String,
    pub beat: Option<String>,
    pub note_beat: Option<String>,
    pub note_accuracy: Option<String>,
}

#[wasm_bindgen]
pub fn timeline_hover(
    seconds: f64,
    beats: bool,
    cursor_beat: Option<f64>,
    note_accuracy: Option<f64>,
    note_beat: Option<f64>,
) -> HoverTexts {
    let note = note_accuracy.map(|accuracy| NextNote {
        accuracy,
        beat: note_beat,
    });
    let label = timeline::hover_label(seconds, beats, cursor_beat, note);
    HoverTexts {
        time: label.time,
        beat: label.beat,
        note_beat: label.note_beat,
        note_accuracy: label.note_accuracy,
    }
}
