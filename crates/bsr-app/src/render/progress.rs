//! The render process's progress lines on its standard output: one JSON object each, `{"event": "render", "phase":
//! ...}`, its keys in alphabetical order.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "lowercase")]
pub(crate) enum Progress {
    Loading,
    Rendering {
        /// Seconds of the output made, of `total`.
        done: f64,
        total: f64,
        /// Output seconds per second, on the lines after the first.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        speed: Option<f64>,
        /// The first line's: the video's encoder (none for a clip), the frames' size and rate.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hardware: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<[u32; 2]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fps: Option<u32>,
    },
    Done {
        path: String,
    },
    Failed {
        error: String,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Event {
    Render,
}

#[derive(Serialize, Deserialize)]
struct Line<P> {
    event: Event,
    #[serde(flatten)]
    progress: P,
}

impl Progress {
    /// The line without its end.
    pub(super) fn line(&self) -> String {
        let line = Line {
            event: Event::Render,
            progress: self,
        };
        serde_json::to_value(line)
            .expect("a progress line is a JSON object")
            .to_string()
    }

    pub(crate) fn print(&self) {
        println!("{}", self.line());
    }

    /// A line of the render process's standard output, if it is a progress line.
    pub(crate) fn parse(line: &str) -> Option<Progress> {
        serde_json::from_str::<Line<Progress>>(line.trim())
            .ok()
            .map(|line| line.progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rendering(
        (done, total): (f64, f64),
        speed: Option<f64>,
        hardware: Option<bool>,
        size: Option<[u32; 2]>,
        fps: Option<u32>,
    ) -> Progress {
        Progress::Rendering {
            done,
            total,
            speed,
            hardware,
            size,
            fps,
        }
    }

    #[test]
    fn lines_keep_their_bytes() {
        let lines = [
            (Progress::Loading, r#"{"event":"render","phase":"loading"}"#),
            (
                rendering((0.0, 187.5), None, Some(true), Some([1920, 1080]), Some(60)),
                r#"{"done":0.0,"event":"render","fps":60,"hardware":true,"phase":"rendering","size":[1920,1080],"total":187.5}"#,
            ),
            (
                rendering((0.0, 4.04), None, None, Some([480, 270]), Some(25)),
                r#"{"done":0.0,"event":"render","fps":25,"phase":"rendering","size":[480,270],"total":4.04}"#,
            ),
            (
                rendering((12.25, 187.5), Some(2.5), None, None, None),
                r#"{"done":12.25,"event":"render","phase":"rendering","speed":2.5,"total":187.5}"#,
            ),
            (
                Progress::Done {
                    path: r"C:\Videos\a.mp4".into(),
                },
                r#"{"event":"render","path":"C:\\Videos\\a.mp4","phase":"done"}"#,
            ),
            (
                Progress::Failed {
                    error: "the replay ended before it played".into(),
                },
                r#"{"error":"the replay ended before it played","event":"render","phase":"failed"}"#,
            ),
        ];
        for (progress, line) in lines {
            assert_eq!(progress.line(), line);
            assert_eq!(Progress::parse(line), Some(progress));
        }
    }

    #[test]
    fn progress_lines_are_render_events() {
        assert_eq!(
            Progress::parse(r#" {"event":"render","phase":"loading"} "#),
            Some(Progress::Loading)
        );
        assert_eq!(Progress::parse(r#"{"event":"frame"}"#), None);
        assert_eq!(
            Progress::parse(r#"{"event":"frame","phase":"loading"}"#),
            None
        );
        assert_eq!(
            Progress::parse(r#"{"event":"render","phase":"paused"}"#),
            None
        );
        assert_eq!(Progress::parse("not json"), None);
    }
}
