//! A replay's end: at the song's end or the recorded fail time it loops or finishes; then, unless it loops or a
//! playlist plays its own next replay, a random score after a 10 s countdown. The random score's source (all, friends,
//! me) can be picked only when logged in; a failing source falls back to everyone.

use bsr_shell_core::json::{self, Json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndAction {
    /// Back to 0.
    Loop,
    /// Paused at the end.
    Finish,
}

/// Checked every 10 ms (not per frame: a hidden tab runs no frames and its replay must still end there).
pub fn end_action(
    time: f64,
    duration: f64,
    fail_time: f64,
    playing: bool,
    loop_replays: bool,
) -> Option<EndAction> {
    if !playing || duration.is_nan() || duration <= 0.0 {
        return None;
    }
    (time >= duration || (fail_time > 0.0 && time >= fail_time)).then_some(if loop_replays {
        EndAction::Loop
    } else {
        EndAction::Finish
    })
}

/// The API's random score source for everyone's replays, and the fallback of the others.
pub const EVERYONE: &str = "general";

/// The randomScoreSource setting ("all", "friends", "me") as the API's source.
pub fn random_source(setting: Option<&str>) -> &'static str {
    match setting.filter(|s| !s.is_empty()).unwrap_or("all") {
        "friends" => "friends",
        "me" => "self",
        _ => EVERYONE,
    }
}

pub fn random_score_url(api_url: &str, source: &str) -> String {
    format!("{api_url}/score/random?scoreSource={source}")
}

/// Whether the countdown runs: the replay stands at its end (within 0.1 s), autoplayRandomScore, no loop, not canceled,
/// no playlist.
pub fn random_due(
    loaded: bool,
    time: f64,
    duration: f64,
    autoplay: bool,
    loop_replays: bool,
    canceled: bool,
    playlist_active: bool,
) -> bool {
    let at_end = loaded && duration > 0.0 && (time - duration).abs() < 0.1;
    !canceled && !playlist_active && autoplay && !loop_replays && at_end
}

/// The API's random score as the box shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct RandomScore {
    pub id: String,
    pub cover: String,
    pub song: String,
    pub player: String,
}

impl RandomScore {
    /// None when the reply lacks its song or player (the page's TypeError).
    pub fn parse(text: &str) -> Option<RandomScore> {
        let score = json::parse(text).ok()?;
        let song = score.get("song").filter(|s| **s != Json::Null)?;
        let player = score.get("player").filter(|p| **p != Json::Null)?;
        let text = |v: Option<&Json>| v.map_or_else(String::new, Json::to_js_string);
        Some(RandomScore {
            id: score
                .get("id")
                .map_or_else(|| "undefined".into(), Json::to_js_string),
            cover: text(song.get("cover")),
            song: text(song.get("name")),
            player: text(player.get("name")),
        })
    }
}

const COUNTDOWN_SECONDS: u32 = 10;

/// The countdown's text, a second at a time: empty from the start, the first tick writes "Next in 10 sec...", the
/// tenth plays. The text stays as the last tick left it.
#[derive(Clone, Debug, Default)]
pub struct Countdown {
    running: bool,
    seconds: u32,
    pub text: String,
}

impl Countdown {
    pub fn running(&self) -> bool {
        self.running
    }

    /// Starts it unless it runs: a later countdown does not show the last one's text during its first second.
    pub fn start(&mut self) {
        if !self.running {
            self.running = true;
            self.seconds = COUNTDOWN_SECONDS;
            self.text.clear();
        }
    }

    /// The reroll: 10 s again (a running countdown keeps running).
    pub fn restart_seconds(&mut self) {
        self.seconds = COUNTDOWN_SECONDS;
    }

    pub fn stop(&mut self) {
        self.running = false;
    }

    /// A second passed: true when the score plays now.
    pub fn tick(&mut self) -> bool {
        self.text = format!("Next in {} sec...", self.seconds);
        self.seconds = self.seconds.wrapping_sub(1);
        self.seconds == 0
    }
}
