//! The page's extras (web/extras.js): the random replay at the end, the context menu's links, the keys' toggles.

use std::sync::Arc;

use bsr_shell::json::Json;
use serde_json::{json, Value};

use super::{cover_host_ok, App};
use crate::load::{PreviewMap, Source};
use crate::net::{Cache, Reply};

/// The random replay's countdown, seconds.
const RANDOM_SECONDS: f64 = 10.0;

/// Logged out, every score source is "general".
fn random_url() -> String {
    format!(
        "{}/score/random?scoreSource=general",
        bsr_shell::sources::api_url("replayx.beatleader.com")
    )
}

/// A score's id, a number or a string.
pub(super) fn score_id(score: &Value) -> Option<String> {
    score["id"]
        .as_u64()
        .map(|i| i.to_string())
        .or_else(|| score["id"].as_str().map(str::to_owned))
}

#[derive(Default)]
pub(super) struct Random {
    score: Option<Value>,
    req: Option<u64>,
    cover_req: Option<u64>,
    cover: Option<Arc<Vec<u8>>>,
    /// The countdown's start.
    since: Option<std::time::Instant>,
    /// Until the next load.
    pub canceled: bool,
    /// A failed fetch waits 10 s before the next.
    failed_at: Option<std::time::Instant>,
    /// The start page's Random replay: the fetched score plays at once.
    instant: bool,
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
        let d = self.duration();
        let replay = self.load.as_ref().is_some_and(|l| {
            l.loader.session.is_some() && !l.loader.is_preview() && l.map_view.is_none()
        });
        let at_end = replay && d > 0.0 && (t - d).abs() < 0.1;
        // A playlist plays its own next replay.
        let on = !self.random.canceled
            && !self.playlist.active
            && self.settings.truthy("autoplayRandomScore")
            && !self.settings.truthy("loopReplays")
            && self.opts.held.is_none()
            && at_end;
        if !on {
            self.random.since = None;
            return;
        }
        match &self.random.score {
            None => {
                let waiting = self
                    .random
                    .failed_at
                    .is_some_and(|f| f.elapsed().as_secs() < 10);
                if self.random.req.is_none() && !waiting {
                    self.random.req = Some(self.net.get(&random_url(), Cache::None, false));
                }
            }
            Some(score) => {
                let since = *self
                    .random
                    .since
                    .get_or_insert_with(std::time::Instant::now);
                if since.elapsed().as_secs_f64() >= RANDOM_SECONDS {
                    let id = score_id(score).unwrap_or_default();
                    self.play_random(id);
                }
            }
        }
    }

    fn play_random(&mut self, id: String) {
        self.random.score = None;
        self.random.since = None;
        self.random.cover = None;
        if id.is_empty() {
            return;
        }
        self.event("randomReplay", json!({"score": id}));
        self.open_query(Source::Score(id), &bsr_shell::query::Params::default());
    }

    pub(super) fn random_reply(&mut self, reply: &Reply) -> bool {
        if self.random.req == Some(reply.id) {
            self.random.req = None;
            match reply
                .result
                .as_ref()
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(b).ok())
                .filter(|s| !s["id"].is_null())
            {
                Some(score) => {
                    let cover = score["song"]["cover"].as_str().unwrap_or("").to_owned();
                    if std::mem::take(&mut self.random.instant) {
                        let id = score_id(&score).unwrap_or_default();
                        self.play_random(id);
                        return true;
                    }
                    if cover_host_ok(&cover) {
                        self.random.cover_req = Some(self.net.get(&cover, Cache::Immutable, false));
                    }
                    self.random.score = Some(score);
                }
                None => {
                    self.random.instant = false;
                    self.random.failed_at = Some(std::time::Instant::now());
                }
            }
            return true;
        }
        if self.random.cover_req == Some(reply.id) {
            self.random.cover_req = None;
            self.random.cover = reply.result.as_ref().ok().map(|b| Arc::new(b.clone()));
            return true;
        }
        false
    }

    pub(super) fn random_view(&self) -> Option<RandomView> {
        let since = self.random.since?;
        let s = self.random.score.as_ref()?;
        Some(RandomView {
            player: s["player"]["name"].as_str().unwrap_or("").to_owned(),
            song: s["song"]["name"].as_str().unwrap_or("").to_owned(),
            cover: self.random.cover.clone(),
            seconds: (RANDOM_SECONDS - since.elapsed().as_secs_f64())
                .ceil()
                .max(1.0) as u32,
        })
    }

    /// Home: back to the empty start page in place. The per-load parts start over; Cinema and Vivify's videos close at
    /// their next tick through the new serial.
    pub fn go_home(&mut self) {
        if self.load.is_none() {
            return;
        }
        self.event("home", json!({"serial": self.serial}));
        self.drop_pending();
        self.load = None;
        self.serial += 1;
        self.env_load_show(false);
        self.audio.pause();
        self.audio.no_song();
        self.player.reset("", "");
        self.hits.reset(&mut self.audio);
        self.on_player(None);
        self.skip = Default::default();
        self.random = Random::default();
        self.map_settings_new_load();
        self.jd_new_load();
        let calls = self.applier.set_preview(&self.settings, false);
        self.dispatch(calls);
        let calls = self.cameras.set_preview(&mut self.settings, false);
        self.dispatch(calls);
        if self.playlist.active {
            self.playlist.active = false;
            self.event("playlist", json!({"closed": "home"}));
        }
    }

    /// The OS's media controls' metadata and state; None while nothing is loaded.
    pub fn media_state(&mut self) -> Option<crate::media::State> {
        let session = self.load.as_ref()?.loader.session.clone()?;
        let preview = self.load.as_ref().is_some_and(|l| l.loader.is_preview());
        let s = |k: &str| session[k].as_str().unwrap_or("").to_owned();
        let (title, sub, author, mapper) = (
            s("songName"),
            s("songSubName"),
            s("songAuthor"),
            s("mapper"),
        );
        // "Expert+", then the characteristic when not Standard.
        let (diff, mode) = self
            .load
            .as_ref()
            .map_or((String::new(), String::new()), |l| {
                (l.loader.difficulty.clone(), l.loader.mode.clone())
            });
        let diff = crate::ui::difficulty_name(&diff);
        let diff = if !diff.is_empty() && !mode.is_empty() && mode != "Standard" {
            format!("{diff} {mode}")
        } else {
            diff
        };
        let (artist, album) = if preview {
            (
                if author.is_empty() { sub } else { author },
                ["Map preview".to_owned(), diff, mapper]
                    .into_iter()
                    .filter(|x| !x.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · "),
            )
        } else {
            let player = self
                .card
                .player
                .as_ref()
                .and_then(|p| p["name"].as_str())
                .map(str::to_owned)
                .unwrap_or_default();
            (sub, player)
        };
        let (art_cover, _) = self.art();
        let cover = art_cover.or_else(|| self.cover.as_ref().and_then(|c| c.1.clone()));
        let playing = self.load.as_ref().is_some_and(|l| l.started)
            && self.opts.held.is_none()
            && self.audio.clock.playing;
        Some(crate::media::State {
            title,
            artist,
            album,
            cover,
            time: self.ui_time,
            duration: self.duration(),
            playing,
            speed: self.audio.clock.speed,
        })
    }

    /// Next / previous without a playlist: a random replay / this replay's start.
    pub fn media_command(&mut self, c: crate::media::Command) {
        use crate::media::Command as C;
        self.event("mediaCommand", json!({"command": format!("{c:?}")}));
        match c {
            C::TogglePlay => {
                self.had_gesture = true;
                self.toggle_play();
            }
            C::Step(dir) => {
                let skip = self.settings.num("skipSeconds");
                let step = (self.audio.clock.speed
                    * if skip.is_finite() { skip.max(0.0) } else { 0.0 })
                .max(0.01);
                let t = self.current_time();
                self.seek(t + dir as f64 * step);
            }
            C::SeekTo(t) => self.seek(t),
            C::Next => {
                if self.playlist.active {
                    self.playlist_go(1);
                } else {
                    self.random_action("start");
                }
            }
            C::Previous => {
                let at = self.playlist.current.as_ref().map(|c| c.0);
                if self.playlist.active && at.is_some_and(|i| i > 0) {
                    self.playlist_go(-1);
                } else if self
                    .load
                    .as_ref()
                    .is_some_and(|l| l.loader.session.is_some())
                {
                    self.seek(0.0);
                }
            }
        }
    }

    /// "start" (the start page's Random replay), "cancel", "reroll", else play now.
    pub fn random_action(&mut self, what: &str) {
        match what {
            "start" => {
                if self.random.score.is_some() {
                    self.random_action("now");
                } else if self.random.req.is_none() {
                    self.random.instant = true;
                    self.random.req = Some(self.net.get(&random_url(), Cache::None, false));
                } else {
                    self.random.instant = true;
                }
            }
            "cancel" => {
                self.random.canceled = true;
                self.random.since = None;
            }
            "reroll" => {
                self.random.score = None;
                self.random.since = None;
                self.random.cover = None;
            }
            _ => {
                let id = self.random.score.as_ref().and_then(score_id);
                if let Some(id) = id {
                    self.play_random(id);
                }
            }
        }
    }

    /// The page's URL of what plays; None for a local file or folder.
    pub fn copy_url(&mut self, with_time: bool, with_camera: bool) -> Option<String> {
        let l = self.load.as_ref()?;
        let mut p: Vec<(&str, String)> = Vec::new();
        let (mode, difficulty) = (l.loader.mode.clone(), l.loader.difficulty.clone());
        let is_url = |s: &str| s.starts_with("https://") || s.starts_with("http://");
        // A replay inside the map view: the map's form with its scoreId.
        if let (Some(mv), Some(id)) = (&l.map_view, &l.score_id) {
            match (&mv.map, l.loader.map_hash.as_ref()) {
                (PreviewMap::Key(k), _) => p.push(("id", k.clone())),
                (_, Some(h)) => p.push(("hash", h.clone())),
                _ => return None,
            }
            p.push(("difficulty", difficulty));
            p.push(("mode", mode));
            p.push(("scoreId", id.clone()));
        } else {
            match &l.loader.source {
                Source::Score(id) => p.push(("scoreId", id.clone())),
                Source::Link(link) if is_url(link) => p.push(("link", link.clone())),
                Source::Files { map, bsor } if is_url(map) && is_url(bsor) => {
                    p.push(("map", map.clone()));
                    p.push(("bsor", bsor.clone()));
                }
                Source::PlayerScore {
                    id,
                    hash,
                    player_id,
                    difficulty,
                    mode,
                    context,
                } => {
                    match (id, hash) {
                        (_, Some(h)) => p.push(("hash", h.clone())),
                        (Some(i), None) => p.push(("id", i.clone())),
                        _ => return None,
                    }
                    p.push(("playerID", player_id.clone()));
                    p.push(("difficulty", difficulty.clone()));
                    p.push(("mode", mode.clone()));
                    p.push(("context", context.clone()));
                }
                Source::Preview { map, .. } => {
                    match map {
                        PreviewMap::Key(k) => p.push(("id", k.clone())),
                        PreviewMap::Hash(h) => p.push(("hash", h.clone())),
                        PreviewMap::Zip(z) if is_url(z) => p.push(("mapLink", z.clone())),
                        PreviewMap::Leaderboard(_) => p.push(("hash", l.loader.map_hash.clone()?)),
                        _ => return None,
                    }
                    if !difficulty.is_empty() {
                        p.push(("difficulty", difficulty));
                        p.push(("mode", mode));
                    }
                }
                _ => return None,
            }
        }
        // The JD slider's value once moved, else the URL's.
        let jd = self.jd_url_param();
        if let Some(jd) = jd {
            p.push(("jd", jd));
        }
        // URLSearchParams.toString: application/x-www-form-urlencoded.
        let enc = |s: &str| {
            let mut out = String::new();
            for b in s.bytes() {
                match b {
                    b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                        out.push(b as char)
                    }
                    b' ' => out.push('+'),
                    _ => out += &format!("%{b:02X}"),
                }
            }
            out
        };
        let mut s = format!(
            "https://replayx.beatleader.com/?{}",
            p.iter()
                .map(|(k, v)| format!("{k}={}", enc(v)))
                .collect::<Vec<_>>()
                .join("&")
        );
        if with_camera {
            s += &format!("&{}", self.cameras.position_query());
        }
        if with_time {
            s += &format!(
                "&time={}&speed={}",
                (self.current_time() * 1000.0).round(),
                (self.base_speed() * 100.0).round()
            );
        }
        Some(s)
    }

    pub fn copy_link(&mut self, with_time: bool, with_camera: bool) {
        match self.copy_url(with_time, with_camera) {
            Some(u) => {
                crate::platform::set_clipboard_text(&u);
                self.event("copied", json!({"url": u}));
                self.notify("Link copied", "link");
            }
            None => self.notify("A local file has no link", "link"),
        }
    }

    /// The time the crash box's Reload starts again at, once the replay played.
    pub fn current_time_after_crash(&self) -> Option<f64> {
        self.load
            .as_ref()
            .filter(|l| l.started)
            .map(|_| self.ui_time)
    }

    pub fn toggle_loop(&mut self) {
        let on = !self.settings.truthy("loopReplays");
        self.set("loopReplays", Json::Bool(on));
        self.notify(
            if on {
                "Loop Replays: On"
            } else {
                "Loop Replays: Off"
            },
            "repeat",
        );
    }

    /// The master by 0.05 (fine: 0.025).
    pub fn volume_step(&mut self, up: bool, fine: bool) {
        let master = bsr_shell::settings_apply::volume_levels(&self.settings).master;
        let v = bsr_shell::settings_apply::step_volume(master, up, fine);
        self.apply(crate::ui::Action::Volume("volume", v));
        self.notify(
            &format!("Volume: {}%", (v * 100.0).round()),
            if up { "volume-up" } else { "volume-down" },
        );
    }

    /// The master only.
    pub fn toggle_mute(&mut self) {
        match self.muted_volume.take() {
            None => {
                self.muted_volume =
                    Some(bsr_shell::settings_apply::volume_levels(&self.settings).master);
                self.apply(crate::ui::Action::Volume("volume", 0.0));
                self.notify("Muted", "volume-mute");
            }
            Some(master) => {
                self.apply(crate::ui::Action::Volume("volume", master));
                self.notify("Unmuted", "volume-up");
            }
        }
    }

    /// A beat (fine: 0.1 beat) through the map's BPM changes.
    pub fn beat_step(&mut self, forward: bool, fine: bool) {
        if !self
            .load
            .as_ref()
            .is_some_and(|l| l.loader.session.is_some())
        {
            return;
        }
        let step = if fine { 0.1 } else { 1.0 } * if forward { 1.0 } else { -1.0 };
        let t = self.current_time();
        let to = self
            .player
            .beat_to_time((self.player.time_to_beat(t as f32) as f64 + step) as f32)
            as f64;
        self.seek(to.max(0.0));
        self.notify(
            &format!(
                "{}{}",
                if forward { "+" } else { "-" },
                if fine { "0.1 Beat" } else { "1 Beat" }
            ),
            if forward {
                "step-forward"
            } else {
                "step-backward"
            },
        );
    }

    pub fn toggle_slow_mo(&mut self) {
        let on = !self.settings.truthy("autoSpeedControls");
        self.set("autoSpeedControls", Json::Bool(on));
        self.notify(
            if on {
                "Slow-mo on mistakes: On"
            } else {
                "Slow-mo on mistakes: Off"
            },
            "robot",
        );
    }

    /// The skip, then a second without checks.
    fn skip_to(&mut self, t: f64) {
        self.event("skipTo", json!({"to": t}));
        self.seek(t);
        self.skip.cooldown_until =
            Some(std::time::Instant::now() + std::time::Duration::from_millis(SKIP_COOLDOWN_MS));
    }

    pub fn skip_intro_key(&mut self) {
        let kind = self.skip.kind;
        if !kind.is_empty() {
            self.notify(
                if kind == "intro" {
                    "Skip Intro"
                } else {
                    "Skip Outro"
                },
                "forward-fast",
            );
        }
        self.skip_now();
    }

    pub(super) fn skip_now(&mut self) {
        match self.skip.kind {
            "intro" => {
                if let Some(t) = self.skip.intro {
                    self.skip_to(t);
                }
            }
            "outro" => {
                if let Some(t) = self.skip.outro {
                    self.skip_to(t);
                }
            }
            _ => {}
        }
        self.skip.kind = "";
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
        if self
            .skip
            .cooldown_until
            .is_some_and(|u| std::time::Instant::now() < u)
        {
            return;
        }
        let playing = self.audio.clock.playing;
        let before = self.skip.kind;
        self.tick_skip_kind(t, playing);
        if self.skip.kind != before {
            self.event("skip", json!({"kind": self.skip.kind, "t": t, "intro": self.skip.intro, "outro": self.skip.outro}));
        }
    }

    fn tick_skip_kind(&mut self, t: f64, playing: bool) {
        match (self.skip.intro, self.skip.last_object, self.skip.outro) {
            (Some(intro), _, _) if playing && t <= intro && t > 0.5 => {
                if self.settings.truthy("autoSkipIntro") {
                    self.skip_to(intro);
                } else {
                    self.skip.kind = "intro";
                }
            }
            (_, Some(last), Some(outro)) if playing && t >= last && t < outro => {
                if self.settings.truthy("autoSkipOutro") {
                    self.skip_to(outro);
                } else {
                    self.skip.kind = "outro";
                }
            }
            _ => self.skip.kind = "",
        }
    }
}

const SKIP_COOLDOWN_MS: u64 = 1000;

#[derive(Default)]
pub(super) struct IntroSkip {
    intro: Option<f64>,
    outro: Option<f64>,
    last_object: Option<f64>,
    duration: f64,
    cooldown_until: Option<std::time::Instant>,
    /// The button shown: "intro", "outro" or "".
    pub kind: &'static str,
}
