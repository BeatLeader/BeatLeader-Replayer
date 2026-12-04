use std::time::{Duration, Instant};

use serde_json::json;

use super::App;
use crate::app::setting_keys as keys;
use crate::ui::{Icon, SkipKind};

const SKIP_COOLDOWN: Duration = Duration::from_millis(1000);

#[derive(Default)]
pub(super) struct SkipState {
    intro: Option<f64>,
    outro: Option<f64>,
    last_object: Option<f64>,
    duration: f64,
    cooldown_until: Option<Instant>,
    /// The button shown.
    pub(super) kind: Option<SkipKind>,
}

impl App {
    /// The skip, then a second without checks.
    fn skip_to(&mut self, t: f64) {
        self.event("skipTo", json!({"to": t}));
        self.seek(t);
        self.skip.cooldown_until = Some(Instant::now() + SKIP_COOLDOWN);
    }

    pub fn skip_intro_key(&mut self) {
        if let Some(kind) = self.skip.kind {
            self.notify(
                match kind {
                    SkipKind::Intro => "Skip Intro",
                    SkipKind::Outro => "Skip Outro",
                },
                Some(Icon::ForwardFast),
            );
        }
        self.skip_now();
    }

    pub(super) fn skip_now(&mut self) {
        let to = match self.skip.kind {
            Some(SkipKind::Intro) => self.skip.intro,
            Some(SkipKind::Outro) => self.skip.outro,
            None => None,
        };
        if let Some(t) = to {
            self.skip_to(t);
        }
        self.skip.kind = None;
    }

    /// The skip button while the song plays in the intro (from 0.5 s to 2 s before the first object, when that is past
    /// 5 s) or the outro (from 0.5 s after the last object to 1.5 s before the end, when that leaves 5 s), or the skip
    /// itself with autoSkipIntro / autoSkipOutro.
    pub(super) fn tick_skip(&mut self, t: f64, duration: f64) {
        if duration > 0.0 && duration != self.skip.duration {
            self.skip.duration = duration;
            let span = self.player.object_span();
            if span.len() >= 2 {
                let (first, last) = (span[0] as f64, span[1] as f64);
                self.skip.intro = (first > 5.0).then_some(first - 2.0);
                if duration - last >= 5.0 {
                    self.skip.outro = Some(duration - 1.5);
                    self.skip.last_object = Some(last + 0.5);
                } else {
                    self.skip.outro = None;
                    self.skip.last_object = None;
                }
            }
        }
        if self.skip.cooldown_until.is_some_and(|u| Instant::now() < u) {
            return;
        }
        let playing = self.audio.clock.playing;
        let before = self.skip.kind;
        self.tick_skip_kind(t, playing);
        if self.skip.kind != before {
            let kind = self.skip.kind.map_or("", SkipKind::id);
            self.event(
                "skip",
                json!({"kind": kind, "t": t, "intro": self.skip.intro, "outro": self.skip.outro}),
            );
        }
    }

    fn tick_skip_kind(&mut self, t: f64, playing: bool) {
        match (self.skip.intro, self.skip.last_object, self.skip.outro) {
            (Some(intro), _, _) if playing && t <= intro && t > 0.5 => {
                if self.settings.truthy(keys::AUTO_SKIP_INTRO) {
                    self.skip_to(intro);
                } else {
                    self.skip.kind = Some(SkipKind::Intro);
                }
            }
            (_, Some(last), Some(outro)) if playing && t >= last && t < outro => {
                if self.settings.truthy(keys::AUTO_SKIP_OUTRO) {
                    self.skip_to(outro);
                } else {
                    self.skip.kind = Some(SkipKind::Outro);
                }
            }
            _ => self.skip.kind = None,
        }
    }
}
