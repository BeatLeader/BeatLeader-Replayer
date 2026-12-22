use std::sync::Arc;
use std::time::Instant;

use bsr_shell_core::json::Json;
use bsr_shell_play::ending::{self, Countdown, RandomScore};
use serde_json::json;

use super::{image_host_allowed, App};
use crate::app::setting_keys as keys;
use crate::load::Source;
use crate::net::{Cache, Reply};
use crate::ui::RandomAction;

const RETRY_AFTER_SECONDS: u64 = 10;

fn random_url(fallback: bool, setting: Option<&str>) -> String {
    let source = if fallback {
        ending::EVERYONE
    } else {
        ending::random_source(setting)
    };
    ending::random_score_url(
        bsr_shell_core::sources::api_url("replayer.beatleader.com"),
        source,
    )
}

#[derive(Default)]
pub(super) struct Random {
    score: Option<RandomScore>,
    /// The request and whether it is everyone's after the source failed.
    request: Option<(u64, bool)>,
    cover_request: Option<u64>,
    cover: Option<Arc<Vec<u8>>>,
    countdown: Countdown,
    /// The countdown's start and the seconds it ticked.
    countdown_since: Option<(Instant, u32)>,
    /// The box shows.
    shown: bool,
    /// Until the next load.
    canceled: bool,
    failed_at: Option<Instant>,
    /// The start page's Random replay: the fetched score plays at once.
    play_at_once: bool,
}

#[derive(Clone, Debug)]
pub struct RandomView {
    pub player: String,
    pub song: String,
    pub cover: Option<Arc<Vec<u8>>>,
    /// "Next in 9 sec...".
    pub countdown: String,
}

impl App {
    fn stop_countdown(&mut self) {
        self.random.countdown.stop();
        self.random.countdown_since = None;
        self.random.shown = false;
    }

    /// A replay's end (not looping, not the map view) shows a random score with a countdown.
    pub(super) fn tick_random(&mut self) {
        let t = self.ui_time;
        let duration = self.duration();
        let loaded = self.load.as_ref().is_some_and(|l| {
            l.loader.session.is_some()
                && !l.loader.is_preview()
                && l.map_view.is_none()
                && l.live.is_none()
        });
        let due = ending::random_due(
            loaded,
            t,
            duration,
            self.settings.truthy(keys::AUTOPLAY_RANDOM_SCORE),
            self.settings.truthy(keys::LOOP_REPLAYS),
            self.random.canceled,
            self.playlist.active,
        ) && self.opts.held.is_none();
        if !due {
            if self.random.shown {
                self.stop_countdown();
            }
            return;
        }
        if self.random.score.is_none() {
            let waiting = self
                .random
                .failed_at
                .is_some_and(|f| f.elapsed().as_secs() < RETRY_AFTER_SECONDS);
            if self.random.request.is_none() && !waiting {
                self.request_random(false);
            }
            return;
        }
        self.random.shown = true;
        if !self.random.countdown.running() {
            self.random.countdown.start();
            self.random.countdown_since = Some((Instant::now(), 0));
        }
        // A tick per second passed, as the page's 1 s interval.
        while let Some((since, ticks)) = self.random.countdown_since {
            if since.elapsed().as_secs_f64() < f64::from(ticks + 1) {
                break;
            }
            self.random.countdown_since = Some((since, ticks + 1));
            if self.random.countdown.tick() {
                let id = self.random.score.as_ref().map(|s| s.id.clone());
                self.play_random(id.unwrap_or_default(), false);
                break;
            }
        }
    }

    fn request_random(&mut self, fallback: bool) {
        let setting = self
            .settings
            .get(keys::RANDOM_SCORE_SOURCE)
            .and_then(Json::as_str)
            .map(str::to_owned);
        let id = self.net.get(
            &random_url(fallback, setting.as_deref()),
            Cache::None,
            false,
        );
        self.random.request = Some((id, fallback));
    }

    /// `picked`: the viewer chose it (the watch counts), not a countdown or the start page's Random replay.
    fn play_random(&mut self, id: String, picked: bool) {
        self.random.score = None;
        self.random.cover = None;
        self.stop_countdown();
        if id.is_empty() {
            return;
        }
        self.event("randomReplay", json!({"score": id}));
        self.auto_load = !picked;
        self.open_query(Source::Score(id), &bsr_shell_core::query::Params::default());
    }

    /// Logged out, only everyone's replays: the source goes back to All.
    pub(super) fn random_source_for_login(&mut self) {
        if self.account_player().is_none() && !self.settings.is(keys::RANDOM_SCORE_SOURCE, "all") {
            self.set(keys::RANDOM_SCORE_SOURCE, Json::str("all"));
        }
    }

    pub(super) fn random_reply(&mut self, reply: &Reply) -> bool {
        if let Some((_, fallback)) = self.random.request.filter(|(id, _)| *id == reply.id) {
            self.random.request = None;
            let text = reply
                .result
                .as_ref()
                .ok()
                .and_then(|bytes| std::str::from_utf8(bytes).ok())
                .filter(|text| bsr_shell_core::json::parse(text).is_ok());
            // A failing source (an error or no JSON) asks everyone's once.
            if text.is_none() && !fallback {
                self.request_random(true);
                return true;
            }
            match text.and_then(RandomScore::parse) {
                Some(score) => {
                    if std::mem::take(&mut self.random.play_at_once) {
                        self.play_random(score.id, false);
                        return true;
                    }
                    if image_host_allowed(&score.cover) {
                        self.random.cover_request =
                            Some(self.net.get(&score.cover, Cache::Immutable, false));
                    }
                    self.random.score = Some(score);
                    self.random.shown = true;
                }
                None => {
                    self.random.play_at_once = false;
                    self.random.failed_at = Some(Instant::now());
                }
            }
            return true;
        }
        if self.random.cover_request == Some(reply.id) {
            self.random.cover_request = None;
            self.random.cover = reply.result.as_ref().ok().map(|b| Arc::new(b.clone()));
            return true;
        }
        false
    }

    pub(super) fn random_view(&self) -> Option<RandomView> {
        let score = self.random.score.as_ref().filter(|_| self.random.shown)?;
        Some(RandomView {
            player: score.player.clone(),
            song: score.song.clone(),
            cover: self.random.cover.clone(),
            countdown: self.random.countdown.text.clone(),
        })
    }

    pub fn random_action(&mut self, action: RandomAction) {
        match action {
            RandomAction::Start => {
                let id = self.random.score.as_ref().map(|s| s.id.clone());
                if let Some(id) = id {
                    self.play_random(id, false);
                } else {
                    self.random.play_at_once = true;
                    if self.random.request.is_none() {
                        self.request_random(false);
                    }
                }
            }
            RandomAction::Cancel => {
                self.random.canceled = true;
                self.stop_countdown();
            }
            RandomAction::Reroll => {
                self.random.score = None;
                self.random.cover = None;
                self.random.countdown.restart_seconds();
                if self.random.request.is_none() {
                    self.request_random(false);
                }
            }
            RandomAction::Play => {
                let id = self.random.score.as_ref().map(|s| s.id.clone());
                if let Some(id) = id {
                    self.play_random(id, true);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn sources_as_the_page_names_them() {
        assert_eq!(
            super::random_url(false, Some("me")),
            "https://api.beatleader.com/score/random?scoreSource=self"
        );
        assert_eq!(
            super::random_url(true, Some("friends")),
            "https://api.beatleader.com/score/random?scoreSource=general"
        );
    }
}
