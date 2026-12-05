use std::sync::Arc;
use std::time::Instant;

use bsr_shell_core::json::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use super::{image_host_allowed, App};
use crate::app::setting_keys as keys;
use crate::load::Source;
use crate::net::{json, Cache, Reply};
use crate::ui::RandomAction;

const COUNTDOWN_SECONDS: f64 = 10.0;
const RETRY_AFTER_SECONDS: u64 = 10;
const EVERYONE: &str = "general";

/// The randomScoreSource setting's API names.
fn api_source(setting: &str) -> &'static str {
    match setting {
        "friends" => "friends",
        "me" => "self",
        _ => EVERYONE,
    }
}

fn random_url(source: &str) -> String {
    format!(
        "{}/score/random?scoreSource={source}",
        bsr_shell_core::sources::api_url("replayx.beatleader.com")
    )
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct RandomScore {
    #[serde(deserialize_with = "json::present")]
    id: Option<Value>,
    #[serde(deserialize_with = "json::object")]
    song: RandomSong,
    #[serde(deserialize_with = "json::object")]
    player: RandomPlayer,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct RandomSong {
    #[serde(deserialize_with = "json::string")]
    name: String,
    #[serde(deserialize_with = "json::string")]
    cover: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct RandomPlayer {
    #[serde(deserialize_with = "json::string")]
    name: String,
}

impl RandomScore {
    fn has_id(&self) -> bool {
        self.id.as_ref().is_some_and(|id| !id.is_null())
    }

    fn id_text(&self) -> Option<String> {
        self.id.as_ref().and_then(json::id_of)
    }
}

#[derive(Default)]
pub(super) struct Random {
    score: Option<RandomScore>,
    /// The request and the source it asked; a failing source falls back to everyone.
    request: Option<(u64, &'static str)>,
    cover_request: Option<u64>,
    cover: Option<Arc<Vec<u8>>>,
    countdown_since: Option<Instant>,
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
    /// Whole seconds left.
    pub seconds: u32,
}

impl App {
    /// A replay's end (not looping, not the map view) shows a random score with a countdown.
    pub(super) fn tick_random(&mut self) {
        let t = self.ui_time;
        let duration = self.duration();
        let replay = self.load.as_ref().is_some_and(|l| {
            l.loader.session.is_some()
                && !l.loader.is_preview()
                && l.map_view.is_none()
                && l.live.is_none()
        });
        let at_end = replay && duration > 0.0 && (t - duration).abs() < 0.1;
        // A playlist plays its own next replay.
        let on = !self.random.canceled
            && !self.playlist.active
            && self.settings.truthy(keys::AUTOPLAY_RANDOM_SCORE)
            && !self.settings.truthy(keys::LOOP_REPLAYS)
            && self.opts.held.is_none()
            && at_end;
        if !on {
            self.random.countdown_since = None;
            return;
        }
        match &self.random.score {
            None => {
                let waiting = self
                    .random
                    .failed_at
                    .is_some_and(|f| f.elapsed().as_secs() < RETRY_AFTER_SECONDS);
                if self.random.request.is_none() && !waiting {
                    self.request_random();
                }
            }
            Some(score) => {
                let since = *self.random.countdown_since.get_or_insert_with(Instant::now);
                if since.elapsed().as_secs_f64() >= COUNTDOWN_SECONDS {
                    let id = score.id_text().unwrap_or_default();
                    self.play_random(id, false);
                }
            }
        }
    }

    fn request_random(&mut self) {
        let setting = self
            .settings
            .get(keys::RANDOM_SCORE_SOURCE)
            .and_then(Json::as_str)
            .unwrap_or("all");
        self.request_random_from(api_source(setting));
    }

    fn request_random_from(&mut self, source: &'static str) {
        let id = self.net.get(&random_url(source), Cache::None, false);
        self.random.request = Some((id, source));
    }

    /// `picked`: the viewer chose it (the watch counts), not a countdown or the start page's Random replay.
    fn play_random(&mut self, id: String, picked: bool) {
        self.random.score = None;
        self.random.countdown_since = None;
        self.random.cover = None;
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
        if let Some((_, source)) = self.random.request.filter(|(id, _)| *id == reply.id) {
            self.random.request = None;
            let score = reply
                .result
                .as_ref()
                .ok()
                .and_then(|bytes| json::parse::<RandomScore>(bytes))
                .filter(RandomScore::has_id);
            if score.is_none() && source != EVERYONE {
                self.request_random_from(EVERYONE);
                return true;
            }
            match score {
                Some(score) => {
                    if std::mem::take(&mut self.random.play_at_once) {
                        self.play_random(score.id_text().unwrap_or_default(), false);
                        return true;
                    }
                    if image_host_allowed(&score.song.cover) {
                        self.random.cover_request =
                            Some(self.net.get(&score.song.cover, Cache::Immutable, false));
                    }
                    self.random.score = Some(score);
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
        let since = self.random.countdown_since?;
        let score = self.random.score.as_ref()?;
        Some(RandomView {
            player: score.player.name.clone(),
            song: score.song.name.clone(),
            cover: self.random.cover.clone(),
            seconds: (COUNTDOWN_SECONDS - since.elapsed().as_secs_f64())
                .ceil()
                .max(1.0) as u32,
        })
    }

    pub fn random_action(&mut self, action: RandomAction) {
        match action {
            RandomAction::Start => {
                let id = self.random.score.as_ref().and_then(RandomScore::id_text);
                if let Some(id) = id {
                    self.play_random(id, false);
                } else if self.random.request.is_none() {
                    self.random.play_at_once = true;
                    self.request_random();
                } else {
                    self.random.play_at_once = true;
                }
            }
            RandomAction::Cancel => {
                self.random.canceled = true;
                self.random.countdown_since = None;
            }
            RandomAction::Reroll => {
                self.random.score = None;
                self.random.countdown_since = None;
                self.random.cover = None;
            }
            RandomAction::Play => {
                let id = self.random.score.as_ref().and_then(RandomScore::id_text);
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
        for (setting, api) in [
            ("all", "general"),
            ("friends", "friends"),
            ("me", "self"),
            ("", "general"),
            ("x", "general"),
        ] {
            assert_eq!(super::api_source(setting), api, "{setting:?}");
        }
        assert_eq!(
            super::random_url("self"),
            "https://api.beatleader.com/score/random?scoreSource=self"
        );
    }
}
