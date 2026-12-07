use bsr_shell_play::skip::SkipFrame;
use serde_json::json;

use super::App;
use crate::app::setting_keys as keys;

impl App {
    fn skip_to(&mut self, t: f64) {
        self.event("skipTo", json!({"to": t}));
        self.seek(t);
    }

    pub fn skip_intro_key(&mut self) {
        if let Some(kind) = self.skip.kind {
            let notice = kind.notice();
            self.notify(notice.text, notice.icon.parse().ok());
        }
        self.skip_now();
    }

    pub(super) fn skip_now(&mut self) {
        let now = self.ms();
        if let Some(t) = self.skip.skip(now) {
            self.skip_to(t);
        }
    }

    /// bsr-shell-play's skip: the button, or the auto skip with autoSkipIntro / autoSkipOutro.
    pub(super) fn tick_skip(&mut self, t: f64, duration: f64) {
        if self.skip.wants_map(duration) {
            let span = self.player.object_span();
            self.skip.read_map(duration, &span);
        }
        let before = self.skip.kind;
        let frame = SkipFrame {
            time: t,
            playing: self.audio.clock.playing,
            auto_intro: self.settings.truthy(keys::AUTO_SKIP_INTRO),
            auto_outro: self.settings.truthy(keys::AUTO_SKIP_OUTRO),
            now_ms: self.ms(),
        };
        if let Some(to) = self.skip.tick(frame) {
            self.skip_to(to);
        }
        if self.skip.kind != before {
            let kind = self.skip.kind.map_or("", |k| k.name());
            self.event(
                "skip",
                json!({"kind": kind, "t": t, "intro": self.skip.intro(), "outro": self.skip.outro()}),
            );
        }
    }
}
