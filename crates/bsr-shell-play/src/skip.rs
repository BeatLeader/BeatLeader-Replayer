//! Skip intro / outro: the button while the song plays in the intro (from 0.5 s to 2 s before the first object, when
//! that is past 5 s) or the outro (from 0.5 s after the last object to 1.5 s before the end, when that leaves 5 s), or
//! the skip itself with autoSkipIntro / autoSkipOutro; a second without checks after a skip.

use crate::hotkeys::Notice;

const COOLDOWN_MS: f64 = 1000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkipKind {
    Intro,
    Outro,
}

impl SkipKind {
    pub const fn name(self) -> &'static str {
        match self {
            SkipKind::Intro => "intro",
            SkipKind::Outro => "outro",
        }
    }

    /// The I key's notice.
    pub const fn notice(self) -> Notice {
        Notice {
            text: match self {
                SkipKind::Intro => "Skip Intro",
                SkipKind::Outro => "Skip Outro",
            },
            icon: "forward-fast",
        }
    }
}

/// JS truthiness of an optional time.
fn truthy(time: Option<f64>) -> Option<f64> {
    time.filter(|time| *time != 0.0 && !time.is_nan())
}

/// The frame's facts the skip reads.
#[derive(Clone, Copy, Debug)]
pub struct SkipFrame {
    pub time: f64,
    pub playing: bool,
    pub auto_intro: bool,
    pub auto_outro: bool,
    /// The clock's milliseconds (the cooldown's).
    pub now_ms: f64,
}

#[derive(Clone, Debug, Default)]
pub struct IntroSkip {
    intro: Option<f64>,
    outro: Option<f64>,
    last_object: Option<f64>,
    duration: f64,
    cooldown_until: f64,
    /// The button shown.
    pub kind: Option<SkipKind>,
}

impl IntroSkip {
    /// A new load: nothing known (the cooldown runs on).
    pub fn reset(&mut self) {
        self.intro = None;
        self.outro = None;
        self.last_object = None;
        self.duration = 0.0;
        self.kind = None;
    }

    pub fn intro(&self) -> Option<f64> {
        self.intro
    }

    pub fn outro(&self) -> Option<f64> {
        self.outro
    }

    fn seek(&mut self, time: f64, now_ms: f64) -> f64 {
        self.cooldown_until = now_ms + COOLDOWN_MS;
        time
    }

    /// The button's (or the I key's) skip: where to seek, if anywhere.
    pub fn skip(&mut self, now_ms: f64) -> Option<f64> {
        let to = match self.kind {
            Some(SkipKind::Intro) => self.intro,
            Some(SkipKind::Outro) => self.outro,
            None => None,
        };
        self.kind = None;
        to.map(|time| self.seek(time, now_ms))
    }

    /// Whether the frame's song length is new: then [`IntroSkip::read_map`] before [`IntroSkip::tick`].
    pub fn wants_map(&self, duration: f64) -> bool {
        duration > 0.0 && duration != self.duration
    }

    /// `span`: [first object, last object] (notes, and walls other than the one-wide outer ones); fewer than two values
    /// keep what was known.
    pub fn read_map(&mut self, duration: f64, span: &[f32]) {
        self.duration = duration;
        let [first, last, ..] = *span else { return };
        let (first, last) = (f64::from(first), f64::from(last));
        self.intro = (first > 5.0).then_some(first - 2.0);
        if duration - last >= 5.0 {
            self.outro = Some(duration - 1.5);
            self.last_object = Some(last + 0.5);
        } else {
            self.outro = None;
            self.last_object = None;
        }
    }

    /// A frame: the auto skip's seek, if any; `kind` is the button now.
    pub fn tick(&mut self, frame: SkipFrame) -> Option<f64> {
        if self.cooldown_until != 0.0 && frame.now_ms < self.cooldown_until {
            return None;
        }
        let time = frame.time;
        match (truthy(self.intro), truthy(self.last_object), self.outro) {
            (Some(intro), _, _) if frame.playing && time <= intro && time > 0.5 => {
                if frame.auto_intro {
                    return Some(self.seek(intro, frame.now_ms));
                }
                self.kind = Some(SkipKind::Intro);
            }
            (_, Some(last), Some(outro)) if frame.playing && time >= last && time < outro => {
                if frame.auto_outro {
                    return Some(self.seek(outro, frame.now_ms));
                }
                self.kind = Some(SkipKind::Outro);
            }
            _ => self.kind = None,
        }
        None
    }
}
