use serde_json::json;

use super::App;
use crate::app::setting_keys as keys;
use crate::integration::media_session::{Command, State};
use crate::ui::RandomAction;

impl App {
    /// The OS's media controls' metadata and state; None while nothing is loaded.
    pub fn media_state(&mut self) -> Option<State> {
        let session = self.load.as_ref()?.loader.session.clone()?;
        let preview = self.load.as_ref().is_some_and(|l| l.loader.is_preview());
        let text = |key: &str| session[key].as_str().unwrap_or("").to_owned();
        let (title, sub, author, mapper) = (
            text("songName"),
            text("songSubName"),
            text("songAuthor"),
            text("mapper"),
        );
        let (difficulty, mode) = self
            .load
            .as_ref()
            .map_or((String::new(), String::new()), |l| {
                (l.loader.difficulty.clone(), l.loader.mode.clone())
            });
        // "Expert+", then the characteristic when not Standard.
        let difficulty = crate::ui::difficulty_name(&difficulty);
        let difficulty = if !difficulty.is_empty() && !mode.is_empty() && mode != "Standard" {
            format!("{difficulty} {mode}")
        } else {
            difficulty
        };
        let (artist, album) = if preview {
            (
                if author.is_empty() { sub } else { author },
                ["Map preview".to_owned(), difficulty, mapper]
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
            && (self.audio.clock.playing || self.scrub_held());
        Some(State {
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
    pub fn media_command(&mut self, command: Command) {
        self.event("mediaCommand", json!({"command": format!("{command:?}")}));
        match command {
            Command::TogglePlay => {
                self.had_gesture = true;
                self.toggle_play();
            }
            Command::Step(direction) => {
                let skip = self.settings.num(keys::SKIP_SECONDS);
                let step = (self.audio.clock.speed
                    * if skip.is_finite() { skip.max(0.0) } else { 0.0 })
                .max(0.01);
                let t = self.current_time();
                self.seek(t + direction as f64 * step);
            }
            Command::SeekTo(t) => self.seek(t),
            Command::Next => {
                if self.playlist.active {
                    self.playlist_go(1);
                } else {
                    self.random_action(RandomAction::Start);
                }
            }
            Command::Previous => {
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
}
